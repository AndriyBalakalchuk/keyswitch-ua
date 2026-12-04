//! The Settings window of KeySwitch UA on macOS, in AppKit: a header with the application icon, a status card that shows
//! the current layout and turns conversion on and off, then grouped cards for the shortcut, the interface language,
//! autostart, excluded applications and manual updates, and a footer with the version and Quit.
//!
//! The look follows the panels of the author's Meet Recorder: violet accent, rounded cards on a quiet background, and
//! switches instead of checkboxes. Every control is placed by hand in a flipped view, top to bottom.
#![cfg_attr(target_os = "macos", expect(unsafe_code, reason = "calls into the macOS system libraries"))]

use std::cell::RefCell;
use std::sync::Arc;

use ks_cast::To as _;
use ks_config::constants::MODE_CUSTOM;
use ks_config::indicator::layout_label_for;
use ks_engine::Hotkey;
use ks_ui::i18n::{LANGUAGE_CHOICES, UiLang, hotkey_problem_text, strings, trigger_choices};
use ks_ui::update_view::update_view;
use ks_updates::UpdateSnapshot;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};

use crate::desktop_app::{Services, awaiting_permission, open_permission_settings, quit, sync_autostart};
use crate::macos_app::VERSION;
use crate::macos_backend::key_name_exists;
use crate::macos_native::run_on_main;
use crate::macos_objc::{Id, string, text_of};
use crate::macos_system::MacApplicationCatalog;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

/// Core Graphics' colour, which Core Animation takes for borders and gradients. Only ever handled by pointer.
#[repr(C)]
pub struct CgColor {
    _private: [u8; 0],
}

// SAFETY: matches CoreGraphics CGPoint layout.
unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
// SAFETY: matches CoreGraphics CGSize layout.
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
// SAFETY: matches CoreGraphics CGRect layout.
unsafe impl Encode for Rect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[Point::ENCODING, Size::ENCODING]);
}
// SAFETY: matches CoreGraphics CGRect pointer encoding.
unsafe impl RefEncode for Rect {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}
// SAFETY: CGColorRef is a pointer to the opaque struct CGColor.
unsafe impl RefEncode for CgColor {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGColor", &[]));
}

#[must_use]
pub fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect { origin: Point { x, y }, size: Size { width, height } }
}

// Geometry, in points. The window is as tall as its content.
const WINDOW_WIDTH: f64 = 480.0;
const PAD: f64 = 16.0;
const CARD_WIDTH: f64 = WINDOW_WIDTH - 2.0 * PAD;
const INSET: f64 = 14.0;
const ROW_HEIGHT: f64 = 38.0;
const SECTION_GAP: f64 = 14.0;
const TITLE_BAR: f64 = 30.0;
const CONTROL_WIDTH: f64 = 260.0;
// Opacities of the label colour: the fill and edge of a card, the edge of a text area. Visible on the white window of
// light mode and on the dark one alike.
const CARD_FILL: f64 = 0.055;
const CARD_EDGE: f64 = 0.11;
const FIELD_EDGE: f64 = 0.16;

// AppKit constants.
const STYLE_TITLED_CLOSABLE_MINIATURIZABLE: u64 = 1 | 2 | 4;
const STYLE_FULL_SIZE_CONTENT_VIEW: u64 = 1 << 15;
const BUFFERED: u64 = 2;
const BEZEL_ROUNDED: u64 = 1;
const TEXT_FIELD_ROUNDED_BEZEL: u64 = 1;
const BOX_SEPARATOR: u64 = 2;
const BOX_CUSTOM: u64 = 4;
const NO_TITLE: u64 = 0;
const NO_BORDER: u64 = 0;
const TITLE_HIDDEN: isize = 1;
const LINE_BREAK_TRUNCATING_TAIL: u64 = 4;
const VIEW_WIDTH_SIZABLE: u64 = 2;
const IMAGE_SCALE_PROPORTIONALLY_UP_OR_DOWN: u64 = 3;
// NSTextAlignment has the values of iOS everywhere but on Intel Macs.
const ALIGN_RIGHT: isize = if cfg!(target_arch = "x86_64") { 1 } else { 2 };
const ALIGN_CENTER: isize = if cfg!(target_arch = "x86_64") { 2 } else { 1 };
const WEIGHT_REGULAR: f64 = 0.0;
const WEIGHT_MEDIUM: f64 = 0.23;
const WEIGHT_SEMIBOLD: f64 = 0.3;
const WEIGHT_BOLD: f64 = 0.4;

// The palette of Meet Recorder: violet and indigo, sRGB.
type Rgba = (f64, f64, f64, f64);
const VIOLET: Rgba = (0.49, 0.42, 1.0, 1.0);
const BADGE_ON: [Rgba; 2] = [(0.58, 0.51, 1.0, 1.0), (0.33, 0.23, 0.84, 1.0)];
const BADGE_OFF: [Rgba; 2] = [(0.66, 0.66, 0.70, 1.0), (0.46, 0.46, 0.51, 1.0)];
const BADGE_WAITING: [Rgba; 2] = [(1.0, 0.72, 0.32, 1.0), (0.96, 0.52, 0.12, 1.0)];
const HERO_ON: [Rgba; 3] = [(0.49, 0.42, 1.0, 0.22), (0.49, 0.42, 1.0, 0.06), (0.49, 0.42, 1.0, 0.28)];
const HERO_OFF: [Rgba; 3] = [(0.55, 0.55, 0.6, 0.18), (0.55, 0.55, 0.6, 0.05), (0.55, 0.55, 0.6, 0.25)];
const HERO_WAITING: [Rgba; 3] = [(1.0, 0.62, 0.2, 0.22), (1.0, 0.62, 0.2, 0.06), (1.0, 0.62, 0.2, 0.3)];

