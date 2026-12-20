mod decide;
mod engine;
pub mod i18n;
pub mod icons;
mod install;
mod mouse;
mod settings;
mod startup;
mod track;
mod ui;

use std::cell::RefCell;
use std::ffi::c_void;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use ui::{window_height_for, Cmd, Fonts, Id, Painter, Theme, Ui, DARK, H, LIGHT, MIN_H, W};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02a3;
const WM_TRAY: u32 = WM_APP + 1;
const WM_STARTUP: u32 = WM_APP + 3;
const WM_QUIT_APP: u32 = WM_APP + 4;
const WM_SETUP_DONE: u32 = WM_APP + 5;
const HELD_TIMER: usize = 1;
const HELD_POLL_MS: u32 = 250;
const TRAY_TIMER: usize = 2;
/// How long the tray shows the blocked icon after a bounce (tokens.css --tray-hold).
const TRAY_HOLD_MS: u32 = 900;
const ANIM_TIMER: usize = 3;
const CLASS: PCWSTR = w!("NawiWindow");
const SETUP_CLASS: PCWSTR = w!("NawiSetupWindow");
const UNINSTALL_CLASS: PCWSTR = w!("NawiUninstallWindow");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

static MSG_TASKBAR: AtomicU32 = AtomicU32::new(0);
static MSG_SHOW: AtomicU32 = AtomicU32::new(0);
static SETUP_ERR: Mutex<Option<String>> = Mutex::new(None);

struct Gfx {
    d2d: ID2D1Factory,
    fonts: Fonts,
}

struct Target {
    rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
}

struct App {
    hwnd: HWND,
    ui: Ui,
    gfx: Option<Gfx>,
    target: Option<Target>,
    tracking: bool,
    /// Tray icons: on, paused, blocked.
    icons: [HICON; 3],
    /// A bounce was blocked less than TRAY_HOLD_MS ago.
    recent_block: bool,
    /// Apps use the dark theme.
    dark: bool,
    /// Last animation frame, while the animation timer runs.
    anim_last: Option<std::time::Instant>,
    hook: Option<std::thread::JoinHandle<()>>,
    held_timer: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

impl Drop for App {
    fn drop(&mut self) {
        destroy_icons(self.icons);
    }
}

fn destroy_icons(icons: [HICON; 3]) {
    for icon in icons {
        if !icon.is_invalid() {
            unsafe { let _ = DestroyIcon(icon); }
        }
    }
}

impl Gfx {
    fn new() -> windows::core::Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let fonts = Fonts::new(&d2d, i18n::current().code())?;
            Ok(Gfx { d2d, fonts })
        }
    }

    fn target(&self, hwnd: HWND, dpi: f32) -> windows::core::Result<Target> {
        unsafe {
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_UNKNOWN, alphaMode: D2D1_ALPHA_MODE_UNKNOWN },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width: (rc.right - rc.left).max(1) as u32, height: (rc.bottom - rc.top).max(1) as u32 },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self.d2d.CreateHwndRenderTarget(&props, &hp)?;
            let brush = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)?;
            Ok(Target { rt, brush })
        }
    }
}

impl Target {
    fn paint(&self, ui: &Ui, fonts: &Fonts, th: &Theme) -> windows::core::Result<()> {
        unsafe {
            let rt: &ID2D1RenderTarget = &self.rt;
            rt.BeginDraw();
            ui.draw(&Painter::new(rt, &self.brush, fonts, th));
            rt.EndDraw(None, None)
        }
    }
}

// ---------- tray icon ----------

fn load_icon(id: u16, size: i32) -> HICON {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        LoadImageW(Some(hinst), PCWSTR(id as usize as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

/// HKCU Personalize DWORD `name`, if set.
fn personalize(name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(v)
}

fn light_taskbar() -> bool {
    personalize(w!("SystemUsesLightTheme")) == Some(1)
}

/// Apps follow the dark theme (Windows default is light).
fn dark_apps() -> bool {
    personalize(w!("AppsUseLightTheme")) == Some(0)
}

/// Windows "Show animations in Windows" setting.
fn motion_on() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut windows::core::BOOL as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

/// The user's preferred Windows display languages, matched to a UI language.
fn system_lang() -> i18n::Lang {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut n, mut len) = (0u32, 0u32);
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, None, &mut len).is_err() || len == 0 {
            return i18n::Lang::EN;
        }
        let mut buf = vec![0u16; len as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, Some(PWSTR(buf.as_mut_ptr())), &mut len).is_err() {
            return i18n::Lang::EN;
        }
        let tags: Vec<String> = buf.split(|&c| c == 0).filter(|t| !t.is_empty()).map(String::from_utf16_lossy).collect();
        i18n::resolve(&tags.iter().map(String::as_str).collect::<Vec<_>>())
    }
}

