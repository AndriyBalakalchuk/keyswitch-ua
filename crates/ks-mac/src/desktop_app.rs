//! macOS desktop application lifecycle: menu bar tray, manual engine, autostart, and manual updates.
#![cfg_attr(target_os = "macos", expect(unsafe_code, reason = "calls into the macOS system libraries"))]

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use ks_backend::InputBackend;
use ks_cast::To as _;
use ks_config::config::{SettingsStore, data_dir};
use ks_config::logsetup;
use ks_engine::KeySwitchEngine;
use ks_ui::i18n::UiLang;
use ks_ui::tray_model::{TrayAction, TrayState};
use ks_ui::update_view::NoUpdates;
use ks_updates::http_curl::CurlOpener;
use ks_updates::{UpdateController, UpdateError, UpdateManager, UpdateSnapshot};
use objc2::{class, msg_send};

use crate::constants::{INSTANCE_LOCK_FILE, MACOS_PERMISSION_POLL_SECONDS, UPDATE_WINDOW_QUERY_TIMEOUT_SECONDS};
use crate::macos_app::VERSION;
use crate::macos_backend::MacBackend;
use crate::macos_context::MacFieldReader;
use crate::macos_native::{NativeAccessibility, run_on_main, run_on_main_after};
use crate::macos_objc::Id;
use crate::macos_system::MacAutostartManager;
use crate::macos_tray_native::StatusItem;
use crate::macos_update::{self, InstallHost, Installer, SystemCommands, UpdateFiles, running_bundle};
use crate::settings_window;

const LOGGER: &str = "keyswitch.desktop_ui";

pub struct Services {
    pub settings: Arc<SettingsStore>,
    pub engine: Arc<KeySwitchEngine>,
    pub backend: Arc<dyn InputBackend>,
    pub updates: Arc<dyn UpdateController>,
    pub autostart: Arc<MacAutostartManager>,
}

struct App {
    services: Arc<Services>,
    permission: Arc<MacBackend>,
    tray: Option<StatusItem>,
    closing: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

static AWAITING_PERMISSION: AtomicBool = AtomicBool::new(false);

#[must_use]
pub fn awaiting_permission() -> bool {
    AWAITING_PERMISSION.load(Ordering::SeqCst)
}

fn with_app<T>(action: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| app.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(action)))
}

pub fn install_platform() {
    unsafe extern "C" {
        fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
    }
    #[repr(C)]
    #[derive(Default)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: i64,
        zone: usize,
    }
    fn local_clock() -> logsetup::LocalTime {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let seconds = now.as_secs().bits::<i64>();
        let mut tm = Tm::default();
        // SAFETY: both pointers are valid for the duration of the call.
        unsafe { localtime_r(&raw const seconds, &raw mut tm) };
        logsetup::LocalTime {
            year: tm.year + 1900,
            month: (tm.mon + 1).bits::<u32>(),
            day: tm.mday.bits::<u32>(),
            hour: tm.hour.bits::<u32>(),
            minute: tm.min.bits::<u32>(),
            second: tm.sec.bits::<u32>(),
            millisecond: now.subsec_millis(),
        }
    }
    logsetup::set_local_clock(local_clock);
    logsetup::set_platform_description("macOS");
}

fn tray_state(app: &App) -> TrayState {
    let snap = app.services.engine.snapshot();
    let cfg = app.services.settings.snapshot();
    TrayState {
        group: snap.current_group,
        layout_codes: snap.layout_codes,
        enabled: snap.enabled,
        language: UiLang::from_code(&cfg.language),
        awaiting_permission: awaiting_permission(),
    }
}

fn sync_tray() {
    with_app(|app| {
        let state = tray_state(app);
        if let Some(tray) = app.tray.as_ref() {
            tray.update(state);
        }
    });
}

pub fn sync_autostart(enabled: bool) -> Result<(), String> {
    let result = with_app(|app| app.services.autostart.set_enabled(enabled, true));
    result.unwrap_or(Ok(()))
}

pub fn show_settings() {
    let services = with_app(|app| app.services.clone());
    if let Some(services) = services {
        settings_window::show(&services);
    }
}

pub fn open_permission_settings() {
    with_app(|app| {
        let _ = app.permission.open_permission_settings();
    });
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
        TrayAction::OpenPermissionSettings => open_permission_settings(),
        TrayAction::QuitApplication => quit(),
    }
}

pub fn quit() {
    let services = with_app(|app| {
        if app.closing {
            return None;
        }
        app.closing = true;
        if let Some(tray) = app.tray.take() {
            tray.close();
        }
        Some(app.services.clone())
    })
    .flatten();
    let Some(services) = services else {
        return;
    };
    settings_window::close();
    services.engine.stop();
    services.backend.close();
    // SAFETY: terminates the NSApplication run loop on the main thread.
    unsafe {
        let application: Id = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![application, terminate: std::ptr::null_mut::<objc2::runtime::AnyObject>()];
    }
}

fn poll_permission() {
    let granted = with_app(|app| !app.closing && app.permission.permission_granted()).unwrap_or(false);
    if !granted {
        if with_app(|app| !app.closing).unwrap_or(false) {
            run_on_main_after(MACOS_PERMISSION_POLL_SECONDS, Box::new(poll_permission));
        }
        return;
    }
    AWAITING_PERMISSION.store(false, Ordering::SeqCst);
    with_app(|app| {
        if let Err(err) = app.services.engine.start() {
            logsetup::error(LOGGER, &format!("engine start failed after permission granted: {err}"));
        }
    });
    sync_tray();
    settings_window::refresh();
}

struct MacInstallHost;

