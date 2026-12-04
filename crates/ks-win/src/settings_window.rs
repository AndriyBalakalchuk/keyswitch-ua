//! The Settings window of KeySwitch UA on Windows, in Win32: a header with the application icon, a status card that
//! shows the current layout and turns conversion on and off, then grouped white cards for the shortcut, the interface
//! language, autostart, excluded applications and manual updates, and a footer with the version and Quit.
//!
//! The look follows the macOS window and the panels of the author's Meet Recorder: violet accent, rounded cards on a
//! quiet background, and switches instead of checkboxes. The window paints the cards, the header and the status card
//! itself; the controls are the system's. Every size is in points at 96 DPI and scaled to the monitor.
#![cfg_attr(windows, expect(unsafe_code, reason = "calls into Win32"))]

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Arc;

use ks_cast::To as _;
use ks_config::constants::MODE_CUSTOM;
use ks_config::indicator::layout_label_for;
use ks_engine::Hotkey;
use ks_ui::i18n::{LANGUAGE_CHOICES, UiLang, hotkey_problem_text, strings, trigger_choices};
use ks_ui::update_view::update_view;
use ks_updates::UpdateSnapshot;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    Ellipse, EndPaint, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, FillRect, GetStockObject, HBRUSH, HDC, HFONT, HGDIOBJ,
    InvalidateRect, LineTo, MoveToEx, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_NOPREFIX, SS_RIGHT};
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_SETCHECK, BN_CLICKED, BN_DOUBLECLICKED, BS_OWNERDRAW, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    CBS_DROPDOWNLIST, CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyIcon, DestroyWindow, DrawIconEx, ES_AUTOHSCROLL,
    ES_AUTOVSCROLL, ES_MULTILINE, GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW, HICON, IMAGE_ICON, LR_DEFAULTCOLOR,
    LoadImageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, SWP_NOZORDER, SendMessageW, SetForegroundWindow,
    SetWindowPos, SetWindowTextW, ShowWindow, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC, WM_DRAWITEM,
    WM_ERASEBKGND, WM_PAINT, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::desktop_app::{Services, quit, sync_autostart};
use crate::windows_app::VERSION;
use crate::windows_backend::key_name_exists;
use crate::windows_native::wide;
use crate::windows_system::WindowsApplicationCatalog;

const SETTINGS_CLASS: &str = "KeySwitchUASettingsWindow";
const FONT_FACE: &str = "Segoe UI";

// Geometry in points at 96 DPI. The window is as tall as its content.
const WINDOW_WIDTH: f64 = 500.0;
const PAD: f64 = 16.0;
const CARD_WIDTH: f64 = WINDOW_WIDTH - 2.0 * PAD;
const INSET: f64 = 14.0;
const ROW_HEIGHT: f64 = 40.0;
const SECTION_GAP: f64 = 18.0;
const CONTROL_WIDTH: f64 = 260.0;
const SWITCH_WIDTH: f64 = 44.0;
const SWITCH_HEIGHT: f64 = 22.0;
const CARD_RADIUS: f64 = 12.0;
const HERO_HEIGHT: f64 = 80.0;
const BADGE_SIDE: f64 = 50.0;
const ICON_SIDE: f64 = 36.0;

// The palette of Meet Recorder on a light Windows window.
const BACKGROUND: (u8, u8, u8) = (243, 243, 246);
const CARD: (u8, u8, u8) = (255, 255, 255);
const CARD_EDGE: (u8, u8, u8) = (226, 226, 232);
const SEPARATOR: (u8, u8, u8) = (236, 236, 240);
const TEXT: (u8, u8, u8) = (28, 28, 30);
const MUTED: (u8, u8, u8) = (110, 110, 118);
const VIOLET: (u8, u8, u8) = (124, 107, 255);
const SWITCH_OFF: (u8, u8, u8) = (196, 196, 204);
const WHITE: (u8, u8, u8) = (255, 255, 255);
/// The status card when conversion works: fill, edge, badge.
const HERO_ON: [(u8, u8, u8); 3] = [(238, 235, 255), (214, 206, 255), (110, 91, 245)];
/// The status card when conversion is paused.
const HERO_OFF: [(u8, u8, u8); 3] = [(238, 238, 242), (218, 218, 224), (142, 142, 150)];

const ID_LANG: i32 = 101;
const ID_TRIGGER: i32 = 102;
const ID_HOTKEY_EDIT: i32 = 103;
const ID_HOTKEY_APPLY: i32 = 104;
const ID_ENABLED: i32 = 105;
const ID_AUTOSTART: i32 = 106;
const ID_APP_PICKER: i32 = 107;
const ID_ADD_APP: i32 = 108;
const ID_EXCLUSIONS_EDIT: i32 = 109;
const ID_SAVE_EXCLUSIONS: i32 = 110;
const ID_CHECK_UPDATES: i32 = 111;
const ID_INSTALL_UPDATE: i32 = 112;
const ID_QUIT: i32 = 113;

