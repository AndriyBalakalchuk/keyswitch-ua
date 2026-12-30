//! Windows desktop application: message-only tray owner window, manual engine, autostart, and manual updates.
#![cfg_attr(windows, expect(unsafe_code, reason = "calls into Win32"))]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ks_backend::{FieldContext, FieldReader, InputBackend};
use ks_cast::To as _;
use ks_config::config::{SettingsStore, data_dir};
use ks_config::logsetup::{self, LocalTime};
use ks_engine::KeySwitchEngine;
use ks_ui::i18n::UiLang;
use ks_ui::tray_model::{TrayAction, TrayState};
use ks_ui::update_view::NoUpdates;
use ks_updates::{UpdateController, UpdateError, UpdateManager, UpdateSnapshot};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::ExitProcess;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MSG, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, TranslateMessage, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};

use crate::constants::{WM_APP, WM_TRAY};
use crate::settings_window;
use crate::tray::Tray;
use crate::windows_app::{Arguments, VERSION};
use crate::windows_backend::WindowsBackend;
use crate::windows_context::WindowsFieldReader;
use crate::windows_instance::WindowsSingleInstance;
use crate::windows_native::wide;
use crate::windows_system::WindowsAutostartManager;
use crate::winhttp::{WinHttpOpener, launch_windows_installer, try_windows_update};

const LOGGER: &str = "keyswitch.desktop_ui";
const WM_POSTED: u32 = WM_APP + 1;
const OWNER_CLASS: &str = "KeySwitchUAHostWindow";

type Posted = Box<dyn FnOnce() + Send>;

static POSTED: Mutex<VecDeque<Posted>> = Mutex::new(VecDeque::new());
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static CLOSING: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

pub struct Services {
    pub settings: Arc<SettingsStore>,
    pub engine: Arc<KeySwitchEngine>,
    pub backend: Arc<dyn InputBackend>,
    pub updates: Arc<dyn UpdateController>,
    pub autostart: Option<WindowsAutostartManager>,
}

struct App {
    services: Arc<Services>,
    tray: Tray,
}

/// Thread-safe wrapper around `WindowsFieldReader` (password-field check only).
struct SensitiveFieldReader {
    inner: Mutex<Option<WindowsFieldReader>>,
}

impl SensitiveFieldReader {
    fn new() -> Self {
        SensitiveFieldReader { inner: Mutex::new(None) }
    }
}

impl FieldReader for SensitiveFieldReader {
    fn read(&self, application: &str, window: i64) -> Option<FieldContext> {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none() {
            *guard = WindowsFieldReader::new().ok();
        }
        guard.as_ref().and_then(|reader| reader.read(application, window).ok().flatten())
    }
}

fn with_app(action: impl FnOnce(&Rc<App>)) {
    let app = APP.with(|slot| slot.borrow().clone());
    if let Some(app) = app {
        action(&app);
    }
}

pub fn post(action: Posted) {
    if CLOSING.load(Ordering::SeqCst) {
        return;
    }
    POSTED.lock().unwrap_or_else(PoisonError::into_inner).push_back(action);
    let hwnd = WINDOW.load(Ordering::SeqCst);
    if hwnd != 0 {
        // SAFETY: PostMessageW is thread-safe for a valid or destroyed HWND.
        unsafe { PostMessageW(hwnd.pointer_mut::<core::ffi::c_void>(), WM_POSTED, 0, 0) };
    }
}

fn drain_posted() {
    loop {
        let next = POSTED.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
        match next {
            Some(action) => action(),
            None => break,
        }
    }
}

fn local_time() -> LocalTime {
    // SAFETY: GetLocalTime writes into a stack SYSTEMTIME struct.
    let st = unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&raw mut st);
        st
    };
    LocalTime {
        year: i32::from(st.wYear),
        month: u32::from(st.wMonth),
        day: u32::from(st.wDay),
        hour: u32::from(st.wHour),
        minute: u32::from(st.wMinute),
        second: u32::from(st.wSecond),
        millisecond: u32::from(st.wMilliseconds),
    }
}

pub fn install_platform() {
    logsetup::set_local_clock(local_time);
    logsetup::set_platform_description("Windows");
}

