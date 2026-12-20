//! Retained UI state, hit-testing, input handling and Direct2D painting (all in logical px).
//! Layout, colors and type follow branding/marca-v2/d2/ui.html and tokens.css.
use crate::engine::{self, Event, Kind};
use crate::i18n::{self, Lang, LANGS};
use crate::icons::{self, Icon};
use crate::mouse;
use crate::settings::{self, GAP_MAX, KEYS_MAX, MAX, MIN, MOUSE_DEFAULT};
use std::cell::Cell;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

pub const W: f32 = 360.0;
/// Client height with one chip line per list (ui.html .client: 18 px top to 16 px bottom padding).
pub const H: f32 = FOOT_Y + FOOT_H + BOTTOM_PAD;
const RADIUS: f32 = 8.0;
const ROW_H: f32 = 28.0;
const STEP: u32 = 5;
const GAP_STEP: u32 = 10;
/// Gap slider position that means "show all" (`max_gap` 0), at the right end of the track.
const GAP_ALL: u32 = GAP_MAX + GAP_STEP;
/// Language menu opening and brow flattening after a new block, ms (tokens.css --quick, --settle).
const QUICK_MS: f32 = 120.0;
const SETTLE_MS: f32 = 440.0;

#[derive(Clone, Copy)]
struct R {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    fn has(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
    fn inset(&self, dx: f32, dy: f32) -> R {
        r(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }
    fn rect(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

// 20 px side padding, 320 px content.
const X0: f32 = 20.0;
const CW: f32 = 320.0;
const TITLE: R = r(24.0, 20.0, 312.0, 28.0);
const ROW1: R = r(X0, 129.0, CW, 30.0);
const SLIDER_HIT: R = r(63.0, 159.0, 282.0, 24.0);
const TRACK_Y: f32 = 171.0;
const HINT_Y: f32 = 185.0;
const ROW_M: R = r(X0, 213.0, CW, 30.0);
const MSLIDER_HIT: R = r(63.0, 243.0, 282.0, 24.0);
const MTRACK_Y: f32 = 255.0;
const ROW3: R = r(X0, 281.0, CW, 30.0);
const TRAVEL_L: f32 = 68.0;
const TRAVEL_R: f32 = 340.0;
const FILT_LABEL: R = r(X0, 344.0, CW, 20.0);
const SEG: R = r(X0, 370.0, CW, 32.0);
const SEG0: R = r(23.0, 373.0, 157.0, 26.0);
const SEG1: R = r(180.0, 373.0, 157.0, 26.0);
const CHIPS_X: f32 = X0;
const CHIPS_W: f32 = CW;
const CHIPS_Y: f32 = 412.0;
const CHIP_H: f32 = 26.0;
const CHIP_GAP: f32 = 6.0;
const LINE_H: f32 = CHIP_H + CHIP_GAP;
const CHIP_LINES: usize = 2;
// Everything below moves down by `Ui::extra` when the filter chips wrap.
const HELD_LABEL: R = r(X0, 482.0, CW, 20.0);
const HELD_Y: f32 = 508.0;
const LABEL: R = r(X0, 569.0, CW, 20.0);
const GAP_ROW: R = r(X0, 595.0, CW, 16.0);
const GAP_HIT: R = r(X0 - 5.0, 611.0, CW + 10.0, 24.0);
const GAP_Y: f32 = 623.0;
const GAP_L: f32 = X0;
const GAP_R: f32 = X0 + CW;
const STRIP: R = r(X0, 645.0, CW, 40.0);
const LIST0: R = r(X0, 695.0, CW, 142.0);
const VIEW_Y: f32 = 699.0;
const VIEW_H: f32 = 134.0;
/// Fewest activity rows kept visible before the page itself scrolls.
const MIN_ROWS: f32 = 3.0;
/// Shortest page: the Activity viewport at `MIN_ROWS` rows.
pub const MIN_H: f32 = H - VIEW_H + MIN_ROWS * ROW_H;
/// Width of the page scrollbar's hit area at the right edge.
const PAGE_BAR_W: f32 = 12.0;
/// Gap kept between the window and the work-area edge, logical px.
pub const MARGIN: f32 = 8.0;
const FOOT_Y: f32 = 851.0;
const FOOT_H: f32 = 32.0;
const BOTTOM_PAD: f32 = 16.0;
// Language menu, opening upward from its button (ui.html .ddl).
const MENU_W: f32 = 236.0;
const MENU_MAX_H: f32 = 248.0;
const ITEM_H: f32 = 30.0;
const MENU_PAD: f32 = 4.0;
/// Menu rows: Automatic, then every language.
const MENU_N: usize = LANGS.len() + 1;


#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Id {
    None,
    Filter,
    Slider,
    GapSlider,
    MouseFilter,
    MouseSlider,
    Startup,
    Mode0,
    Mode1,
    Chip(u8),
    Add,
    RowAdd(u16),
    List,
    Thumb,
    PageThumb,
    Quit,
    /// Language menu button, and its rows (0 Automatic, then `LANGS`).
    Lang,
    LangItem(u8),
    Change,
    Auto,
    Desk,
    Cancel,
    Primary,
}
const SETUP_FORM: [Id; 5] = [Id::Change, Id::Auto, Id::Desk, Id::Cancel, Id::Primary];
const SETUP_DONE: [Id; 2] = [Id::Cancel, Id::Primary];
const UNINSTALL_FORM: [Id; 3] = [Id::Auto, Id::Cancel, Id::Primary];
const UNINSTALL_DONE: [Id; 1] = [Id::Primary];
const TAB_HEAD: [Id; 5] = [Id::Filter, Id::Slider, Id::MouseFilter, Id::MouseSlider, Id::Startup];
const TAB_TAIL: [Id; 4] = [Id::GapSlider, Id::List, Id::Lang, Id::Quit];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    None,
    ToggleFilter,
    SetThreshold(u32),
    ToggleMouse,
    SetMouseThreshold(u32),
    SetMaxGap(u32),
    /// The filter mode or key list changed: save it and send it to the hook thread.
    SetFilter,
    ToggleStartup,
    Quit,
    PickDir,
    Install,
    OpenInstalled,
    Uninstall,
    /// Language picked: an index into `LANGS`, or None for automatic.
    SetLang(Option<u8>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Form,
    Installing,
    Done,
}

/// Installer-mode state; when present, `Ui` shows the install screens instead of the filter UI.
pub struct Setup {
    pub stage: Stage,
    pub dir: String,
    pub autostart: bool,
    pub desktop: bool,
    pub uninstall: bool,
    pub keep: bool,
    pub error: Option<String>,
    rev: u32,
}

impl Setup {
    pub fn set_dir(&mut self, d: String) {
        self.dir = d;
        self.rev += 1;
    }
    pub fn set_error(&mut self, e: Option<String>) {
        self.error = e;
        self.rev += 1;
    }
    fn sig(&self) -> u32 {
        self.stage as u32 | (self.autostart as u32) << 4 | (self.desktop as u32) << 5 | (self.keep as u32) << 6 | self.rev << 7
    }
    fn ids(&self) -> &'static [Id] {
        if self.uninstall {
            return match self.stage {
                Stage::Form => &UNINSTALL_FORM,
                Stage::Installing => &[],
                Stage::Done => &UNINSTALL_DONE,
            };
        }
        match self.stage {
            Stage::Form => &SETUP_FORM,
            Stage::Installing => &[],
            Stage::Done => &SETUP_DONE,
        }
    }
}

const S_TEXT: R = r(24.0, 64.0, 312.0, 84.0);
const S_LABEL: R = r(24.0, 160.0, 312.0, 20.0);
const S_FIELD: R = r(24.0, 184.0, 220.0, 36.0);
const S_CHANGE: R = r(252.0, 184.0, 84.0, 36.0);
const S_ROW1: R = r(24.0, 236.0, 312.0, 44.0);
const S_ROW2: R = r(24.0, 280.0, 312.0, 44.0);
const S_ERR: R = r(24.0, 340.0, 312.0, 100.0);
const U_TEXT: R = r(24.0, 64.0, 312.0, 52.0);
const U_ROW: R = r(24.0, 128.0, 312.0, 44.0);
const U_ERR: R = r(24.0, 188.0, 312.0, 100.0);
const S_CANCEL: R = r(112.0, 476.0, 104.0, 32.0);
const S_PRIMARY: R = r(224.0, 476.0, 112.0, 32.0);

pub struct Ui {
    pub hover: Id,
    pub pressed: Id,
    key_pressed: Id,
    pub focus: Id,
    pub focus_visible: bool,
    pub scroll: f32,
    pub page_scroll: f32,
    client_h: f32,
    view_h: f32,
    grab: f32,
    slider_wheel: i32,
    pub enabled: bool,
    pub threshold: u32,
    pub mouse_enabled: bool,
    pub mouse_threshold: u32,
    pub max_gap: u32,
    pub startup: bool,
    pub busy: bool,
    pub blocked: u32,
    pub events: Vec<Event>,
    pub held: Vec<String>,
    shown: Vec<Event>,
    pub setup: Option<Setup>,
    pub filter_mode: u32,
    pub filter_keys: Vec<u32>,
    /// Cached display names of `filter_keys`.
    names: Vec<String>,
    ftab: [bool; 256],
    /// Waiting for the next key or mouse button to add to the list.
    pub capturing: bool,
    /// Rect of each key chip, then of the "Add" chip (page coords, above the shifted sections).
    chips: Vec<R>,
    /// Extra page height from wrapped chip lines.
    extra: f32,
    frev: u32,
    /// Last pointer position in client coords.
    mouse: (f32, f32),
    /// Saved language choice: an index into `LANGS`, or None for automatic.
    pub lang_pref: Option<u8>,
    /// What "Automatic" resolves to.
    pub sys_lang: Lang,
    pub lang_open: bool,
    /// Highlighted menu row (keyboard).
    lang_active: usize,
    lang_scroll: f32,
    /// 0..1 progress of the menu opening and of the brow flattening after a new block.
    menu_t: f32,
    brow_t: f32,
    /// Windows animations are on.
    pub motion: bool,
}

type Sig = (Id, Id, Id, Id, bool, i32, u32, bool, bool, bool, u32, ((u32, u32, bool, i32, u32, Option<usize>), (bool, usize, i32, Option<u8>, u32, u32)));

pub fn snap_gap(v: u32) -> u32 {
    ((v.min(GAP_MAX) + GAP_STEP / 2) / GAP_STEP * GAP_STEP).min(GAP_MAX)
}

/// Activity rows to show: with max_gap > 0, Normal/Near presses whose duration is unknown or above it are hidden; Blocked always stay.
pub fn visible(events: &[Event], max_gap: u32) -> Vec<Event> {
    events
        .iter()
        .filter(|e| max_gap == 0 || e.kind == Kind::Blocked || e.dur.is_some_and(|g| g <= max_gap))
        .cloned()
        .collect()
}

/// East Asian wide characters, roughly one em wide.
fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6)
}

/// Estimated text width at `size` px. Layout runs without DirectWrite; drawn text that overflows is cut with an ellipsis.
fn est_w(s: &str, size: f32) -> f32 {
    3.0 + s.chars().map(|c| if is_wide(c) { size } else if c.is_ascii_uppercase() || c == 'm' || c == 'w' { size * 0.76 } else { size * 0.62 }).sum::<f32>()
}

/// Width of a held-key chip.
fn chip_w(s: &str) -> f32 {
    (est_w(s, 12.5) + 20.0).max(28.0)
}

/// Flows chips left to right over `avail` px in at most `CHIP_LINES` lines. Returns (line, x) per shown chip and,
/// when some do not fit, the trailing "+N" chip as (line, x, N); shown chips are dropped until "+N" fits.
fn chip_layout(names: &[String], avail: f32) -> (Vec<(usize, f32)>, Option<(usize, f32, usize)>) {
    let (mut pos, mut line, mut x) = (Vec::new(), 0, 0.0f32);
    for (i, n) in names.iter().enumerate() {
        let w = chip_w(n);
        if x > 0.0 && x + w > avail {
            line += 1;
            x = 0.0;
        }
        if line >= CHIP_LINES {
            let mut hidden = names.len() - i;
            loop {
                let more = chip_w(&format!("+{hidden}"));
                let end = pos.last().map_or((0, 0.0), |&(l, px)| (l, px + chip_w(&names[pos.len() - 1]) + CHIP_GAP));
                if end.1 + more <= avail || pos.is_empty() {
                    return (pos, Some((end.0, end.1, hidden)));
                }
                pos.pop();
                hidden += 1;
            }
        }
        pos.push((line, x));
        x += w + CHIP_GAP;
    }
    (pos, None)
}

/// Flows boxes of the given widths left to right over `avail` px, wrapping as needed. Returns (line, x) per box and the line count (at least 1).
fn flow_layout(widths: &[f32], avail: f32) -> (Vec<(usize, f32)>, usize) {
    let (mut pos, mut line, mut x) = (Vec::new(), 0, 0.0f32);
    for &w in widths {
        if x > 0.0 && x + w > avail {
            line += 1;
            x = 0.0;
        }
        pos.push((line, x));
        x += w + CHIP_GAP;
    }
    (pos, line + 1)
}

/// Width of a key chip of the filter list: name plus the remove button.
fn key_chip_w(name: &str) -> f32 {
    (est_w(name, 12.5) + 38.0).min(CHIPS_W)
}

fn add_chip_w(capturing: bool) -> f32 {
    let t = i18n::t();
    (est_w(if capturing { t.capture } else { t.add }, 12.5) + 36.0).min(CHIPS_W)
}

/// Logical client height for a window on a work area `work_h` px tall: `H` when it fits, otherwise the
/// available height (keeping `MARGIN` and the non-client `frame` px); below `MIN_H` the page scrolls.
#[cfg(test)]
pub fn window_height(work_h: i32, frame: i32, scale: f32) -> f32 {
    window_height_for(work_h, frame, scale, 0.0)
}

/// `window_height` when wrapped filter chips make the page `extra` px taller than `H`.
pub fn window_height_for(work_h: i32, frame: i32, scale: f32, extra: f32) -> f32 {
    let avail = (work_h - frame) as f32 / scale - MARGIN;
    avail.floor().clamp(PAGE_MIN_CLIENT, H + extra)
}

/// Smallest client height the window may take, logical px.
const PAGE_MIN_CLIENT: f32 = 160.0;

/// Clamps a page scroll offset to `0..=page_h - client_h`.
fn clamp_page(scroll: f32, page_h: f32, client_h: f32) -> f32 {
    scroll.clamp(0.0, (page_h - client_h).max(0.0))
}