const CBN_SELCHANGE: u32 = 1;

fn rgb((red, green, blue): (u8, u8, u8)) -> COLORREF {
    u32::from(red) | (u32::from(green) << 8) | (u32::from(blue) << 16)
}

/// What the window paints and how its controls are coloured. Kept apart from `Ui`: the system asks for colours while a
/// handler of `Ui` runs (a label whose text changes asks at once), and this is borrowed only for those moments.
struct Style {
    scale: f64,
    background: HBRUSH,
    card: HBRUSH,
    hero_brush: HBRUSH,
    cards: Vec<RECT>,
    separators: Vec<(i32, i32, i32)>,
    hero: RECT,
    badge: RECT,
    header_icon: HICON,
    header_title: Vec<u16>,
    header_subtitle: Vec<u16>,
    caption: Vec<u16>,
    badge_text: Vec<u16>,
    state_text: Vec<u16>,
    enabled: bool,
    autostart: bool,
    /// Controls that stand on the window's background rather than on a card.
    on_background: Vec<HWND>,
    /// Controls in the secondary text colour.
    muted: Vec<HWND>,
    fonts: Fonts,
}

#[derive(Clone, Copy)]
struct Fonts {
    body: HFONT,
    small: HFONT,
    section: HFONT,
    strong: HFONT,
    title: HFONT,
    state: HFONT,
    badge: HFONT,
}

struct Ui {
    services: Arc<Services>,
    hwnd: HWND,
    lang_combo: HWND,
    trigger_combo: HWND,
    hotkey_edit: HWND,
    hotkey_apply: HWND,
    enabled_switch: HWND,
    autostart_switch: HWND,
    app_picker: HWND,
    catalog_items: Vec<(String, String)>,
    exclusions_edit: HWND,
    update_status: HWND,
    update_check: HWND,
    update_install: HWND,
    status_label: HWND,
    current_lang: UiLang,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static STYLE: RefCell<Option<Style>> = const { RefCell::new(None) };
}

fn with_ui<T>(action: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(action)))
}

fn with_style<T>(action: impl FnOnce(&Style) -> T) -> Option<T> {
    STYLE.with(|slot| slot.try_borrow().ok().and_then(|g| g.as_ref().map(action)))
}

fn with_style_mut<T>(action: impl FnOnce(&mut Style) -> T) -> Option<T> {
    STYLE.with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(action)))
}

fn get_text(hwnd: HWND) -> String {
    // SAFETY: queries text length and copies UTF-16 from valid Win32 control HWND.
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1).to::<usize>()];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len().low::<i32>());
        let slice = buf.get(..copied.max(0).to::<usize>()).unwrap_or_default();
        String::from_utf16_lossy(slice)
    }
}

fn set_text(hwnd: HWND, text: &str) {
    let w = wide(text);
    // SAFETY: updates text of valid Win32 control HWND.
    unsafe { SetWindowTextW(hwnd, w.as_ptr()) };
}

/// A length in points, in pixels of this monitor.
fn px(scale: f64, points: f64) -> i32 {
    (points * scale).round().to::<i32>()
}

fn make_font(scale: f64, points: f64, weight: u32) -> HFONT {
    let face = wide(FONT_FACE);
    // SAFETY: creates a GDI font; the window deletes it when it closes.
    unsafe {
        CreateFontW(
            -px(scale, points),
            0,
            0,
            0,
            weight.bits::<i32>(),
            0,
            0,
            0,
            DEFAULT_CHARSET.to::<u32>(),
            OUT_DEFAULT_PRECIS.to::<u32>(),
            CLIP_DEFAULT_PRECIS.to::<u32>(),
            CLEARTYPE_QUALITY.to::<u32>(),
            DEFAULT_PITCH.to::<u32>(),
            face.as_ptr(),
        )
    }
}

impl Fonts {
    fn new(scale: f64) -> Fonts {
        Fonts {
            body: make_font(scale, 14.0, FW_NORMAL),
            small: make_font(scale, 12.5, FW_NORMAL),
            section: make_font(scale, 11.5, FW_SEMIBOLD),
            strong: make_font(scale, 14.0, FW_SEMIBOLD),
            title: make_font(scale, 19.0, FW_SEMIBOLD),
            state: make_font(scale, 24.0, FW_SEMIBOLD),
            badge: make_font(scale, 18.0, FW_BOLD),
        }
    }

    fn delete(self) {
        for font in [self.body, self.small, self.section, self.strong, self.title, self.state, self.badge] {
            if !font.is_null() {
                // SAFETY: the font belongs to the closing window and no control uses it any more.
                unsafe { DeleteObject(font) };
            }
        }
    }
}

/// Places controls in points, top to bottom, on the settings window.
struct Builder {
    hwnd: HWND,
    scale: f64,
}