pub fn leave(code: i32) -> ! {
    // SAFETY: terminates the current Windows process cleanly with exit code.
    unsafe { ExitProcess(code.bits::<u32>()) }
}

fn tray_state(services: &Services) -> TrayState {
    let snap = services.engine.snapshot();
    let cfg = services.settings.snapshot();
    TrayState {
        group: snap.current_group,
        layout_codes: snap.layout_codes,
        enabled: snap.enabled,
        language: UiLang::from_code(&cfg.language),
        awaiting_permission: false,
    }
}

fn sync_tray() {
    with_app(|app| {
        app.tray.update(tray_state(&app.services));
    });
}

pub fn sync_autostart(enabled: bool) -> Result<(), String> {
    let mut result = Ok(());
    with_app(|app| {
        if let Some(manager) = app.services.autostart.as_ref() {
            result = manager.set_enabled(enabled, true, true).map_err(|e| e.to_string());
        }
    });
    result
}

pub fn show_settings() {
    with_app(|app| {
        settings_window::show(&app.services);
    });
}

pub fn quit() {
    if CLOSING.swap(true, Ordering::SeqCst) {
        return;
    }
    settings_window::close();
    with_app(|app| {
        app.tray.close();
        app.services.engine.stop();
        app.services.backend.close();
    });
    let hwnd = WINDOW.swap(0, Ordering::SeqCst);
    if hwnd != 0 {
        // SAFETY: destroys owned host window on UI thread.
        unsafe { DestroyWindow(hwnd.pointer_mut::<core::ffi::c_void>()) };
    }
    // SAFETY: terminates Win32 message loop.
    unsafe { PostQuitMessage(0) };
}

fn handle_tray_action(action: TrayAction) {
    match action {
        TrayAction::ShowSettings => show_settings(),
        TrayAction::ToggleEngine => {
            with_app(|app| {
                app.services.engine.toggle_enabled();
            });
            sync_tray();
            settings_window::refresh();
        }
        TrayAction::OpenPermissionSettings => {}
        TrayAction::QuitApplication => quit(),
    }
}

unsafe extern "system" fn host_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_POSTED {
        drain_posted();
        return 0;
    }
    if msg == WM_TRAY {
        let mouse_msg = (lparam & 0xFFFF).low::<u32>();
        if mouse_msg == WM_LBUTTONUP {
            show_settings();
        } else if mouse_msg == WM_RBUTTONUP {
            let mut picked = None;
            with_app(|app| picked = app.tray.show_menu());
            if let Some(action) = picked {
                handle_tray_action(action);
            }
        }
        return 0;
    }
    let taskbar_msg = TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        with_app(|app| app.tray.add());
        return 0;
    }
    if msg == WM_DPICHANGED {
        sync_tray();
        return 0;
    }
    if msg == WM_CLOSE {
        quit();
        return 0;
    }
    if msg == WM_DESTROY {
        // SAFETY: posts WM_QUIT.
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    // SAFETY: forwards unhandled messages to Win32 default handler.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn create_host_window() -> Option<HWND> {
    // SAFETY: registers a hidden host window class and creates one instance on the UI thread.
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let class_name = wide(OWNER_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(host_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&raw const wc);
        let title = wide("KeySwitch UA");
        let hwnd = CreateWindowExW(0, class_name.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), hinstance, null());
        if hwnd.is_null() { None } else { Some(hwnd) }
    }
}

/// The status line of the settings window has room for the start of the reason only, so the whole of it, with what to do, is
/// said in a message box. It has a thread of its own: the update ends as failed at once, whenever the user closes the box.
fn tell_of_failed_update(reason: &str) {
    let text = wide(&format!("Оновлення не встановлено: {reason}"));
    let _ = std::thread::Builder::new().name("keyswitch-update-message".into()).spawn(move || {
        let title = wide("KeySwitch UA");
        // SAFETY: both texts end with a zero and outlive the call; a box without an owner has its own message loop.
        unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND) };
    });
}