/// Page scroll offset that brings the page span `top..bottom` into a client `client_h` tall, moving as little
/// as possible (the top edge wins when the span is taller than the client).
fn reveal(scroll: f32, top: f32, bottom: f32, page_h: f32, client_h: f32) -> f32 {
    let s = if top < scroll {
        top
    } else if bottom > scroll + client_h {
        (bottom - client_h).min(top)
    } else {
        scroll
    };
    clamp_page(s, page_h, client_h)
}

pub fn snap(v: u32) -> u32 {
    (MIN + (v.clamp(MIN, MAX) - MIN + STEP / 2) / STEP * STEP).min(MAX)
}

impl Ui {
    pub fn new(threshold: u32, enabled: bool) -> Self {
        Ui {
            hover: Id::None,
            pressed: Id::None,
            key_pressed: Id::None,
            focus: Id::Filter,
            focus_visible: false,
            scroll: 0.0,
            page_scroll: 0.0,
            client_h: H,
            view_h: VIEW_H,
            grab: 0.0,
            slider_wheel: 0,
            enabled,
            threshold,
            mouse_enabled: true,
            mouse_threshold: MOUSE_DEFAULT,
            max_gap: 0,
            startup: false,
            busy: false,
            blocked: 0,
            events: Vec::new(),
            held: Vec::new(),
            shown: Vec::new(),
            setup: None,
            filter_mode: 0,
            filter_keys: Vec::new(),
            names: Vec::new(),
            ftab: [true; 256],
            capturing: false,
            chips: vec![r(CHIPS_X, CHIPS_Y, add_chip_w(false), CHIP_H)],
            extra: 0.0,
            frev: 0,
            mouse: (-1.0, -1.0),
            lang_pref: None,
            sys_lang: Lang::EN,
            lang_open: false,
            lang_active: 0,
            lang_scroll: 0.0,
            menu_t: 1.0,
            brow_t: 1.0,
            motion: true,
        }
    }

    pub fn new_setup(dir: String) -> Self {
        let mut u = Ui::new(crate::settings::DEFAULT, true);
        u.focus = Id::Primary;
        u.setup = Some(Setup { stage: Stage::Form, dir, autostart: true, desktop: true, uninstall: false, keep: true, error: None, rev: 0 });
        u
    }

    pub fn new_uninstall(dir: String) -> Self {
        let mut u = Ui::new_setup(dir);
        if let Some(s) = u.setup.as_mut() {
            s.uninstall = true;
        }
        u
    }

    pub fn sig(&self) -> Sig {
        (self.hover, self.pressed, self.key_pressed, self.focus, self.focus_visible, self.scroll as i32, self.threshold, self.enabled, self.startup, self.busy, self.setup.as_ref().map_or(0, |s| s.sig()), ((self.max_gap, self.mouse_threshold, self.mouse_enabled, self.page_scroll as i32, self.frev, self.hover_row()), (self.lang_open, self.lang_active, self.lang_scroll as i32, self.lang_pref, (self.menu_t * 1e3) as u32, (self.brow_t * 1e3) as u32)))
    }

    pub fn set_events(&mut self, events: Vec<Event>) {
        self.events = events;
        self.refilter();
    }

    fn refilter(&mut self) {
        self.shown = visible(&self.events, self.max_gap);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    pub fn set_held(&mut self, held: Vec<String>) {
        self.held = held;
    }

    pub fn set_max_gap(&mut self, v: u32) -> Cmd {
        let v = snap_gap(v);
        if v == self.max_gap {
            return Cmd::None;
        }
        self.max_gap = v;
        self.refilter();
        Cmd::SetMaxGap(v)
    }

    fn list(&self) -> R {
        r(LIST0.x, LIST0.y, LIST0.w, self.view_h + (LIST0.h - VIEW_H))
    }

    fn quit(&self) -> R {
        let w = est_w(i18n::t().quit, 13.0) + 44.0;
        r(X0 + CW - w, FOOT_Y + self.view_h - VIEW_H, w, FOOT_H)
    }

    fn lang_value(&self) -> &'static str {
        self.lang_pref.map_or(i18n::t().auto, |i| LANGS[i as usize].1)
    }

    /// Language menu button, as wide as its text up to 200 px and never into the Quit button.
    fn lang_btn(&self) -> R {
        let q = self.quit();
        let w = (est_w(self.lang_value(), 13.0) + 64.0).min(200.0).min(q.x - X0 - 8.0);
        r(X0, q.y, w, FOOT_H)
    }

    fn menu_content_h() -> f32 {
        2.0 * MENU_PAD + MENU_N as f32 * ITEM_H + 4.0
    }

    fn menu_max_scroll() -> f32 {
        (Self::menu_content_h() - MENU_MAX_H).max(0.0)
    }

    /// The open menu, above its button (lower-section coords).
    fn menu_rect(&self) -> R {
        let h = Self::menu_content_h().min(MENU_MAX_H);
        r(X0, self.lang_btn().y - 6.0 - h, MENU_W, h)
    }

    /// Top of menu row `i` inside the menu content; Automatic is set apart by 4 px.
    fn item_top(i: usize) -> f32 {
        MENU_PAD + i as f32 * ITEM_H + if i > 0 { 4.0 } else { 0.0 }
    }

    fn item_at(&self, x: f32, y: f32) -> Option<usize> {
        let m = self.menu_rect();
        if !m.has(x, y) {
            return None;
        }
        let cy = y - m.y + self.lang_scroll;
        (0..MENU_N).find(|&i| cy >= Self::item_top(i) && cy < Self::item_top(i) + ITEM_H)
    }

    fn reveal_item(&mut self, i: usize) {
        let (top, view) = (Self::item_top(i), self.menu_rect().h);
        if top - MENU_PAD < self.lang_scroll {
            self.lang_scroll = top - MENU_PAD;
        } else if top + ITEM_H + MENU_PAD > self.lang_scroll + view {
            self.lang_scroll = top + ITEM_H + MENU_PAD - view;
        }
        self.lang_scroll = self.lang_scroll.clamp(0.0, Self::menu_max_scroll());
    }

    fn open_menu(&mut self) {
        self.lang_open = true;
        self.lang_active = self.lang_pref.map_or(0, |i| i as usize + 1);
        self.lang_scroll = 0.0;
        self.reveal_item(self.lang_active);
        self.menu_t = if self.motion { 0.0 } else { 1.0 };
        self.focus = Id::Lang;
    }

    pub fn close_menu(&mut self) {
        self.lang_open = false;
    }

    /// Menu row `i` chosen: 0 is automatic.
    fn pick_lang(&mut self, i: usize) -> Cmd {
        self.close_menu();
        self.focus = Id::Lang;
        let pref = (i > 0).then(|| (i - 1) as u8);
        if pref == self.lang_pref {
            return Cmd::None;
        }
        self.lang_pref = pref;
        Cmd::SetLang(pref)
    }

    /// Typeahead in the open menu: the next row whose name starts with `c`. True when the menu took it.
    pub fn type_char(&mut self, c: char) -> bool {
        if !self.lang_open || c.is_control() {
            return false;
        }
        let lc: String = c.to_lowercase().collect();
        let name = |i: usize| if i == 0 { i18n::t().auto } else { LANGS[i - 1].1 };
        if let Some(i) = (1..=MENU_N).map(|k| (self.lang_active + k) % MENU_N).find(|&i| name(i).to_lowercase().starts_with(&lc)) {
            self.lang_active = i;
            self.reveal_item(i);
        }
        true
    }

    /// A new bounce was blocked: the counter's brow flattens again.
    pub fn bounce(&mut self) {
        self.brow_t = if self.motion { 0.0 } else { 1.0 };
    }

    pub fn animating(&self) -> bool {
        (self.lang_open && self.menu_t < 1.0) || self.brow_t < 1.0
    }

