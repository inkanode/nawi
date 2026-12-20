//! Hook thread: WH_KEYBOARD_LL (+ WH_MOUSE_LL while the mouse filter is on), own message loop, on-demand flush timer.
use crate::decide::{Action, Decider, Pend};
use crate::mouse;
use crate::settings::{self, DEFAULT, MOUSE_DEFAULT};
use crate::track::{Held, Tracker};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Mutex};
use std::thread::{JoinHandle, LocalKey};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_CHANGED: u32 = WM_APP + 2;
const WM_CONFIGURE: u32 = WM_APP + 1;
const WM_FILTER: u32 = WM_APP + 6;
const MAX_EVENTS: usize = 200;

pub static BLOCKED: AtomicU32 = AtomicU32::new(0);
pub static UI_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTIFIED: AtomicBool = AtomicBool::new(false);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
static LOG: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
static HELD: Mutex<Held> = Mutex::new(Held::new());
/// Per-id "goes through the debouncer" table, written by the UI thread and copied by the hook thread on `WM_FILTER`.
static FILTER: Mutex<[bool; 256]> = Mutex::new([true; 256]);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Blocked,
    Near,
    Normal,
}

#[derive(Clone)]
pub struct Event {
    pub time: String,
    pub key: String,
    /// vkCode of the key, or the mouse button id (VK_LBUTTON...).
    pub id: u32,
    /// press duration in ms; None when unknown.
    pub dur: Option<u32>,
    pub kind: Kind,
}

thread_local! {
    static DECIDER: RefCell<Decider> = const { RefCell::new(Decider::new(DEFAULT)) };
    static MDECIDER: RefCell<Decider> = const { RefCell::new(Decider::new(MOUSE_DEFAULT)) };
    static MHOOK: Cell<HHOOK> = Cell::new(HHOOK(std::ptr::null_mut()));
    static MOUSE_ENABLED: Cell<bool> = const { Cell::new(true) };
    static FILTERED: RefCell<[bool; 256]> = const { RefCell::new([true; 256]) };
    static TRACK: RefCell<Tracker> = const { RefCell::new(Tracker::new()) };
    static PRESS_KIND: RefCell<[Kind; 256]> = const { RefCell::new([Kind::Normal; 256]) };
    static TIMER: Cell<(usize, u32, u32)> = const { Cell::new((0, 0, 0)) };
    static ENABLED: Cell<bool> = const { Cell::new(true) };
}

pub fn snapshot() -> Vec<Event> {
    LOG.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default()
}

/// Names of the keys physically held now, in press order.
pub fn held() -> Vec<String> {
    HELD.lock().map(|h| h.names()).unwrap_or_default()
}

fn held_change(f: impl FnOnce(&mut Held) -> bool) {
    if HELD.lock().is_ok_and(|mut h| f(&mut h)) {
        notify();
    }
}

/// Drops held keys `is_down` reports as released (a missed key-up). Runs under the hook's mutex.
pub fn release_stale(is_down: impl Fn(u32) -> bool) {
    held_change(|h| h.prune(is_down));
}

/// Called by the UI thread; coalesced so a burst of events posts one message.
pub fn clear_notified() {
    NOTIFIED.store(false, Relaxed);
}

fn notify() {
    let h = UI_HWND.load(Relaxed);
    if h != 0 && !NOTIFIED.swap(true, Relaxed) {
        unsafe {
            if PostMessageW(Some(HWND(h as *mut _)), WM_CHANGED, WPARAM(0), LPARAM(0)).is_err() {
                NOTIFIED.store(false, Relaxed);
            }
        }
    }
}

pub fn is_modifier(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C)
}

fn key_input(vk: u32, scan: u32, ll_flags: KBDLLHOOKSTRUCT_FLAGS, up: bool) -> INPUT {
    let mut f = KEYBD_EVENT_FLAGS(0);
    if up {
        f |= KEYEVENTF_KEYUP;
    }
    if ll_flags.contains(LLKHF_EXTENDED) {
        f |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk as u16), wScan: scan as u16, dwFlags: f, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn mouse_input(id: u32, up: bool) -> INPUT {
    let (flags, data) = mouse::input(id, up);
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// The mouse filter runs only while both it and the master switch are on.
fn mouse_on() -> bool {
    ENABLED.get() && MOUSE_ENABLED.get()
}

fn send(inputs: &[INPUT]) -> usize {
    unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) as usize }
}

