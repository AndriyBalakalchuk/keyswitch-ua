//! Minimal StatusNotifierItem and DBusMenu tray integration for Linux desktop panels.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ks_config::indicator::layout_icon_name;
use ks_config::logsetup;
use ks_ui::i18n::{UiLang, strings};
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const LOGGER: &str = "keyswitch.tray";
pub const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";
pub const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
pub const OBJECT_PATH: &str = "/StatusNotifierItem";
pub const MENU_PATH: &str = "/MenuBar";
const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const BUS_NAME_PREFIX: &str = "io.github.andriybalakalchuk.KeySwitchUA.StatusNotifierItem.p";

pub const MENU_SETTINGS: i32 = 1;
pub const MENU_ENABLED: i32 = 2;
pub const MENU_SEPARATOR: i32 = 3;
pub const MENU_QUIT: i32 = 4;
pub const MENU_ITEM_IDS: [i32; 4] = [MENU_SETTINGS, MENU_ENABLED, MENU_SEPARATOR, MENU_QUIT];
pub const DBUSMENU_INTERFACE_VERSION: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    ShowSettings,
    ToggleEngine,
    Quit,
}

pub type ActionHandler = Arc<dyn Fn(TrayAction) + Send + Sync>;

fn action_of(item: i32) -> Option<TrayAction> {
    match item {
        MENU_SETTINGS => Some(TrayAction::ShowSettings),
        MENU_ENABLED => Some(TrayAction::ToggleEngine),
        MENU_QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Property {
    Text(String),
    Flag(bool),
    Number(i32),
}

fn text(value: &str) -> Property {
    Property::Text(value.to_owned())
}

fn variant(property: &Property) -> OwnedValue {
    let value = match property {
        Property::Text(value) => Value::from(value.clone()),
        Property::Flag(value) => Value::from(*value),
        Property::Number(value) => Value::from(*value),
    };
    value.try_to_owned().expect("plain D-Bus value")
}

fn variants(properties: &[(String, Property)], requested: &[String]) -> HashMap<String, OwnedValue> {
    properties
        .iter()
        .filter(|(name, _)| requested.is_empty() || requested.contains(name))
        .map(|(name, value)| (name.clone(), variant(value)))
        .collect()
}

#[derive(Clone, Debug)]
pub struct MenuState {
    pub revision: u32,
    pub enabled: bool,
    pub language: UiLang,
    pub layout_icon: String,
    pub title: String,
}

impl Default for MenuState {
    fn default() -> Self {
        MenuState {
            revision: 1,
            enabled: true,
            language: UiLang::Uk,
            layout_icon: "keyswitch".to_owned(),
            title: "KeySwitch UA".to_owned(),
        }
    }
}

pub type Properties = Vec<(String, Property)>;

impl MenuState {
    #[must_use]
    pub fn item_properties(&self, item: i32) -> Option<Properties> {
        if item == 0 {
            return Some(vec![("children-display".to_owned(), text("submenu"))]);
        }
        if !MENU_ITEM_IDS.contains(&item) {
            return None;
        }
        if item == MENU_SEPARATOR {
            return Some(vec![("type".to_owned(), text("separator"))]);
        }
        let s = strings(self.language);
        let (label, icon) = match item {
            MENU_SETTINGS => (s.tray_settings, "preferences-system-symbolic"),
            MENU_ENABLED => (s.tray_enabled, "input-keyboard-symbolic"),
            _ => (s.tray_quit, "application-exit-symbolic"),
        };
        let mut props = vec![("label".to_owned(), text(label)), ("icon-name".to_owned(), text(icon))];
        if item == MENU_ENABLED {
            props.push(("toggle-type".to_owned(), text("checkmark")));
            props.push(("toggle-state".to_owned(), Property::Number(i32::from(self.enabled))));
        }
        Some(props)
    }
}

type MenuLayout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

fn menu_node(state: &MenuState, item: i32, depth: i32, requested: &[String]) -> MenuLayout {
    let props = state.item_properties(item).map_or_else(HashMap::new, |p| variants(&p, requested));
    let children = if item == 0 && depth != 0 {
        let next = if depth > 0 { depth - 1 } else { -1 };
        MENU_ITEM_IDS
            .iter()
            .map(|&child| Value::from(menu_node(state, child, next, requested)).try_to_owned().expect("menu node"))
            .collect()
    } else {
        Vec::new()
    };
    (item, props, children)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Shared {
    state: Mutex<MenuState>,
    icon_theme_path: String,
    on_action: ActionHandler,
}

struct ItemObject {
    shared: Arc<Shared>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl ItemObject {
    #[zbus(property)]
    fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &'static str {
        "keyswitch-ua"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        lock(&self.shared.state).title.clone()
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        lock(&self.shared.state).layout_icon.clone()
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> String {
        self.shared.icon_theme_path.clone()
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    fn activate(&self, x: i32, y: i32) {
        let _ = (x, y);
        (self.shared.on_action)(TrayAction::ShowSettings);
    }

    fn secondary_activate(&self, x: i32, y: i32) {
        let _ = (x, y);
        (self.shared.on_action)(TrayAction::ToggleEngine);
    }

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct MenuObject {
    shared: Arc<Shared>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl MenuObject {
    #[zbus(property)]
    fn version(&self) -> u32 {
        DBUSMENU_INTERFACE_VERSION
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "normal"
    }

    fn get_layout(&self, parent: i32, recursion_depth: i32, property_names: Vec<String>) -> (u32, MenuLayout) {
        let state = lock(&self.shared.state).clone();
        (state.revision, menu_node(&state, parent, recursion_depth, &property_names))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let state = lock(&self.shared.state).clone();
        ids.into_iter()
            .filter_map(|id| state.item_properties(id).map(|p| (id, variants(&p, &property_names))))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        let state = lock(&self.shared.state).clone();
        state
            .item_properties(id)
            .and_then(|props| props.into_iter().find(|(k, _)| *k == name).map(|(_, v)| variant(&v)))
            .ok_or_else(|| zbus::fdo::Error::Failed(format!("unknown property {name}")))
    }

    fn event(&self, id: i32, event_id: String, data: Value<'_>, timestamp: u32) {
        let _ = (data, timestamp);
        if event_id == "clicked"
            && let Some(action) = action_of(id)
        {
            (self.shared.on_action)(action);
        }
    }

    fn about_to_show(&self, id: i32) -> bool {
        let _ = id;
        false
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

pub struct StatusNotifierItem {
    connection: Connection,
    shared: Arc<Shared>,
    closed: AtomicBool,
}

impl StatusNotifierItem {
    pub fn start(icon_dir: &Path, on_action: ActionHandler) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            state: Mutex::new(MenuState::default()),
            icon_theme_path: icon_dir.to_string_lossy().into_owned(),
            on_action,
        });
        let bus_name = format!("{BUS_NAME_PREFIX}{}", std::process::id());
        let connection = Builder::session()
            .map_err(|e| e.to_string())?
            .name(bus_name.as_str())
            .map_err(|e| e.to_string())?
            .serve_at(OBJECT_PATH, ItemObject { shared: Arc::clone(&shared) })
            .map_err(|e| e.to_string())?
            .serve_at(MENU_PATH, MenuObject { shared: Arc::clone(&shared) })
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())?;

        if let Err(err) = connection.call_method(
            Some(WATCHER_NAME),
            WATCHER_PATH,
            Some(WATCHER_NAME),
            "RegisterStatusNotifierItem",
            &(bus_name.as_str(),),
        ) {
            logsetup::warning(LOGGER, &format!("StatusNotifierWatcher registration skipped: {err}"));
        }

        Ok(StatusNotifierItem { connection, shared, closed: AtomicBool::new(false) })
    }

    pub fn update(&self, enabled: bool, layout_code: &str, language: UiLang, title: String) {
        if self.closed.load(Ordering::Relaxed) {
            return;
        }
        let icon = layout_icon_name(enabled, layout_code).to_owned();
        let revision = {
            let mut st = lock(&self.shared.state);
            st.enabled = enabled;
            st.language = language;
            st.layout_icon = icon;
            st.title = title;
            st.revision = st.revision.wrapping_add(1);
            st.revision
        };
        let server = self.connection.object_server();
        if let Ok(iface) = server.interface::<_, ItemObject>(OBJECT_PATH) {
            let emitter = iface.signal_emitter();
            let _ = zbus::block_on(ItemObject::new_icon(emitter));
            let _ = zbus::block_on(ItemObject::new_title(emitter));
        }
        if let Ok(iface) = server.interface::<_, MenuObject>(MENU_PATH) {
            let emitter = iface.signal_emitter();
            let _ = zbus::block_on(MenuObject::layout_updated(emitter, revision, 0));
        }
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }
}