    /// Advances animations by `dt` ms; true while any still runs.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.lang_open {
            self.menu_t = (self.menu_t + dt / QUICK_MS).min(1.0);
        }
        self.brow_t = (self.brow_t + dt / SETTLE_MS).min(1.0);
        self.animating()
    }

    /// Sets the logical client height; the Activity viewport absorbs the difference to `H`.
    pub fn set_height(&mut self, h: f32) {
        self.client_h = h;
        self.fit_view();
    }

    fn fit_view(&mut self) {
        self.view_h = (VIEW_H + self.client_h - H - self.extra).max(MIN_ROWS * ROW_H);
        self.refilter();
        self.page_scroll = clamp_page(self.page_scroll, self.page_h(), self.client_h);
    }

    fn page_h(&self) -> f32 {
        H + self.extra - VIEW_H + self.view_h
    }

    /// Page height added by wrapped filter chips; the window grows by this much.
    pub fn extra(&self) -> f32 {
        self.extra
    }

    /// Sets the filter from the saved settings.
    pub fn set_filter(&mut self, mode: u32, keys: Vec<u32>) {
        self.filter_mode = mode;
        self.names = keys.iter().map(|&k| engine::id_name(k)).collect();
        self.filter_keys = keys;
        self.relayout();
    }

    fn relayout(&mut self) {
        let mut w: Vec<f32> = self.names.iter().map(|n| key_chip_w(n)).collect();
        w.push(add_chip_w(self.capturing));
        let (pos, lines) = flow_layout(&w, CHIPS_W);
        self.chips = pos.iter().zip(&w).map(|(&(l, x), &w)| r(CHIPS_X + x, CHIPS_Y + l as f32 * LINE_H, w, CHIP_H)).collect();
        self.extra = (lines - 1) as f32 * LINE_H;
        self.ftab = settings::table(self.filter_mode, &self.filter_keys);
        self.frev += 1;
        self.fit_view();
    }

    fn listed(&self, id: u32) -> bool {
        self.filter_keys.contains(&id)
    }

    pub fn filtered(&self, id: u32) -> bool {
        self.ftab.get(id as usize).copied().unwrap_or(true)
    }

    fn set_mode(&mut self, mode: u32) -> Cmd {
        if mode == self.filter_mode {
            return Cmd::None;
        }
        self.filter_mode = mode;
        self.relayout();
        Cmd::SetFilter
    }

    /// Adds `id` to the list (no-op when listed or the list is full).
    fn add_key(&mut self, id: u32) -> Cmd {
        if !(1..=255).contains(&id) || self.listed(id) || self.filter_keys.len() >= KEYS_MAX {
            return Cmd::None;
        }
        self.filter_keys.push(id);
        self.names.push(engine::id_name(id));
        self.relayout();
        Cmd::SetFilter
    }

    fn remove_chip(&mut self, i: usize) -> Cmd {
        if i >= self.filter_keys.len() {
            return Cmd::None;
        }
        self.filter_keys.remove(i);
        self.names.remove(i);
        self.focus = if i < self.filter_keys.len() { Id::Chip(i as u8) } else { Id::Add };
        self.relayout();
        Cmd::SetFilter
    }

    pub fn cancel_capture(&mut self) {
        if self.capturing {
            self.capturing = false;
            self.relayout();
        }
    }

    /// Key or mouse button pressed while `capturing`: Esc cancels, modifiers keep waiting, anything else is added.
    pub fn capture(&mut self, id: u32) -> Cmd {
        if !self.capturing || engine::is_modifier(id) {
            return Cmd::None;
        }
        self.capturing = false;
        if id == 0x1B {
            self.relayout();
            return Cmd::None;
        }
        let cmd = self.add_key(id);
        if cmd == Cmd::None {
            self.relayout();
        }
        cmd
    }

    /// Hint under the filter chips and whether it is a warning.
    fn hint(&self) -> (&'static str, bool) {
        let t = i18n::t();
        let none = self.filter_keys.is_empty();
        match (self.capturing, self.filter_mode == 1, none) {
            (true, _, _) => (t.h_cap, false),
            (_, true, true) => (t.h_none1, true),
            (_, true, false) => (t.h_1, false),
            (_, false, true) => (t.h_none0, false),
            (_, false, false) => (t.h_0, false),
        }
    }

    /// Page y -> y in the coordinates of the sections below the filter card (which move with `extra`).
    fn lower_y(&self, y: f32) -> Option<f32> {
        (y >= HELD_LABEL.y + self.extra).then_some(y - self.extra)
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let l = self.list();
        if x < l.x + 1.0 || x >= l.x + l.w - 1.0 || y < VIEW_Y || y >= VIEW_Y + self.view_h {
            return None;
        }
        let i = ((y - VIEW_Y + self.scroll) / ROW_H) as usize;
        (i < self.shown.len()).then_some(i)
    }

    /// Activity row under the pointer.
    fn hover_row(&self) -> Option<usize> {
        let y = self.lower_y(self.mouse.1 + self.page_scroll)?;
        if self.setup.is_some() { None } else { self.row_at(self.mouse.0, y) }
    }

    fn row_plus(&self, i: usize) -> R {
        let l = self.list();
        r(l.x + l.w - 28.0, VIEW_Y + i as f32 * ROW_H - self.scroll + 2.0, 24.0, 24.0)
    }

    fn tab_ids(&self) -> Vec<Id> {
        let chips = (0..self.filter_keys.len()).map(|i| Id::Chip(i as u8));
        TAB_HEAD.iter().copied().chain([Id::Mode0, Id::Mode1]).chain(chips).chain([Id::Add]).chain(TAB_TAIL).collect()
    }

    fn max_page_scroll(&self) -> f32 {
        if self.setup.is_some() { 0.0 } else { (self.page_h() - self.client_h).max(0.0) }
    }

    fn page_scroll_by(&mut self, d: f32) {
        self.page_scroll = clamp_page(self.page_scroll + d, self.max_page_scroll() + self.client_h, self.client_h).round();
    }

    /// (y, h) of the page scrollbar thumb in client coords, only while the page scrolls.
    fn page_thumb(&self) -> Option<(f32, f32)> {
        let max = self.max_page_scroll();
        if max <= 0.0 {
            return None;
        }
        let h = (self.client_h * self.client_h / self.page_h()).max(24.0);
        Some((self.page_scroll / max * (self.client_h - h), h))
    }

    fn page_thumb_rect(&self) -> Option<R> {
        self.page_thumb().map(|(y, h)| r(W - PAGE_BAR_W, y, PAGE_BAR_W, h))
    }

    /// Hit-test at client coords: the page scrollbar first, then the page content under the scroll offset.
    fn hit_client(&self, x: f32, y: f32) -> Id {
        if self.page_thumb_rect().is_some_and(|t| t.has(x, y)) {
            return Id::PageThumb;
        }
        self.hit(x, y + self.page_scroll)
    }

    fn focus_rect(&self, id: Id) -> Option<R> {
        Some(match id {
            Id::Filter => ROW1,
            Id::Slider => SLIDER_HIT,
            Id::MouseFilter => ROW_M,
            Id::MouseSlider => MSLIDER_HIT,
            Id::Startup => ROW3,
            Id::Mode0 => SEG0,
            Id::Mode1 => SEG1,
            Id::Chip(i) => *self.chips.get(i as usize)?,
            Id::Add => *self.chips.last()?,
            Id::GapSlider | Id::List | Id::Lang | Id::Quit => {
                let b = match id {
                    Id::GapSlider => GAP_HIT,
                    Id::List => self.list(),
                    Id::Lang => self.lang_btn(),
                    _ => self.quit(),
                };
                r(b.x, b.y + self.extra, b.w, b.h)
            }
            _ => return None,
        })
    }

    /// Scrolls the page so the focused control (and its ring) is visible.
    fn reveal_focus(&mut self) {
        if let Some(b) = self.focus_rect(self.focus) {
            self.page_scroll = reveal(self.page_scroll, b.y - 6.0, b.y + b.h + 6.0, self.page_h(), self.client_h).min(self.max_page_scroll()).round();
        }
    }

    fn max_scroll(&self) -> f32 {
        (self.shown.len() as f32 * ROW_H - self.view_h).max(0.0)
    }

    /// (y, h) of the scrollbar thumb, if the list overflows.
    fn thumb(&self) -> Option<(f32, f32)> {
        let max = self.max_scroll();
        if max <= 0.0 {
            return None;
        }
        let total = self.view_h + max;
        let h = (self.view_h * self.view_h / total).max(24.0);
        Some((VIEW_Y + self.scroll / max * (self.view_h - h), h))
    }

    fn thumb_rect(&self) -> Option<R> {
        self.thumb().map(|(y, h)| r(self.list().x + self.list().w - 14.0, y, 14.0, h))
    }

    fn track_x(v: u32) -> f32 {
        TRAVEL_L + (v - MIN) as f32 / (MAX - MIN) as f32 * (TRAVEL_R - TRAVEL_L)
    }

    fn slider_x(&self) -> f32 {
        Self::track_x(self.threshold)
    }

    fn value_at(x: f32) -> u32 {
        let t = ((x - TRAVEL_L) / (TRAVEL_R - TRAVEL_L)).clamp(0.0, 1.0);
        snap(MIN + (t * (MAX - MIN) as f32).round() as u32)
    }

    /// Gap slider position: `GAP_STEP..=GAP_MAX` ms, then `GAP_ALL` for "All" (`max_gap` 0) at the right end.
    fn gap_pos(&self) -> u32 {
        if self.max_gap == 0 { GAP_ALL } else { self.max_gap }
    }

    fn gap_from_pos(v: u32) -> u32 {
        if v >= GAP_ALL { 0 } else { v.max(GAP_STEP) }
    }

    fn gap_x(&self) -> f32 {
        GAP_L + (self.gap_pos() - GAP_STEP) as f32 / (GAP_ALL - GAP_STEP) as f32 * (GAP_R - GAP_L)
    }

    fn gap_at(x: f32) -> u32 {
        let t = ((x - GAP_L) / (GAP_R - GAP_L)).clamp(0.0, 1.0);
        Self::gap_from_pos(GAP_STEP + ((t * (GAP_ALL - GAP_STEP) as f32 / GAP_STEP as f32).round() as u32) * GAP_STEP)
    }

    fn setup_hit(&self, s: &Setup, x: f32, y: f32) -> Id {
        let (cancel, primary) = (S_CANCEL.has(x, y), S_PRIMARY.has(x, y));
        if s.uninstall {
            return match s.stage {
                Stage::Installing => Id::None,
                Stage::Done if primary => Id::Primary,
                Stage::Done => Id::None,
                Stage::Form if cancel => Id::Cancel,
                Stage::Form if primary => Id::Primary,
                Stage::Form if U_ROW.has(x, y) => Id::Auto,
                Stage::Form => Id::None,
            };
        }
        match s.stage {
            Stage::Installing => Id::None,
            Stage::Done if cancel => Id::Cancel,
            Stage::Done if primary => Id::Primary,
            Stage::Done => Id::None,
            Stage::Form if cancel => Id::Cancel,
            Stage::Form if primary => Id::Primary,
            Stage::Form if S_CHANGE.has(x, y) => Id::Change,
            Stage::Form if S_ROW1.has(x, y) => Id::Auto,
            Stage::Form if S_ROW2.has(x, y) => Id::Desk,
            Stage::Form => Id::None,
        }
    }

    fn hit(&self, x: f32, y: f32) -> Id {
        if let Some(s) = &self.setup {
            return self.setup_hit(s, x, y);
        }
        if self.lang_open {
            let Some(y) = self.lower_y(y) else { return Id::None };
            return match self.item_at(x, y) {
                Some(i) => Id::LangItem(i as u8),
                None if self.lang_btn().has(x, y) => Id::Lang,
                None => Id::None,
            };
        }
        if let Some(y) = self.lower_y(y) {
            return if self.thumb_rect().is_some_and(|t| t.has(x, y)) {
                Id::Thumb
            } else if self.quit().has(x, y) {
                Id::Quit
            } else if self.lang_btn().has(x, y) {
                Id::Lang
            } else if GAP_HIT.has(x, y) {
                Id::GapSlider
            } else if let Some(i) = self.row_at(x, y).filter(|&i| self.row_plus(i).has(x, y) && !self.listed(self.shown[i].id)) {
                Id::RowAdd(i as u16)
            } else if self.list().has(x, y) {
                Id::List
            } else {
                Id::None
            };
        }
        if ROW1.has(x, y) {
            Id::Filter
        } else if SLIDER_HIT.has(x, y) {
            Id::Slider
        } else if ROW_M.has(x, y) {
            Id::MouseFilter
        } else if MSLIDER_HIT.has(x, y) {
            Id::MouseSlider
        } else if ROW3.has(x, y) {
            Id::Startup
        } else if SEG0.has(x, y) {
            Id::Mode0
        } else if SEG1.has(x, y) {
            Id::Mode1
        } else if self.chips.last().is_some_and(|c| c.has(x, y)) {
            Id::Add
        } else if let Some(i) = (0..self.filter_keys.len()).find(|&i| self.chip_x(i).has(x, y)) {
            Id::Chip(i as u8)
        } else {
            Id::None
        }
    }

    /// Remove-button area (right end) of key chip `i`.
    fn chip_x(&self, i: usize) -> R {
        let c = self.chips[i];
        r(c.x + c.w - 22.0, c.y, 22.0, c.h)
    }

    fn set_threshold(&mut self, v: u32) -> Cmd {
        let v = snap(v);
        if v == self.threshold {
            return Cmd::None;
        }
        self.threshold = v;
        Cmd::SetThreshold(v)
    }

    fn set_mouse_threshold(&mut self, v: u32) -> Cmd {
        let v = snap(v);
        if v == self.mouse_threshold {
            return Cmd::None;
        }
        self.mouse_threshold = v;
        Cmd::SetMouseThreshold(v)
    }

    /// Current value and setter of the threshold slider `id` (keyboard or mouse).
    fn slider_value(&self, id: Id) -> u32 {
        if id == Id::MouseSlider { self.mouse_threshold } else { self.threshold }
    }

    fn set_slider(&mut self, id: Id, v: u32) -> Cmd {
        if id == Id::MouseSlider { self.set_mouse_threshold(v) } else { self.set_threshold(v) }
    }

    fn scroll_by(&mut self, d: f32) {
        self.scroll = (self.scroll + d).clamp(0.0, self.max_scroll());
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) -> Cmd {
        self.mouse = (x, y);
        self.hover = self.hit_client(x, y);
        if self.pressed == Id::PageThumb {
            if let Some((_, h)) = self.page_thumb() {
                let f = ((y - self.grab) / (self.client_h - h)).clamp(0.0, 1.0);
                self.page_scroll = (f * self.max_page_scroll()).round();
            }
            return Cmd::None;
        }
        let y = y + self.page_scroll;
        match self.pressed {
            Id::Slider | Id::MouseSlider => return self.set_slider(self.pressed, Self::value_at(x)),
            Id::GapSlider => return self.set_max_gap(Self::gap_at(x)),
            Id::Thumb => {
                if let Some((_, h)) = self.thumb() {
                    let f = ((y - self.extra - self.grab - VIEW_Y) / (self.view_h - h)).clamp(0.0, 1.0);
                    self.scroll = f * self.max_scroll();
                }
            }
            _ => {}
        }
        Cmd::None
    }

    pub fn mouse_leave(&mut self) {
        self.hover = Id::None;
        self.mouse = (-1.0, -1.0);
    }

    pub fn mouse_down(&mut self, x: f32, y: f32) -> Cmd {
        self.mouse = (x, y);
        let id = self.hit_client(x, y);
        self.hover = id;
        if self.lang_open && !matches!(id, Id::Lang | Id::LangItem(_)) {
            // A click outside the open menu only closes it.
            self.close_menu();
            return Cmd::None;
        }
        self.pressed = id;
        if id == Id::PageThumb {
            self.grab = y - self.page_thumb().map_or(0.0, |t| t.0);
            return Cmd::None;
        }
        let y = y + self.page_scroll;
        if id == Id::None {
            return Cmd::None;
        }
        self.focus_visible = false;
        self.focus = if matches!(id, Id::Thumb | Id::RowAdd(_)) { Id::List } else { id };
        match id {
            Id::Slider | Id::MouseSlider => self.set_slider(id, Self::value_at(x)),
            Id::GapSlider => self.set_max_gap(Self::gap_at(x)),
            Id::Thumb => {
                self.grab = y - self.extra - self.thumb().map_or(0.0, |t| t.0);
                Cmd::None
            }
            _ => Cmd::None,
        }
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Cmd {
        let was = self.pressed;
        self.pressed = Id::None;
        self.hover = self.hit_client(x, y);
        if was == self.hover {
            return self.activate(was);
        }
        Cmd::None
    }

    pub fn cancel_press(&mut self) {
        self.pressed = Id::None;
    }

    pub fn release_key(&mut self) {
        self.key_pressed = Id::None;
    }

    fn activate(&mut self, id: Id) -> Cmd {
        if let Some(s) = &mut self.setup {
            if s.uninstall {
                return match (s.stage, id) {
                    (Stage::Form, Id::Auto) => {
                        s.keep = !s.keep;
                        Cmd::None
                    }
                    (Stage::Form, Id::Primary) => Cmd::Uninstall,
                    (Stage::Form, Id::Cancel) | (Stage::Done, Id::Primary) => Cmd::Quit,
                    _ => Cmd::None,
                };
            }
            return match (s.stage, id) {
                (Stage::Form, Id::Change) => Cmd::PickDir,
                (Stage::Form, Id::Auto) => {
                    s.autostart = !s.autostart;
                    Cmd::None
                }
                (Stage::Form, Id::Desk) => {
                    s.desktop = !s.desktop;
                    Cmd::None
                }
                (Stage::Form, Id::Primary) => Cmd::Install,
                (Stage::Done, Id::Primary) => Cmd::OpenInstalled,
                (Stage::Form | Stage::Done, Id::Cancel) => Cmd::Quit,
                _ => Cmd::None,
            };
        }
        match id {
            Id::Filter => Cmd::ToggleFilter,
            Id::MouseFilter => Cmd::ToggleMouse,
            Id::Startup if !self.busy => Cmd::ToggleStartup,
            Id::Quit => Cmd::Quit,
            Id::Lang => {
                if self.lang_open {
                    self.close_menu();
                } else {
                    self.open_menu();
                }
                Cmd::None
            }
            Id::LangItem(i) => self.pick_lang(i as usize),
            Id::Mode0 => self.set_mode(0),
            Id::Mode1 => self.set_mode(1),
            Id::Chip(i) => self.remove_chip(i as usize),
            Id::Add => {
                self.capturing = true;
                self.relayout();
                Cmd::None
            }
            Id::RowAdd(i) => match self.shown.get(i as usize).map(|e| e.id) {
                Some(id) => self.add_key(id),
                None => Cmd::None,
            },
            _ => Cmd::None,
        }
    }

    pub fn wheel(&mut self, x: f32, y: f32, delta: i32) -> Cmd {
        self.mouse = (x, y);
        let step = -(delta as f32 / WHEEL_DELTA as f32) * 3.0 * ROW_H / 2.0;
        let id = self.hit_client(x, y);
        let cmd = self.wheel_on(id, delta, step);
        self.hover = self.hit_client(x, y);
        cmd
    }

    fn wheel_on(&mut self, id: Id, delta: i32, step: f32) -> Cmd {
        if self.lang_open {
            if matches!(id, Id::LangItem(_)) {
                self.lang_scroll = (self.lang_scroll + step).clamp(0.0, Self::menu_max_scroll());
            }
            return Cmd::None;
        }
        match id {
            id @ (Id::Slider | Id::MouseSlider) => {
                self.slider_wheel += delta;
                let steps = self.slider_wheel / WHEEL_DELTA as i32;
                self.slider_wheel %= WHEEL_DELTA as i32;
                if steps == 0 {
                    return Cmd::None;
                }
                self.set_slider(id, (self.slider_value(id) as i32 + steps * STEP as i32).max(0) as u32)
            }
            Id::GapSlider => {
                self.slider_wheel += delta;
                let steps = self.slider_wheel / WHEEL_DELTA as i32;
                self.slider_wheel %= WHEEL_DELTA as i32;
                if steps == 0 {
                    return Cmd::None;
                }
                self.set_max_gap(Self::gap_from_pos((self.gap_pos() as i32 + steps * GAP_STEP as i32).max(GAP_STEP as i32) as u32))
            }
            Id::List | Id::Thumb | Id::RowAdd(_) => {
                let before = self.scroll;
                self.scroll_by(step);
                if self.scroll == before {
                    self.page_scroll_by(step);
                }
                Cmd::None
            }
            _ => {
                self.page_scroll_by(step);
                Cmd::None
            }
        }
    }

    /// Returns false when the key is not handled here.
    pub fn key(&mut self, vk: u32, shift: bool, repeat: bool, out: &mut Cmd) -> bool {
        const TAB_K: u32 = 0x09;
        const ENTER: u32 = 0x0D;
        const SPACE: u32 = 0x20;
        const PGUP: u32 = 0x21;
        const PGDN: u32 = 0x22;
        const END: u32 = 0x23;
        const HOME: u32 = 0x24;
        const LEFT: u32 = 0x25;
        const UP: u32 = 0x26;
        const RIGHT: u32 = 0x27;
        const DOWN: u32 = 0x28;
        const DELETE: u32 = 0x2E;
        const ESC: u32 = 0x1B;
        *out = Cmd::None;
        if let Some(s) = &self.setup {
            let ids = s.ids();
            if ids.is_empty() {
                return false;
            }
            if vk == TAB_K {
                let i = ids.iter().position(|t| *t == self.focus).unwrap_or(ids.len() - 1);
                let n = ids.len();
                self.focus = if shift { ids[(i + n - 1) % n] } else { ids[(i + 1) % n] };
                self.focus_visible = true;
                return true;
            }
            if vk != SPACE && vk != ENTER {
                return false;
            }
            self.focus_visible = true;
            if repeat {
                return true;
            }
            let id = if vk == ENTER && matches!(self.focus, Id::Auto | Id::Desk) { Id::Primary } else { self.focus };
            if !ids.contains(&id) {
                return true;
            }
            *out = self.activate(id);
            if *out != Cmd::None {
                self.key_pressed = id;
            }
            return true;
        }
        if self.lang_open {
            if vk == TAB_K {
                self.close_menu();
            } else {
                let (a, last) = (self.lang_active, MENU_N - 1);
                let page = (MENU_MAX_H / ITEM_H) as usize - 1;
                let to = match vk {
                    UP => a.saturating_sub(1),
                    DOWN => (a + 1).min(last),
                    HOME => 0,
                    END => last,
                    PGUP => a.saturating_sub(page),
                    PGDN => (a + page).min(last),
                    ENTER | SPACE => {
                        if !repeat {
                            *out = self.pick_lang(a);
                        }
                        return true;
                    }
                    ESC => {
                        self.close_menu();
                        return true;
                    }
                    _ => return true,
                };
                self.lang_active = to;
                self.reveal_item(to);
                self.focus_visible = true;
                return true;
            }
        }
        if vk == TAB_K {
            let tab = self.tab_ids();
            let i = tab.iter().position(|t| *t == self.focus).unwrap_or(0);
            let n = tab.len();
            self.focus = if shift { tab[(i + n - 1) % n] } else { tab[(i + 1) % n] };
            self.focus_visible = true;
            self.reveal_focus();
            return true;
        }
        match self.focus {
            Id::Chip(i) if matches!(vk, SPACE | ENTER | DELETE) => {
                self.focus_visible = true;
                if !repeat {
                    *out = self.remove_chip(i as usize);
                }
                true
            }
            Id::Lang if matches!(vk, SPACE | ENTER | UP | DOWN) => {
                self.focus_visible = true;
                if !repeat {
                    self.open_menu();
                }
                true
            }
            Id::Filter | Id::MouseFilter | Id::Startup | Id::Quit | Id::Mode0 | Id::Mode1 | Id::Add if vk == SPACE || vk == ENTER => {
                self.focus_visible = true;
                if !repeat {
                    *out = self.activate(self.focus);
                    if *out != Cmd::None {
                        self.key_pressed = self.focus;
                    }
                }
                true
            }
            id @ (Id::Slider | Id::MouseSlider) => {
                let t = self.slider_value(id);
                let v = match vk {
                    LEFT | DOWN => t.saturating_sub(STEP),
                    RIGHT | UP => t + STEP,
                    PGDN => t.saturating_sub(20),
                    PGUP => t + 20,
                    HOME => MIN,
                    END => MAX,
                    _ => return false,
                };
                self.focus_visible = true;
                *out = self.set_slider(id, v);
                true
            }
            Id::GapSlider => {
                let g = self.gap_pos();
                let v = match vk {
                    LEFT | DOWN => g.saturating_sub(GAP_STEP),
                    RIGHT | UP => g + GAP_STEP,
                    PGDN => g.saturating_sub(100),
                    PGUP => g + 100,
                    HOME => GAP_STEP,
                    END => GAP_ALL,
                    _ => return false,
                };
                self.focus_visible = true;
                *out = self.set_max_gap(Self::gap_from_pos(v));
                true
            }
            Id::List => {
                match vk {
                    UP => self.scroll_by(-ROW_H),
                    DOWN => self.scroll_by(ROW_H),
                    PGUP => self.scroll_by(-self.view_h),
                    PGDN => self.scroll_by(self.view_h),
                    HOME => self.scroll = 0.0,
                    END => self.scroll = self.max_scroll(),
                    _ => return false,
                }
                self.focus_visible = true;
                true
            }
            _ => false,
        }
    }

    pub fn clickable(&self) -> bool {
        matches!(self.hover, Id::Filter | Id::Slider | Id::MouseFilter | Id::MouseSlider | Id::GapSlider | Id::Startup | Id::Mode0 | Id::Mode1 | Id::Chip(_) | Id::Add | Id::RowAdd(_) | Id::Quit | Id::Lang | Id::LangItem(_) | Id::Thumb | Id::PageThumb | Id::Change | Id::Auto | Id::Desk | Id::Cancel | Id::Primary)
    }
}