fn build_updates() -> Arc<dyn UpdateController> {
    let dir = data_dir().join("updates");
    let Ok(manager) = UpdateManager::with_opener(VERSION, dir, Arc::new(WinHttpOpener)) else {
        return Arc::new(NoUpdates::new(VERSION));
    };
    let install_request = Arc::new(|path: &Path| -> Result<(), UpdateError> {
        // The new version is tried while this one works: one that an antivirus takes away, or that does not start here,
        // leaves the user with the program there is.
        if let Err(error) = try_windows_update(path) {
            logsetup::warning(LOGGER, &format!("the new version failed its trial: {error}"));
            tell_of_failed_update(&error.to_string());
            return Err(error);
        }
        launch_windows_installer(path)?;
        post(Box::new(quit));
        Ok(())
    });
    Arc::new(manager.with_install_request(install_request))
}

#[must_use]
pub fn run(args: Arguments) -> i32 {
    // SAFETY: enables per-monitor V2 DPI awareness before creating any windows.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let mut instance = match WindowsSingleInstance::new(None) {
        Ok(inst) => inst,
        Err(err) => {
            logsetup::error(LOGGER, &format!("single-instance init failed: {err}"));
            return 1;
        }
    };
    if instance.acquire().ok() != Some(true) {
        logsetup::info(LOGGER, "Another instance of KeySwitch UA is already running");
        return 0;
    }

    let Some(hwnd) = create_host_window() else {
        logsetup::error(LOGGER, "Failed to create hidden Win32 host window");
        return 1;
    };
    WINDOW.store(hwnd.to::<usize>().bits::<isize>(), Ordering::SeqCst);
    CLOSING.store(false, Ordering::SeqCst);
    let taskbar_name = wide("TaskbarCreated");
    // SAFETY: registers standard Explorer restart broadcast message.
    TASKBAR_CREATED.store(unsafe { RegisterWindowMessageW(taskbar_name.as_ptr()) }, Ordering::Relaxed);

    let settings = Arc::new(SettingsStore::new(None));
    let backend_concrete = match WindowsBackend::new(None) {
        Ok(b) => Arc::new(b),
        Err(err) => {
            logsetup::error(LOGGER, &format!("WindowsBackend creation failed: {err}"));
            return 1;
        }
    };
    let backend: Arc<dyn InputBackend> = backend_concrete;
    let reader: Arc<dyn FieldReader> = Arc::new(SensitiveFieldReader::new());
    let engine = Arc::new(KeySwitchEngine::new(Arc::clone(&settings), Arc::clone(&backend), Some(reader)));
    let updates = build_updates();
    let autostart = WindowsAutostartManager::new(None, None, None).ok();

    let initial = settings.snapshot();
    if let Some(manager) = autostart.as_ref()
        && let Ok(status) = manager.status()
        && status.effective() != initial.autostart
    {
        let _ = manager.set_enabled(initial.autostart, true, true);
    }

    let services = Arc::new(Services {
        settings: Arc::clone(&settings),
        engine: Arc::clone(&engine),
        backend,
        updates: Arc::clone(&updates),
        autostart,
    });

    let tray = Tray::new(hwnd, WM_TRAY, tray_state(&services));
    APP.with(|slot| {
        *slot.borrow_mut() = Some(Rc::new(App { services: Arc::clone(&services), tray }));
    });

    engine.on_state_change(Arc::new(|_| {
        post(Box::new(|| {
            sync_tray();
            settings_window::refresh();
        }));
    }));

    let _unsub = settings.subscribe(Arc::new(|_| {
        post(Box::new(|| {
            sync_tray();
            settings_window::refresh();
        }));
    }));

    updates.subscribe(Arc::new(|snapshot: &UpdateSnapshot| {
        let snap = snapshot.clone();
        post(Box::new(move || {
            settings_window::update_updates_view(&snap);
        }));
    }));

    if !args.no_engine
        && let Err(err) = engine.start()
    {
        logsetup::error(LOGGER, &format!("engine start failed: {err}"));
    }

    if !args.hidden && !initial.start_hidden {
        show_settings();
    }

    // SAFETY: standard Win32 message loop on UI thread.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
    APP.with(|slot| *slot.borrow_mut() = None);
    0
}