fn key_name(vk: u32, scan: u32, flags: KBDLLHOOKSTRUCT_FLAGS) -> String {
    let mut lparam = ((scan & 0xff) << 16) as i32;
    if flags.contains(LLKHF_EXTENDED) {
        lparam |= 1 << 24;
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetKeyNameTextW(lparam, &mut buf) };
    if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        format!("0x{vk:02X}")
    }
}

/// Display name of a keyboard vkCode or mouse button id (cache it; this calls Win32).
pub fn id_name(id: u32) -> String {
    if mouse::IDS.contains(&id) {
        return mouse::name(id).to_string();
    }
    let sc = unsafe { MapVirtualKeyW(id, MAPVK_VK_TO_VSC_EX) };
    let ext = matches!(sc >> 8, 0xE0 | 0xE1) || matches!(id, 0x90 | 0x6F);
    key_name(id, sc & 0xff, if ext { LLKHF_EXTENDED } else { KBDLLHOOKSTRUCT_FLAGS(0) })
}

/// Sets which ids go through the debouncer (see `settings::filtered`) and tells the hook thread.
pub fn set_filter(mode: u32, keys: &[u32]) {
    if let Ok(mut t) = FILTER.lock() {
        *t = settings::table(mode, keys);
    }
    post(WM_FILTER, WPARAM(0), LPARAM(0));
}

fn is_filtered(id: u32) -> bool {
    FILTERED.with(|f| f.borrow().get(id as usize).copied().unwrap_or(true))
}

fn set_press_kind(id: u32, kind: Kind) {
    PRESS_KIND.with(|k| {
        if let Some(s) = k.borrow_mut().get_mut(id as usize) {
            *s = kind;
        }
    });
}

/// Kind decided at the down of the press that is now being released.
fn press_kind(id: u32) -> Kind {
    PRESS_KIND.with(|k| k.borrow().get(id as usize).copied().unwrap_or(Kind::Normal))
}

fn record(vk: u32, scan: u32, flags: KBDLLHOOKSTRUCT_FLAGS, dur: Option<u32>, kind: Kind) {
    record_named(key_name(vk, scan, flags), vk, dur, kind);
}

fn record_named(key: String, id: u32, dur: Option<u32>, kind: Kind) {
    let t = unsafe { GetLocalTime() };
    let ev = Event { time: format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond), key, id, dur, kind };
    if let Ok(mut l) = LOG.lock() {
        l.push_front(ev);
        l.truncate(MAX_EVENTS);
    }
    notify();
}

fn schedule_timer() -> bool {
    let now = unsafe { GetTickCount() };
    let delay = DECIDER.with(|d| d.borrow().next_delay(now)).into_iter().chain(MDECIDER.with(|d| d.borrow().next_delay(now))).min();
    let Some(delay) = delay else {
        disarm_timer();
        return true;
    };
    let interval = delay.max(USER_TIMER_MINIMUM);
    let (id, armed_at, previous) = TIMER.get();
    if id != 0 && previous.saturating_sub(now.wrapping_sub(armed_at)) <= interval {
        return true;
    }
    disarm_timer();
    let id = unsafe { SetTimer(None, 0, interval, None) };
    TIMER.set((id, now, interval));
    id != 0
}

fn disarm_timer() {
    let (id, _, _) = TIMER.replace((0, 0, 0));
    if id != 0 {
        unsafe { let _ = KillTimer(None, id); }
    }
}

/// Releases held-back ups that are due (all of them when `all` or that filter is off).
fn flush(all: bool) {
    flush_with(&DECIDER, all || !ENABLED.get(), |vk, p| key_input(vk, p.scan, KBDLLHOOKSTRUCT_FLAGS(p.flags), true));
    flush_with(&MDECIDER, all || !mouse_on(), |id, _| mouse_input(id, true));
}

fn flush_with(decider: &'static LocalKey<RefCell<Decider>>, all: bool, input: fn(u32, Pend) -> INPUT) {
    flush_by(decider, input, |d, f| d.drain_due(unsafe { GetTickCount() }, all, f));
}

/// Sends the key-ups `drain` takes out of the decider; the ones SendInput refuses go back as pending.
fn flush_by(decider: &'static LocalKey<RefCell<Decider>>, input: fn(u32, Pend) -> INPUT, drain: impl FnOnce(&mut Decider, &mut dyn FnMut(u32, Pend))) {
    let mut due = Vec::new();
    decider.with(|d| drain(&mut d.borrow_mut(), &mut |vk, p| due.push((vk, p))));
    if due.is_empty() {
        return;
    }
    let ups: Vec<_> = due.iter().map(|&(vk, p)| input(vk, p)).collect();
    let sent = send(&ups);
    if sent < due.len() {
        decider.with(|d| {
            let mut d = d.borrow_mut();
            for (vk, p) in due.into_iter().skip(sent) {
                d.restore_pending(vk, p);
            }
        });
    }
}