/// Saved language (empty = automatic) and what automatic resolves to; sets the current language.
fn init_lang() -> (Option<u8>, i18n::Lang) {
    let sys = system_lang();
    let pref = i18n::from_code(&settings::load_language());
    i18n::set(pref.unwrap_or(sys));
    (pref.map(|l| l.0 as u8), sys)
}

/// (on, paused, blocked) tray icons for the taskbar theme, at the small-icon size for `dpi` (resources 2-4 dark, 5-7 light).
fn tray_icons(dpi: u32) -> [HICON; 3] {
    let n = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.max(16);
    let base = if light_taskbar() { 5 } else { 2 };
    [0, 1, 2].map(|i| load_icon(base + i, n))
}

fn reload_tray_icons(hwnd: HWND) {
    let icons = tray_icons(unsafe { GetDpiForWindow(hwnd) }.max(96));
    with_app(|a| destroy_icons(std::mem::replace(&mut a.icons, icons)));
    tray(NIM_MODIFY);
}

fn tray_data(a: &App) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = a.hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = a.icons[if a.recent_block { 2 } else if a.ui.enabled || a.ui.mouse_enabled { 0 } else { 1 }];
    let n = a.ui.blocked;
    let tip: Vec<u16> = format!("Nawi: {n} {}", i18n::t().cap.pick(i18n::current(), n as u64)).encode_utf16().take(nid.szTip.len() - 1).collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

fn tray(msg: NOTIFY_ICON_MESSAGE) {
    if let Some(Some(data)) = with_app(|a| a.ui.setup.is_none().then(|| tray_data(a))) {
        unsafe { let _ = Shell_NotifyIconW(msg, &data); }
    }
}

// ---------- window helpers ----------

fn dpi_of(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 }
}

fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Sizes the window to fit its monitor's work area at the current DPI (see `ui::window_height`) and keeps it
/// inside that area; `center` also centers it.
fn fit(hwnd: HWND, center: bool) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96);
        let s = dpi as f32 / 96.0;
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let have_wa = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool();
        let wa = mi.rcWork;
        let mut nc = RECT::default();
        let _ = AdjustWindowRectExForDpi(&mut nc, STYLE, false, WINDOW_EX_STYLE(0), dpi);
        let extra = with_app(|a| a.ui.extra()).unwrap_or(0.0);
        let mut lh = if have_wa { window_height_for(wa.bottom - wa.top, nc.bottom - nc.top, s, extra) } else { H + extra };
        if with_app(|a| a.ui.setup.is_some()) == Some(true) {
            lh = lh.max(MIN_H); // installer screens are not scrollable
        }
        with_app(|a| a.ui.set_height(lh));
        let mut rc = RECT { left: 0, top: 0, right: (W * s).round() as i32, bottom: (lh * s).round() as i32 };
        let _ = AdjustWindowRectExForDpi(&mut rc, STYLE, false, WINDOW_EX_STYLE(0), dpi);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        let (mut x, mut y, mut flags) = (0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
        if have_wa {
            let mut cur = RECT::default();
            let _ = GetWindowRect(hwnd, &mut cur);
            (x, y) = if center { (wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2) } else { (cur.left, cur.top) };
            // Keep fully inside the work area; if taller than it, align to the top.
            x = x.min(wa.right - w).max(wa.left);
            y = y.min(wa.bottom - h).max(wa.top);
            flags = SWP_NOZORDER | SWP_NOACTIVATE;
        }
        let _ = SetWindowPos(hwnd, None, x, y, w, h, flags);
    }
}

/// Runs the stuck-key poll only while the window is visible and some key is held.
fn sync_held_timer(hwnd: HWND, visible: bool) {
    let want = visible && with_app(|a| !a.ui.held.is_empty()) == Some(true);
    if with_app(|a| std::mem::replace(&mut a.held_timer, want)) == Some(want) {
        return;
    }
    unsafe {
        if want {
            SetTimer(Some(hwnd), HELD_TIMER, HELD_POLL_MS, None);
        } else {
            let _ = KillTimer(Some(hwnd), HELD_TIMER);
        }
    }
}

fn show_window(hwnd: HWND) {
    let ready = with_app(|a| {
        if a.gfx.is_none() {
            a.gfx = Gfx::new().ok();
        }
        a.ui.set_events(engine::snapshot());
        a.ui.set_held(engine::held());
        a.gfx.is_some()
    });
    if ready != Some(true) {
        message(i18n::t().e_gfx);
        return;
    }
    with_app(|a| a.ui.motion = motion_on());
    if !unsafe { IsIconic(hwnd) }.as_bool() {
        fit(hwnd, false);
    }
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
    sync_held_timer(hwnd, true);
    invalidate(hwnd);
}

