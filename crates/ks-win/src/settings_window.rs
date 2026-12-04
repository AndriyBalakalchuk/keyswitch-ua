//! Clean, compact single-window Win32 Settings UI for KeySwitch UA (Windows).
#![cfg_attr(windows, expect(unsafe_code, reason = "calls into Win32"))]

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Arc;

use ks_cast::To as _;
use ks_config::constants::MODE_CUSTOM;
use ks_engine::Hotkey;
use ks_ui::i18n::{LANGUAGE_CHOICES, UiLang, hotkey_problem_text, strings, trigger_choices};
use ks_ui::update_view::update_view;
use ks_updates::UpdateSnapshot;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOW, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DeleteObject, HFONT, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    CBS_DROPDOWNLIST, CreateWindowExW, DefWindowProcW, DestroyWindow, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE,
    GetWindowTextLengthW, GetWindowTextW, RegisterClassW, SW_HIDE, SW_SHOW, SendMessageW, SetForegroundWindow,
    SetWindowTextW, ShowWindow, WM_CLOSE, WM_COMMAND, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::desktop_app::{Services, quit, sync_autostart};
use crate::windows_app::VERSION;
use crate::windows_backend::key_name_exists;
use crate::windows_native::wide;
use crate::windows_system::WindowsApplicationCatalog;

const SETTINGS_CLASS: &str = "KeySwitchUASettingsWindow";
const WINDOW_W: i32 = 520;
const WINDOW_H: i32 = 580;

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

const BN_CLICKED: u32 = 0;
const CBN_SELCHANGE: u32 = 1;
const BST_CHECKED: usize = 1;

struct Ui {
    services: Arc<Services>,
    hwnd: HWND,
    font: HFONT,
    lang_combo: HWND,
    trigger_combo: HWND,
    hotkey_edit: HWND,
    hotkey_apply: HWND,
    enabled_check: HWND,
    autostart_check: HWND,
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
}

fn with_ui<T>(action: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(action)))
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