impl InstallHost for MacInstallHost {
    fn stop_engine(&self) {
        run_on_main(Box::new(|| {
            with_app(|app| app.services.engine.stop());
        }));
    }

    fn start_engine(&self) {
        run_on_main(Box::new(|| {
            with_app(|app| {
                let _ = app.services.engine.start();
            });
        }));
    }

    fn window_shown(&self) -> bool {
        let (tx, rx) = mpsc::channel();
        run_on_main(Box::new(move || {
            let _ = tx.send(settings_window::is_open());
        }));
        rx.recv_timeout(Duration::from_secs_f64(UPDATE_WINDOW_QUERY_TIMEOUT_SECONDS)).unwrap_or(false)
    }

    fn quit(&self) {
        run_on_main(Box::new(quit));
    }
}

fn build_updates(files: &UpdateFiles) -> Arc<dyn UpdateController> {
    let Ok(manager) = UpdateManager::with_opener(VERSION, files.downloads.clone(), Arc::new(CurlOpener)) else {
        return Arc::new(NoUpdates::new(VERSION));
    };
    let executable = std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(&p).ok()).unwrap_or_default();
    let installer = Arc::new(Installer {
        commands: Arc::new(SystemCommands),
        host: Arc::new(MacInstallHost),
        files: files.clone(),
        executable,
        process: std::process::id(),
        current_version: VERSION.to_owned(),
    });
    let install_request = Arc::new(move |archive: &Path| -> Result<(), UpdateError> { installer.install(archive) });
    Arc::new(manager.with_install_request(install_request))
}

fn acquire_single_instance(path: &Path) -> Option<std::fs::File> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd as _;
        unsafe extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }
        const LOCK_EX_NB: i32 = 2 | 4;
        // SAFETY: fd belongs to the open File handle.
        if unsafe { flock(file.as_raw_fd(), LOCK_EX_NB) } != 0 {
            return None;
        }
    }
    Some(file)
}

#[must_use]
pub fn run(hidden: bool, no_engine: bool) -> i32 {
    let data = data_dir();
    let _lock = if let Some(file) = acquire_single_instance(&data.join(INSTANCE_LOCK_FILE)) {
        file
    } else {
        logsetup::info(LOGGER, "Another instance of KeySwitch UA is already running");
        return 0;
    };

    let files = UpdateFiles::new(&data);
    let current_bundle = std::env::current_exe().ok().and_then(|exe| std::fs::canonicalize(exe).ok()).and_then(|exe| running_bundle(&exe).ok());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = macos_update::startup(&files, current_bundle.as_ref(), now);

    let settings = Arc::new(SettingsStore::new(None));
    let backend_concrete = match MacBackend::new(None) {
        Ok(b) => Arc::new(b),
        Err(err) => {
            logsetup::error(LOGGER, &format!("MacBackend creation failed: {err}"));
            return 1;
        }
    };
    let backend: Arc<dyn InputBackend> = backend_concrete.clone();
    let reader: Arc<dyn ks_backend::FieldReader> = Arc::new(MacFieldReader::new(NativeAccessibility::new()));
    let engine = Arc::new(KeySwitchEngine::new(Arc::clone(&settings), Arc::clone(&backend), Some(reader)));
    let updates = build_updates(&files);
    let autostart = Arc::new(MacAutostartManager::new(None, None));

    // Sync autostart file with saved setting on launch.
    let initial = settings.snapshot();
    if initial.autostart != autostart.status().effective() {
        let _ = autostart.set_enabled(initial.autostart, true);
    }

    let services = Arc::new(Services { settings: Arc::clone(&settings), engine: Arc::clone(&engine), backend, updates: Arc::clone(&updates), autostart });

    engine.on_state_change(Arc::new(|_| {
        run_on_main(Box::new(|| {
            sync_tray();
            settings_window::refresh();
        }));
    }));

    let _unsub_settings = settings.subscribe(Arc::new(|_| {
        run_on_main(Box::new(|| {
            sync_tray();
            settings_window::refresh();
        }));
    }));

    updates.subscribe(Arc::new(|snapshot: &UpdateSnapshot| {
        let snapshot = snapshot.clone();
        run_on_main(Box::new(move || {
            settings_window::update_updates_view(&snapshot);
        }));
    }));

    let need_permission = !no_engine && !backend_concrete.permission_granted();
    AWAITING_PERMISSION.store(need_permission, Ordering::SeqCst);

    let initial_tray = TrayState {
        group: engine.snapshot().current_group,
        layout_codes: engine.snapshot().layout_codes,
        enabled: initial.enabled,
        language: UiLang::from_code(&initial.language),
        awaiting_permission: need_permission,
    };

    let tray = match StatusItem::start(
        Arc::new(|action| {
            run_on_main(Box::new(move || handle_tray_action(action)));
        }),
        initial_tray,
    ) {
        Ok(item) => Some(item),
        Err(err) => {
            logsetup::error(LOGGER, &format!("tray creation failed: {err}"));
            None
        }
    };

    APP.with(|slot| {
        *slot.borrow_mut() = Some(App { services: Arc::clone(&services), permission: Arc::clone(&backend_concrete), tray, closing: false });
    });

    if !no_engine {
        if need_permission {
            let _ = backend_concrete.request_permission();
            run_on_main_after(MACOS_PERMISSION_POLL_SECONDS, Box::new(poll_permission));
        } else if let Err(err) = engine.start() {
            logsetup::error(LOGGER, &format!("engine start failed: {err}"));
        }
    }

    let start_hidden = hidden || initial.start_hidden;
    if !start_hidden || need_permission {
        show_settings();
    }

    // SAFETY: runs the NSApplication main event loop on the main thread.
    unsafe {
        let application: Id = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![application, run];
    }
    0
}