/// Drops every Direct2D/DirectWrite object and the UI timer, then trims the working set once.
/// Called whenever the window stops being visible; `show_window` / WM_SIZE rebuild `gfx` on demand.
fn release_graphics(hwnd: HWND) {
    with_app(|a| {
        a.target = None;
        a.gfx = None;
        a.ui.mouse_leave();
        a.ui.cancel_press();
        a.ui.release_key();
        a.ui.close_menu();
    });
    sync_held_timer(hwnd, false);
    sync_anim(hwnd, false);
    trim_memory();
}

fn trim_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn hide_window(hwnd: HWND) {
    unsafe {
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    release_graphics(hwnd);
}

/// Sends the current filter settings to the hook thread and saves them.
fn push_config() {
    if let Some((t, on, mt, mon)) = with_app(|a| (a.ui.threshold, a.ui.enabled, a.ui.mouse_threshold, a.ui.mouse_enabled)) {
        engine::configure(t, on, mt, mon);
        settings::save(t, on);
        settings::save_mouse(mt, mon);
    }
}

fn apply(hwnd: HWND, cmd: Cmd) {
    match cmd {
        Cmd::None => {}
        Cmd::ToggleFilter => {
            with_app(|a| a.ui.enabled = !a.ui.enabled);
            push_config();
            tray(NIM_MODIFY);
            invalidate(hwnd);
        }
        Cmd::ToggleMouse => {
            with_app(|a| a.ui.mouse_enabled = !a.ui.mouse_enabled);
            push_config();
            tray(NIM_MODIFY);
            invalidate(hwnd);
        }
        Cmd::SetThreshold(_) | Cmd::SetMouseThreshold(_) => push_config(),
        Cmd::SetMaxGap(v) => settings::save_max_gap(v),
        Cmd::SetFilter => {
            if let Some((mode, keys)) = with_app(|a| (a.ui.filter_mode, a.ui.filter_keys.clone())) {
                engine::set_filter(mode, &keys);
                settings::save_filter(mode, &keys);
            }
        }
        Cmd::ToggleStartup => {
            if let Some(Some(on)) = with_app(|a| (!a.ui.busy).then_some(!a.ui.startup)) {
                refresh_startup(hwnd, Some(on));
            }
        }
        Cmd::Quit => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_QUIT_APP, WPARAM(0), LPARAM(0));
        },
        Cmd::PickDir => {
            let cur = with_app(|a| a.ui.setup.as_ref().map(|s| s.dir.clone())).flatten().unwrap_or_default();
            if let Some(picked) = pick_folder(hwnd, &cur) {
                with_app(|a| a.ui.setup.as_mut().map(|s| s.set_dir(install::normalize_dir(&picked))));
                invalidate(hwnd);
            }
        }
        Cmd::SetLang(pref) => {
            settings::save_language(pref.map_or("", |i| i18n::Lang(i as usize).code()));
            let sys = system_lang();
            i18n::set(pref.map_or(sys, |i| i18n::Lang(i as usize)));
            with_app(|a| {
                a.ui.sys_lang = sys;
                let (mode, keys) = (a.ui.filter_mode, a.ui.filter_keys.clone());
                a.ui.set_filter(mode, keys); // chip names and widths
                if a.gfx.is_some() {
                    a.gfx = Gfx::new().ok(); // the locale picks the CJK fallback font
                }
            });
            tray(NIM_MODIFY);
            fit(hwnd, false);
            invalidate(hwnd);
        }
        Cmd::Install => start_install(hwnd),
        Cmd::Uninstall => start_uninstall(hwnd),
        Cmd::OpenInstalled => {
            if let Some(Some(dir)) = with_app(|a| a.ui.setup.as_ref().map(|s| s.dir.clone())) {
                let exe = std::path::Path::new(&dir).join("Nawi.exe");
                if std::process::Command::new(exe).spawn().is_ok() {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
        }
    }
}

fn start_install(hwnd: HWND) {
    let Some(Some((dir, auto, desk))) = with_app(|a| {
        let s = a.ui.setup.as_mut()?;
        (s.stage == ui::Stage::Form).then(|| (s.dir.clone(), s.autostart, s.desktop))
    }) else {
        return;
    };
    run_setup_job(hwnd, i18n::t().e_job, move || {
        install::install(&dir, auto, desk).and_then(|()| {
            std::process::Command::new(std::path::Path::new(&dir).join("Nawi.exe"))
                .arg("--hidden")
                .spawn()
                .map(|_| ())
                .map_err(|e| i18n::fill(i18n::t().e_launch, e))
        })
    });
}

fn start_uninstall(hwnd: HWND) {
    let Some(Some(keep)) = with_app(|a| {
        let s = a.ui.setup.as_ref()?;
        (s.uninstall && s.stage == ui::Stage::Form).then_some(s.keep)
    }) else {
        return;
    };
    run_setup_job(hwnd, i18n::t().e_job, move || install::uninstall(keep));
}

/// Marks the setup window busy, runs `job` on a worker thread and reports back with WM_SETUP_DONE.
fn run_setup_job(hwnd: HWND, spawn_err: &str, job: impl FnOnce() -> Result<(), String> + Send + 'static) {
    with_app(|a| {
        if let Some(s) = a.ui.setup.as_mut() {
            s.stage = ui::Stage::Installing;
            s.set_error(None);
        }
    });
    invalidate(hwnd);
    let dest = hwnd.0 as isize;
    let spawned = std::thread::Builder::new().spawn(move || {
        let res = job();
        let ok = res.is_ok();
        if let Ok(mut g) = SETUP_ERR.lock() {
            *g = res.err();
        }
        unsafe {
            let _ = PostMessageW(Some(HWND(dest as *mut _)), WM_SETUP_DONE, WPARAM(ok as usize), LPARAM(0));
        }
    });
    if spawned.is_err() {
        with_app(|a| {
            if let Some(s) = a.ui.setup.as_mut() {
                s.stage = ui::Stage::Form;
                s.set_error(Some(spawn_err.into()));
            }
        });
        invalidate(hwnd);
    }
}

/// Native folder picker (COM is initialised on the UI thread in installer mode).
fn pick_folder(hwnd: HWND, start: &str) -> Option<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        let parent = std::path::Path::new(start).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let w: Vec<u16> = parent.encode_utf16().chain(Some(0)).collect();
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(w.as_ptr()), None) {
            let _ = dlg.SetFolder(&item);
        }
        dlg.Show(Some(hwnd)).ok()?;
        let item = dlg.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// Closes the installer (unless busy) or hides the filter window.
