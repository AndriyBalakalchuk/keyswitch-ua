//! Clean, compact single-window AppKit Settings UI for KeySwitch UA (macOS).
//!
//! Includes only: interface language (UK/EN), conversion trigger/hotkey, autostart,
//! excluded applications, and explicit manual update check/install.
#![cfg_attr(target_os = "macos", expect(unsafe_code, reason = "calls into the macOS system libraries"))]

use std::cell::RefCell;
use std::sync::Arc;

use ks_cast::To as _;
use ks_config::constants::MODE_CUSTOM;
use ks_engine::Hotkey;
use ks_ui::i18n::{LANGUAGE_CHOICES, UiLang, hotkey_problem_text, strings, trigger_choices};
use ks_ui::update_view::update_view;
use ks_updates::UpdateSnapshot;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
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

#[must_use]
pub fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect { origin: Point { x, y }, size: Size { width, height } }
}

const WINDOW_WIDTH: f64 = 520.0;
const WINDOW_HEIGHT: f64 = 580.0;
const STYLE_TITLED_CLOSABLE_MINIATURIZABLE: u64 = 1 | 2 | 4;
const BUFFERED: u64 = 2;
const BUTTON_TYPE_SWITCH: u64 = 3;
const BEZEL_ROUNDED: u64 = 1;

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
    autostart_check: Id,
    enabled_check: Id,
    app_picker: Id,
    catalog_items: Vec<(String, String)>,
    exclusions_text: Id,
    update_status_label: Id,
    update_check_btn: Id,
    update_install_btn: Id,
    status_label: Id,
    current_lang: UiLang,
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
        let lang = UiLang::from_code(&cfg.language);
        if lang != ui.current_lang {
            return true;
        }
        ui.sync_controls();
        false
    });
    if needs_rebuild == Some(true) {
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

extern "C-unwind" fn action_fired(_this: &AnyObject, _selector: Sel, sender: *mut AnyObject) {
    // SAFETY: sender is the NSControl passed by AppKit during this callback.
    let tag: isize = unsafe { msg_send![sender, tag] };
    run_on_main(Box::new(move || {
        with_ui(|ui| ui.handle_action(tag));
    }));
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

fn make_label(frame: Rect, text: &str, bold: bool, size: f64) -> Id {
    // SAFETY: creates an NSTextField configured as a static label on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSTextField), alloc];
        let label: Id = msg_send![alloc, initWithFrame: frame];
        let _: () = msg_send![label, setStringValue: string(text)];
        let _: () = msg_send![label, setBezeled: false];
        let _: () = msg_send![label, setDrawsBackground: false];
        let _: () = msg_send![label, setEditable: false];
        let _: () = msg_send![label, setSelectable: false];
        let font: Id = if bold {
            msg_send![class!(NSFont), boldSystemFontOfSize: size]
        } else {
            msg_send![class!(NSFont), systemFontOfSize: size]
        };
        let _: () = msg_send![label, setFont: font];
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

fn make_checkbox(frame: Rect, title: &str, tag: isize, target: Id) -> Id {
    // SAFETY: creates a checkbox NSButton on the main thread.
    unsafe {
        let alloc: Id = msg_send![class!(NSButton), alloc];
        let btn: Id = msg_send![alloc, initWithFrame: frame];
        let _: () = msg_send![btn, setButtonType: BUTTON_TYPE_SWITCH];
        let _: () = msg_send![btn, setTitle: string(title)];
        let _: () = msg_send![btn, setTag: tag];
        let _: () = msg_send![btn, setTarget: target];
        let _: () = msg_send![btn, setAction: sel!(keySwitchAction:)];
        btn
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

    objc2::rc::autoreleasepool(|_| {
        let cfg = services.settings.snapshot();
        let lang = UiLang::from_code(&cfg.language);
        let s = strings(lang);
        let cls = target_class();

        // SAFETY: constructs and displays native AppKit NSWindow on the main thread.
        unsafe {
            let t_alloc: Id = msg_send![cls, alloc];
            let target: Id = msg_send![t_alloc, init];

            let w_alloc: Id = msg_send![class!(NSWindow), alloc];
            let window: Id = msg_send![
                w_alloc,
                initWithContentRect: rect(200.0, 200.0, WINDOW_WIDTH, WINDOW_HEIGHT),
                styleMask: STYLE_TITLED_CLOSABLE_MINIATURIZABLE,
                backing: BUFFERED,
                defer: false
            ];
            let _: () = msg_send![window, setReleasedWhenClosed: false];
            let _: () = msg_send![window, setTitle: string(s.window_title)];
            let _: () = msg_send![window, center];
            let content: Id = msg_send![window, contentView];

            let mut y = WINDOW_HEIGHT - 38.0;
            let title = make_label(rect(20.0, y, WINDOW_WIDTH - 40.0, 24.0), s.app_name, true, 16.0);
            let _: () = msg_send![content, addSubview: title];
            y -= 20.0;
            let subtitle = make_label(rect(20.0, y, WINDOW_WIDTH - 40.0, 18.0), s.subtitle, false, 11.5);
            let _: () = msg_send![content, addSubview: subtitle];

            if awaiting_permission() {
                y -= 40.0;
                let perm = make_label(rect(20.0, y + 12.0, WINDOW_WIDTH - 40.0, 28.0), s.permission_banner, true, 11.5);
                let _: () = msg_send![content, addSubview: perm];
                y -= 24.0;
                let perm_btn = make_button(rect(20.0, y, 280.0, 26.0), s.tray_open_accessibility, TAG_OPEN_ACCESSIBILITY, target);
                let _: () = msg_send![content, addSubview: perm_btn];
            }

            // Language row
            y -= 38.0;
            let lang_lbl = make_label(rect(20.0, y + 3.0, 200.0, 20.0), s.language_label, true, 12.5);
            let _: () = msg_send![content, addSubview: lang_lbl];
            let lang_titles: Vec<&str> = LANGUAGE_CHOICES.iter().map(|(_, label)| *label).collect();
            let lang_popup = make_popup(rect(225.0, y, 275.0, 26.0), &lang_titles, TAG_LANGUAGE, target);
            let _: () = msg_send![content, addSubview: lang_popup];

            // Trigger mode row
            y -= 36.0;
            let trig_lbl = make_label(rect(20.0, y + 3.0, 200.0, 20.0), s.trigger_label, true, 12.5);
            let _: () = msg_send![content, addSubview: trig_lbl];
            let triggers = trigger_choices(lang);
            let trig_titles: Vec<&str> = triggers.iter().map(|(_, label)| *label).collect();
            let trigger_popup = make_popup(rect(225.0, y, 275.0, 26.0), &trig_titles, TAG_TRIGGER, target);
            let _: () = msg_send![content, addSubview: trigger_popup];

            // Custom hotkey row
            y -= 34.0;
            let hk_lbl = make_label(rect(20.0, y + 3.0, 200.0, 20.0), s.custom_hotkey_label, false, 12.0);
            let _: () = msg_send![content, addSubview: hk_lbl];
            let hk_alloc: Id = msg_send![class!(NSTextField), alloc];
            let hotkey_field: Id = msg_send![hk_alloc, initWithFrame: rect(225.0, y, 175.0, 24.0)];
            let _: () = msg_send![hotkey_field, setPlaceholderString: string(s.custom_hotkey_placeholder)];
            let _: () = msg_send![content, addSubview: hotkey_field];
            let hotkey_apply_btn = make_button(rect(408.0, y - 2.0, 92.0, 28.0), s.apply_button, TAG_APPLY_HOTKEY, target);
            let _: () = msg_send![content, addSubview: hotkey_apply_btn];

            // Checkboxes: Enabled + Autostart
            y -= 34.0;
            let enabled_check = make_checkbox(rect(20.0, y, 220.0, 22.0), s.enabled_label, TAG_ENABLED, target);
            let _: () = msg_send![content, addSubview: enabled_check];
            let autostart_check = make_checkbox(rect(240.0, y, 260.0, 22.0), s.autostart_label, TAG_AUTOSTART, target);
            let _: () = msg_send![content, addSubview: autostart_check];

            // Exclusions section
            y -= 34.0;
            let ex_lbl = make_label(rect(20.0, y, WINDOW_WIDTH - 40.0, 20.0), s.exclusions_label, true, 12.5);
            let _: () = msg_send![content, addSubview: ex_lbl];
            y -= 18.0;
            let ex_hint = make_label(rect(20.0, y, WINDOW_WIDTH - 40.0, 18.0), s.exclusions_hint, false, 11.0);
            let _: () = msg_send![content, addSubview: ex_hint];

            y -= 32.0;
            let installed = MacApplicationCatalog::default().installed();
            let mut catalog_items: Vec<(String, String)> = Vec::new();
            let mut picker_titles: Vec<String> = vec![s.app_picker_placeholder.to_owned()];
            for app_item in installed {
                picker_titles.push(format!("{} ({})", app_item.name, app_item.identifier));
                catalog_items.push((app_item.identifier, app_item.name));
            }
            let picker_refs: Vec<&str> = picker_titles.iter().map(String::as_str).collect();
            let app_picker = make_popup(rect(20.0, y, 370.0, 26.0), &picker_refs, 0, target);
            let _: () = msg_send![content, addSubview: app_picker];
            let add_btn = make_button(rect(398.0, y - 1.0, 102.0, 28.0), s.add_button, TAG_ADD_APP, target);
            let _: () = msg_send![content, addSubview: add_btn];

            y -= 92.0;
            let scroll_alloc: Id = msg_send![class!(NSScrollView), alloc];
            let scroll: Id = msg_send![scroll_alloc, initWithFrame: rect(20.0, y, WINDOW_WIDTH - 40.0, 84.0)];
            let _: () = msg_send![scroll, setHasVerticalScroller: true];
            let _: () = msg_send![scroll, setBorderType: 2isize];
            let tv_alloc: Id = msg_send![class!(NSTextView), alloc];
            let exclusions_text: Id = msg_send![tv_alloc, initWithFrame: rect(0.0, 0.0, WINDOW_WIDTH - 56.0, 80.0)];
            let _: () = msg_send![scroll, setDocumentView: exclusions_text];
            let _: () = msg_send![content, addSubview: scroll];

            y -= 32.0;
            let save_ex_btn = make_button(rect(20.0, y, 190.0, 28.0), s.save_exclusions_button, TAG_SAVE_EXCLUSIONS, target);
            let _: () = msg_send![content, addSubview: save_ex_btn];

            // Updates section (manual-only)
            y -= 36.0;
            let upd_title = format!("{} ({} {VERSION})", s.updates_label, s.version_prefix);
            let upd_lbl = make_label(rect(20.0, y, WINDOW_WIDTH - 40.0, 20.0), &upd_title, true, 12.5);
            let _: () = msg_send![content, addSubview: upd_lbl];
            y -= 18.0;
            let priv_lbl = make_label(rect(20.0, y, WINDOW_WIDTH - 40.0, 18.0), s.updates_privacy_note, false, 10.5);
            let _: () = msg_send![content, addSubview: priv_lbl];
            y -= 24.0;
            let update_status_label = make_label(rect(20.0, y, WINDOW_WIDTH - 40.0, 20.0), s.update_idle, false, 12.0);
            let _: () = msg_send![content, addSubview: update_status_label];
            y -= 32.0;
            let update_check_btn = make_button(rect(20.0, y, 210.0, 28.0), s.check_updates_button, TAG_CHECK_UPDATES, target);
            let _: () = msg_send![content, addSubview: update_check_btn];
            let update_install_btn = make_button(rect(240.0, y, 220.0, 28.0), s.install_update_button, TAG_INSTALL_UPDATE, target);
            let _: () = msg_send![update_install_btn, setHidden: true];
            let _: () = msg_send![content, addSubview: update_install_btn];

            // Footer
            let status_label = make_label(rect(20.0, 16.0, 320.0, 20.0), "", false, 11.5);
            let _: () = msg_send![content, addSubview: status_label];
            let quit_btn = make_button(rect(WINDOW_WIDTH - 170.0, 12.0, 150.0, 28.0), s.quit_button, TAG_QUIT, target);
            let _: () = msg_send![content, addSubview: quit_btn];

            let ui = Ui {
                services: Arc::clone(services),
                window,
                target,
                lang_popup,
                trigger_popup,
                hotkey_field,
                hotkey_apply_btn,
                autostart_check,
                enabled_check,
                app_picker,
                catalog_items,
                exclusions_text,
                update_status_label,
                update_check_btn,
                update_install_btn,
                status_label,
                current_lang: lang,
            };
            ui.sync_controls();
            let snap = services.updates.snapshot();
            ui.apply_update_snapshot(&snap);

            UI.with(|slot| *slot.borrow_mut() = Some(ui));

            let app: Id = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
            let _: () = msg_send![window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
        }
    });
}

impl Ui {
    fn sync_controls(&self) {
        let cfg = self.services.settings.snapshot();
        let lang_idx = LANGUAGE_CHOICES.iter().position(|(code, _)| *code == cfg.language).unwrap_or(0);
        let trig_list = trigger_choices(self.current_lang);
        let trig_idx = trig_list.iter().position(|(code, _)| *code == cfg.convert_mode).unwrap_or(0);
        let is_custom = cfg.convert_mode == MODE_CUSTOM;
        let excl_joined = cfg.excluded_applications.join("\n");

        // SAFETY: updates owned AppKit controls on the main thread.
        unsafe {
            let _: () = msg_send![self.lang_popup, selectItemAtIndex: lang_idx.bits::<isize>()];
            let _: () = msg_send![self.trigger_popup, selectItemAtIndex: trig_idx.bits::<isize>()];
            let _: () = msg_send![self.hotkey_field, setStringValue: string(&cfg.convert_hotkey)];
            let _: () = msg_send![self.hotkey_field, setEnabled: is_custom];
            let _: () = msg_send![self.hotkey_apply_btn, setEnabled: is_custom];
            let _: () = msg_send![self.enabled_check, setState: isize::from(cfg.enabled)];
            let _: () = msg_send![self.autostart_check, setState: isize::from(cfg.autostart)];
            let _: () = msg_send![self.exclusions_text, setString: string(&excl_joined)];
        }
    }

    fn apply_update_snapshot(&self, snapshot: &UpdateSnapshot) {
        let view = update_view(snapshot, self.current_lang, true);
        // SAFETY: updates update controls on main thread.
        unsafe {
            let _: () = msg_send![self.update_status_label, setStringValue: string(&view.status_text)];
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
                // SAFETY: reads checkbox state on main thread.
                let state: isize = unsafe { msg_send![self.enabled_check, state] };
                self.services.engine.set_enabled(state != 0);
                self.set_status(s.saved_status);
            }
            TAG_AUTOSTART => {
                // SAFETY: reads checkbox state on main thread.
                let state: isize = unsafe { msg_send![self.autostart_check, state] };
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
                    let _ = self.services.settings.update(|cfg| cfg.excluded_applications.push(ident));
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
        let _ = awaiting_permission();
    }
}