impl Builder {
    fn rect(&self, x: f64, y: f64, width: f64, height: f64) -> RECT {
        let left = px(self.scale, x);
        let top = px(self.scale, y);
        RECT { left, top, right: left + px(self.scale, width), bottom: top + px(self.scale, height) }
    }

    fn control(&self, font: HFONT, class: &str, text: &str, style: u32, frame: (f64, f64, f64, f64), id: i32) -> HWND {
        let cls = wide(class);
        let txt = wide(text);
        let r = self.rect(frame.0, frame.1, frame.2, frame.3);
        // SAFETY: creates a child Win32 control inside the owned settings window.
        unsafe {
            let hinst = GetModuleHandleW(null());
            let hwnd = CreateWindowExW(
                0,
                cls.as_ptr(),
                txt.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                self.hwnd,
                id.to::<isize>().pointer_mut::<core::ffi::c_void>(),
                hinst,
                null(),
            );
            if !hwnd.is_null() && !font.is_null() {
                SendMessageW(hwnd, WM_SETFONT, font.to::<usize>(), 1);
            }
            hwnd
        }
    }
}

pub fn close() {
    let ui = UI.with(|slot| slot.borrow_mut().take());
    let style = STYLE.with(|slot| slot.borrow_mut().take());
    if let Some(ui) = ui {
        // SAFETY: destroys the owned Win32 window on the UI thread.
        unsafe { DestroyWindow(ui.hwnd) };
    }
    if let Some(style) = style {
        // SAFETY: the window and its controls are gone; nothing paints with these any more.
        unsafe {
            for brush in [style.background, style.card, style.hero_brush] {
                if !brush.is_null() {
                    DeleteObject(brush);
                }
            }
            if !style.header_icon.is_null() {
                DestroyIcon(style.header_icon);
            }
        }
        style.fonts.delete();
    }
}

pub fn refresh() {
    let rebuild = with_ui(|ui| {
        let cfg = ui.services.settings.snapshot();
        if UiLang::from_code(&cfg.language) != ui.current_lang {
            return true;
        }
        ui.sync_controls();
        false
    });
    if rebuild == Some(true) {
        let services = with_ui(|ui| ui.services.clone());
        if let Some(services) = services {
            close();
            show(&services);
        }
    }
}

pub fn update_updates_view(snapshot: &UpdateSnapshot) {
    with_ui(|ui| ui.apply_update_snapshot(snapshot));
}

fn fill(hdc: HDC, rect: &RECT, brush: HBRUSH) {
    // SAFETY: paints on the device context of the current paint or draw message.
    unsafe { FillRect(hdc, rect, brush) };
}

/// A rounded rectangle with a one-pixel edge.
fn rounded(hdc: HDC, rect: &RECT, radius: i32, fill_color: (u8, u8, u8), edge: (u8, u8, u8)) {
    // SAFETY: GDI objects are created, selected, restored and deleted within this call.
    unsafe {
        let brush = CreateSolidBrush(rgb(fill_color));
        let pen = CreatePen(PS_SOLID, 1, rgb(edge));
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, pen);
        RoundRect(hdc, rect.left, rect.top, rect.right, rect.bottom, radius * 2, radius * 2);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        DeleteObject(brush);
        DeleteObject(pen);
    }
}

fn ellipse(hdc: HDC, rect: &RECT, fill_color: (u8, u8, u8)) {
    // SAFETY: GDI objects are created, selected, restored and deleted within this call.
    unsafe {
        let brush = CreateSolidBrush(rgb(fill_color));
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        Ellipse(hdc, rect.left, rect.top, rect.right, rect.bottom);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        DeleteObject(brush);
    }
}

fn text(hdc: HDC, font: HFONT, color: (u8, u8, u8), content: &[u16], rect: &RECT, format: u32) {
    let mut area = *rect;
    let length = content.len().saturating_sub(1).low::<i32>();
    // SAFETY: draws text with a font of the window on the current device context.
    unsafe {
        let old: HGDIOBJ = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT.bits::<i32>());
        SetTextColor(hdc, rgb(color));
        DrawTextW(hdc, content.as_ptr(), length, &raw mut area, format | DT_NOPREFIX);
        SelectObject(hdc, old);
    }
}

impl Style {
    fn hero_colors(&self) -> [(u8, u8, u8); 3] {
        if self.enabled { HERO_ON } else { HERO_OFF }
    }