const TAG_LANGUAGE: isize = 1;
const TAG_TRIGGER: isize = 2;
const TAG_APPLY_HOTKEY: isize = 3;
const TAG_AUTOSTART: isize = 4;
const TAG_ENABLED: isize = 5;
const TAG_ADD_APP: isize = 6;
const TAG_SAVE_EXCLUSIONS: isize = 7;
const TAG_CHECK_UPDATES: isize = 8;
const TAG_INSTALL_UPDATE: isize = 9;
const TAG_OPEN_ACCESSIBILITY: isize = 10;
const TAG_QUIT: isize = 11;

struct Ui {
    services: Arc<Services>,
    window: Id,
    target: Id,
    lang_popup: Id,
    trigger_popup: Id,
    hotkey_field: Id,
    hotkey_apply_btn: Id,
    autostart_switch: Id,
    enabled_switch: Id,
    app_picker: Id,
    catalog_items: Vec<(String, String)>,
    exclusions_text: Id,
    update_status_label: Id,
    update_check_btn: Id,
    update_install_btn: Id,
    status_label: Id,
    hero_layer: Id,
    badge_layer: Id,
    badge_label: Id,
    state_label: Id,
    current_lang: UiLang,
    /// Whether the window was built with the Accessibility banner: it is rebuilt without it once permission is granted.
    built_awaiting: bool,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn with_ui<T>(action: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|ui| ui.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(action)))
}

#[must_use]
pub fn is_open() -> bool {
    with_ui(|ui| {
        // SAFETY: queries window visibility on the main thread.
        unsafe { msg_send![ui.window, isVisible] }
    })
    .unwrap_or(false)
}

pub fn close() {
    let window = UI.with(|slot| slot.borrow_mut().take().map(|ui| ui.window));
    if let Some(window) = window {
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: closes owned NSWindow on the main thread.
            unsafe {
                let _: () = msg_send![window, close];
                let _: () = msg_send![window, release];
            }
        });
    }
}

pub fn refresh() {
    let needs_rebuild = with_ui(|ui| {
        let cfg = ui.services.settings.snapshot();
        if UiLang::from_code(&cfg.language) != ui.current_lang || ui.built_awaiting != awaiting_permission() {
            return true;
        }
        ui.sync_controls();
        false
    });
    if needs_rebuild == Some(true) {
        let reopen = with_ui(|ui| {
            // SAFETY: queries window visibility on the main thread.
            let visible: bool = unsafe { msg_send![ui.window, isVisible] };
            (ui.services.clone(), visible)
        });
        if let Some((services, visible)) = reopen {
            close();
            if visible {
                show(&services);
            }
        }
    }
}

pub fn update_updates_view(snapshot: &UpdateSnapshot) {
    with_ui(|ui| ui.apply_update_snapshot(snapshot));
}

extern "C-unwind" fn action_fired(_this: &AnyObject, _selector: Sel, sender: *mut AnyObject) {
    // SAFETY: sender is the NSControl passed by AppKit during this callback.
    let tag: isize = unsafe { msg_send![sender, tag] };
    run_on_main(Box::new(move || {
        with_ui(|ui| ui.handle_action(tag));
    }));
}

extern "C-unwind" fn flipped(_this: &AnyObject, _selector: Sel) -> Bool {
    Bool::YES
}

fn target_class() -> &'static AnyClass {
    if let Some(existing) = AnyClass::get(c"KeySwitchUASettingsTarget") {
        return existing;
    }
    let mut builder = ClassBuilder::new(c"KeySwitchUASettingsTarget", class!(NSObject)).expect("settings target class");
    // SAFETY: matches Objective-C action signature.
    unsafe {
        builder.add_method(sel!(keySwitchAction:), {
            let method: extern "C-unwind" fn(_, _, _) = action_fired;
            method
        });
    }
    builder.register()
}

/// A view whose origin is its top left corner: the window is laid out top to bottom.
fn flipped_view_class() -> &'static AnyClass {
    if let Some(existing) = AnyClass::get(c"KeySwitchUAFlippedView") {
        return existing;
    }
    let mut builder = ClassBuilder::new(c"KeySwitchUAFlippedView", class!(NSView)).expect("flipped view class");
    // SAFETY: matches the signature of -[NSView isFlipped].
    unsafe {
        builder.add_method(sel!(isFlipped), {
            let method: extern "C-unwind" fn(_, _) -> _ = flipped;
            method
        });
    }
    builder.register()
}

fn srgb(color: Rgba) -> Id {
    let (red, green, blue, alpha) = color;
    // SAFETY: creates an autoreleased NSColor.
    unsafe { msg_send![class!(NSColor), colorWithSRGBRed: red, green: green, blue: blue, alpha: alpha] }
}

fn cg(color: Rgba) -> *mut CgColor {
    // SAFETY: the CGColor belongs to the autoreleased NSColor, which outlives the call that takes it.
    unsafe { msg_send![srgb(color), CGColor] }
}

fn secondary_color() -> Id {
    // SAFETY: a shared system colour that follows light and dark mode.
    unsafe { msg_send![class!(NSColor), secondaryLabelColor] }
}

