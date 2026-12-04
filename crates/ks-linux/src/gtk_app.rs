//! Linux GTK4/libadwaita application lifecycle: tray, manual engine, AT-SPI password check, autostart, manual updates.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use adw::prelude::*;
use gtk::{gio, glib};
use ks_backend::{FieldContext, FieldReader};
use ks_config::config::{SettingsStore, data_dir};
use ks_config::logsetup;
use ks_engine::KeySwitchEngine;
use ks_ui::i18n::UiLang;
use ks_ui::tray_model::TrayState;
use ks_ui::update_view::NoUpdates;
use ks_updates::{UpdateController, UpdateManager, UpdateSnapshot};

use crate::atspi_bus;
use crate::atspi_context::AtspiFieldReader;
use crate::constants::APP_ID;
use crate::desktop_backend::{DesktopBackend, new_desktop_backend};
use crate::gtk_window::{MainWindow, Services};
use crate::linux_app::{VERSION, resource_dir};
use crate::system::AutostartManager;
use crate::tray::{StatusNotifierItem, TrayAction};
use crate::x11_backend::ProcessForWindow;

const LOGGER: &str = "keyswitch.app";

struct SensitiveAtspiReader {
    process_for_window: ProcessForWindow,
    inner: Mutex<Option<AtspiFieldReader>>,
}

impl SensitiveAtspiReader {
    fn new(process_for_window: ProcessForWindow) -> Self {
        SensitiveAtspiReader { process_for_window, inner: Mutex::new(None) }
    }
}

// SAFETY: AtspiFieldReader is only ever accessed while holding `self.inner` mutex.
#[expect(unsafe_code, reason = "serialized access to AT-SPI field reader behind a Mutex")]
unsafe impl Send for SensitiveAtspiReader {}
#[expect(unsafe_code, reason = "serialized access to AT-SPI field reader behind a Mutex")]
unsafe impl Sync for SensitiveAtspiReader {}