    fn paint(&self, hdc: HDC, dirty: &RECT) {
        fill(hdc, dirty, self.background);
        let s = self.scale;

        // Header.
        if !self.header_icon.is_null() {
            // SAFETY: draws the owned icon on the current device context.
            unsafe { DrawIconEx(hdc, px(s, PAD), px(s, PAD), self.header_icon, px(s, ICON_SIDE), px(s, ICON_SIDE), 0, null_mut(), DI_NORMAL) };
        }
        let text_left = px(s, PAD + ICON_SIDE + 12.0);
        let right = px(s, PAD + CARD_WIDTH);
        let title = RECT { left: text_left, top: px(s, PAD - 2.0), right, bottom: px(s, PAD + 22.0) };
        text(hdc, self.fonts.title, TEXT, &self.header_title, &title, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
        let subtitle = RECT { left: text_left, top: px(s, PAD + 21.0), right, bottom: px(s, PAD + 39.0) };
        text(hdc, self.fonts.small, MUTED, &self.header_subtitle, &subtitle, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);

        // Status card: the layout in a round badge, the state beside it.
        let [hero_fill, hero_edge, badge] = self.hero_colors();
        rounded(hdc, &self.hero, px(s, 16.0), hero_fill, hero_edge);
        ellipse(hdc, &self.badge, badge);
        text(hdc, self.fonts.badge, WHITE, &self.badge_text, &self.badge, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        let state_left = self.badge.right + px(s, 14.0);
        let switch_left = self.hero.right - px(s, 16.0 + SWITCH_WIDTH + 8.0);
        let caption = RECT { left: state_left, top: self.hero.top + px(s, 15.0), right: switch_left, bottom: self.hero.top + px(s, 33.0) };
        text(hdc, self.fonts.small, MUTED, &self.caption, &caption, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
        let state = RECT { left: state_left, top: self.hero.top + px(s, 32.0), right: switch_left, bottom: self.hero.top + px(s, 66.0) };
        text(hdc, self.fonts.state, TEXT, &self.state_text, &state, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);

        // Cards and the lines between their rows.
        for card in &self.cards {
            rounded(hdc, card, px(s, CARD_RADIUS), CARD, CARD_EDGE);
        }
        // SAFETY: GDI objects are created, selected, restored and deleted within this block.
        unsafe {
            let pen = CreatePen(PS_SOLID, 1, rgb(SEPARATOR));
            let old = SelectObject(hdc, pen);
            for &(left, right, top) in &self.separators {
                MoveToEx(hdc, left, top, null_mut());
                LineTo(hdc, right, top);
            }
            SelectObject(hdc, old);
            DeleteObject(pen);
        }
    }

    /// A switch: a violet track when on, grey when off, with a white knob at the end it points to.
    fn draw_switch(&self, item: &DRAWITEMSTRUCT) {
        let on = if item.CtlID == ID_ENABLED.bits::<u32>() { self.enabled } else { self.autostart };
        let behind = if item.CtlID == ID_ENABLED.bits::<u32>() { self.hero_brush } else { self.card };
        let hdc = item.hDC;
        let area = item.rcItem;
        fill(hdc, &area, behind);
        let height = area.bottom - area.top;
        let color = if on { VIOLET } else { SWITCH_OFF };
        rounded(hdc, &area, height / 2, color, color);
        let inset = (height / 8).max(2);
        let knob = height - 2 * inset;
        let left = if on { area.right - inset - knob } else { area.left + inset };
        ellipse(hdc, &RECT { left, top: area.top + inset, right: left + knob, bottom: area.top + inset + knob }, WHITE);
    }

    /// The brush and colours of a label or button: the card's white, or the window's background.
    fn colour_control(&self, hdc: HDC, control: HWND) -> HBRUSH {
        let on_background = self.on_background.contains(&control);
        let color = if self.muted.contains(&control) { MUTED } else { TEXT };
        // SAFETY: sets colours on the device context the system handed over for this control.
        unsafe {
            SetTextColor(hdc, rgb(color));
            SetBkColor(hdc, rgb(if on_background { BACKGROUND } else { CARD }));
        }
        if on_background { self.background } else { self.card }
    }
}

unsafe extern "system" fn settings_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            // SAFETY: hides settings window to keep app running in tray.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            return 0;
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF).low::<i32>();
            let code = ((wparam >> 16) & 0xFFFF).low::<u32>();
            with_ui(|ui| ui.handle_command(id, code));
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            // SAFETY: the paint cycle of this window, begun and ended here.
            unsafe {
                let hdc = BeginPaint(hwnd, &raw mut paint);
                let dirty = paint.rcPaint;
                with_style(|style| style.paint(hdc, &dirty));
                EndPaint(hwnd, &raw const paint);
            }
            return 0;
        }
        WM_DRAWITEM => {
            let item = lparam.pointer::<DRAWITEMSTRUCT>();
            // SAFETY: the system passes a valid DRAWITEMSTRUCT for an owner-drawn control of this window.
            if let Some(item) = unsafe { item.as_ref() } {
                with_style(|style| style.draw_switch(item));
            }
            return 1;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam.pointer_mut::<core::ffi::c_void>();
            let control = lparam.pointer_mut::<core::ffi::c_void>();
            if let Some(brush) = with_style(|style| style.colour_control(hdc, control)) {
                return brush.to::<isize>();
            }
        }
        _ => {}
    }
    // SAFETY: forwards unhandled messages to Win32 default handler.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn show(services: &Arc<Services>) {
    if let Some(hwnd) = with_ui(|ui| {
        ui.sync_controls();
        ui.hwnd
    }) {
        // SAFETY: shows and focuses existing settings window on UI thread.
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
        return;
    }

    let cfg = services.settings.snapshot();
    let lang = UiLang::from_code(&cfg.language);
    let s = strings(lang);
    let window_style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

    // SAFETY: registers class, builds Win32 window and child controls on UI thread.
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls = wide(SETTINGS_CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(settings_wnd_proc), hInstance: hinst, lpszClassName: cls.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&raw const wc);

        let title = wide(s.window_title);
        let hwnd = CreateWindowExW(0, cls.as_ptr(), title.as_ptr(), window_style, 200, 160, 520, 600, null_mut(), null_mut(), hinst, null());
        if hwnd.is_null() {
            return;
        }
        let dpi = GetDpiForWindow(hwnd).max(96);
        let scale = f64::from(dpi) / 96.0;
        let fonts = Fonts::new(scale);
        let b = Builder { hwnd, scale };
        let mut cards = Vec::new();
        let mut separators = Vec::new();
        let mut on_background = Vec::new();
        let mut muted = Vec::new();
        let static_style = SS_NOPREFIX;
        let combo_style = CBS_DROPDOWNLIST.bits::<u32>() | WS_TABSTOP | WS_VSCROLL;
        let push = BS_PUSHBUTTON.bits::<u32>() | WS_TABSTOP;
        let switch_style = BS_OWNERDRAW.bits::<u32>() | WS_TABSTOP;
        let inner_x = PAD + INSET;
        let inner_width = CARD_WIDTH - 2.0 * INSET;
        let control_x = PAD + CARD_WIDTH - INSET - CONTROL_WIDTH;

        // Header, painted.
        let mut y = PAD + ICON_SIDE + SECTION_GAP;

        // Status card, painted, with the switch that turns conversion off.
        let hero = b.rect(PAD, y, CARD_WIDTH, HERO_HEIGHT);
        let badge = b.rect(PAD + 15.0, y + 15.0, BADGE_SIDE, BADGE_SIDE);
        let enabled_switch = b.control(fonts.body, "BUTTON", s.enabled_label, switch_style, (PAD + CARD_WIDTH - 16.0 - SWITCH_WIDTH, y + 29.0, SWITCH_WIDTH, SWITCH_HEIGHT), ID_ENABLED);
        y += HERO_HEIGHT + SECTION_GAP;

        let section = |y: f64, text: &str, on_background: &mut Vec<HWND>, muted: &mut Vec<HWND>| -> f64 {
            let label = b.control(fonts.section, "STATIC", &text.to_uppercase(), static_style, (PAD + 4.0, y, CARD_WIDTH - 8.0, 16.0), 0);
            on_background.push(label);
            muted.push(label);
            y + 22.0
        };
        let row_label = |row_top: f64, text: &str, control: f64| {
            b.control(fonts.body, "STATIC", text, static_style, (inner_x, row_top + 11.0, CARD_WIDTH - control - 2.0 * INSET - 8.0, 20.0), 0);
        };

        // General: the shortcut, the interface language, autostart.
        y = section(y, s.section_general, &mut on_background, &mut muted);
        let card_top = y;
        cards.push(b.rect(PAD, card_top, CARD_WIDTH, 4.0 * ROW_HEIGHT));
        for row in 1..4 {
            let line = b.rect(inner_x, card_top + ROW_HEIGHT * f64::from(row), CARD_WIDTH - INSET, 1.0);
            separators.push((line.left, line.right, line.top));
        }
        row_label(card_top, s.trigger_label, CONTROL_WIDTH);
        let trigger_combo = b.control(fonts.body, "COMBOBOX", "", combo_style, (control_x, card_top + 7.0, CONTROL_WIDTH, 220.0), ID_TRIGGER);
        for (_, label) in trigger_choices(lang) {
            let w = wide(label);
            SendMessageW(trigger_combo, CB_ADDSTRING, 0, w.as_ptr().to::<usize>().bits::<isize>());
        }

        let row = card_top + ROW_HEIGHT;
        row_label(row, s.custom_hotkey_label, CONTROL_WIDTH);
        let apply_width = 104.0;
        let hotkey_edit = b.control(fonts.body, "EDIT", "", WS_BORDER | ES_AUTOHSCROLL.bits::<u32>() | WS_TABSTOP, (control_x, row + 8.0, CONTROL_WIDTH - apply_width - 8.0, 24.0), ID_HOTKEY_EDIT);
        let hotkey_apply = b.control(fonts.body, "BUTTON", s.apply_button, push, (control_x + CONTROL_WIDTH - apply_width, row + 6.0, apply_width, 28.0), ID_HOTKEY_APPLY);

        let row = card_top + 2.0 * ROW_HEIGHT;
        row_label(row, s.language_label, CONTROL_WIDTH);
        let lang_combo = b.control(fonts.body, "COMBOBOX", "", combo_style, (control_x, row + 7.0, CONTROL_WIDTH, 140.0), ID_LANG);
        for (_, label) in LANGUAGE_CHOICES {
            let w = wide(label);
            SendMessageW(lang_combo, CB_ADDSTRING, 0, w.as_ptr().to::<usize>().bits::<isize>());
        }

        let row = card_top + 3.0 * ROW_HEIGHT;
        row_label(row, s.autostart_label, SWITCH_WIDTH);
        let autostart_switch = b.control(fonts.body, "BUTTON", s.autostart_label, switch_style, (PAD + CARD_WIDTH - INSET - SWITCH_WIDTH, row + 9.0, SWITCH_WIDTH, SWITCH_HEIGHT), ID_AUTOSTART);
        y = card_top + 4.0 * ROW_HEIGHT + SECTION_GAP;

        // Excluded applications.
        y = section(y, s.exclusions_label, &mut on_background, &mut muted);
        let card_top = y;
        let card_height = 192.0;
        cards.push(b.rect(PAD, card_top, CARD_WIDTH, card_height));
        let hint = b.control(fonts.small, "STATIC", s.exclusions_hint, static_style, (inner_x, card_top + 12.0, inner_width, 18.0), 0);
        muted.push(hint);
        let add_width = 92.0;
        let app_picker = b.control(fonts.body, "COMBOBOX", "", combo_style, (inner_x, card_top + 38.0, inner_width - add_width - 8.0, 240.0), ID_APP_PICKER);
        let placeholder = wide(s.app_picker_placeholder);
        SendMessageW(app_picker, CB_ADDSTRING, 0, placeholder.as_ptr().to::<usize>().bits::<isize>());
        let mut catalog_items = Vec::new();
        for app_item in WindowsApplicationCatalog::new(None).and_then(|c| c.installed()).unwrap_or_default() {
            let line = wide(&format!("{} ({})", app_item.name, app_item.identifier));
            SendMessageW(app_picker, CB_ADDSTRING, 0, line.as_ptr().to::<usize>().bits::<isize>());
            catalog_items.push((app_item.identifier, app_item.name));
        }
        SendMessageW(app_picker, CB_SETCURSEL, 0, 0);
        b.control(fonts.body, "BUTTON", s.add_button, push, (inner_x + inner_width - add_width, card_top + 37.0, add_width, 28.0), ID_ADD_APP);
        let exclusions_edit = b.control(
            fonts.body,
            "EDIT",
            "",
            WS_BORDER | ES_MULTILINE.bits::<u32>() | ES_AUTOVSCROLL.bits::<u32>() | WS_VSCROLL | WS_TABSTOP,
            (inner_x, card_top + 74.0, inner_width, 72.0),
            ID_EXCLUSIONS_EDIT,
        );
        let save_width = 190.0;
        b.control(fonts.body, "BUTTON", s.save_exclusions_button, push, (inner_x + inner_width - save_width, card_top + 152.0, save_width, 28.0), ID_SAVE_EXCLUSIONS);
        y = card_top + card_height + SECTION_GAP;

        // Updates, checked only on demand.
        y = section(y, s.updates_label, &mut on_background, &mut muted);
        let card_top = y;
        let card_height = 116.0;
        cards.push(b.rect(PAD, card_top, CARD_WIDTH, card_height));
        let update_status = b.control(fonts.strong, "STATIC", s.update_idle, static_style, (inner_x, card_top + 12.0, inner_width, 20.0), 0);
        let note = b.control(fonts.small, "STATIC", s.updates_privacy_note, static_style, (inner_x, card_top + 36.0, inner_width, 34.0), 0);
        muted.push(note);
        let update_check = b.control(fonts.body, "BUTTON", s.check_updates_button, push, (inner_x, card_top + 76.0, 210.0, 28.0), ID_CHECK_UPDATES);
        let update_install = b.control(fonts.body, "BUTTON", s.install_update_button, push, (inner_x + 218.0, card_top + 76.0, 222.0, 28.0), ID_INSTALL_UPDATE);
        ShowWindow(update_install, SW_HIDE);
        y = card_top + card_height + 12.0;

        // Footer: what was just saved, the version, and Quit.
        let quit_width = 150.0;
        let status_label = b.control(fonts.small, "STATIC", "", static_style, (PAD + 4.0, y + 6.0, 200.0, 18.0), 0);
        let version_text = format!("{} {VERSION}", s.version_prefix.to_lowercase());
        let version_label = b.control(fonts.small, "STATIC", &version_text, static_style | SS_RIGHT, (PAD + 208.0, y + 6.0, CARD_WIDTH - 216.0 - quit_width, 18.0), 0);
        on_background.extend([status_label, version_label]);
        muted.extend([status_label, version_label]);
        b.control(fonts.body, "BUTTON", s.quit_button, push, (PAD + CARD_WIDTH - quit_width, y, quit_width, 28.0), ID_QUIT);
        y += 28.0 + PAD;

        // The application icon of KeySwitch.exe (resource 1), at the size of the header.
        let header_icon = LoadImageW(hinst, 1usize.pointer::<u16>(), IMAGE_ICON, px(scale, ICON_SIDE), px(scale, ICON_SIDE), LR_DEFAULTCOLOR);
        let hero_colors = if services.engine.snapshot().enabled { HERO_ON } else { HERO_OFF };
        let style = Style {
            scale,
            background: CreateSolidBrush(rgb(BACKGROUND)),
            card: CreateSolidBrush(rgb(CARD)),
            hero_brush: CreateSolidBrush(rgb(hero_colors[0])),
            cards,
            separators,
            hero,
            badge,
            header_icon,
            header_title: wide(s.app_name),
            header_subtitle: wide(s.subtitle),
            caption: wide(s.status_caption),
            badge_text: wide(""),
            state_text: wide(""),
            enabled: true,
            autostart: false,
            on_background,
            muted,
            fonts,
        };
        STYLE.with(|slot| *slot.borrow_mut() = Some(style));

        // The window is as tall as its content, and opens in the middle of the screen.
        let mut frame = RECT { left: 0, top: 0, right: px(scale, WINDOW_WIDTH), bottom: px(scale, y) };
        AdjustWindowRectExForDpi(&raw mut frame, window_style, 0, 0, dpi);
        let width = frame.right - frame.left;
        let height = frame.bottom - frame.top;
        let x = ((GetSystemMetrics(SM_CXSCREEN) - width) / 2).max(0);
        let top = ((GetSystemMetrics(SM_CYSCREEN) - height) / 2).max(0);
        SetWindowPos(hwnd, null_mut(), x, top, width, height, SWP_NOZORDER);

        let ui = Ui {
            services: Arc::clone(services),
            hwnd,
            lang_combo,
            trigger_combo,
            hotkey_edit,
            hotkey_apply,
            enabled_switch,
            autostart_switch,
            app_picker,
            catalog_items,
            exclusions_edit,
            update_status,
            update_check,
            update_install,
            status_label,
            current_lang: lang,
        };
        ui.sync_controls();
        let snap = services.updates.snapshot();
        ui.apply_update_snapshot(&snap);
        UI.with(|slot| *slot.borrow_mut() = Some(ui));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