fn blocked_total() -> u32 {
    let n = |d: &'static LocalKey<RefCell<Decider>>| d.with(|d| d.borrow().blocked);
    n(&DECIDER).saturating_add(n(&MDECIDER))
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && ENABLED.get() {
        let k = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if !k.flags.contains(LLKHF_INJECTED) {
            let up = wparam.0 as u32 == WM_KEYUP || wparam.0 as u32 == WM_SYSKEYUP;
            held_change(|h| if up { h.up(k.vkCode) } else { h.down(k.vkCode, || key_name(k.vkCode, k.scanCode, k.flags)) });
            let (real, dur) = TRACK.with(|t| {
                let mut t = t.borrow_mut();
                if up {
                    (false, t.up(k.vkCode, k.time))
                } else {
                    (t.press(k.vkCode, k.time), None)
                }
            });
            if let Some(dur) = dur {
                record(k.vkCode, k.scanCode, k.flags, Some(dur), press_kind(k.vkCode));
            }
            if is_modifier(k.vkCode) {
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if !is_filtered(k.vkCode) {
                if real {
                    set_press_kind(k.vkCode, Kind::Normal);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            let out = DECIDER.with(|d| d.borrow_mut().decide(k.vkCode, k.scanCode, k.flags.0, up, k.time));
            let mut action = out.action;
            if let Action::Replay(held) = out.action {
                let inputs = [
                    key_input(k.vkCode, held.scan, KBDLLHOOKSTRUCT_FLAGS(held.flags), true),
                    key_input(k.vkCode, k.scanCode, k.flags, false),
                ];
                if send(&inputs) != inputs.len() {
                    action = Action::Pass;
                }
            }
            if let Some(note) = out.note {
                if note.blocked {
                    BLOCKED.store(blocked_total(), Relaxed);
                }
            }
            if real {
                set_press_kind(k.vkCode, out.note.map_or(Kind::Normal, |n| if n.blocked { Kind::Blocked } else { Kind::Near }));
            }
            if out.action != Action::Pass && !schedule_timer() {
                if up {
                    DECIDER.with(|d| d.borrow_mut().forget_up(k.vkCode));
                    action = Action::Pass;
                }
                flush(true);
            }
            if action != Action::Pass {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && mouse_on() {
        let m = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        if m.flags & LLMHF_INJECTED == 0 {
            if let Some((id, up)) = mouse::button(wparam.0 as u32, m.mouseData) {
                held_change(|h| if up { h.up(id) } else { h.down(id, || mouse::name(id).to_string()) });
                let (real, dur) = TRACK.with(|t| {
                    let mut t = t.borrow_mut();
                    if up {
                        (false, t.up(id, m.time))
                    } else {
                        (t.press(id, m.time), None)
                    }
                });
                if let Some(dur) = dur {
                    record_named(mouse::name(id).to_string(), id, Some(dur), press_kind(id));
                }
                if !is_filtered(id) {
                    if real {
                        set_press_kind(id, Kind::Normal);
                    }
                    return CallNextHookEx(None, code, wparam, lparam);
                }
                let out = MDECIDER.with(|d| d.borrow_mut().decide(id, 0, 0, up, m.time));
                let mut action = out.action;
                if let Action::Replay(_) = out.action {
                    let inputs = [mouse_input(id, true), mouse_input(id, false)];
                    if send(&inputs) != inputs.len() {
                        action = Action::Pass;
                    }
                }
                if let Some(note) = out.note {
                    if note.blocked {
                        BLOCKED.store(blocked_total(), Relaxed);
                    }
                }
                if real {
                    set_press_kind(id, out.note.map_or(Kind::Normal, |n| if n.blocked { Kind::Blocked } else { Kind::Near }));
                }
                if out.action != Action::Pass && !schedule_timer() {
                    if up {
                        MDECIDER.with(|d| d.borrow_mut().forget_up(id));
                        action = Action::Pass;
                    }
                    flush(true);
                }
                if action != Action::Pass {
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Installs WH_MOUSE_LL only while the mouse filter is on, so an idle filter costs no per-move callbacks.
unsafe fn sync_mouse_hook() {
    let cur = MHOOK.get();
    if mouse_on() && cur.is_invalid() {
        let hmod = GetModuleHandleW(None).unwrap_or_default();
        if let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(HINSTANCE(hmod.0)), 0) {
            MHOOK.set(h);
        }
    } else if !mouse_on() && !cur.is_invalid() {
        let _ = UnhookWindowsHookEx(MHOOK.replace(HHOOK(std::ptr::null_mut())));
    }
}

/// Starts the hook thread. Err when the hook cannot be installed.
pub fn start(threshold: u32, enabled: bool, mouse_threshold: u32, mouse_enabled: bool) -> Result<JoinHandle<()>, ()> {
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::Builder::new().spawn(move || unsafe {
        DECIDER.with(|d| d.borrow_mut().threshold = threshold);
        MDECIDER.with(|d| d.borrow_mut().threshold = mouse_threshold);
        ENABLED.set(enabled);
        MOUSE_ENABLED.set(mouse_enabled);
        FILTERED.with(|f| *f.borrow_mut() = FILTER.lock().map_or([true; 256], |t| *t));
        held_change(Held::clear);
        let hmod = GetModuleHandleW(None).unwrap_or_default();
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), Some(HINSTANCE(hmod.0)), 0);
        let Ok(hook) = hook else {
            let _ = tx.send(false);
            return;
        };
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // create the message queue
        THREAD_ID.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(true);
        sync_mouse_hook();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                WM_TIMER if msg.wParam.0 == TIMER.get().0 => {
                    disarm_timer();
                    flush(false);
                    if !schedule_timer() {
                        flush(true);
                    }
                }
                WM_FILTER => {
                    let new = FILTER.lock().map_or([true; 256], |t| *t);
                    let old = FILTERED.with(|f| std::mem::replace(&mut *f.borrow_mut(), new));
                    // An id that stops being filtered must not keep a held-back key-up (it would stay pressed).
                    let gone = |id: u32| old.get(id as usize) == Some(&true) && new.get(id as usize) == Some(&false);
                    flush_by(&DECIDER, |vk, p| key_input(vk, p.scan, KBDLLHOOKSTRUCT_FLAGS(p.flags), true), |d, f| d.drain_ids(gone, f));
                    flush_by(&MDECIDER, |id, _| mouse_input(id, true), |d, f| d.drain_ids(gone, f));
                    if !schedule_timer() {
                        flush(true);
                    }
                }
                WM_CONFIGURE => {
                    let on = msg.lParam.0 & 1 != 0;
                    let (was_on, was_mouse) = (ENABLED.replace(on), mouse_on());
                    MOUSE_ENABLED.set(msg.lParam.0 & 2 != 0);
                    if on != was_on {
                        held_change(Held::clear);
                    } else if was_mouse != mouse_on() {
                        held_change(|h| h.forget(&mouse::IDS));
                    }
                    DECIDER.with(|d| {
                        let mut d = d.borrow_mut();
                        d.threshold = (msg.wParam.0 & 0xffff) as u32;
                        if !on {
                            d.clear_history();
                        }
                    });
                    MDECIDER.with(|d| {
                        let mut d = d.borrow_mut();
                        d.threshold = (msg.wParam.0 >> 16) as u32;
                        if !mouse_on() {
                            d.clear_history();
                        }
                    });
                    TRACK.with(|t| {
                        if !on {
                            t.borrow_mut().clear();
                        } else if !mouse_on() {
                            t.borrow_mut().forget(&mouse::IDS);
                        }
                    });
                    flush(false);
                    sync_mouse_hook();
                    if !schedule_timer() {
                        flush(true);
                    }
                }
                _ => {}
            }
        }
        flush(true);
        disarm_timer();
        let _ = UnhookWindowsHookEx(MHOOK.replace(HHOOK(std::ptr::null_mut())));
        let _ = UnhookWindowsHookEx(hook);
    }).map_err(|_| ())?;
    if rx.recv().unwrap_or(false) {
        Ok(handle)
    } else {
        Err(())
    }
}

pub fn configure(threshold: u32, enabled: bool, mouse_threshold: u32, mouse_enabled: bool) {
    post(WM_CONFIGURE, WPARAM((threshold | mouse_threshold << 16) as usize), LPARAM(enabled as isize | (mouse_enabled as isize) << 1));
}

fn post(msg: u32, wp: WPARAM, lp: LPARAM) {
    unsafe {
        let _ = PostThreadMessageW(THREAD_ID.load(Relaxed), msg, wp, lp);
    }
}

/// Flushes pending key-ups, removes the hook and joins the thread.
pub fn stop(handle: JoinHandle<()>) {
    post(WM_QUIT, WPARAM(0), LPARAM(0));
    let _ = handle.join();
}