// ---------- painting ----------

/// Colors of tokens.css for one theme; `fill2` and `tint` are its color-mix() values flattened over `bg`.
pub struct Theme {
    pub bg: u32,
    pub ink: u32,
    pub surface: u32,
    pub muted: u32,
    pub line: u32,
    pub control: u32,
    pub active: u32,
    pub blocked: u32,
    pub fill2: u32,
    pub tint: u32,
}

pub const LIGHT: Theme = Theme { bg: 0xEEF0EA, ink: 0x1A1E1C, surface: 0xE1E5DD, muted: 0x59615B, line: 0xCBD1C8, control: 0x677069, active: 0x356816, blocked: 0xB0204F, fill2: 0xD4D7D0, tint: 0xD0DAC8 };
pub const DARK: Theme = Theme { bg: 0x1A1E1C, ink: 0xEEF0EA, surface: 0x272D29, muted: 0xA2ADA5, line: 0x38413C, control: 0x7F8A82, active: 0x9AD14E, blocked: 0xFF86A6, fill2: 0x343936, tint: 0x2F3B24 };

/// A point value of the type Direct2D expects (windows_numerics is not a direct dependency).
macro_rules! pt {
    ($x:expr, $y:expr) => {{
        let mut p = D2D1_ELLIPSE::default().point;
        p.X = $x;
        p.Y = $y;
        p
    }};
}

#[derive(Clone, Copy, PartialEq)]
enum F {
    Num,
    Body,
    Label,
    Sec,
    Small,
    SmallB,
    Chip,
    Btn,
    Title,
    Item,
    ItemB,
}
/// (size, weight) per `F`, in order.
const FONT_SPECS: [(f32, f32); 11] = [(56.0, 720.0), (13.0, 450.0), (13.5, 650.0), (13.0, 650.0), (12.0, 450.0), (12.0, 650.0), (12.5, 650.0), (13.0, 650.0), (20.0, 650.0), (13.0, 450.0), (13.0, 650.0)];

#[derive(Clone, Copy, PartialEq)]
enum A {
    Lead,
    Center,
    Trail,
    Wrap,
}

static HUBOT: &[u8] = include_bytes!("../res/fonts/HubotSans.ttf");
static MONA: &[u8] = include_bytes!("../res/fonts/MonaSans.ttf");

/// Text formats on the embedded Hubot Sans (digits from Mona Sans), plus the icon geometries.
pub struct Fonts {
    formats: Vec<IDWriteTextFormat>,
    signs: Vec<Option<IDWriteInlineObject>>,
    dw: IDWriteFactory,
    tnum: Option<IDWriteTypography>,
    /// The embedded fonts loaded; otherwise Segoe UI is used.
    brand: bool,
    /// System fonts, for scripts the brand font lacks.
    system: Option<IDWriteFontCollection>,
    locale: String,
    loader: Option<IDWriteInMemoryFontFileLoader>,
    d2d: ID2D1Factory,
    icons: Vec<ID2D1PathGeometry>,
    stroke: ID2D1StrokeStyle,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A collection with the two embedded fonts; the loader must stay registered while it is used.
unsafe fn brand_collection(dw: &IDWriteFactory) -> windows::core::Result<(IDWriteFontCollection, IDWriteInMemoryFontFileLoader)> {
    let dw5: IDWriteFactory5 = dw.cast()?;
    let loader = dw5.CreateInMemoryFontFileLoader()?;
    dw5.RegisterFontFileLoader(&loader)?;
    let coll = (|| -> windows::core::Result<IDWriteFontCollection> {
        let builder = dw5.CreateFontSetBuilder()?;
        for data in [HUBOT, MONA] {
            let file = loader.CreateInMemoryFontFileReference(&dw5, data.as_ptr().cast(), data.len() as u32, None)?;
            builder.AddFontFile(&file)?;
        }
        let set = builder.CreateFontSet()?;
        match dw.cast::<IDWriteFactory6>() {
            Ok(dw6) => dw6.CreateFontCollectionFromFontSet(&set, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)?.cast(),
            Err(_) => dw5.CreateFontCollectionFromFontSet(&set)?.cast(),
        }
    })();
    match coll {
        Ok(c) => Ok((c, loader)),
        Err(e) => {
            let _ = dw5.UnregisterFontFileLoader(&loader);
            Err(e)
        }
    }
}

/// Script fallback: Segoe UI for Cyrillic, Nirmala UI for Devanagari, and the CJK UI font of the text's locale.
unsafe fn fallback(dw: &IDWriteFactory) -> windows::core::Result<IDWriteFontFallback> {
    let dw2: IDWriteFactory2 = dw.cast()?;
    let b = dw2.CreateFontFallbackBuilder()?;
    let map = |ranges: &[(u32, u32)], families: &[&str], locale: &str| {
        let ranges: Vec<DWRITE_UNICODE_RANGE> = ranges.iter().map(|&(first, last)| DWRITE_UNICODE_RANGE { first, last }).collect();
        let names: Vec<Vec<u16>> = families.iter().map(|f| wide(f)).collect();
        let ptrs: Vec<*const u16> = names.iter().map(|n| n.as_ptr()).collect();
        let loc = wide(locale);
        let loc = if locale.is_empty() { PCWSTR::null() } else { PCWSTR(loc.as_ptr()) };
        b.AddMapping(&ranges, &ptrs, None, loc, PCWSTR::null(), 1.0)
    };
    map(&[(0x0400, 0x052F), (0x1C80, 0x1C8F), (0x2DE0, 0x2DFF), (0xA640, 0xA69F)], &["Segoe UI Variable Text", "Segoe UI"], "")?;
    map(&[(0x0900, 0x097F), (0xA8E0, 0xA8FF)], &["Nirmala UI"], "")?;
    let han = [(0x2E80, 0x2FDF), (0x3000, 0x30FF), (0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xF900, 0xFAFF), (0xFF00, 0xFFEF)];
    map(&han, &["Yu Gothic UI", "Meiryo UI"], "ja")?;
    map(&han, &["Microsoft JhengHei UI", "Microsoft JhengHei"], "zh-Hant")?;
    map(&han, &["Microsoft YaHei UI", "Microsoft YaHei"], "zh-Hans")?;
    map(&[(0x1100, 0x11FF), (0x3130, 0x318F), (0xAC00, 0xD7AF)], &["Malgun Gothic"], "")?;
    b.AddMappings(&dw2.GetSystemFontFallback()?)?;
    b.CreateFontFallback()
}

impl Fonts {
    /// `locale`: the UI language code; it picks the CJK fallback font.
    pub fn new(d2d: &ID2D1Factory, locale: &str) -> windows::core::Result<Fonts> {
        unsafe {
            // Isolated, so the embedded fonts' loader goes away with this object.
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            let (coll, loader) = match brand_collection(&dw) {
                Ok((c, l)) => (Some(c), Some(l)),
                Err(_) => (None, None),
            };
            let brand = coll.is_some();
            let family = if brand { "Hubot Sans" } else { system_family(&dw) };
            let fam = wide(family);
            let loc = wide(locale);
            let fb = fallback(&dw).ok();
            let mut formats = Vec::new();
            let mut signs = Vec::new();
            for (size, weight) in FONT_SPECS {
                // Without the variable brand font, snap to the system font's weights.
                let wt = if brand { weight } else { (weight / 100.0).floor() * 100.0 };
                let f = dw.CreateTextFormat(PCWSTR(fam.as_ptr()), coll.as_ref(), DWRITE_FONT_WEIGHT(wt as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, PCWSTR(loc.as_ptr()))?;
                if let (Some(fb), Ok(f1)) = (&fb, f.cast::<IDWriteTextFormat1>()) {
                    let _ = f1.SetFontFallback(fb);
                }
                if let Ok(f3) = f.cast::<IDWriteTextFormat3>() {
                    let _ = f3.SetFontAxisValues(&[DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: wt }]);
                }
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                signs.push(dw.CreateEllipsisTrimmingSign(&f).ok());
                formats.push(f);
            }
            let tnum = dw.CreateTypography().ok().filter(|t| t.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 }).is_ok());
            let icons = Icon::ALL.iter().map(|i| icons::geometry(d2d, i.paths())).collect::<windows::core::Result<Vec<_>>>()?;
            let stroke = icons::round_stroke(d2d)?;
            let mut system = None;
            let _ = dw.GetSystemFontCollection(&mut system, false);
            Ok(Fonts { formats, signs, dw, tnum, brand, system, locale: locale.into(), loader, d2d: d2d.clone(), icons, stroke })
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        self.formats.clear();
        self.signs.clear();
        if let Some(l) = &self.loader {
            unsafe {
                let _ = self.dw.UnregisterFontFileLoader(l);
            }
        }
    }
}

/// System family for a character the brand font lacks (it covers Latin), by script and UI locale.
fn script_family(c: u16, locale: &str) -> Option<&'static str> {
    match c {
        0x0400..=0x052F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => Some("Segoe UI Variable Text"),
        0x0900..=0x097F | 0xA8E0..=0xA8FF => Some("Nirmala UI"),
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Some("Malgun Gothic"),
        0x2E80..=0x2FDF | 0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF => Some(match locale {
            "ja" => "Yu Gothic UI",
            "zh-Hant" => "Microsoft JhengHei UI",
            "ko" => "Malgun Gothic",
            _ => "Microsoft YaHei UI",
        }),
        _ => None,
    }
}

unsafe fn system_family(dw: &IDWriteFactory) -> &'static str {
    let mut coll = None;
    let _ = dw.GetSystemFontCollection(&mut coll, false);
    ["Segoe UI Variable Text", "Segoe UI"]
        .into_iter()
        .find(|name| {
            let (mut idx, mut exists) = (0, false.into());
            coll.as_ref().is_some_and(|c: &IDWriteFontCollection| c.FindFamilyName(PCWSTR(wide(name).as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool())
        })
        .unwrap_or("Segoe UI")
}

pub struct Painter<'a> {
    rt: &'a ID2D1RenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    fonts: &'a Fonts,
    th: &'a Theme,
    dy: Cell<f32>,
    alpha: Cell<f32>,
}