fn make_control(parent: HWND, font: HFONT, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: i32) -> HWND {
    let cls = wide(class);
    let txt = wide(text);
    // SAFETY: creates a child Win32 control inside owned parent window.
    unsafe {
        let hinst = GetModuleHandleW(null());
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            parent,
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

pub fn close() {
    let ui = UI.with(|slot| slot.borrow_mut().take());
    if let Some(ui) = ui {
        // SAFETY: destroys owned Win32 window and font on UI thread.
        unsafe {
            DestroyWindow(ui.hwnd);
            if !ui.font.is_null() {
                DeleteObject(ui.font);
            }
        }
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

unsafe extern "system" fn settings_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        // SAFETY: hides settings window to keep app running in tray.
        unsafe { ShowWindow(hwnd, SW_HIDE) };
        return 0;
    }
    if msg == WM_COMMAND {
        let id = (wparam & 0xFFFF).low::<i32>();
        let code = ((wparam >> 16) & 0xFFFF).low::<u32>();
        with_ui(|ui| ui.handle_command(id, code));
        return 0;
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

    // SAFETY: registers class, builds Win32 window and child controls on UI thread.
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls = wide(SETTINGS_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinst,
            hbrBackground: (COLOR_WINDOW + 1).to::<usize>().pointer_mut::<core::ffi::c_void>(),
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&raw const wc);

        let title = wide(s.window_title);
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
            200,
            160,
            WINDOW_W,
            WINDOW_H,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let face = wide("Segoe UI");
        let font = CreateFontW(
            -14,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET.to::<u32>(),
            OUT_DEFAULT_PRECIS.to::<u32>(),
            CLIP_DEFAULT_PRECIS.to::<u32>(),
            CLEARTYPE_QUALITY.to::<u32>(),
            DEFAULT_PITCH.to::<u32>(),
            face.as_ptr(),
        );

        let mut y = 16;
        make_control(hwnd, font, "STATIC", s.subtitle, 0, 16, y, 470, 22, 0);

        // Language
        y += 32;
        make_control(hwnd, font, "STATIC", s.language_label, 0, 16, y + 4, 190, 22, 0);
        let lang_combo = make_control(hwnd, font, "COMBOBOX", "", CBS_DROPDOWNLIST.bits::<u32>() | WS_TABSTOP, 215, y, 270, 140, ID_LANG);
        for (_, label) in LANGUAGE_CHOICES {
            let w = wide(label);
            SendMessageW(lang_combo, CB_ADDSTRING, 0, w.as_ptr().to::<usize>().bits::<isize>());
        }

        // Trigger mode
        y += 36;
        make_control(hwnd, font, "STATIC", s.trigger_label, 0, 16, y + 4, 190, 22, 0);
        let trigger_combo = make_control(hwnd, font, "COMBOBOX", "", CBS_DROPDOWNLIST.bits::<u32>() | WS_TABSTOP, 215, y, 270, 180, ID_TRIGGER);
        for (_, label) in trigger_choices(lang) {
            let w = wide(label);
            SendMessageW(trigger_combo, CB_ADDSTRING, 0, w.as_ptr().to::<usize>().bits::<isize>());
        }

        // Custom hotkey
        y += 36;
        make_control(hwnd, font, "STATIC", s.custom_hotkey_label, 0, 16, y + 4, 190, 22, 0);
        let hotkey_edit = make_control(hwnd, font, "EDIT", "", WS_BORDER | ES_AUTOHSCROLL.bits::<u32>() | WS_TABSTOP, 215, y, 175, 24, ID_HOTKEY_EDIT);
        let hotkey_apply = make_control(hwnd, font, "BUTTON", s.apply_button, BS_PUSHBUTTON.bits::<u32>() | WS_TABSTOP, 398, y - 1, 87, 26, ID_HOTKEY_APPLY);

        // Checkboxes
        y += 36;
        let enabled_check = make_control(hwnd, font, "BUTTON", s.enabled_label, BS_AUTOCHECKBOX.bits::<u32>() | WS_TABSTOP, 16, y, 200, 22, ID_ENABLED);
        let autostart_check = make_control(hwnd, font, "BUTTON", s.autostart_label, BS_AUTOCHECKBOX.bits::<u32>() | WS_TABSTOP, 220, y, 265, 22, ID_AUTOSTART);

        // Exclusions
        y += 36;
        make_control(hwnd, font, "STATIC", s.exclusions_label, 0, 16, y, 470, 20, 0);
        y += 20;
        make_control(hwnd, font, "STATIC", s.exclusions_hint, 0, 16, y, 470, 18, 0);
        y += 24;
        let app_picker = make_control(hwnd, font, "COMBOBOX", "", CBS_DROPDOWNLIST.bits::<u32>() | WS_TABSTOP | WS_VSCROLL, 16, y, 365, 200, ID_APP_PICKER);
        let placeholder = wide(s.app_picker_placeholder);
        SendMessageW(app_picker, CB_ADDSTRING, 0, placeholder.as_ptr().to::<usize>().bits::<isize>());
        let mut catalog_items = Vec::new();
        for app_item in WindowsApplicationCatalog::new(None).and_then(|c| c.installed()).unwrap_or_default() {
            let line = wide(&format!("{} ({})", app_item.name, app_item.identifier));
            SendMessageW(app_picker, CB_ADDSTRING, 0, line.as_ptr().to::<usize>().bits::<isize>());
            catalog_items.push((app_item.identifier, app_item.name));
        }
        SendMessageW(app_picker, CB_SETCURSEL, 0, 0);
        make_control(hwnd, font, "BUTTON", s.add_button, BS_PUSHBUTTON.bits::<u32>() | WS_TABSTOP, 390, y - 1, 95, 26, ID_ADD_APP);

        y += 32;
        let exclusions_edit = make_control(
            hwnd,
            font,
            "EDIT",
            "",
            WS_BORDER | ES_MULTILINE.bits::<u32>() | ES_AUTOVSCROLL.bits::<u32>() | WS_VSCROLL | WS_TABSTOP,
            16,
            y,
            469,
            88,
            ID_EXCLUSIONS_EDIT,
        );
        y += 94;
        make_control(hwnd, font, "BUTTON", s.save_exclusions_button, BS_PUSHBUTTON.bits::<u32>() | WS_TABSTOP, 16, y, 190, 28, ID_SAVE_EXCLUSIONS);

        // Updates
        y += 40;
        let upd_heading = format!("{} ({} {VERSION})", s.updates_label, s.version_prefix);
        make_control(hwnd, font, "STATIC", &upd_heading, 0, 16, y, 470, 20, 0);
        y += 20;
        make_control(hwnd, font, "STATIC", s.updates_privacy_note, 0, 16, y, 470, 20, 0);
        y += 22;
        let update_status = make_control(hwnd, font, "STATIC", s.update_idle, 0, 16, y, 470, 22, 0);
        y += 26;
        let update_check = make_control(hwnd, font, "BUTTON", s.check_updates_button, BS_PUSHBUTTON.bits::<u32>() | WS_TABSTOP, 16, y, 210, 28, ID_CHECK_UPDATES);
        let update_install = make_control(hwnd, font, "BUTTON", s.install_update_button, BS_PUSHBUTTON.bits::<u32>() | WS_TABSTOP, 236, y, 220, 28, ID_INSTALL_UPDATE);
        ShowWindow(update_install, SW_HIDE);

        // Footer
        y += 42;
        let status_label = make_control(hwnd, font, "STATIC", "", 0, 16, y + 4, 310, 20, 0);
        make_control(hwnd, font, "BUTTON", s.quit_button, BS_PUSHBUTTON.bits::<u32>() | WS_TABSTOP, 335, y, 150, 28, ID_QUIT);

        let ui = Ui {
            services: Arc::clone(services),
            hwnd,
            font,
            lang_combo,
            trigger_combo,
            hotkey_edit,
            hotkey_apply,
            enabled_check,
            autostart_check,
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
        SetForegroundWindow(hwnd);
    }
}

impl Ui {
    fn sync_controls(&self) {
        let cfg = self.services.settings.snapshot();
        let lang_idx = LANGUAGE_CHOICES.iter().position(|(code, _)| *code == cfg.language).unwrap_or(0);
        let trig_list = trigger_choices(self.current_lang);
        let trig_idx = trig_list.iter().position(|(code, _)| *code == cfg.convert_mode).unwrap_or(0);
        let is_custom = cfg.convert_mode == MODE_CUSTOM;
        let excl = cfg.excluded_applications.join("\r\n");

        // SAFETY: updates owned child controls on UI thread.
        unsafe {
            SendMessageW(self.lang_combo, CB_SETCURSEL, lang_idx, 0);
            SendMessageW(self.trigger_combo, CB_SETCURSEL, trig_idx, 0);
            set_text(self.hotkey_edit, &cfg.convert_hotkey);
            EnableWindow(self.hotkey_edit, i32::from(is_custom));
            EnableWindow(self.hotkey_apply, i32::from(is_custom));
            SendMessageW(self.enabled_check, BM_SETCHECK, usize::from(cfg.enabled), 0);
            SendMessageW(self.autostart_check, BM_SETCHECK, usize::from(cfg.autostart), 0);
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
        match (id, code) {
            (ID_LANG, CBN_SELCHANGE) => {
                // SAFETY: reads combo selection index on UI thread.
                let idx = unsafe { SendMessageW(self.lang_combo, CB_GETCURSEL, 0, 0) };
                if let Some((lang_code, _)) = usize::try_from(idx).ok().and_then(|i| LANGUAGE_CHOICES.get(i)) {
                    let lang_code = (*lang_code).to_owned();
                    let _ = self.services.settings.update(|cfg| cfg.language = lang_code);
                }
            }
            (ID_TRIGGER, CBN_SELCHANGE) => {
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
            (ID_HOTKEY_APPLY, BN_CLICKED) => {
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
            (ID_ENABLED, BN_CLICKED) => {
                // SAFETY: reads checkbox state on UI thread.
                let checked = unsafe { SendMessageW(self.enabled_check, BM_GETCHECK, 0, 0) }.bits::<usize>() == BST_CHECKED;
                self.services.engine.set_enabled(checked);
                set_text(self.status_label, s.saved_status);
            }
            (ID_AUTOSTART, BN_CLICKED) => {
                // SAFETY: reads checkbox state on UI thread.
                let checked = unsafe { SendMessageW(self.autostart_check, BM_GETCHECK, 0, 0) }.bits::<usize>() == BST_CHECKED;
                match sync_autostart(checked) {
                    Ok(()) => {
                        let _ = self.services.settings.update(|cfg| cfg.autostart = checked);
                        set_text(self.status_label, s.saved_status);
                    }
                    Err(err) => {
                        set_text(self.status_label, &err);
                        self.sync_controls();
                    }
                }
            }
            (ID_ADD_APP, BN_CLICKED) => {
                // SAFETY: reads app picker selection index on UI thread.
                let idx = unsafe { SendMessageW(self.app_picker, CB_GETCURSEL, 0, 0) };
                if let Some(item_idx) = usize::try_from(idx).ok().and_then(|i| i.checked_sub(1))
                    && let Some((ident, _)) = self.catalog_items.get(item_idx)
                {
                    let ident = ident.clone();
                    let _ = self.services.settings.update(|cfg| cfg.excluded_applications.push(ident));
                    self.sync_controls();
                    set_text(self.status_label, s.saved_status);
                }
            }
            (ID_SAVE_EXCLUSIONS, BN_CLICKED) => {
                let raw = get_text(self.exclusions_edit);
                let apps: Vec<String> = raw.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect();
                let _ = self.services.settings.update(|cfg| cfg.excluded_applications = apps);
                self.sync_controls();
                set_text(self.status_label, s.saved_status);
            }
            (ID_CHECK_UPDATES, BN_CLICKED) => {
                self.services.updates.check(false, false);
            }
            (ID_INSTALL_UPDATE, BN_CLICKED) => {
                self.services.updates.install_available();
            }
            (ID_QUIT, BN_CLICKED) => quit(),
            _ => {}
        }
    }
}