impl FieldReader for SensitiveAtspiReader {
    fn read(&self, application: &str, window: i64) -> Option<FieldContext> {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none()
            && let Ok(api) = atspi_bus::connect()
        {
            *guard = Some(AtspiFieldReader::new(Box::new(api), Some(Arc::clone(&self.process_for_window))));
        }
        guard.as_ref().and_then(|r| r.read_field(application, window).ok().flatten())
    }
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

struct App {
    application: adw::Application,
    services: Rc<Services>,
    desktop: DesktopBackend,
    window: RefCell<Option<Rc<MainWindow>>>,
    tray: RefCell<Option<StatusNotifierItem>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    initialized: Cell<bool>,
}

fn with_app(action: impl FnOnce(&Rc<App>)) {
    let app = APP.with(|slot| slot.borrow().clone());
    if let Some(app) = app {
        action(&app);
    }
}

fn sync_tray(app: &Rc<App>) {
    let snap = app.services.engine.snapshot();
    let cfg = app.services.settings.snapshot();
    let lang = UiLang::from_code(&cfg.language);
    let tray_state = TrayState {
        group: snap.current_group,
        layout_codes: snap.layout_codes,
        enabled: snap.enabled,
        language: lang,
        awaiting_permission: false,
    };
    if let Some(tray) = app.tray.borrow().as_ref() {
        tray.update(tray_state.enabled, tray_state.layout_code(), lang, tray_state.title());
    }
}

fn show_settings(app: &Rc<App>) {
    let cfg = app.services.settings.snapshot();
    let lang = UiLang::from_code(&cfg.language);
    let need_rebuild = app.window.borrow().as_ref().is_some_and(|w| w.language() != lang);
    if need_rebuild && let Some(old) = app.window.borrow_mut().take() {
        old.window.destroy();
    }
    if app.window.borrow().is_none() {
        let on_quit = Rc::new(|| {
            with_app(quit);
        });
        let win = MainWindow::build(&app.application, Rc::clone(&app.services), on_quit);
        *app.window.borrow_mut() = Some(win);
    }
    if let Some(win) = app.window.borrow().as_ref() {
        win.sync_from_settings();
        win.window.present();
    }
}

fn quit(app: &Rc<App>) {
    if let Some(tray) = app.tray.borrow_mut().take() {
        tray.close();
    }
    app.services.engine.stop();
    app.desktop.input.close();
    *app.hold.borrow_mut() = None;
    app.application.quit();
}

fn handle_tray_action(action: TrayAction) {
    with_app(|app| match action {
        TrayAction::ShowSettings => show_settings(app),
        TrayAction::ToggleEngine => {
            app.services.engine.toggle_enabled();
            sync_tray(app);
            if let Some(win) = app.window.borrow().as_ref() {
                win.sync_from_settings();
            }
        }
        TrayAction::Quit => quit(app),
    });
}

fn build_updates() -> Arc<dyn UpdateController> {
    match UpdateManager::with_opener(VERSION, data_dir().join("updates"), Arc::new(crate::http_curl::CurlOpener)) {
        Ok(manager) => Arc::new(manager),
        Err(_) => Arc::new(NoUpdates::new(VERSION)),
    }
}

#[must_use]
#[expect(clippy::too_many_lines, reason = "application startup wires backend, tray, settings, and updates")]
pub fn run(hidden: bool, no_engine: bool) -> i32 {
    let application = adw::Application::builder().application_id(APP_ID).build();

    let desktop = new_desktop_backend();
    let settings = Arc::new(SettingsStore::new(None));
    let reader: Arc<dyn FieldReader> = Arc::new(SensitiveAtspiReader::new(Arc::clone(&desktop.process_for_window)));
    let engine = Arc::new(KeySwitchEngine::new(Arc::clone(&settings), Arc::clone(&desktop.input), Some(reader)));
    let updates = build_updates();
    let autostart = Arc::new(AutostartManager::new(None));

    let initial = settings.snapshot();
    if autostart.enabled() != initial.autostart {
        let _ = autostart.set_enabled(initial.autostart, true);
    }

    let services = Rc::new(Services {
        settings: Arc::clone(&settings),
        engine: Arc::clone(&engine),
        updates: Arc::clone(&updates),
        autostart,
    });

    let app_state = Rc::new(App {
        application: application.clone(),
        services,
        desktop,
        window: RefCell::new(None),
        tray: RefCell::new(None),
        hold: RefCell::new(None),
        initialized: Cell::new(false),
    });

    APP.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&app_state)));

    engine.on_state_change(Arc::new(|_| {
        glib::idle_add_once(|| {
            with_app(|app| {
                sync_tray(app);
                if let Some(win) = app.window.borrow().as_ref() {
                    win.sync_from_settings();
                }
            });
        });
    }));

    let _unsub = settings.subscribe(Arc::new(|_| {
        glib::idle_add_once(|| {
            with_app(|app| {
                sync_tray(app);
                let visible = app.window.borrow().as_ref().is_some_and(|w| w.window.is_visible());
                if visible {
                    show_settings(app);
                }
            });
        });
    }));

    updates.subscribe(Arc::new(|snapshot: &UpdateSnapshot| {
        let snap = snapshot.clone();
        glib::idle_add_once(move || {
            with_app(|app| {
                if let Some(win) = app.window.borrow().as_ref() {
                    win.apply_update_snapshot(&snap);
                }
            });
        });
    }));

    let start_hidden = hidden || initial.start_hidden;
    application.connect_activate(move |_| {
        with_app(|app| {
            if !app.initialized.replace(true) {
                *app.hold.borrow_mut() = Some(app.application.hold());
                let icon_dir = resource_dir();
                match StatusNotifierItem::start(
                    &icon_dir,
                    Arc::new(|action| {
                        glib::idle_add_once(move || handle_tray_action(action));
                    }),
                ) {
                    Ok(tray) => {
                        *app.tray.borrow_mut() = Some(tray);
                        sync_tray(app);
                    }
                    Err(err) => logsetup::warning(LOGGER, &format!("tray unavailable: {err}")),
                }
                if !no_engine
                    && let Err(err) = app.services.engine.start()
                {
                    logsetup::error(LOGGER, &format!("engine start failed: {err}"));
                }
                if !start_hidden {
                    show_settings(app);
                }
            } else {
                show_settings(app);
            }
        });
    });

    application.run_with_args::<&str>(&[]).into()
}