fn col(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: (hex >> 16 & 255) as f32 / 255.0, g: (hex >> 8 & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl<'a> Painter<'a> {
    pub fn new(rt: &'a ID2D1RenderTarget, brush: &'a ID2D1SolidColorBrush, fonts: &'a Fonts, th: &'a Theme) -> Self {
        Painter { rt, brush, fonts, th, dy: Cell::new(0.0), alpha: Cell::new(1.0) }
    }
    fn color(&self, hex: u32, a: f32) {
        unsafe { self.brush.SetColor(&col(hex, a * self.alpha.get())) };
    }
    fn fill(&self, b: R, radius: f32, hex: u32, a: f32) {
        self.color(hex, a);
        let rr = D2D1_ROUNDED_RECT { rect: b.rect(), radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rr, self.brush) };
    }
    fn stroke(&self, b: R, radius: f32, hex: u32, a: f32, width: f32) {
        self.color(hex, a);
        let rr = D2D1_ROUNDED_RECT { rect: b.inset(width / 2.0, width / 2.0).rect(), radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.brush, width, None) };
    }
    fn xf(&self, m: [f32; 6]) {
        // Matrix3x2 is six f32 (M11 M12 M21 M22 M31 M32).
        unsafe { self.rt.SetTransform(m.as_ptr().cast()) };
    }
    fn translate(&self, dy: f32) {
        self.dy.set(dy);
        self.xf([1.0, 0.0, 0.0, 1.0, 0.0, dy]);
    }
    fn clip(&self, b: R) {
        unsafe { self.rt.PushAxisAlignedClip(&b.rect(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    }
    fn unclip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() };
    }

    /// A layout with Mona Sans digits, tabular figures for value fonts and the counter's tight tracking.
    fn layout(&self, s: &str, f: F, w: f32, h: f32) -> Option<IDWriteTextLayout> {
        let ws: Vec<u16> = s.encode_utf16().collect();
        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: ws.len() as u32 };
        unsafe {
            let l = self.fonts.dw.CreateTextLayout(&ws, &self.fonts.formats[f as usize], w.max(0.0), h.max(0.0)).ok()?;
            if self.fonts.brand {
                // Runs of digits take Mona Sans; runs of other scripts take their system UI font, so weights hold.
                let fam = |c: u16| if (0x30..=0x39).contains(&c) { Some("Mona Sans") } else { script_family(c, &self.fonts.locale) };
                let mut i = 0;
                while i < ws.len() {
                    let (start, f) = (i, fam(ws[i]));
                    // spaces and punctuation stay with the run they sit in
                    while i < ws.len() && (fam(ws[i]) == f || (f.is_some() && f != Some("Mona Sans") && fam(ws[i]).is_none() && !(ws[i] < 128 && (ws[i] as u8).is_ascii_alphanumeric()))) {
                        i += 1;
                    }
                    if let Some(name) = f {
                        let range = DWRITE_TEXT_RANGE { startPosition: start as u32, length: (i - start) as u32 };
                        if name != "Mona Sans" {
                            let _ = l.SetFontCollection(self.fonts.system.as_ref(), range);
                            // classic weight matching: CJK UI fonts are static faces
                            if let Ok(l4) = l.cast::<IDWriteTextLayout4>() {
                                let _ = l4.SetFontAxisValues(&[], range);
                            }
                        }
                        let _ = l.SetFontFamilyName(PCWSTR(wide(name).as_ptr()), range);
                    }
                }
            }
            if matches!(f, F::Label | F::Small | F::SmallB) {
                if let Some(t) = &self.fonts.tnum {
                    let _ = l.SetTypography(t, all);
                }
            }
            if f == F::Num {
                if let Ok(l1) = l.cast::<IDWriteTextLayout1>() {
                    let _ = l1.SetCharacterSpacing(0.0, -0.055 * FONT_SPECS[0].0, 0.0, all);
                }
            }
            Some(l)
        }
    }

    fn text(&self, s: &str, f: F, b: R, hex: u32, a: A) {
        let Some(l) = self.layout(s, f, b.w, b.h) else { return };
        unsafe {
            let _ = l.SetTextAlignment(match a {
                A::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                A::Trail => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            });
            if a == A::Wrap {
                let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            } else if let Some(sign) = &self.fonts.signs[f as usize] {
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = l.SetTrimming(&trim, sign);
            }
            self.color(hex, 1.0);
            self.rt.DrawTextLayout(pt!(b.x, b.y), &l, self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }

    fn measure(&self, s: &str, f: F) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        self.layout(s, f, 4096.0, 100.0).map_or(0.0, |l| unsafe {
            let _ = l.GetMetrics(&mut m);
            m.widthIncludingTrailingWhitespace
        })
    }

    /// A Lucide icon `size` px square at (x, y); `flip` turns it upside down.
    fn icon(&self, i: Icon, x: f32, y: f32, size: f32, hex: u32, flip: bool) {
        let (s, dy) = (size / 24.0, self.dy.get());
        self.xf(if flip { [s, 0.0, 0.0, -s, x, y + size + dy] } else { [s, 0.0, 0.0, s, x, y + dy] });
        self.color(hex, 1.0);
        unsafe { self.rt.DrawGeometry(&self.fonts.icons[i as usize], self.brush, 2.0, &self.fonts.stroke) };
        self.xf([1.0, 0.0, 0.0, 1.0, 0.0, dy]);
    }

    /// The brand brow in a 32 x 16 box at (x, y), squashed vertically to `k` (1 = zigzag) with a 3 px stroke.
    fn brow(&self, x: f32, y: f32, k: f32, hex: u32) {
        let (bx, by, bw, bh) = icons::BROW_BOX;
        let (sx, sy) = (32.0 / bw, 16.0 / bh * k);
        if let Ok(g) = icons::geometry_xf(&self.fonts.d2d, &[icons::BROW], sx, sy, x - bx * sx, y + 8.0 - (by + bh / 2.0) * sy) {
            self.color(hex, 1.0);
            unsafe { self.rt.DrawGeometry(&g, self.brush, 3.0, &self.fonts.stroke) };
        }
    }
}

impl Ui {
    fn hot(&self, id: Id) -> bool {
        self.hover == id && (self.pressed == Id::None || self.pressed == id)
    }

    fn down(&self, id: Id) -> bool {
        (self.pressed == id && self.hot(id)) || self.key_pressed == id
    }

    fn focus_ring(&self, id: Id) -> bool {
        self.focus_visible && self.focus == id
    }

    /// 2 px focus outline, 2 px outside `b` (ui.html :focus-visible).
    fn ring(&self, p: &Painter, b: R, radius: f32, id: Id) {
        if self.focus_ring(id) {
            p.stroke(b.inset(-4.0, -4.0), radius + 4.0, p.th.active, 1.0, 2.0);
        }
    }

    fn switch(&self, p: &Painter, x: f32, y: f32, on: bool, busy: bool) {
        let th = p.th;
        let a = if busy { 0.5 } else { 1.0 };
        p.fill(r(x, y, 36.0, 20.0), 6.0, if on { th.active } else { th.fill2 }, a);
        p.fill(r(if on { x + 22.0 } else { x + 5.0 }, y + 5.0, 9.0, 10.0), 3.0, if on { th.bg } else { th.control }, a);
    }

    /// Switch, icon, label and optional value, vertically centered in `row`; a row with a value dims while off.
    #[allow(clippy::too_many_arguments)]
    fn switch_row(&self, p: &Painter, row: R, id: Id, icon: Option<Icon>, label: &str, value: Option<&str>, on: bool, busy: bool) {
        let th = p.th;
        let sy = row.y + (row.h - 20.0) / 2.0;
        self.switch(p, row.x, sy, on, busy);
        let tc = if value.is_some() && !on { th.muted } else { th.ink };
        let mut x = row.x + 36.0;
        if let Some(i) = icon {
            p.icon(i, x + 12.0, row.y + (row.h - 16.0) / 2.0, 16.0, th.muted, false);
            x += 28.0;
        }
        let vw = value.map_or(0.0, |v| p.measure(v, F::Label) + 8.0);
        p.text(label, F::Label, r(x + 8.0, row.y, row.x + row.w - x - 8.0 - vw, row.h), tc, A::Lead);
        if let Some(v) = value {
            p.text(v, F::Label, r(row.x + row.w - vw, row.y, vw, row.h), tc, A::Trail);
        }
        self.ring(p, r(row.x, sy, 36.0, 20.0), 6.0, id);
    }

    fn slider(&self, p: &Painter, id: Id, left: f32, right: f32, tx: f32, cy: f32, dim: bool) {
        let th = p.th;
        let c = if dim { th.control } else { th.active };
        p.fill(r(left, cy - 2.0, right - left, 4.0), 2.0, th.fill2, 1.0);
        p.fill(r(left, cy - 2.0, tx - left, 4.0), 2.0, c, 1.0);
        let thumb = r(tx - 5.0, cy - 7.0, 10.0, 14.0);
        p.fill(thumb, 4.0, c, 1.0);
        self.ring(p, thumb, 4.0, id);
    }

    fn sec(&self, p: &Painter, b: R, icon: Icon, label: &str) {
        p.icon(icon, b.x, b.y + 2.0, 16.0, p.th.muted, false);
        p.text(label, F::Sec, r(b.x + 24.0, b.y, b.w - 24.0, b.h), p.th.ink, A::Lead);
    }

    /// kind: 0 primary (ink), 1 secondary (filled), 2 ghost.
    fn button(&self, p: &Painter, b: R, id: Id, label: &str, kind: u8, dim: bool) {
        let th = p.th;
        let (hot, down) = (!dim && self.hot(id), !dim && self.down(id));
        let a = if dim { 0.5 } else { 1.0 };
        match kind {
            0 => {
                p.fill(b, RADIUS, if down { th.muted } else { th.ink }, a);
                p.text(label, F::Btn, b, th.bg, A::Center);
            }
            1 => {
                p.fill(b, RADIUS, if down || hot { th.fill2 } else { th.surface }, a);
                p.text(label, F::Btn, b, th.ink, A::Center);
            }
            _ => {
                if down || hot {
                    p.fill(b, RADIUS, if down { th.fill2 } else { th.surface }, 1.0);
                }
                p.text(label, F::Btn, b, if hot { th.ink } else { th.muted }, A::Center);
            }
        }
        if !dim {
            self.ring(p, b, RADIUS, id);
        }
    }

    fn done_mark(&self, p: &Painter) {
        p.fill(r(24.0, 64.0, 48.0, 48.0), 12.0, p.th.tint, 1.0);
        p.icon(Icon::Check, 34.0, 74.0, 28.0, p.th.active, false);
    }

    fn draw_setup(&self, p: &Painter, s: &Setup) {
        let (t, th) = (i18n::t(), p.th);
        match s.stage {
            Stage::Done => {
                self.done_mark(p);
                p.text(t.done, F::Title, r(24.0, 124.0, 312.0, 28.0), th.ink, A::Lead);
                p.text(t.s_tray, F::Body, r(24.0, 160.0, 312.0, 84.0), th.muted, A::Wrap);
                self.button(p, S_CANCEL, Id::Cancel, t.close, 2, false);
                self.button(p, S_PRIMARY, Id::Primary, t.s_open, 0, false);
            }
            _ => {
                let busy = s.stage == Stage::Installing;
                p.text(t.s_title, F::Title, TITLE, th.ink, A::Lead);
                p.text(t.s_intro, F::Body, S_TEXT, th.muted, A::Wrap);
                p.text(t.s_folder, F::Sec, S_LABEL, th.ink, A::Lead);
                p.fill(S_FIELD, RADIUS, th.surface, 1.0);
                p.text(&s.dir, F::Small, S_FIELD.inset(12.0, 0.0), th.ink, A::Lead);
                self.button(p, S_CHANGE, Id::Change, t.change, 1, busy);
                self.switch_row(p, S_ROW1, Id::Auto, Some(Icon::Power), t.startup, None, s.autostart, busy);
                self.switch_row(p, S_ROW2, Id::Desk, None, t.desktop, None, s.desktop, busy);
                if let Some(e) = &s.error {
                    p.text(e, F::Small, S_ERR, th.blocked, A::Wrap);
                }
                self.button(p, S_CANCEL, Id::Cancel, t.cancel, 2, busy);
                self.button(p, S_PRIMARY, Id::Primary, if busy { t.installing } else { t.install }, 0, busy);
            }
        }
    }

    fn draw_uninstall(&self, p: &Painter, s: &Setup) {
        let (t, th) = (i18n::t(), p.th);
        if s.stage == Stage::Done {
            self.done_mark(p);
            p.text(t.done, F::Title, r(24.0, 124.0, 312.0, 28.0), th.ink, A::Lead);
            p.text(t.u_done, F::Body, r(24.0, 160.0, 312.0, 84.0), th.muted, A::Wrap);
            self.button(p, S_PRIMARY, Id::Primary, t.close, 0, false);
            return;
        }
        let busy = s.stage == Stage::Installing;
        p.text(t.u_title, F::Title, TITLE, th.ink, A::Lead);
        p.text(t.u_intro, F::Body, U_TEXT, th.muted, A::Wrap);
        self.switch_row(p, U_ROW, Id::Auto, None, t.keep, None, s.keep, busy);
        if let Some(e) = &s.error {
            p.text(e, F::Small, U_ERR, th.blocked, A::Wrap);
        }
        self.button(p, S_CANCEL, Id::Cancel, t.cancel, 2, busy);
        self.button(p, S_PRIMARY, Id::Primary, if busy { t.uninstalling } else { t.uninstall }, 0, busy);
    }

    pub fn draw(&self, p: &Painter) {
        unsafe { p.rt.Clear(Some(&col(p.th.bg, 1.0))) };
        if let Some(s) = &self.setup {
            if s.uninstall {
                return self.draw_uninstall(p, s);
            }
            return self.draw_setup(p, s);
        }
        p.translate(-self.page_scroll);
        self.draw_page(p);
        p.translate(self.extra - self.page_scroll);
        self.draw_lower(p);
        if self.lang_open {
            self.draw_menu(p);
        }
        p.translate(0.0);
        if let Some((ty, th)) = self.page_thumb() {
            let hot = self.hover == Id::PageThumb || self.pressed == Id::PageThumb;
            p.fill(r(W - 8.0, ty + 2.0, 4.0, th - 4.0), 2.0, if hot { p.th.muted } else { p.th.control }, 1.0);
        }
    }

    fn draw_page(&self, p: &Painter) {
        let (t, th) = (i18n::t(), p.th);
        // counter with the brow, and the state
        let n = self.blocked.to_string();
        p.text(&n, F::Num, r(X0, 18.0, CW, 56.0), th.ink, A::Lead);
        let k = if self.blocked == 0 { 1.0 } else { 1.0 - 0.92 * ease_out(self.brow_t) };
        p.brow(X0 + p.measure(&n, F::Num) + 9.0, 26.0, k, if self.blocked == 0 { th.control } else { th.blocked });
        p.text(t.cap.pick(i18n::current(), self.blocked as u64), F::Body, r(X0, 78.0, CW, 18.0), th.muted, A::Lead);
        let active = self.enabled || self.mouse_enabled;
        let st = if active { t.state_on } else { t.state_off };
        let pw = 36.0 + p.measure(st, F::Sec);
        let pill = r(X0 + CW - pw, 27.0, pw, 26.0);
        let c = if active { th.active } else { th.muted };
        p.fill(pill, 6.0, if active { th.tint } else { th.surface }, 1.0);
        p.icon(if active { Icon::Eye } else { Icon::EyeOff }, pill.x + 7.0, pill.y + 6.0, 14.0, c, false);
        p.text(st, F::Sec, r(pill.x + 27.0, pill.y, pw - 27.0, pill.h), c, A::Lead);
        // keyboard, mouse, startup
        self.switch_row(p, ROW1, Id::Filter, Some(Icon::Keyboard), t.kb, Some(&format!("{} ms", self.threshold)), self.enabled, false);
        self.slider(p, Id::Slider, TRAVEL_L, TRAVEL_R, self.slider_x(), TRACK_Y, !self.enabled);
        p.text(t.kb_hint, F::Small, r(TRAVEL_L, HINT_Y, TRAVEL_R - TRAVEL_L, 16.0), th.muted, A::Lead);
        self.switch_row(p, ROW_M, Id::MouseFilter, Some(Icon::Mouse), t.ms, Some(&format!("{} ms", self.mouse_threshold)), self.mouse_enabled, false);
        self.slider(p, Id::MouseSlider, TRAVEL_L, TRAVEL_R, Self::track_x(self.mouse_threshold), MTRACK_Y, !self.mouse_enabled);
        self.switch_row(p, ROW3, Id::Startup, Some(Icon::Power), t.startup, None, self.startup, self.busy);
        self.draw_filter(p);
    }

    fn seg_button(&self, p: &Painter, b: R, id: Id, label: &str, on: bool) {
        let th = p.th;
        if on {
            p.fill(b, 5.0, th.ink, 1.0);
        } else if self.down(id) {
            p.fill(b, 5.0, th.fill2, 1.0);
        }
        p.text(label, F::Btn, b.inset(6.0, 0.0), if on { th.bg } else if self.hot(id) { th.ink } else { th.muted }, A::Center);
        self.ring(p, b, 5.0, id);
    }

    fn draw_filter(&self, p: &Painter) {
        let (t, th) = (i18n::t(), p.th);
        self.sec(p, FILT_LABEL, Icon::Funnel, t.keys);
        p.fill(SEG, RADIUS, th.surface, 1.0);
        self.seg_button(p, SEG0, Id::Mode0, t.mode0, self.filter_mode == 0);
        self.seg_button(p, SEG1, Id::Mode1, t.mode1, self.filter_mode == 1);
        for (i, name) in self.names.iter().enumerate() {
            let b = self.chips[i];
            let id = Id::Chip(i as u8);
            p.fill(b, 6.0, th.surface, 1.0);
            p.text(name, F::Chip, r(b.x + 10.0, b.y, b.w - 38.0, b.h), th.ink, A::Lead);
            let x = r(b.x + b.w - 22.0, b.y + 4.0, 18.0, 18.0);
            if self.hot(id) || self.down(id) {
                p.fill(x, 4.0, th.fill2, 1.0);
            }
            p.icon(Icon::X, x.x + 2.0, x.y + 2.0, 14.0, if self.hot(id) { th.ink } else { th.muted }, false);
            self.ring(p, b, 6.0, id);
        }
        let add = self.chips[self.filter_keys.len()];
        if self.capturing {
            p.fill(add, 6.0, th.tint, 1.0);
            p.icon(Icon::Keyboard, add.x + 6.0, add.y + 6.0, 14.0, th.active, false);
            p.text(t.capture, F::Chip, r(add.x + 26.0, add.y, add.w - 30.0, add.h), th.active, A::Lead);
        } else {
            let hot = self.hot(Id::Add) || self.down(Id::Add);
            if hot {
                p.fill(add, 6.0, th.surface, 1.0);
            }
            let c = if hot { th.ink } else { th.muted };
            p.icon(Icon::Plus, add.x + 6.0, add.y + 6.0, 14.0, c, false);
            p.text(t.add, F::Chip, r(add.x + 26.0, add.y, add.w - 30.0, add.h), c, A::Lead);
        }
        self.ring(p, add, 6.0, Id::Add);
        let (hint, warn) = self.hint();
        let y = CHIPS_Y + (self.extra / LINE_H + 1.0) * LINE_H - CHIP_GAP + 8.0;
        p.text(hint, F::Small, r(X0, y, CW, 16.0), if warn { th.blocked } else { th.muted }, A::Lead);
    }

    /// Display name of an activity row: mouse buttons in the current language, keys as Windows names them.
    fn event_name(e: &Event) -> &str {
        if mouse::IDS.contains(&e.id) { mouse::name(e.id) } else { &e.key }
    }

    fn draw_strip(&self, p: &Painter) {
        let th = p.th;
        let s = STRIP;
        let mut x = s.x;
        while x < s.x + s.w {
            p.fill(r(x, s.y, 1.0, 1.0), 0.0, th.line, 1.0);
            x += 2.0;
        }
        p.fill(r(s.x, s.y + s.h - 1.0, s.w, 1.0), 0.0, th.line, 1.0);
        let base = s.y + s.h - 1.0;
        let mut x = s.x + s.w;
        for e in self.shown.iter().take(30) {
            let d = e.dur.unwrap_or(0) as f32;
            let w = if e.kind == Kind::Blocked { 10.0 } else { 7.0 };
            x -= w;
            if x < s.x {
                break;
            }
            if e.kind == Kind::Blocked {
                p.fill(r(x, base - 5.0, w, 4.0), 2.0, th.blocked, 1.0);
            } else {
                let h = (d / 200.0 * 38.0).clamp(4.0, 38.0);
                let bar = r(x, base - h, w, h);
                p.fill(bar, 2.0, th.active, 1.0);
                p.fill(r(x, base - 2.0, w, 2.0), 0.0, th.active, 1.0);
                if e.kind == Kind::Near {
                    p.fill(bar.inset(1.0, 1.0), 1.0, th.bg, 1.0);
                } else if d > 200.0 {
                    p.fill(r(x, bar.y + 3.0, w, 2.0), 0.0, th.bg, 1.0);
                }
            }
            x -= 4.0;
        }
    }

    fn draw_lower(&self, p: &Painter) {
        let (t, th) = (i18n::t(), p.th);
        // held keys
        self.sec(p, HELD_LABEL, Icon::Key, t.held);
        if self.held.is_empty() {
            p.text(t.none, F::Small, r(X0, HELD_Y, CW, CHIP_H), th.muted, A::Lead);
        } else {
            let (pos, more) = chip_layout(&self.held, CW);
            let chip = |s: &str, line: usize, x: f32| {
                let b = r(X0 + x, HELD_Y + line as f32 * LINE_H, chip_w(s), CHIP_H);
                p.fill(b, 6.0, th.tint, 1.0);
                p.text(s, F::Chip, b.inset(10.0, 0.0), th.ink, A::Center);
            };
            for (name, &(line, x)) in self.held.iter().zip(&pos) {
                chip(name, line, x);
            }
            if let Some((line, x, n)) = more {
                chip(&format!("+{n}"), line, x);
            }
        }
        // activity
        self.sec(p, LABEL, Icon::Activity, t.activity);
        let gv = if self.max_gap == 0 { t.all.to_string() } else { format!("{} ms", self.max_gap) };
        let gw = p.measure(&gv, F::Label) + 4.0;
        p.text(t.hide, F::Body, r(X0, GAP_ROW.y, CW - gw - 8.0, GAP_ROW.h), th.muted, A::Lead);
        p.text(&gv, F::Label, r(X0 + CW - gw, GAP_ROW.y, gw, GAP_ROW.h), th.ink, A::Trail);
        self.slider(p, Id::GapSlider, GAP_L, GAP_R, self.gap_x(), GAP_Y, false);
        self.draw_strip(p);
        let (list, view_h) = (self.list(), self.view_h);
        p.fill(list, RADIUS, th.surface, 1.0);
        if self.shown.is_empty() {
            let msg = if self.events.is_empty() { t.empty0 } else { t.empty1 };
            p.text(msg, F::Small, list.inset(12.0, 0.0), th.muted, A::Center);
        } else {
            p.clip(r(list.x, VIEW_Y, list.w, view_h));
            let hover_row = if self.lang_open { None } else { self.hover_row() };
            for (i, e) in self.shown.iter().enumerate() {
                let y = VIEW_Y + i as f32 * ROW_H - self.scroll;
                if y + ROW_H < VIEW_Y || y > VIEW_Y + view_h {
                    continue;
                }
                let row_hot = hover_row == Some(i);
                if row_hot {
                    p.fill(r(list.x, y, list.w, ROW_H), 0.0, th.fill2, 1.0);
                }
                let (icon, ic) = match e.kind {
                    Kind::Blocked => (Icon::Ban, th.blocked),
                    Kind::Near => (Icon::Clock, th.active),
                    Kind::Normal => (Icon::Check, th.active),
                };
                p.icon(icon, list.x + 9.0, y + 7.0, 14.0, ic, false);
                p.text(&e.time, F::Small, r(list.x + 32.0, y, 64.0, ROW_H), th.muted, A::Lead);
                let dur = e.dur.map_or("—".to_string(), |g| format!("{g} ms"));
                let (label, lf, lc) = match e.kind {
                    Kind::Blocked => (format!("{} {}", t.blocked, dur), F::SmallB, th.blocked),
                    Kind::Near => (format!("{} {}", t.near, dur), F::Small, th.active),
                    Kind::Normal => (dur, F::Small, th.muted),
                };
                let lw = p.measure(&label, lf) + 2.0;
                let right = list.x + list.w - 4.0 - 28.0;
                p.text(&label, lf, r(right - lw, y, lw, ROW_H), lc, A::Trail);
                let on = self.filtered(e.id);
                p.text(Self::event_name(e), if on { F::Label } else { F::Body }, r(list.x + 104.0, y, right - lw - 6.0 - (list.x + 104.0), ROW_H), if on { th.ink } else { th.muted }, A::Lead);
                if row_hot && !self.listed(e.id) {
                    let b = self.row_plus(i);
                    let id = Id::RowAdd(i as u16);
                    if self.hot(id) || self.down(id) {
                        p.fill(b, 5.0, th.surface, 1.0);
                    }
                    p.icon(Icon::Plus, b.x + 5.0, b.y + 5.0, 14.0, if self.hot(id) { th.ink } else { th.muted }, false);
                }
            }
            p.unclip();
            if let Some((ty, h)) = self.thumb() {
                let hot = self.hover == Id::Thumb || self.pressed == Id::Thumb;
                p.fill(r(list.x + list.w - 6.0, ty + 2.0, 4.0, h - 4.0), 2.0, if hot { th.muted } else { th.control }, 1.0);
            }
        }
        self.ring(p, list, RADIUS, Id::List);
        // language and quit
        let lb = self.lang_btn();
        p.fill(lb, RADIUS, if self.hot(Id::Lang) || self.lang_open { th.fill2 } else { th.surface }, 1.0);
        p.icon(Icon::Languages, lb.x + 10.0, lb.y + 8.0, 16.0, th.muted, false);
        p.text(self.lang_value(), F::Btn, r(lb.x + 34.0, lb.y, lb.w - 64.0, lb.h), th.ink, A::Lead);
        p.icon(Icon::ChevronDown, lb.x + lb.w - 22.0, lb.y + 9.0, 14.0, th.muted, self.lang_open);
        self.ring(p, lb, RADIUS, Id::Lang);
        let q = self.quit();
        let hot = self.hot(Id::Quit) || self.down(Id::Quit);
        if hot {
            p.fill(q, RADIUS, th.surface, 1.0);
        }
        let c = if hot { th.ink } else { th.muted };
        p.icon(Icon::LogOut, q.x + 12.0, q.y + 9.0, 14.0, c, false);
        p.text(t.quit, F::Btn, r(q.x + 32.0, q.y, q.w - 44.0, q.h), c, A::Lead);
        self.ring(p, q, RADIUS, Id::Quit);
    }

    fn draw_menu(&self, p: &Painter) {
        let (t, th) = (i18n::t(), p.th);
        let a = ease_out(self.menu_t);
        let m = self.menu_rect();
        let m = r(m.x, m.y + (1.0 - a) * 6.0, m.w, m.h);
        p.alpha.set(a);
        for (grow, alpha) in [(8.0, 0.03), (4.0, 0.05), (1.0, 0.08)] {
            p.fill(r(m.x - grow, m.y - grow + 4.0, m.w + 2.0 * grow, m.h + 2.0 * grow), RADIUS + grow, 0x000000, alpha);
        }
        p.fill(m.inset(-1.0, -1.0), RADIUS + 1.0, th.line, 1.0);
        p.fill(m, RADIUS, th.bg, 1.0);
        p.clip(m.inset(0.0, 2.0));
        let sel = self.lang_pref.map_or(0, |i| i as usize + 1);
        for i in 0..MENU_N {
            let y = m.y + Self::item_top(i) - self.lang_scroll;
            if y + ITEM_H < m.y || y > m.y + m.h {
                continue;
            }
            let it = r(m.x + 4.0, y, m.w - 8.0, ITEM_H);
            if self.lang_active == i || self.hot(Id::LangItem(i as u8)) {
                p.fill(it, 5.0, th.surface, 1.0);
            }
            if i == sel {
                p.icon(Icon::Check, it.x + 8.0, it.y + 8.0, 14.0, th.active, false);
            }
            let f = if i == sel { F::ItemB } else { F::Item };
            let tx = it.x + 30.0;
            if i == 0 {
                let sys = self.sys_lang.name();
                let sw = p.measure(sys, F::Small) + 2.0;
                p.text(sys, F::Small, r(it.x + it.w - 8.0 - sw, y, sw, ITEM_H), th.muted, A::Trail);
                p.text(t.auto, f, r(tx, y, it.x + it.w - 16.0 - sw - tx, ITEM_H), th.ink, A::Lead);
                p.fill(r(it.x, y + ITEM_H + 1.5, it.w, 1.0), 0.0, th.line, 1.0);
            } else {
                p.text(LANGS[i - 1].1, f, r(tx, y, it.x + it.w - 8.0 - tx, ITEM_H), th.ink, A::Lead);
            }
        }
        p.unclip();
        let max = Self::menu_max_scroll();
        if max > 0.0 {
            let h = (m.h * m.h / (m.h + max)).max(24.0);
            let y = m.y + self.lang_scroll / max * (m.h - h);
            p.fill(r(m.x + m.w - 6.0, y + 4.0, 4.0, h - 8.0), 2.0, th.control, 1.0);
        }
        p.alpha.set(1.0);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_height_fits_work_area() {
        // (work height px, non-client px, scale): taskbar 48/60/72 px, caption+border ~39 px at 100%.
        let h = |w, f, s: f32| window_height(w, (f as f32 * s).round() as i32, s);
        assert_eq!(h(1032, 39, 1.0), H);
        assert_eq!(h(1020, 39, 1.25), 768.0);
        let h150 = h(1008, 39, 1.5);
        assert_eq!(h150, 624.0); // available height, below MIN_H: the page scrolls
        assert_eq!(h(728, 39, 1.0), 681.0);
        let mut u = Ui::new(40, true);
        u.set_events((0..20).map(|i| Event { time: String::new(), key: i.to_string(), id: 0, kind: Kind::Normal, dur: None }).collect());
        u.set_height(h150);
        assert_eq!(u.view_h, MIN_ROWS * ROW_H);
        assert_eq!(u.page_h(), MIN_H);
        u.scroll_by(1e6);
        assert_eq!(u.scroll, u.max_scroll());
        let tall = H;
        u.set_height(tall);
        assert_eq!((u.view_h, u.max_page_scroll(), u.page_thumb().is_none()), (VIEW_H, 0.0, true));
        assert_eq!(u.quit().y + u.quit().h + BOTTOM_PAD, tall);
    }

    #[test]
    fn page_scroll_math_and_input() {
        assert_eq!(clamp_page(-5.0, 740.0, 624.0), 0.0);
        assert_eq!(clamp_page(500.0, 740.0, 624.0), 116.0);
        assert_eq!(clamp_page(50.0, 600.0, 624.0), 0.0);
        // reveal: already visible, below, above, taller than the client
        assert_eq!(reveal(10.0, 100.0, 200.0, 740.0, 624.0), 10.0);
        assert_eq!(reveal(0.0, 600.0, 700.0, 740.0, 624.0), 76.0);
        assert_eq!(reveal(100.0, 20.0, 60.0, 740.0, 624.0), 20.0);
        assert_eq!(reveal(0.0, 100.0, 900.0, 1000.0, 624.0), 100.0);
        let mut u = Ui::new(40, true);
        u.set_events((0..20).map(|i| Event { time: String::new(), key: i.to_string(), id: 0, kind: Kind::Normal, dur: None }).collect());
        u.set_height(500.0);
        let max = u.max_page_scroll();
        assert_eq!(max, MIN_H - 500.0);
        // wheel over a non-list control scrolls the page; hit-testing uses page coordinates
        u.wheel(40.0, ROW1.y + 4.0, -120);
        assert!(u.page_scroll > 0.0);
        let ps = u.page_scroll;
        assert_eq!(u.hit_client(40.0, ROW1.y + 4.0 - ps), Id::Filter);
        // the list scrolls first, then the page once the list is at its end
        u.page_scroll = 0.0;
        let ly = VIEW_Y + 10.0 - 0.0;
        u.scroll = u.max_scroll();
        u.wheel(40.0, ly, -120);
        assert!(u.page_scroll > 0.0);
        u.page_scroll = 0.0;
        u.scroll = 0.0;
        u.wheel(40.0, ly, -120);
        assert_eq!((u.page_scroll, u.scroll > 0.0), (0.0, true));
        // keyboard focus moving to Quit scrolls it into view
        u.scroll = 0.0;
        u.focus = Id::List;
        let mut c = Cmd::None;
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::Lang);
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::Quit);
        assert!(u.page_scroll + u.client_h >= u.quit().y + u.quit().h);
        // page scrollbar: thumb drag reaches the end, and it only exists while scrolling
        let (ty, th) = u.page_thumb().unwrap();
        u.page_scroll = 0.0;
        let (ty0, _) = u.page_thumb().unwrap();
        assert_eq!(ty0, 0.0);
        u.mouse_down(W - 4.0, ty0 + 2.0);
        assert_eq!(u.pressed, Id::PageThumb);
        u.mouse_move(W - 4.0, 1e6);
        assert_eq!(u.page_scroll, max);
        u.mouse_up(W - 4.0, 1e6);
        assert!(ty + th <= u.client_h + 0.5);
    }

    use super::*;

    #[test]
    fn chips_wrap_and_overflow() {
        let n = |k: usize| (0..k).map(|i| format!("K{i}")).collect::<Vec<_>>();
        let (pos, more) = chip_layout(&n(3), 312.0);
        assert_eq!((pos.len(), more), (3, None));
        assert!(pos.iter().all(|p| p.0 == 0));
        let (pos, more) = chip_layout(&n(12), 312.0);
        assert!(pos.iter().any(|p| p.0 == 1) && more.is_none());
        let (pos, more) = chip_layout(&n(40), 312.0);
        let (line, x, hidden) = more.unwrap();
        assert_eq!(pos.len() + hidden, 40);
        assert!(line < CHIP_LINES && x + chip_w(&format!("+{hidden}")) <= 312.0);
        assert!(chip_layout(&[], 312.0).0.is_empty());
    }

    #[test]
    fn slider_math() {
        assert_eq!(Ui::value_at(0.0), 15);
        assert_eq!(Ui::value_at(1000.0), 150);
        assert_eq!(snap(43), 45);
        assert_eq!(snap(1), 15);
        assert_eq!(snap(999), 150);
        let mut u = Ui::new(60, true);
        u.threshold = 150;
        assert!((u.slider_x() - TRAVEL_R).abs() < 0.01);
    }

    fn ev(kind: Kind, dur: Option<u32>) -> Event {
        Event { time: "00:00:00".into(), key: "A".into(), id: 65, dur, kind }
    }

    #[test]
    fn visible_filters_by_duration() {
        let evs = vec![
            ev(Kind::Normal, Some(50)),
            ev(Kind::Normal, None),
            ev(Kind::Near, Some(120)),
            ev(Kind::Blocked, Some(500)),
            ev(Kind::Blocked, None),
            ev(Kind::Normal, Some(100)),
        ];
        assert_eq!(visible(&evs, 0).len(), 6);
        let v = visible(&evs, 100);
        let got: Vec<_> = v.iter().map(|e| (e.kind, e.dur)).collect();
        assert_eq!(got, [(Kind::Normal, Some(50)), (Kind::Blocked, Some(500)), (Kind::Blocked, None), (Kind::Normal, Some(100))]);
        assert!(visible(&evs, 10).iter().all(|e| e.kind == Kind::Blocked));
    }

    #[test]
    fn gap_control_updates_list_and_keeps_data() {
        let mut u = Ui::new(60, true);
        u.set_events(vec![ev(Kind::Normal, Some(500)), ev(Kind::Normal, Some(20))]);
        assert_eq!(u.shown.len(), 2);
        assert_eq!(u.set_max_gap(53), Cmd::SetMaxGap(50));
        assert_eq!(u.shown.len(), 1);
        assert_eq!(u.set_max_gap(50), Cmd::None);
        u.set_max_gap(0);
        assert_eq!(u.shown.len(), 2);
        assert_eq!((snap_gap(2000), snap_gap(4), snap_gap(5)), (1000, 0, 10));
        // "All" sits at the right end of the track, the shortest gap at the left
        assert_eq!((Ui::gap_at(0.0), Ui::gap_at(1000.0), Ui::gap_at(GAP_R - 0.1)), (GAP_STEP, 0, 0));
        u.set_max_gap(0);
        assert!((u.gap_x() - GAP_R).abs() < 0.01);
        u.set_max_gap(GAP_STEP);
        assert!((u.gap_x() - GAP_L).abs() < 0.01);
    }

    #[test]
    fn gap_slider_keyboard() {
        let mut u = Ui::new(60, true);
        let mut c = Cmd::None;
        u.focus = Id::GapSlider;
        // starts at "All" (right end): right does nothing, left steps into milliseconds
        u.key(0x27, false, false, &mut c);
        assert_eq!(c, Cmd::None);
        u.key(0x25, false, false, &mut c);
        assert_eq!(c, Cmd::SetMaxGap(1000));
        u.key(0x22, false, false, &mut c);
        assert_eq!(c, Cmd::SetMaxGap(900));
        u.key(0x24, false, false, &mut c);
        assert_eq!(c, Cmd::SetMaxGap(10));
        u.key(0x25, false, false, &mut c);
        assert_eq!(c, Cmd::None);
        u.key(0x23, false, false, &mut c);
        assert_eq!(c, Cmd::SetMaxGap(0));
    }

    #[test]
    fn setup_keyboard_and_clicks() {
        let mut u = Ui::new_setup("C:\\x\\Nawi".into());
        let mut c = Cmd::None;
        u.key(0x0D, false, false, &mut c);
        assert_eq!(c, Cmd::Install);
        u.release_key();
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::Change);
        u.key(0x20, false, false, &mut c);
        assert_eq!(c, Cmd::PickDir);
        u.key(0x09, false, false, &mut c);
        u.key(0x20, false, false, &mut c);
        assert!(!u.setup.as_ref().unwrap().autostart);
        u.key(0x0D, false, false, &mut c);
        assert_eq!(c, Cmd::Install);
        assert_eq!(u.mouse_down(S_CANCEL.x + 2.0, S_CANCEL.y + 2.0), Cmd::None);
        assert_eq!(u.mouse_up(S_CANCEL.x + 2.0, S_CANCEL.y + 2.0), Cmd::Quit);
        u.setup.as_mut().unwrap().stage = Stage::Installing;
        assert_eq!(u.mouse_down(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0), Cmd::None);
        assert_eq!(u.mouse_up(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0), Cmd::None);
        u.setup.as_mut().unwrap().stage = Stage::Done;
        u.mouse_down(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0);
        assert_eq!(u.mouse_up(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0), Cmd::OpenInstalled);
    }

    #[test]
    fn uninstall_keyboard_and_clicks() {
        let mut u = Ui::new_uninstall("C:\\x\\Nawi".into());
        let mut c = Cmd::None;
        assert!(u.setup.as_ref().unwrap().keep);
        u.key(0x0D, false, false, &mut c);
        assert_eq!(c, Cmd::Uninstall);
        u.release_key();
        u.key(0x09, true, false, &mut c);
        u.key(0x09, true, false, &mut c);
        assert_eq!(u.focus, Id::Auto);
        u.key(0x20, false, false, &mut c);
        assert!(!u.setup.as_ref().unwrap().keep);
        u.key(0x0D, false, false, &mut c);
        assert_eq!(c, Cmd::Uninstall);
        u.mouse_down(S_CANCEL.x + 2.0, S_CANCEL.y + 2.0);
        assert_eq!(u.mouse_up(S_CANCEL.x + 2.0, S_CANCEL.y + 2.0), Cmd::Quit);
        u.setup.as_mut().unwrap().stage = Stage::Installing;
        u.mouse_down(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0);
        assert_eq!(u.mouse_up(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0), Cmd::None);
        u.setup.as_mut().unwrap().stage = Stage::Done;
        u.mouse_down(S_CANCEL.x + 2.0, S_CANCEL.y + 2.0);
        assert_eq!(u.mouse_up(S_CANCEL.x + 2.0, S_CANCEL.y + 2.0), Cmd::None);
        u.mouse_down(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0);
        assert_eq!(u.mouse_up(S_PRIMARY.x + 2.0, S_PRIMARY.y + 2.0), Cmd::Quit);
    }

    #[test]
    fn mouse_controls_keyboard_and_pointer() {
        let mut u = Ui::new(60, true);
        let mut c = Cmd::None;
        assert_eq!((u.mouse_enabled, u.mouse_threshold), (true, 40));
        u.focus = Id::Slider;
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::MouseFilter);
        u.key(0x20, false, false, &mut c);
        assert_eq!(c, Cmd::ToggleMouse);
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::MouseSlider);
        u.key(0x27, false, false, &mut c);
        assert_eq!((c, u.mouse_threshold, u.threshold), (Cmd::SetMouseThreshold(45), 45, 60));
        u.key(0x23, false, false, &mut c);
        assert_eq!(c, Cmd::SetMouseThreshold(150));
        u.key(0x24, false, false, &mut c);
        assert_eq!(c, Cmd::SetMouseThreshold(15));
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::Startup);
        let (x, y) = (TRAVEL_R, MTRACK_Y);
        assert_eq!(u.hit(x, y), Id::MouseSlider);
        assert_eq!(u.mouse_down(x, y), Cmd::SetMouseThreshold(150));
        assert_eq!(u.mouse_move(TRAVEL_L, y), Cmd::SetMouseThreshold(15));
        u.mouse_up(TRAVEL_L, y);
        assert_eq!(u.wheel(x, y, 120), Cmd::SetMouseThreshold(20));
        assert_eq!(u.hit(40.0, ROW_M.y + 4.0), Id::MouseFilter);
        u.mouse_down(40.0, ROW_M.y + 4.0);
        assert_eq!(u.mouse_up(40.0, ROW_M.y + 4.0), Cmd::ToggleMouse);
        assert_eq!(u.hit(40.0, ROW3.y + 4.0), Id::Startup);
        assert!(ROW_M.y + ROW_M.h == MSLIDER_HIT.y && MSLIDER_HIT.y + MSLIDER_HIT.h <= ROW3.y && ROW1.y + ROW1.h == SLIDER_HIT.y);
    }

    #[test]
    fn keyboard_focus_and_slider() {
        let mut u = Ui::new(60, true);
        let mut c = Cmd::None;
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::Slider);
        u.key(0x27, false, false, &mut c);
        assert_eq!(c, Cmd::SetThreshold(65));
        u.key(0x24, false, false, &mut c);
        assert_eq!(c, Cmd::SetThreshold(15));
        u.key(0x09, true, false, &mut c);
        assert_eq!(u.focus, Id::Filter);
        u.key(0x20, false, false, &mut c);
        assert_eq!(c, Cmd::ToggleFilter);
    }

    fn click(u: &mut Ui, b: R) -> Cmd {
        let (x, y) = (b.x + b.w - 4.0, b.y + b.h / 2.0);
        u.mouse_down(x, y);
        u.mouse_up(x, y)
    }

    #[test]
    fn flow_layout_wraps_without_limit() {
        let (pos, lines) = flow_layout(&[], 280.0);
        assert_eq!((pos.len(), lines), (0, 1));
        let (pos, lines) = flow_layout(&[100.0, 100.0, 100.0], 280.0);
        assert_eq!((pos, lines), (vec![(0, 0.0), (0, 106.0), (1, 0.0)], 2));
        let (_, lines) = flow_layout(&[100.0; 10], 280.0);
        assert_eq!(lines, 5);
        assert!(add_chip_w(true) > add_chip_w(false) && key_chip_w(&"M".repeat(100)) == CHIPS_W);
    }

    #[test]
    fn filter_list_edits_and_hint() {
        let mut u = Ui::new(60, true);
        let t = i18n::t();
        assert_eq!((u.hint(), u.extra()), ((t.h_none0, false), 0.0));
        assert_eq!(u.add_key(32), Cmd::SetFilter);
        assert_eq!((u.add_key(32), u.add_key(0), u.add_key(256)), (Cmd::None, Cmd::None, Cmd::None));
        assert_eq!(u.hint().0, t.h_0);
        assert!(!u.filtered(32) && u.filtered(65));
        assert_eq!(u.set_mode(1), Cmd::SetFilter);
        assert_eq!(u.set_mode(1), Cmd::None);
        assert!(u.filtered(32) && !u.filtered(65));
        assert_eq!(u.hint().0, t.h_1);
        assert_eq!(u.remove_chip(0), Cmd::SetFilter);
        assert_eq!((u.hint(), u.focus), ((t.h_none1, true), Id::Add));
        assert_eq!(u.remove_chip(0), Cmd::None);
        u.capturing = true;
        assert_eq!(u.hint(), (t.h_cap, false));
        for i in 1..=255 {
            u.add_key(i);
        }
        assert_eq!(u.filter_keys.len(), KEYS_MAX);
    }

    #[test]
    fn chips_wrap_grow_the_page() {
        let mut u = Ui::new(60, true);
        u.set_filter(1, vec![1, 2, 4, 5, 6, 32, 13, 8, 9, 27]);
        assert!(u.extra() > 0.0 && u.extra() % LINE_H == 0.0);
        assert_eq!(u.page_h(), H + u.extra() - VIEW_H + u.view_h);
        assert!(u.chips.iter().all(|c| c.x >= CHIPS_X && c.x + c.w <= CHIPS_X + CHIPS_W + 0.5));
        // growing the window by `extra` keeps the Activity viewport
        u.set_height(H + u.extra());
        assert_eq!((u.view_h, u.max_page_scroll()), (VIEW_H, 0.0));
        assert_eq!(u.quit().y + u.extra + u.quit().h + BOTTOM_PAD, H + u.extra());
        // lower controls are hit-tested below the shifted filter card
        let q = u.quit();
        assert_eq!(u.hit(q.x + 2.0, q.y + u.extra() + 2.0), Id::Quit);
        assert_ne!(u.hit(q.x + 2.0, q.y + 2.0), Id::Quit);
        assert_eq!(u.focus_rect(Id::Quit).unwrap().y, q.y + u.extra());
        // the last chip line holds "Add"; its hint sits below it
        let add = *u.chips.last().unwrap();
        assert_eq!(u.hit(add.x + 2.0, add.y + 2.0), Id::Add);
        u.set_height(300.0);
        assert!(u.max_page_scroll() > 0.0);
    }

    #[test]
    fn filter_mouse_and_keyboard() {
        let mut u = Ui::new(60, true);
        assert_eq!(click(&mut u, SEG1), Cmd::SetFilter);
        assert_eq!(u.filter_mode, 1);
        let add = u.chips[0];
        assert_eq!(click(&mut u, add), Cmd::None);
        assert!(u.capturing);
        // modifiers keep waiting, Esc cancels, other keys are added, a listed key just ends capture
        assert_eq!(u.capture(0x10), Cmd::None);
        assert!(u.capturing);
        assert_eq!(u.capture(0xA2), Cmd::None);
        assert!(u.capturing);
        assert_eq!(u.capture(0x1B), Cmd::None);
        assert!(!u.capturing && u.filter_keys.is_empty());
        u.capturing = true;
        assert_eq!(u.capture(0x20), Cmd::SetFilter);
        assert_eq!((u.capturing, u.filter_keys.clone()), (false, vec![0x20]));
        u.capturing = true;
        assert_eq!(u.capture(0x20), Cmd::None);
        assert!(!u.capturing && u.filter_keys == [0x20]);
        u.capturing = true;
        assert_eq!(u.capture(2), Cmd::SetFilter);
        assert_eq!(u.names[1], mouse::name(2));
        assert_eq!(u.capture(5), Cmd::None); // not capturing any more
        // chip x removes
        let cx = u.chip_x(0);
        assert_eq!(u.hit(cx.x + 2.0, cx.y + 2.0), Id::Chip(0));
        assert_eq!(click(&mut u, cx), Cmd::SetFilter);
        assert_eq!(u.filter_keys, [2]);
        // tab order: head, modes, chips, add, tail
        u.focus = Id::Startup;
        let mut c = Cmd::None;
        let mut seen = vec![];
        for _ in 0..6 {
            u.key(0x09, false, false, &mut c);
            seen.push(u.focus);
        }
        assert_eq!(seen, [Id::Mode0, Id::Mode1, Id::Chip(0), Id::Add, Id::GapSlider, Id::List]);
        u.focus = Id::Mode0;
        u.key(0x20, false, false, &mut c);
        assert_eq!((c, u.filter_mode), (Cmd::SetFilter, 0));
        u.release_key();
        u.focus = Id::Chip(0);
        u.key(0x2E, false, false, &mut c);
        assert_eq!((c, u.filter_keys.is_empty(), u.focus), (Cmd::SetFilter, true, Id::Add));
        u.key(0x0D, false, false, &mut c);
        assert_eq!((c, u.capturing), (Cmd::None, true));
    }

    #[test]
    fn activity_row_plus_adds_and_hides() {
        let mut u = Ui::new(60, true);
        u.set_events(vec![ev(Kind::Normal, Some(5)), ev(Kind::Blocked, Some(5))]);
        let (x, y) = (LIST0.x + 100.0, VIEW_Y + 5.0);
        u.mouse_move(x, y);
        assert_eq!(u.hover_row(), Some(0));
        assert_eq!(u.hover, Id::List);
        let plus = u.row_plus(1);
        let (px, py) = (plus.x + 2.0, plus.y + 2.0);
        assert_eq!(u.hit(px, py), Id::RowAdd(1));
        u.mouse_move(px, py);
        u.mouse_down(px, py);
        assert_eq!(u.mouse_up(px, py), Cmd::SetFilter);
        assert_eq!(u.filter_keys, [65]);
        assert_eq!(u.hit(px, py), Id::List); // already listed: no button
        assert!(!u.filtered(65));
        u.mouse_leave();
        assert_eq!(u.hover_row(), None);
    }

    #[test]
    fn language_menu_mouse_and_keyboard() {
        let mut u = Ui::new(60, true);
        let lb = u.lang_btn();
        let (x, y) = (lb.x + 4.0, lb.y + u.extra + 4.0);
        assert_eq!(u.hit(x, y), Id::Lang);
        let b = r(lb.x, lb.y + u.extra, 8.0, lb.h);
        assert_eq!(click(&mut u, b), Cmd::None);
        assert!(u.lang_open && u.lang_active == 0);
        // the menu opens upward and stays inside the page
        let m = u.menu_rect();
        assert!(m.y + m.h <= lb.y && m.y > HELD_LABEL.y && m.x + m.w <= W);
        // keyboard: down twice picks the second language
        let mut c = Cmd::None;
        u.key(0x28, false, false, &mut c);
        u.key(0x28, false, false, &mut c);
        assert_eq!(u.lang_active, 2);
        u.key(0x0D, false, false, &mut c);
        assert_eq!((c, u.lang_open, u.lang_pref, u.focus), (Cmd::SetLang(Some(1)), false, Some(1), Id::Lang));
        // reopening highlights the saved choice; End reaches the last row and scrolls it into view
        u.key(0x20, false, false, &mut c);
        assert!(u.lang_open && u.lang_active == 2);
        u.key(0x23, false, false, &mut c);
        assert_eq!(u.lang_active, MENU_N - 1);
        assert_eq!(u.lang_scroll, Ui::menu_max_scroll());
        // typeahead and Escape
        assert!(u.type_char('e'));
        assert!(LANGS[u.lang_active - 1].1.to_lowercase().starts_with('e'));
        u.key(0x1B, false, false, &mut c);
        assert!(!u.lang_open);
        assert!(!u.type_char('e'));
        // a click on a row picks it; a click outside only closes
        u.key(0x0D, false, false, &mut c);
        let m = u.menu_rect();
        let (ix, iy) = (m.x + 20.0, m.y + Ui::item_top(0) - u.lang_scroll + 10.0 + u.extra);
        assert_eq!(u.hit(ix, iy), Id::LangItem(0));
        u.mouse_down(ix, iy);
        assert_eq!(u.mouse_up(ix, iy), Cmd::SetLang(None));
        u.key(0x0D, false, false, &mut c);
        assert!(u.lang_open);
        assert_eq!(u.mouse_down(ROW1.x + 4.0, ROW1.y + 4.0), Cmd::None);
        assert!(!u.lang_open && u.enabled);
        // the language button sits left of Quit in the tab order
        u.focus = Id::List;
        u.key(0x09, false, false, &mut c);
        assert_eq!(u.focus, Id::Lang);
    }

    #[test]
    fn animations_advance_and_respect_motion() {
        let mut u = Ui::new(60, true);
        assert!(!u.animating());
        u.bounce();
        assert!(u.animating());
        assert!(u.tick(200.0));
        assert!(!u.tick(300.0));
        u.motion = false;
        u.bounce();
        u.open_menu();
        assert!(!u.animating());
    }

    /// Renders sample screens to PNG for visual review: `SNAP_DIR=<dir> cargo test snapshots -- --ignored`.
    #[test]
    #[ignore]
    fn snapshots() {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        use windows::Win32::Graphics::Imaging::*;
        use windows::Win32::System::Com::*;
        let dir = std::env::var("SNAP_DIR").expect("SNAP_DIR");
        let ev = |time: &str, key: &str, id: u32, dur: Option<u32>, kind: Kind| Event { time: time.into(), key: key.into(), id, dur, kind };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let shot = |name: &str, lang: &str, th: &Theme, h: f32, f: &dyn Fn(&mut Ui)| {
                i18n::set(i18n::from_code(lang).unwrap());
                let fonts = Fonts::new(&d2d, lang).unwrap();
                let mut u = Ui::new(60, true);
                u.sys_lang = i18n::from_code(lang).unwrap();
                u.mouse_enabled = true;
                u.startup = true;
                u.blocked = 3;
                u.set_filter(0, vec![0x41, 0x20, 1]);
                u.set_held(vec!["Shift".into()]);
                u.set_events(vec![
                    ev("10:42:07", "A", 0x41, Some(38), Kind::Blocked),
                    ev("10:42:07", "A", 0x41, Some(92), Kind::Normal),
                    ev("10:42:05", i18n::t().names.space, 0x20, Some(71), Kind::Near),
                    ev("10:42:04", "", 1, Some(120), Kind::Normal),
                    ev("10:42:02", "E", 0x45, Some(260), Kind::Normal),
                    ev("10:42:01", "", 2, None, Kind::Normal),
                ]);
                u.set_max_gap(0);
                f(&mut u);
                let (sw, sh) = ((W * 2.0) as u32, (h * 2.0) as u32);
                let bmp = wic.CreateBitmap(sw, sh, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand).unwrap();
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 192.0,
                    dpiY: 192.0,
                    ..Default::default()
                };
                let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &props).unwrap();
                let brush = rt.CreateSolidColorBrush(&col(0, 1.0), None).unwrap();
                rt.BeginDraw();
                u.draw(&Painter::new(&rt, &brush, &fonts, th));
                rt.EndDraw(None, None).unwrap();
                let path: Vec<u16> = format!("{dir}\\{name}.png").encode_utf16().chain(Some(0)).collect();
                let stream = wic.CreateStream().unwrap();
                stream.InitializeFromFilename(PCWSTR(path.as_ptr()), 0x4000_0000).unwrap();
                let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).unwrap();
                enc.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
                let mut frame = None;
                enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).unwrap();
                let frame = frame.unwrap();
                frame.Initialize(None).unwrap();
                frame.SetSize(sw, sh).unwrap();
                let mut fmt = GUID_WICPixelFormat32bppPBGRA;
                frame.SetPixelFormat(&mut fmt).unwrap();
                frame.WriteSource(&bmp, std::ptr::null()).unwrap();
                frame.Commit().unwrap();
                enc.Commit().unwrap();
            };
            shot("en-light", "en", &LIGHT, H, &|_| {});
            shot("en-dark", "en", &DARK, H, &|_| {});
            shot("es-light", "es", &LIGHT, H, &|_| {});
            shot("es-dark", "es", &DARK, H, &|_| {});
            shot("es-dark-menu", "es", &DARK, H, &|u| {
                u.lang_pref = Some(i18n::from_code("es").unwrap().0 as u8);
                u.open_menu();
                u.menu_t = 1.0;
            });
            shot("de-dark", "de", &DARK, H, &|u| u.blocked = 0);
            shot("ru-light", "ru", &LIGHT, H, &|u| {
                u.enabled = false;
                u.mouse_enabled = false;
                u.blocked = 21;
            });
            shot("ja-light", "ja", &LIGHT, H, &|u| u.capturing = true);
            shot("hi-dark", "hi", &DARK, H, &|u| u.set_filter(1, vec![]));
            shot("zh-Hant-light", "zh-Hant", &LIGHT, H, &|_| {});
            shot("setup-es-light", "es", &LIGHT, 524.0, &|u| *u = Ui::new_setup(r"C:\Users\Test\AppData\Local\Programs\Nawi".into()));
            shot("setup-done-es-dark", "es", &DARK, 524.0, &|u| {
                *u = Ui::new_setup(String::new());
                u.setup.as_mut().unwrap().stage = Stage::Done;
            });
            i18n::set(Lang::EN);
        }
    }
}