fn dismiss(hwnd: HWND) {
    match with_app(|a| a.ui.setup.as_ref().map(|s| s.stage)) {
        Some(Some(ui::Stage::Installing)) => {}
        Some(Some(_)) => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        _ => hide_window(hwnd),
    }
}

fn refresh_startup(hwnd: HWND, change: Option<bool>) {
    let dest = hwnd.0 as isize;
    let worker = std::thread::Builder::new().spawn(move || {
        if let Some(on) = change {
            startup::set(on);
        }
        let exists = startup::exists();
        unsafe {
            let _ = PostMessageW(Some(HWND(dest as *mut _)), WM_STARTUP, WPARAM(exists as usize), LPARAM(0));
        }
    });
    if worker.is_ok() {
        with_app(|a| a.ui.busy = true);
        invalidate(hwnd);
    }
}

/// Runs the ~60 fps animation timer only while the window is visible and something animates.
fn sync_anim(hwnd: HWND, visible: bool) {
    let want = visible && with_app(|a| a.ui.animating()) == Some(true);
    let Some(running) = with_app(|a| a.anim_last.is_some()) else { return };
    unsafe {
        if want && !running {
            with_app(|a| a.anim_last = Some(std::time::Instant::now()));
            SetTimer(Some(hwnd), ANIM_TIMER, 16, None);
        } else if !want && running {
            with_app(|a| a.anim_last = None);
            let _ = KillTimer(Some(hwnd), ANIM_TIMER);
        }
    }
}

/// Runs an input handler, applies its command and repaints only when visible state changed.
fn input(hwnd: HWND, f: impl FnOnce(&mut Ui) -> Cmd) {
    if let Some((cmd, changed, grown)) = with_app(|a| {
        let (before, extra) = (a.ui.sig(), a.ui.extra());
        let cmd = f(&mut a.ui);
        (cmd, a.ui.sig() != before, a.ui.extra() != extra)
    }) {
        apply(hwnd, cmd);
        if grown {
            fit(hwnd, false);
        }
        if changed {
            invalidate(hwnd);
        }
        sync_anim(hwnd, unsafe { IsWindowVisible(hwnd) }.as_bool());
    }
}

/// While the filter list waits for a key, a mouse-button press in the window is the answer. True when it was taken.
fn capture_click(hwnd: HWND, msg: u32, wp: WPARAM) -> bool {
    let id = match msg {
        WM_LBUTTONDOWN => 1,
        WM_RBUTTONDOWN => 2,
        WM_MBUTTONDOWN => 4,
        _ => match (wp.0 >> 16) & 0xffff {
            1 => 5,
            2 => 6,
            _ => return false,
        },
    };
    if with_app(|a| a.ui.capturing) != Some(true) {
        return false;
    }
    input(hwnd, |u| u.capture(id));
    true
}

fn logical(hwnd: HWND, x: i32, y: i32) -> (f32, f32) {
    let s = dpi_of(hwnd) / 96.0;
    (x as f32 / s, y as f32 / s)
}