fn tertiary_color() -> Id {
    // SAFETY: a shared system colour that follows light and dark mode.
    unsafe { msg_send![class!(NSColor), tertiaryLabelColor] }
}

/// Whether the application is drawn in dark mode now.
fn dark_mode() -> bool {
    // SAFETY: reads the effective appearance of the shared application on the main thread.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let appearance: Id = msg_send![app, effectiveAppearance];
        let names = [string("NSAppearanceNameAqua"), string("NSAppearanceNameDarkAqua")];
        let array: Id = msg_send![class!(NSArray), arrayWithObjects: names.as_ptr(), count: names.len()];
        let best: Id = msg_send![appearance, bestMatchFromAppearancesWithNames: array];
        text_of(best) == "NSAppearanceNameDarkAqua"
    }
}

/// Black or white at a low opacity, after the mode: the fill and the edge of a card. A colour derived from the dynamic
/// label colour is not drawn by a custom `NSBox` in light mode, so the window takes the mode it opens in.
fn label_tint(alpha: f64) -> Id {
    let level = if dark_mode() { 1.0 } else { 0.0 };
    srgb((level, level, level, alpha))
}

fn font(size: f64, weight: f64) -> Id {
    // SAFETY: returns a shared system font.
    unsafe { msg_send![class!(NSFont), systemFontOfSize: size, weight: weight] }
}

fn add(parent: Id, view: Id) {
    // SAFETY: adds a subview on the main thread; the parent retains it.
    unsafe {
        let _: () = msg_send![parent, addSubview: view];
    }
}

fn make_label(frame: Rect, text: &str, size: f64, weight: f64, color: Option<Id>) -> Id {
    // SAFETY: creates an autoreleased static NSTextField on the main thread.
    unsafe {
        let label: Id = msg_send![class!(NSTextField), labelWithString: string(text)];
        let _: () = msg_send![label, setFrame: frame];
        let _: () = msg_send![label, setFont: font(size, weight)];
        let _: () = msg_send![label, setLineBreakMode: LINE_BREAK_TRUNCATING_TAIL];
        if let Some(color) = color {
            let _: () = msg_send![label, setTextColor: color];
        }
        label
    }
}

fn make_wrapping_label(frame: Rect, text: &str, size: f64, color: Option<Id>) -> Id {
    // SAFETY: creates an autoreleased multi-line static NSTextField on the main thread.
    unsafe {
        let label: Id = msg_send![class!(NSTextField), wrappingLabelWithString: string(text)];
        let _: () = msg_send![label, setFrame: frame];
        let _: () = msg_send![label, setFont: font(size, WEIGHT_REGULAR)];
        let _: () = msg_send![label, setSelectable: false];
        if let Some(color) = color {
            let _: () = msg_send![label, setTextColor: color];
        }
        label
    }
}

fn make_button(frame: Rect, title: &str, tag: isize, target: Id) -> Id {
    // SAFETY: creates a standard push NSButton on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSButton), alloc];
        let btn: Id = msg_send![alloc, initWithFrame: frame];
        let _: () = msg_send![btn, setTitle: string(title)];
        let _: () = msg_send![btn, setBezelStyle: BEZEL_ROUNDED];
        let _: () = msg_send![btn, setTag: tag];
        let _: () = msg_send![btn, setTarget: target];
        let _: () = msg_send![btn, setAction: sel!(keySwitchAction:)];
        btn
    }
}

fn symbol(name: &str, description: &str) -> Id {
    // SAFETY: returns an autoreleased SF Symbol image, or nil on a system without it.
    unsafe { msg_send![class!(NSImage), imageWithSystemSymbolName: string(name), accessibilityDescription: string(description)] }
}

/// A borderless button that shows an SF Symbol, like the icon buttons of Meet Recorder.
fn make_icon_button(frame: Rect, symbol_name: &str, help: &str, tag: isize, target: Id) -> Id {
    // SAFETY: creates an NSButton on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSButton), alloc];
        let btn: Id = msg_send![alloc, initWithFrame: frame];
        let image = symbol(symbol_name, help);
        if image.is_null() {
            let _: () = msg_send![btn, setTitle: string(help)];
            let _: () = msg_send![btn, setBezelStyle: BEZEL_ROUNDED];
        } else {
            let _: () = msg_send![btn, setImage: image];
            let _: () = msg_send![btn, setTitle: string("")];
            let _: () = msg_send![btn, setBordered: false];
            let _: () = msg_send![btn, setContentTintColor: secondary_color()];
        }
        let _: () = msg_send![btn, setToolTip: string(help)];
        let _: () = msg_send![btn, setTag: tag];
        let _: () = msg_send![btn, setTarget: target];
        let _: () = msg_send![btn, setAction: sel!(keySwitchAction:)];
        btn
    }
}

fn make_switch(frame: Rect, tag: isize, target: Id) -> Id {
    // SAFETY: creates an NSSwitch (macOS 10.15+) on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSSwitch), alloc];
        let control: Id = msg_send![alloc, initWithFrame: frame];
        let _: () = msg_send![control, setTag: tag];
        let _: () = msg_send![control, setTarget: target];
        let _: () = msg_send![control, setAction: sel!(keySwitchAction:)];
        control
    }
}