impl Ui {
    fn sync_controls(&self) {
        let cfg = self.services.settings.snapshot();
        let engine = self.services.engine.snapshot();
        let s = strings(self.current_lang);
        let lang_idx = LANGUAGE_CHOICES.iter().position(|(code, _)| *code == cfg.language).unwrap_or(0);
        let trig_list = trigger_choices(self.current_lang);
        let trig_idx = trig_list.iter().position(|(code, _)| *code == cfg.convert_mode).unwrap_or(0);
        let is_custom = cfg.convert_mode == MODE_CUSTOM;
        let excl = cfg.excluded_applications.join("\r\n");
        let layout = layout_label_for(engine.current_group, &engine.layout_codes);
        let state = if engine.enabled { s.status_on } else { s.status_off };

        let hero = with_style_mut(|style| {
            let changed_colour = style.enabled != engine.enabled;
            style.enabled = engine.enabled;
            style.autostart = cfg.autostart;
            style.badge_text = wide(layout);
            style.state_text = wide(state);
            (style.hero, changed_colour.then(|| style.hero_colors()[0]), style.hero_brush)
        });
        // SAFETY: updates owned child controls and repaints the owned window on the UI thread.
        unsafe {
            if let Some((hero_rect, new_fill, old_brush)) = hero {
                if let Some(fill_color) = new_fill {
                    let brush = CreateSolidBrush(rgb(fill_color));
                    with_style_mut(|style| style.hero_brush = brush);
                    DeleteObject(old_brush);
                }
                InvalidateRect(self.hwnd, &raw const hero_rect, 0);
            }
            InvalidateRect(self.enabled_switch, null(), 0);
            InvalidateRect(self.autostart_switch, null(), 0);
            SendMessageW(self.lang_combo, CB_SETCURSEL, lang_idx, 0);
            SendMessageW(self.trigger_combo, CB_SETCURSEL, trig_idx, 0);
            set_text(self.hotkey_edit, &cfg.convert_hotkey);
            EnableWindow(self.hotkey_edit, i32::from(is_custom));
            EnableWindow(self.hotkey_apply, i32::from(is_custom));
            SendMessageW(self.enabled_switch, BM_SETCHECK, usize::from(engine.enabled), 0);
            SendMessageW(self.autostart_switch, BM_SETCHECK, usize::from(cfg.autostart), 0);
            set_text(self.exclusions_edit, &excl);
        }
    }