fn tray_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let on = with_app(|a| a.ui.enabled).unwrap_or(false);
        let t = i18n::t();
        let (open, active, quit) = (wide(t.t_open), wide(t.t_on), wide(t.t_quit));
        let _ = AppendMenuW(menu, MF_STRING, 1, PCWSTR(open.as_ptr()));
        let _ = AppendMenuW(menu, if on { MF_STRING | MF_CHECKED } else { MF_STRING }, 2, PCWSTR(active.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 3, PCWSTR(quit.as_ptr()));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match cmd.0 {
            1 => show_window(hwnd),
            2 => apply(hwnd, Cmd::ToggleFilter),
            3 => apply(hwnd, Cmd::Quit),
            _ => {}
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (lx, ly) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            let recreate = with_app(|a| {
                let Some(gfx) = &a.gfx else { return false };
                if a.target.is_none() {
                    a.target = gfx.target(hwnd, dpi_of(hwnd)).ok();
                }
                let th = if a.dark { &DARK } else { &LIGHT };
                let lost = a.target.as_ref().is_some_and(|t| {
                    t.paint(&a.ui, &gfx.fonts, th).is_err_and(|e| e.code() == D2DERR_RECREATE_TARGET)
                });
                if lost {
                    a.target = None;
                }
                lost
            });
            let _ = EndPaint(hwnd, &ps);
            if recreate == Some(true) {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let (width, height) = ((lp.0 & 0xffff) as u32, ((lp.0 >> 16) & 0xffff) as u32);
            if wp.0 as u32 == SIZE_MINIMIZED {
                release_graphics(hwnd);
            } else if width > 0 && height > 0 {
                let visible = IsWindowVisible(hwnd).as_bool();
                with_app(|a| {
                    if visible && a.gfx.is_none() {
                        a.gfx = Gfx::new().ok(); // restored from minimized: graphics were released
                    }
                    a.ui.set_events(engine::snapshot());
                    a.ui.set_held(engine::held());
                    if a.target.as_ref().is_some_and(|t| t.rt.Resize(&D2D_SIZE_U { width, height }).is_err()) {
                        a.target = None;
                    }
                });
                sync_held_timer(hwnd, visible);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            with_app(|a| a.target = None);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            fit(hwnd, false);
            reload_tray_icons(hwnd);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE if lp.0 != 0 && PCWSTR(lp.0 as *const u16).to_string().is_ok_and(|t| t == "ImmersiveColorSet" || t == "ImmersiveColorScheme") => {
            let dark = dark_apps();
            with_app(|a| a.dark = dark);
            frame(hwnd, dark);
            reload_tray_icons(hwnd);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if with_app(|a| !a.tracking) == Some(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let tracking = TrackMouseEvent(&mut t).is_ok();
                with_app(|a| a.tracking = tracking);
            }
            let (x, y) = logical(hwnd, lx, ly);
            input(hwnd, |u| u.mouse_move(x, y));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.tracking = false);
            input(hwnd, |u| {
                u.mouse_leave();
                Cmd::None
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN if capture_click(hwnd, msg, wp) => LRESULT((msg == WM_XBUTTONDOWN) as isize),
        WM_LBUTTONDOWN => {
            let (x, y) = logical(hwnd, lx, ly);
            input(hwnd, |u| u.mouse_down(x, y));
            if with_app(|a| a.ui.pressed != Id::None) == Some(true) {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = logical(hwnd, lx, ly);
            input(hwnd, |u| u.mouse_up(x, y));
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            input(hwnd, |u| {
                u.cancel_press();
                Cmd::None
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let mut pt = POINT { x: lx, y: ly };
            let _ = ScreenToClient(hwnd, &mut pt);
            let (x, y) = logical(hwnd, pt.x, pt.y);
            let delta = (wp.0 >> 16) as i16 as i32;
            input(hwnd, |u| u.wheel(x, y, delta));
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if with_app(|a| a.ui.capturing) == Some(true) => {
            if lp.0 & (1 << 30) == 0 {
                let vk = wp.0 as u32;
                input(hwnd, |u| u.capture(vk));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u32;
            if vk == VK_ESCAPE.0 as u32 && with_app(|a| a.ui.lang_open) != Some(true) {
                dismiss(hwnd);
            } else {
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let repeat = lp.0 & (1 << 30) != 0;
                input(hwnd, |u| {
                    let mut cmd = Cmd::None;
                    u.key(vk, shift, repeat, &mut cmd);
                    cmd
                });
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let mut took = false;
            if let Some(c) = char::from_u32(wp.0 as u32) {
                input(hwnd, |u| {
                    took = u.type_char(c);
                    Cmd::None
                });
            }
            if took { LRESULT(0) } else { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_KEYUP if wp.0 == VK_SPACE.0 as usize || wp.0 == VK_RETURN.0 as usize => {
            input(hwnd, |u| {
                u.release_key();
                Cmd::None
            });
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            input(hwnd, |u| {
                u.cancel_capture();
                u.release_key();
                Cmd::None
            });
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
            if with_app(|a| a.ui.clickable()) == Some(true) {
                SetCursor(LoadCursorW(None, IDC_HAND).ok());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            dismiss(hwnd);
            LRESULT(0)
        }
        WM_QUIT_APP => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_ENDSESSION if wp.0 != 0 => {
            if let Some(Some(hook)) = with_app(|a| a.hook.take()) {
                engine::stop(hook);
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            tray(NIM_DELETE);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_TRAY => {
            match (lp.0 & 0xffff) as u32 {
                WM_LBUTTONUP => {
                    if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                        hide_window(hwnd);
                    } else {
                        show_window(hwnd);
                    }
                }
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        engine::WM_CHANGED => {
            engine::clear_notified();
            let n = engine::BLOCKED.load(Relaxed);
            let visible = IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
            let changed = with_app(|a| {
                let changed = n != a.ui.blocked;
                if n > a.ui.blocked {
                    a.recent_block = true;
                    unsafe { SetTimer(Some(hwnd), TRAY_TIMER, TRAY_HOLD_MS, None) };
                    a.ui.bounce();
                }
                a.ui.blocked = n;
                if visible {
                    a.ui.set_events(engine::snapshot());
                    a.ui.set_held(engine::held());
                }
                changed
            });
            sync_held_timer(hwnd, visible);
            sync_anim(hwnd, visible);
            if changed == Some(true) {
                tray(NIM_MODIFY);
            }
            if visible {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TRAY_TIMER => {
            let _ = KillTimer(Some(hwnd), TRAY_TIMER);
            with_app(|a| a.recent_block = false);
            tray(NIM_MODIFY);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == ANIM_TIMER => {
            let now = std::time::Instant::now();
            with_app(|a| {
                let dt = a.anim_last.map_or(16.0, |t| (now - t).as_secs_f32() * 1000.0);
                a.anim_last = Some(now);
                a.ui.tick(dt);
            });
            invalidate(hwnd);
            sync_anim(hwnd, IsWindowVisible(hwnd).as_bool());
            LRESULT(0)
        }
        WM_TIMER if wp.0 == HELD_TIMER => {
            engine::release_stale(|vk| GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0);
            LRESULT(0)
        }
        WM_SETUP_DONE => {
            let err = SETUP_ERR.lock().ok().and_then(|mut g| g.take());
            with_app(|a| {
                if let Some(s) = a.ui.setup.as_mut() {
                    s.stage = if wp.0 != 0 { ui::Stage::Done } else { ui::Stage::Form };
                    s.set_error(err);
                    a.ui.focus = Id::Primary;
                }
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_STARTUP => {
            input(hwnd, |u| {
                u.startup = wp.0 != 0;
                u.busy = false;
                Cmd::None
            });
            LRESULT(0)
        }
        m if m != 0 && m == MSG_SHOW.load(Relaxed) => {
            show_window(hwnd);
            LRESULT(0)
        }
        m if m != 0 && m == MSG_TASKBAR.load(Relaxed) => {
            tray(NIM_ADD);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Title bar in the theme's surface and ink, window border in its control color.
fn frame(hwnd: HWND, dark: bool) {
    let th = if dark { &DARK } else { &LIGHT };
    let colorref = |c: u32| (c >> 16 & 0xff) | (c & 0xff00) | (c & 0xff) << 16;
    unsafe {
        let set = |attr: DWMWINDOWATTRIBUTE, v: u32| {
            let _ = DwmSetWindowAttribute(hwnd, attr, &v as *const u32 as *const c_void, 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
        set(DWMWA_CAPTION_COLOR, colorref(th.surface));
        set(DWMWA_TEXT_COLOR, colorref(th.ink));
        set(DWMWA_BORDER_COLOR, colorref(th.control));
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn message_box(text: PCWSTR) {
    unsafe {
        MessageBoxW(None, text, w!("Nawi"), MB_OK | MB_ICONERROR);
    }
}

fn message(text: &str) {
    message_box(PCWSTR(wide(text).as_ptr()));
}

pub fn run() {
    let (lang_pref, sys_lang) = init_lang();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.iter().any(|a| a == "--install") {
        match install::install(&install::target_dir(), true, true) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("{e}");
                let w: Vec<u16> = e.encode_utf16().chain(Some(0)).collect();
                message_box(PCWSTR(w.as_ptr()));
                std::process::exit(1);
            }
        }
    }
    let uninstall_mode = args.iter().any(|a| a == "--uninstall");
    let setup_mode = uninstall_mode || install::should_run_installer();
    unsafe {
        let show_message = RegisterWindowMessageW(w!("Nawi.Show"));
        let taskbar_message = RegisterWindowMessageW(w!("TaskbarCreated"));
        MSG_SHOW.store(show_message, Relaxed);
        MSG_TASKBAR.store(taskbar_message, Relaxed);

        let class = if uninstall_mode { UNINSTALL_CLASS } else if setup_mode { SETUP_CLASS } else { CLASS };
        let mutex_name = if uninstall_mode { w!("Local\\NawiUninstall") } else if setup_mode { w!("Local\\NawiSetup") } else { w!("Local\\Nawi") };
        let mutex = CreateMutexW(None, false, mutex_name);
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        let Ok(mutex) = mutex else {
            message(i18n::t().e_running);
            return;
        };
        let _mutex = OwnedHandle::from_raw_handle(mutex.0);
        if existing {
            if show_message != 0 {
                if let Ok(h) = FindWindowW(class, PCWSTR::null()) {
                    let mut pid = 0;
                    if GetWindowThreadProcessId(h, Some(&mut pid)) != 0 {
                        let _ = AllowSetForegroundWindow(pid);
                    }
                    let _ = PostMessageW(Some(h), show_message, WPARAM(0), LPARAM(0));
                }
            }
            return;
        }
        if !setup_mode {
            if let Ok(exe) = std::env::current_exe() {
                if install::is_installed_exe(&exe.to_string_lossy(), &install::target_dir()) {
                    install::migrate_from_harka(&exe);
                }
            }
        }

        let (threshold, enabled) = settings::load();
        let (mouse_threshold, mouse_enabled) = settings::load_mouse();
        let (filter_mode, filter_keys) = settings::load_filter();
        engine::set_filter(filter_mode, &filter_keys);
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hIcon: load_icon(1, GetSystemMetrics(SM_CXICON)),
            hIconSm: load_icon(1, GetSystemMetrics(SM_CXSMICON)),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let title = wide(if uninstall_mode { i18n::t().u_title } else if setup_mode { i18n::t().s_title } else { "Nawi" });
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, PCWSTR(title.as_ptr()), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 400, 600, None, None, Some(hinst), None)
            .unwrap_or_default();
        if hwnd.0.is_null() {
            message(i18n::t().e_window);
            return;
        }
        let hook = if setup_mode {
            None
        } else {
            match engine::start(threshold, enabled, mouse_threshold, mouse_enabled) {
                Ok(h) => Some(h),
                Err(_) => {
                    let _ = DestroyWindow(hwnd);
                    message(i18n::t().e_hook);
                    return;
                }
            }
        };
        let dark = dark_apps();
        frame(hwnd, dark);
        // Explorer can run at a lower integrity level than the elevated window.
        for msg in [WM_TRAY, taskbar_message] {
            if msg != 0 {
                let _ = ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None);
            }
        }

        let icons = tray_icons(GetDpiForWindow(hwnd).max(96));

        let mut ui;
        if setup_mode {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            ui = if uninstall_mode { Ui::new_uninstall(install::target_dir()) } else { Ui::new_setup(install::target_dir()) };
        } else {
            engine::UI_HWND.store(hwnd.0 as isize, Relaxed);
            ui = Ui::new(threshold, enabled);
            ui.mouse_threshold = mouse_threshold;
            ui.mouse_enabled = mouse_enabled;
            ui.set_max_gap(settings::load_max_gap());
            ui.set_filter(filter_mode, filter_keys);
            ui.blocked = engine::BLOCKED.load(Relaxed);
        }
        ui.lang_pref = lang_pref;
        ui.sys_lang = sys_lang;
        APP.replace(Some(App { hwnd, ui, gfx: None, target: None, tracking: false, icons, recent_block: false, dark, anim_last: None, hook, held_timer: false }));
        fit(hwnd, true);
        if !setup_mode {
            tray(NIM_ADD);
            refresh_startup(hwnd, None);
        }

        if setup_mode || !std::env::args_os().any(|a| a == "--hidden") {
            show_window(hwnd);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        engine::UI_HWND.store(0, Relaxed);
        if let Some(mut app) = APP.take() {
            if let Some(s) = app.ui.setup.as_ref().filter(|s| s.uninstall && s.stage == ui::Stage::Done) {
                install::remove_dir_later(&s.dir);
            }
            if let Some(hook) = app.hook.take() {
                engine::stop(hook);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds the real D2D/DirectWrite resources on a throwaway window and paints every state once.
    #[test]
    fn paints_without_errors() {
        unsafe {
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("t"), STYLE, 0, 0, 400, 600, None, None, None, None).unwrap();
            let gfx = Gfx::new().expect("d2d/dwrite factories");
            let t = gfx.target(hwnd, 96.0).expect("render target");
            let mut u = Ui::new(60, true);
            let ev = |i: usize| engine::Event {
                time: "12:00:00".into(),
                key: "Space".into(),
                id: [32, 1, 65][i % 3],
                dur: (i % 4 != 3).then_some(7 + i as u32 * 20),
                kind: [engine::Kind::Blocked, engine::Kind::Near, engine::Kind::Normal][i % 3],
            };
            t.paint(&u, &gfx.fonts, &LIGHT).expect("empty state");
            u.blocked = 3;
            u.set_events((0..12).map(ev).collect());
            u.set_held(vec!["Ctrl".into(), "Shift".into(), "A".into()]);
            t.paint(&u, &gfx.fonts, &LIGHT).expect("held keys");
            u.set_held((0..30).map(|i| format!("Tecla{i}")).collect());
            t.paint(&u, &gfx.fonts, &LIGHT).expect("held overflow");
            u.set_filter(1, vec![1, 2, 32, 8, 65, 66, 67, 68, 69, 70, 71, 72]);
            t.paint(&u, &gfx.fonts, &LIGHT).expect("filter chips");
            u.capturing = true;
            u.mouse_move(ui::W - 60.0, 600.0);
            t.paint(&u, &gfx.fonts, &LIGHT).expect("filter capture");
            u.capturing = false;
            u.scroll = 40.0;
            u.focus_visible = true;
            u.set_max_gap(100);
            for f in [ui::Id::Filter, ui::Id::Slider, ui::Id::Startup, ui::Id::GapSlider, ui::Id::List, ui::Id::Quit, ui::Id::Mode0, ui::Id::Mode1, ui::Id::Add, ui::Id::Chip(0), ui::Id::Chip(3), ui::Id::RowAdd(1)] {
                u.focus = f;
                u.hover = f;
                u.pressed = f;
                u.enabled = !u.enabled;
                u.busy = !u.busy;
                t.paint(&u, &gfx.fonts, &LIGHT).expect("paint state");
            }
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn graphics_can_be_released_and_rebuilt() {
        unsafe {
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("t"), STYLE, 0, 0, 400, 600, None, None, None, None).unwrap();
            let mut u = Ui::new(60, true);
            u.set_held(vec!["Left click".into(), "Mouse button 4".into()]);
            u.mouse_enabled = false;
            let mut gfx = Some(Gfx::new().expect("d2d/dwrite factories"));
            let mut target = gfx.as_ref().unwrap().target(hwnd, 96.0).ok();
            target.as_ref().expect("render target").paint(&u, &gfx.as_ref().unwrap().fonts, &DARK).expect("first paint");
            target = None; // what release_graphics does: target first, then factories and fonts
            gfx = None;
            trim_memory();
            assert!(target.is_none() && gfx.is_none());
            let gfx = Gfx::new().expect("recreated factories");
            let t = gfx.target(hwnd, 96.0).expect("recreated target");
            t.paint(&u, &gfx.fonts, &LIGHT).expect("paint after recreate");
            u.mouse_enabled = true;
            t.paint(&u, &gfx.fonts, &LIGHT).expect("paint mouse switch on");
            for f in [Id::MouseFilter, Id::MouseSlider] {
                u.focus = f;
                u.hover = f;
                u.pressed = f;
                u.focus_visible = true;
                u.mouse_enabled = !u.mouse_enabled;
                t.paint(&u, &gfx.fonts, &LIGHT).expect("paint mouse state");
            }
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn paints_uninstall_states() {
        unsafe {
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("t"), STYLE, 0, 0, 400, 600, None, None, None, None).unwrap();
            let gfx = Gfx::new().expect("d2d/dwrite factories");
            let t = gfx.target(hwnd, 96.0).expect("render target");
            let mut u = Ui::new_uninstall(r"C:\Users\Test\AppData\Local\Programs\Nawi".into());
            u.focus_visible = true;
            for stage in [ui::Stage::Form, ui::Stage::Installing, ui::Stage::Done] {
                for keep in [true, false] {
                    let s = u.setup.as_mut().unwrap();
                    s.stage = stage;
                    s.keep = keep;
                    s.set_error((stage == ui::Stage::Form).then(|| "Registro: acceso denegado".to_string()));
                    for f in [Id::Auto, Id::Cancel, Id::Primary] {
                        u.focus = f;
                        u.hover = f;
                        u.pressed = f;
                        t.paint(&u, &gfx.fonts, &LIGHT).expect("paint uninstall state");
                    }
                }
            }
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn paints_setup_states() {
        unsafe {
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("t"), STYLE, 0, 0, 400, 600, None, None, None, None).unwrap();
            let gfx = Gfx::new().expect("d2d/dwrite factories");
            let t = gfx.target(hwnd, 96.0).expect("render target");
            let mut u = Ui::new_setup(r"C:\Users\Test\AppData\Local\Programs\Nawi".into());
            u.focus_visible = true;
            for stage in [ui::Stage::Form, ui::Stage::Installing, ui::Stage::Done] {
                let s = u.setup.as_mut().unwrap();
                s.stage = stage;
                s.set_error((stage == ui::Stage::Form).then(|| "No se pudo copiar el ejecutable: acceso denegado".to_string()));
                for f in [Id::Change, Id::Auto, Id::Desk, Id::Cancel, Id::Primary] {
                    u.focus = f;
                    u.hover = f;
                    u.pressed = f;
                    t.paint(&u, &gfx.fonts, &LIGHT).expect("paint setup state");
                }
            }
            let _ = DestroyWindow(hwnd);
        }
    }
}