fn make_popup(frame: Rect, items: &[&str], tag: isize, target: Id) -> Id {
    // SAFETY: creates an NSPopUpButton on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSPopUpButton), alloc];
        let popup: Id = msg_send![alloc, initWithFrame: frame, pullsDown: false];
        for item in items {
            let _: () = msg_send![popup, addItemWithTitle: string(item)];
        }
        let _: () = msg_send![popup, setTag: tag];
        let _: () = msg_send![popup, setTarget: target];
        let _: () = msg_send![popup, setAction: sel!(keySwitchAction:)];
        popup
    }
}

/// A rounded box: the background of a group of settings.
fn make_card(frame: Rect, fill: Id, border: Id, radius: f64) -> Id {
    // SAFETY: creates a custom NSBox on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSBox), alloc];
        let card: Id = msg_send![alloc, initWithFrame: frame];
        let _: () = msg_send![card, setBoxType: BOX_CUSTOM];
        let _: () = msg_send![card, setTitlePosition: NO_TITLE];
        let _: () = msg_send![card, setFillColor: fill];
        let _: () = msg_send![card, setBorderColor: border];
        let _: () = msg_send![card, setBorderWidth: 1.0f64];
        let _: () = msg_send![card, setCornerRadius: radius];
        let _: () = msg_send![card, setContentViewMargins: Size { width: 0.0, height: 0.0 }];
        card
    }
}

fn make_separator(frame: Rect) -> Id {
    // SAFETY: creates a separator NSBox on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSBox), alloc];
        let line: Id = msg_send![alloc, initWithFrame: frame];
        let _: () = msg_send![line, setBoxType: BOX_SEPARATOR];
        line
    }
}

/// A layer-hosting view with a gradient from its top left to its bottom right corner. Returns the view and its layer,
/// whose colours change with the state of KeySwitch.
fn make_gradient(frame: Rect, radius: f64) -> (Id, Id) {
    // SAFETY: creates an NSView that hosts an autoreleased CAGradientLayer, on the main thread.
    unsafe {
        let layer: Id = msg_send![class!(CAGradientLayer), layer];
        let _: () = msg_send![layer, setCornerRadius: radius];
        let _: () = msg_send![layer, setCornerCurve: string("continuous")];
        let _: () = msg_send![layer, setStartPoint: Point { x: 0.0, y: 1.0 }];
        let _: () = msg_send![layer, setEndPoint: Point { x: 1.0, y: 0.0 }];
        let alloc: Id = msg_send![class!(NSView), alloc];
        let view: Id = msg_send![alloc, initWithFrame: frame];
        let _: () = msg_send![view, setLayer: layer];
        let _: () = msg_send![view, setWantsLayer: true];
        let _: Id = msg_send![view, autorelease];
        (view, layer)
    }
}

fn set_gradient(layer: Id, from: Rgba, to: Rgba, border: Option<Rgba>) {
    let colors = [cg(from).cast::<AnyObject>(), cg(to).cast::<AnyObject>()];
    // SAFETY: the array retains both colours; the layer retains the array.
    unsafe {
        let array: Id = msg_send![class!(NSArray), arrayWithObjects: colors.as_ptr(), count: colors.len()];
        let _: () = msg_send![layer, setColors: array];
        if let Some(border) = border {
            let _: () = msg_send![layer, setBorderWidth: 1.0f64];
            let _: () = msg_send![layer, setBorderColor: cg(border)];
        }
    }
}

/// The small uppercase caption above a card.
fn section_title(root: Id, top: f64, text: &str) -> f64 {
    add(root, make_label(rect(PAD + 4.0, top, CARD_WIDTH - 8.0, 14.0), &text.to_uppercase(), 10.5, WEIGHT_SEMIBOLD, Some(secondary_color())));
    top + 19.0
}

/// A card that holds rows of settings, divided by thin lines.
fn rows_card(root: Id, top: f64, rows: usize) -> f64 {
    let height = ROW_HEIGHT * rows.to::<f64>();
    add(root, make_card(rect(PAD, top, CARD_WIDTH, height), label_tint(CARD_FILL), label_tint(CARD_EDGE), 12.0));
    for row in 1..rows {
        add(root, make_separator(rect(PAD + INSET, top + ROW_HEIGHT * row.to::<f64>(), CARD_WIDTH - INSET, 1.0)));
    }
    height
}

/// The name of a row; `control` is the width of what stands at its right.
fn row_label(root: Id, row_top: f64, text: &str, control: f64) {
    add(root, make_label(rect(PAD + INSET, row_top + 10.0, CARD_WIDTH - control - 2.0 * INSET - 8.0, 18.0), text, 13.0, WEIGHT_REGULAR, None));
}

fn control_x(width: f64) -> f64 {
    PAD + CARD_WIDTH - INSET - width
}