    fn apply_update_snapshot(&self, snapshot: &UpdateSnapshot) {
        let view = update_view(snapshot, self.current_lang, true);
        set_text(self.update_status, &view.status_text);
        // SAFETY: updates owned update controls on UI thread.
        unsafe {
            EnableWindow(self.update_check, i32::from(view.check_enabled));
            ShowWindow(self.update_install, if view.show_install { SW_SHOW } else { SW_HIDE });
            EnableWindow(self.update_install, i32::from(view.install_enabled));
        }
    }

    fn handle_command(&mut self, id: i32, code: u32) {
        let s = strings(self.current_lang);
        // An owner-drawn button reports a quick second click as a double click.
        let clicked = code == BN_CLICKED || code == BN_DOUBLECLICKED;
        match id {
            ID_LANG if code == CBN_SELCHANGE => {
                // SAFETY: reads combo selection index on UI thread.
                let idx = unsafe { SendMessageW(self.lang_combo, CB_GETCURSEL, 0, 0) };
                if let Some((lang_code, _)) = usize::try_from(idx).ok().and_then(|i| LANGUAGE_CHOICES.get(i)) {
                    let lang_code = (*lang_code).to_owned();
                    let _ = self.services.settings.update(|cfg| cfg.language = lang_code);
                }
            }
            ID_TRIGGER if code == CBN_SELCHANGE => {
                // SAFETY: reads combo selection index on UI thread.
                let idx = unsafe { SendMessageW(self.trigger_combo, CB_GETCURSEL, 0, 0) };
                let list = trigger_choices(self.current_lang);
                if let Some((mode_code, _)) = usize::try_from(idx).ok().and_then(|i| list.get(i)) {
                    let mode_code = (*mode_code).to_owned();
                    let _ = self.services.settings.update(|cfg| cfg.convert_mode = mode_code);
                    self.sync_controls();
                    set_text(self.status_label, s.saved_status);
                }
            }
            ID_HOTKEY_APPLY if code == BN_CLICKED => {
                let raw = get_text(self.hotkey_edit);
                match Hotkey::validate(&raw, &key_name_exists) {
                    Ok(_) => {
                        let _ = self.services.settings.update(|cfg| {
                            MODE_CUSTOM.clone_into(&mut cfg.convert_mode);
                            raw.trim().clone_into(&mut cfg.convert_hotkey);
                        });
                        set_text(self.status_label, s.saved_status);
                    }
                    Err(problem) => set_text(self.status_label, hotkey_problem_text(self.current_lang, problem)),
                }
            }
            ID_ENABLED if clicked => {
                let on = !self.services.engine.snapshot().enabled;
                self.services.engine.set_enabled(on);
                self.sync_controls();
                set_text(self.status_label, s.saved_status);
            }
            ID_AUTOSTART if clicked => {
                let on = !self.services.settings.snapshot().autostart;
                match sync_autostart(on) {
                    Ok(()) => {
                        let _ = self.services.settings.update(|cfg| cfg.autostart = on);
                        self.sync_controls();
                        set_text(self.status_label, s.saved_status);
                    }
                    Err(err) => {
                        set_text(self.status_label, &err);
                        self.sync_controls();
                    }
                }
            }
            ID_ADD_APP if code == BN_CLICKED => {
                // SAFETY: reads app picker selection index on UI thread.
                let idx = unsafe { SendMessageW(self.app_picker, CB_GETCURSEL, 0, 0) };
                if let Some(item_idx) = usize::try_from(idx).ok().and_then(|i| i.checked_sub(1))
                    && let Some((ident, _)) = self.catalog_items.get(item_idx)
                {
                    let ident = ident.clone();
                    let _ = self.services.settings.update(|cfg| {
                        if !cfg.excluded_applications.contains(&ident) {
                            cfg.excluded_applications.push(ident);
                        }
                    });
                    self.sync_controls();
                    set_text(self.status_label, s.saved_status);
                }
            }
            ID_SAVE_EXCLUSIONS if code == BN_CLICKED => {
                let raw = get_text(self.exclusions_edit);
                let apps: Vec<String> = raw.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect();
                let _ = self.services.settings.update(|cfg| cfg.excluded_applications = apps);
                self.sync_controls();
                set_text(self.status_label, s.saved_status);
            }
            ID_CHECK_UPDATES if code == BN_CLICKED => {
                self.services.updates.check(false, false);
            }
            ID_INSTALL_UPDATE if code == BN_CLICKED => {
                self.services.updates.install_available();
            }
            ID_QUIT if code == BN_CLICKED => quit(),
            _ => {}
        }
    }
}