pub fn show(services: &Arc<Services>) {
    if is_open() {
        with_ui(|ui| {
            ui.sync_controls();
            // SAFETY: brings existing window to front on main thread.
            unsafe {
                let app: Id = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![app, activateIgnoringOtherApps: true];
                let _: () = msg_send![ui.window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
            }
        });
        return;
    }
    // A window that was closed with its button is still there: build it anew, with fresh settings.
    close();

    objc2::rc::autoreleasepool(|_| {
        let cfg = services.settings.snapshot();
        let lang = UiLang::from_code(&cfg.language);
        let s = strings(lang);
        let awaiting = awaiting_permission();

        // SAFETY: constructs and displays native AppKit NSWindow on the main thread.
        unsafe {
            let t_alloc: Id = msg_send![target_class(), alloc];
            let target: Id = msg_send![t_alloc, init];

            let r_alloc: Id = msg_send![flipped_view_class(), alloc];
            let root: Id = msg_send![r_alloc, initWithFrame: rect(0.0, 0.0, WINDOW_WIDTH, 900.0)];

            // Header: the application icon, its name and what it does.
            let mut y = TITLE_BAR + 4.0;
            let app: Id = msg_send![class!(NSApplication), sharedApplication];
            let icon: Id = msg_send![app, applicationIconImage];
            let icon_view: Id = msg_send![class!(NSImageView), imageViewWithImage: icon];
            let _: () = msg_send![icon_view, setFrame: rect(PAD, y, 38.0, 38.0)];
            let _: () = msg_send![icon_view, setImageScaling: IMAGE_SCALE_PROPORTIONALLY_UP_OR_DOWN];
            add(root, icon_view);
            add(root, make_label(rect(PAD + 48.0, y + 1.0, CARD_WIDTH - 48.0, 20.0), s.app_name, 15.0, WEIGHT_SEMIBOLD, None));
            add(root, make_label(rect(PAD + 48.0, y + 21.0, CARD_WIDTH - 48.0, 16.0), s.subtitle, 11.0, WEIGHT_REGULAR, Some(secondary_color())));
            y += 38.0 + SECTION_GAP;

            // The Accessibility and Input Monitoring permissions, while macOS has not granted them.
            if awaiting {
                let orange: Id = msg_send![class!(NSColor), systemOrangeColor];
                let fill: Id = msg_send![orange, colorWithAlphaComponent: 0.12f64];
                let border: Id = msg_send![orange, colorWithAlphaComponent: 0.35f64];
                add(root, make_card(rect(PAD, y, CARD_WIDTH, 100.0), fill, border, 14.0));
                let warning = symbol("exclamationmark.triangle.fill", "");
                if !warning.is_null() {
                    let image_view: Id = msg_send![class!(NSImageView), imageViewWithImage: warning];
                    let _: () = msg_send![image_view, setFrame: rect(PAD + INSET, y + 13.0, 18.0, 18.0)];
                    let _: () = msg_send![image_view, setContentTintColor: orange];
                    add(root, image_view);
                }
                let text_x = PAD + INSET + 28.0;
                add(root, make_wrapping_label(rect(text_x, y + 12.0, CARD_WIDTH - INSET - 28.0 - INSET, 48.0), s.permission_banner, 12.0, None));
                add(root, make_button(rect(text_x - 6.0, y + 64.0, 280.0, 28.0), s.tray_open_accessibility, TAG_OPEN_ACCESSIBILITY, target));
                y += 100.0 + SECTION_GAP;
            }

            // Status: the current layout in a round badge, whether conversion works, and the switch that turns it off.
            let hero_height = 80.0;
            let (hero, hero_layer) = make_gradient(rect(PAD, y, CARD_WIDTH, hero_height), 18.0);
            add(root, hero);
            let badge_side = 50.0;
            let (badge, badge_layer) = make_gradient(rect(PAD + 15.0, y + 15.0, badge_side, badge_side), badge_side / 2.0);
            let _: () = msg_send![badge_layer, setShadowOpacity: 0.3f32];
            let _: () = msg_send![badge_layer, setShadowRadius: 5.0f64];
            add(root, badge);
            let white: Id = msg_send![class!(NSColor), whiteColor];
            let badge_label = make_label(rect(PAD + 15.0, y + 15.0 + 14.0, badge_side, 22.0), "", 17.0, WEIGHT_BOLD, Some(white));
            let _: () = msg_send![badge_label, setAlignment: ALIGN_CENTER];
            add(root, badge_label);
            let text_x = PAD + 15.0 + badge_side + 14.0;
            add(root, make_label(rect(text_x, y + 17.0, 240.0, 16.0), s.status_caption, 12.0, WEIGHT_MEDIUM, Some(secondary_color())));
            let state_label = make_label(rect(text_x, y + 34.0, 250.0, 30.0), "", 23.0, WEIGHT_SEMIBOLD, None);
            add(root, state_label);
            let enabled_switch = make_switch(rect(PAD + CARD_WIDTH - 16.0 - 42.0, y + 28.0, 42.0, 24.0), TAG_ENABLED, target);
            let _: () = msg_send![enabled_switch, setToolTip: string(s.enabled_label)];
            add(root, enabled_switch);
            y += hero_height + SECTION_GAP + 4.0;

            // General: the shortcut, the interface language, autostart.
            y = section_title(root, y, s.section_general);
            let card_top = y;
            y += rows_card(root, card_top, 4);

            row_label(root, card_top, s.trigger_label, CONTROL_WIDTH);
            let triggers = trigger_choices(lang);
            let trig_titles: Vec<&str> = triggers.iter().map(|(_, label)| *label).collect();
            let trigger_popup = make_popup(rect(control_x(CONTROL_WIDTH), card_top + 6.0, CONTROL_WIDTH, 26.0), &trig_titles, TAG_TRIGGER, target);
            add(root, trigger_popup);

            let row = card_top + ROW_HEIGHT;
            row_label(root, row, s.custom_hotkey_label, CONTROL_WIDTH);
            let apply_width = 108.0;
            let field_width = CONTROL_WIDTH - apply_width - 6.0;
            let hk_alloc: Id = msg_send![class!(NSTextField), alloc];
            let hotkey_field: Id = msg_send![hk_alloc, initWithFrame: rect(control_x(CONTROL_WIDTH) + 3.0, row + 8.0, field_width - 3.0, 22.0)];
            let _: () = msg_send![hotkey_field, setBezelStyle: TEXT_FIELD_ROUNDED_BEZEL];
            let _: () = msg_send![hotkey_field, setPlaceholderString: string(s.custom_hotkey_placeholder)];
            let _: () = msg_send![hotkey_field, setFont: font(12.0, WEIGHT_REGULAR)];
            add(root, hotkey_field);
            let hotkey_apply_btn = make_button(rect(control_x(apply_width) + 4.0, row + 5.0, apply_width, 28.0), s.apply_button, TAG_APPLY_HOTKEY, target);
            add(root, hotkey_apply_btn);

            let row = card_top + 2.0 * ROW_HEIGHT;
            row_label(root, row, s.language_label, CONTROL_WIDTH);
            let lang_titles: Vec<&str> = LANGUAGE_CHOICES.iter().map(|(_, label)| *label).collect();
            let lang_popup = make_popup(rect(control_x(CONTROL_WIDTH), row + 6.0, CONTROL_WIDTH, 26.0), &lang_titles, TAG_LANGUAGE, target);
            add(root, lang_popup);

            let row = card_top + 3.0 * ROW_HEIGHT;
            row_label(root, row, s.autostart_label, 42.0);
            let autostart_switch = make_switch(rect(control_x(42.0), row + 7.0, 42.0, 24.0), TAG_AUTOSTART, target);
            add(root, autostart_switch);
            y += SECTION_GAP + 4.0;

            // Excluded applications.
            y = section_title(root, y, s.exclusions_label);
            let card_top = y;
            let card_height = 184.0;
            add(root, make_card(rect(PAD, card_top, CARD_WIDTH, card_height), label_tint(CARD_FILL), label_tint(CARD_EDGE), 12.0));
            let inner_x = PAD + INSET;
            let inner_width = CARD_WIDTH - 2.0 * INSET;
            add(root, make_label(rect(inner_x, card_top + 12.0, inner_width, 16.0), s.exclusions_hint, 11.5, WEIGHT_REGULAR, Some(secondary_color())));

            let installed = MacApplicationCatalog::default().installed();
            let mut catalog_items: Vec<(String, String)> = Vec::new();
            let mut picker_titles: Vec<String> = vec![s.app_picker_placeholder.to_owned()];
            for app_item in installed {
                picker_titles.push(format!("{} ({})", app_item.name, app_item.identifier));
                catalog_items.push((app_item.identifier, app_item.name));
            }
            let picker_refs: Vec<&str> = picker_titles.iter().map(String::as_str).collect();
            let add_width = 88.0;
            let app_picker = make_popup(rect(inner_x, card_top + 36.0, inner_width - add_width - 8.0, 26.0), &picker_refs, 0, target);
            add(root, app_picker);
            add(root, make_button(rect(inner_x + inner_width - add_width + 4.0, card_top + 35.0, add_width, 28.0), s.add_button, TAG_ADD_APP, target));

            let text_top = card_top + 72.0;
            let text_height = 64.0;
            let text_bg: Id = msg_send![class!(NSColor), textBackgroundColor];
            add(root, make_card(rect(inner_x, text_top, inner_width, text_height), text_bg, label_tint(FIELD_EDGE), 8.0));
            let scroll_alloc: Id = msg_send![class!(NSScrollView), alloc];
            let scroll: Id = msg_send![scroll_alloc, initWithFrame: rect(inner_x + 2.0, text_top + 2.0, inner_width - 4.0, text_height - 4.0)];
            let _: () = msg_send![scroll, setHasVerticalScroller: true];
            let _: () = msg_send![scroll, setAutohidesScrollers: true];
            let _: () = msg_send![scroll, setBorderType: NO_BORDER];
            let _: () = msg_send![scroll, setDrawsBackground: false];
            let tv_alloc: Id = msg_send![class!(NSTextView), alloc];
            let exclusions_text: Id = msg_send![tv_alloc, initWithFrame: rect(0.0, 0.0, inner_width - 4.0, text_height - 4.0)];
            let _: () = msg_send![exclusions_text, setAutoresizingMask: VIEW_WIDTH_SIZABLE];
            let _: () = msg_send![exclusions_text, setDrawsBackground: false];
            let _: () = msg_send![exclusions_text, setRichText: false];
            let _: () = msg_send![exclusions_text, setFont: font(12.0, WEIGHT_REGULAR)];
            let _: () = msg_send![exclusions_text, setTextContainerInset: Size { width: 4.0, height: 4.0 }];
            // Bundle identifiers are typed exactly: no smart quotes, dashes or corrections.
            let _: () = msg_send![exclusions_text, setAutomaticQuoteSubstitutionEnabled: false];
            let _: () = msg_send![exclusions_text, setAutomaticDashSubstitutionEnabled: false];
            let _: () = msg_send![exclusions_text, setAutomaticTextReplacementEnabled: false];
            let _: () = msg_send![exclusions_text, setAutomaticSpellingCorrectionEnabled: false];
            let _: () = msg_send![exclusions_text, setContinuousSpellCheckingEnabled: false];
            let _: () = msg_send![scroll, setDocumentView: exclusions_text];
            add(root, scroll);
            let save_width = 190.0;
            add(root, make_button(rect(inner_x + inner_width - save_width + 4.0, card_top + 143.0, save_width, 28.0), s.save_exclusions_button, TAG_SAVE_EXCLUSIONS, target));
            y = card_top + card_height + SECTION_GAP + 4.0;

            // Updates, checked only on demand.
            y = section_title(root, y, s.updates_label);
            let card_top = y;
            let card_height = 124.0;
            add(root, make_card(rect(PAD, card_top, CARD_WIDTH, card_height), label_tint(CARD_FILL), label_tint(CARD_EDGE), 12.0));
            // Two lines, for an error to be read; the whole of a longer one in its tooltip, and selectable to be copied.
            let update_status_label = make_wrapping_label(rect(inner_x, card_top + 10.0, inner_width, 34.0), s.update_idle, 13.0, None);
            let _: () = msg_send![update_status_label, setFont: font(13.0, WEIGHT_MEDIUM)];
            let _: () = msg_send![update_status_label, setSelectable: true];
            let status_cell: Id = msg_send![update_status_label, cell];
            let _: () = msg_send![status_cell, setTruncatesLastVisibleLine: true];
            add(root, update_status_label);
            add(root, make_wrapping_label(rect(inner_x, card_top + 48.0, inner_width, 30.0), s.updates_privacy_note, 11.0, Some(secondary_color())));
            let update_check_btn = make_button(rect(inner_x - 6.0, card_top + 84.0, 210.0, 28.0), s.check_updates_button, TAG_CHECK_UPDATES, target);
            add(root, update_check_btn);
            let update_install_btn = make_button(rect(inner_x + 206.0, card_top + 84.0, 216.0, 28.0), s.install_update_button, TAG_INSTALL_UPDATE, target);
            let _: () = msg_send![update_install_btn, setBezelColor: srgb(VIOLET)];
            let _: () = msg_send![update_install_btn, setHidden: true];
            add(root, update_install_btn);
            y = card_top + card_height + 10.0;

            // Footer: what was just saved, the version, and Quit.
            let status_label = make_label(rect(PAD + 4.0, y + 7.0, 230.0, 16.0), "", 11.5, WEIGHT_REGULAR, Some(secondary_color()));
            add(root, status_label);
            let version_text = format!("{} {VERSION}", s.version_prefix.to_lowercase());
            let version_label = make_label(rect(PAD + CARD_WIDTH - 32.0 - 160.0, y + 7.0, 156.0, 16.0), &version_text, 11.0, WEIGHT_REGULAR, Some(tertiary_color()));
            let _: () = msg_send![version_label, setAlignment: ALIGN_RIGHT];
            add(root, version_label);
            add(root, make_icon_button(rect(PAD + CARD_WIDTH - 28.0, y + 1.0, 28.0, 28.0), "power", s.quit_button, TAG_QUIT, target));
            y += 30.0 + 12.0;

            let _: () = msg_send![root, setFrameSize: Size { width: WINDOW_WIDTH, height: y }];

            let w_alloc: Id = msg_send![class!(NSWindow), alloc];
            let window: Id = msg_send![
                w_alloc,
                initWithContentRect: rect(200.0, 200.0, WINDOW_WIDTH, y),
                styleMask: STYLE_TITLED_CLOSABLE_MINIATURIZABLE | STYLE_FULL_SIZE_CONTENT_VIEW,
                backing: BUFFERED,
                defer: false
            ];
            let _: () = msg_send![window, setReleasedWhenClosed: false];
            let _: () = msg_send![window, setTitle: string(s.window_title)];
            let _: () = msg_send![window, setTitlebarAppearsTransparent: true];
            let _: () = msg_send![window, setTitleVisibility: TITLE_HIDDEN];
            let _: () = msg_send![window, setMovableByWindowBackground: true];
            let _: () = msg_send![window, setContentView: root];
            let _: () = msg_send![root, release];
            let _: () = msg_send![window, center];

            let ui = Ui {
                services: Arc::clone(services),
                window,
                target,
                lang_popup,
                trigger_popup,
                hotkey_field,
                hotkey_apply_btn,
                autostart_switch,
                enabled_switch,
                app_picker,
                catalog_items,
                exclusions_text,
                update_status_label,
                update_check_btn,
                update_install_btn,
                status_label,
                hero_layer,
                badge_layer,
                badge_label,
                state_label,
                current_lang: lang,
                built_awaiting: awaiting,
            };
            ui.sync_controls();
            let snap = services.updates.snapshot();
            ui.apply_update_snapshot(&snap);

            UI.with(|slot| *slot.borrow_mut() = Some(ui));

            let _: () = msg_send![app, activateIgnoringOtherApps: true];
            let _: () = msg_send![window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
        }
    });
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
        let excl_joined = cfg.excluded_applications.join("\n");
        let waiting = awaiting_permission();
        let (badge, hero, state) = if waiting {
            (BADGE_WAITING, HERO_WAITING, s.status_waiting)
        } else if engine.enabled {
            (BADGE_ON, HERO_ON, s.status_on)
        } else {
            (BADGE_OFF, HERO_OFF, s.status_off)
        };
        let layout = layout_label_for(engine.current_group, &engine.layout_codes);

        set_gradient(self.hero_layer, hero[0], hero[1], Some(hero[2]));
        set_gradient(self.badge_layer, badge[0], badge[1], None);
        // SAFETY: updates owned AppKit controls on the main thread.
        unsafe {
            let shadow = cg(badge[1]);
            let _: () = msg_send![self.badge_layer, setShadowColor: shadow];
            let _: () = msg_send![self.badge_label, setStringValue: string(layout)];
            let _: () = msg_send![self.state_label, setStringValue: string(state)];
            let _: () = msg_send![self.lang_popup, selectItemAtIndex: lang_idx.bits::<isize>()];
            let _: () = msg_send![self.trigger_popup, selectItemAtIndex: trig_idx.bits::<isize>()];
            let _: () = msg_send![self.hotkey_field, setStringValue: string(&cfg.convert_hotkey)];
            let _: () = msg_send![self.hotkey_field, setEnabled: is_custom];
            let _: () = msg_send![self.hotkey_apply_btn, setEnabled: is_custom];
            let _: () = msg_send![self.enabled_switch, setState: isize::from(engine.enabled)];
            let _: () = msg_send![self.enabled_switch, setEnabled: !waiting];
            let _: () = msg_send![self.autostart_switch, setState: isize::from(cfg.autostart)];
            let _: () = msg_send![self.exclusions_text, setString: string(&excl_joined)];
        }
    }

    fn apply_update_snapshot(&self, snapshot: &UpdateSnapshot) {
        let view = update_view(snapshot, self.current_lang, true);
        // SAFETY: updates update controls on main thread.
        unsafe {
            let _: () = msg_send![self.update_status_label, setStringValue: string(&view.status_text)];
            let _: () = msg_send![self.update_status_label, setToolTip: string(&view.status_text)];
            let _: () = msg_send![self.update_check_btn, setEnabled: view.check_enabled];
            let _: () = msg_send![self.update_install_btn, setHidden: !view.show_install];
            let _: () = msg_send![self.update_install_btn, setEnabled: view.install_enabled];
        }
    }

    fn set_status(&self, text: &str) {
        // SAFETY: sets label text on main thread.
        unsafe {
            let _: () = msg_send![self.status_label, setStringValue: string(text)];
        }
    }

    fn handle_action(&mut self, tag: isize) {
        let s = strings(self.current_lang);
        match tag {
            TAG_LANGUAGE => {
                // SAFETY: reads selected popup index on main thread.
                let idx: isize = unsafe { msg_send![self.lang_popup, indexOfSelectedItem] };
                if let Some((code, _)) = usize::try_from(idx).ok().and_then(|i| LANGUAGE_CHOICES.get(i)) {
                    let code = (*code).to_owned();
                    let _ = self.services.settings.update(|cfg| cfg.language = code);
                }
            }
            TAG_TRIGGER => {
                // SAFETY: reads selected trigger index on main thread.
                let idx: isize = unsafe { msg_send![self.trigger_popup, indexOfSelectedItem] };
                let list = trigger_choices(self.current_lang);
                if let Some((code, _)) = usize::try_from(idx).ok().and_then(|i| list.get(i)) {
                    let code = (*code).to_owned();
                    let _ = self.services.settings.update(|cfg| cfg.convert_mode = code);
                    self.sync_controls();
                    self.set_status(s.saved_status);
                }
            }
            TAG_APPLY_HOTKEY => {
                // SAFETY: reads NSTextField string on main thread.
                let raw = unsafe {
                    let val: Id = msg_send![self.hotkey_field, stringValue];
                    text_of(val)
                };
                match Hotkey::validate(&raw, &key_name_exists) {
                    Ok(_) => {
                        let _ = self.services.settings.update(|cfg| {
                            MODE_CUSTOM.clone_into(&mut cfg.convert_mode);
                            raw.trim().clone_into(&mut cfg.convert_hotkey);
                        });
                        self.set_status(s.saved_status);
                    }
                    Err(problem) => self.set_status(hotkey_problem_text(self.current_lang, problem)),
                }
            }
            TAG_ENABLED => {
                // SAFETY: reads switch state on main thread.
                let state: isize = unsafe { msg_send![self.enabled_switch, state] };
                self.services.engine.set_enabled(state != 0);
                self.sync_controls();
                self.set_status(s.saved_status);
            }
            TAG_AUTOSTART => {
                // SAFETY: reads switch state on main thread.
                let state: isize = unsafe { msg_send![self.autostart_switch, state] };
                let on = state != 0;
                match sync_autostart(on) {
                    Ok(()) => {
                        let _ = self.services.settings.update(|cfg| cfg.autostart = on);
                        self.set_status(s.saved_status);
                    }
                    Err(err) => {
                        self.set_status(&err);
                        self.sync_controls();
                    }
                }
            }
            TAG_ADD_APP => {
                // SAFETY: reads app picker selection on main thread.
                let idx: isize = unsafe { msg_send![self.app_picker, indexOfSelectedItem] };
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
                    self.set_status(s.saved_status);
                }
            }
            TAG_SAVE_EXCLUSIONS => {
                // SAFETY: reads NSTextView string on main thread.
                let raw = unsafe {
                    let val: Id = msg_send![self.exclusions_text, string];
                    text_of(val)
                };
                let apps: Vec<String> = raw.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect();
                let _ = self.services.settings.update(|cfg| cfg.excluded_applications = apps);
                self.sync_controls();
                self.set_status(s.saved_status);
            }
            TAG_CHECK_UPDATES => {
                self.services.updates.check(false, false);
            }
            TAG_INSTALL_UPDATE => {
                self.services.updates.install_available();
            }
            TAG_OPEN_ACCESSIBILITY => {
                open_permission_settings();
            }
            TAG_QUIT => {
                let _ = &self.target;
                quit();
            }
            _ => {}
        }
    }
}
