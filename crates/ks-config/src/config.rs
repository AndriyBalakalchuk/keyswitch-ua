//! Persistent, observable minimal application settings (`config.json`).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::constants::{
    ALL_CONVERT_MODES, APP_DIR_NAME_UNIX, APP_DIR_NAME_WINDOWS, DEFAULT_CONVERT_MODE,
    DEFAULT_CUSTOM_HOTKEY_MACOS, DEFAULT_CUSTOM_HOTKEY_OTHER, DEFAULT_EXCLUDED_APPLICATIONS,
    DEFAULT_LANGUAGE, LANG_EN, LANG_UK, SETTINGS_FILE_NAME,
};
use crate::pycompat::{create_parent, write_text};

/// What [`SettingsStore::subscribe`] invokes when settings change.
pub type SettingsCallback = Arc<dyn Fn(&SettingsData) + Send + Sync>;
/// Returned by [`SettingsStore::subscribe`]; calling it removes the callback.
pub type Unsubscribe = Box<dyn Fn() + Send + Sync>;

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Home directory of the current user.
#[must_use]
pub fn home_dir() -> PathBuf {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env_nonempty(variable).map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// Directory storing `config.json`: `KEYSWITCH_CONFIG_DIR`, else `%APPDATA%\KeySwitchUA` on Windows
/// and `$XDG_CONFIG_HOME/keyswitch-ua` (`~/.config/keyswitch-ua`) elsewhere.
#[must_use]
pub fn config_dir_from(windows: bool, home: &Path, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    let get = |name: &str| env(name).filter(|value| !value.is_empty());
    if let Some(over) = get("KEYSWITCH_CONFIG_DIR") {
        return PathBuf::from(over);
    }
    if windows {
        let base = get("APPDATA").map_or_else(|| home.join("AppData").join("Roaming"), PathBuf::from);
        return base.join(APP_DIR_NAME_WINDOWS);
    }
    let base = get("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    base.join(APP_DIR_NAME_UNIX)
}

#[must_use]
pub fn config_dir() -> PathBuf {
    config_dir_from(cfg!(windows), &home_dir(), &|name| std::env::var(name).ok())
}

/// Directory storing runtime data (update downloads, single-instance lock, lifecycle log):
/// `KEYSWITCH_DATA_DIR`, else `%LOCALAPPDATA%\KeySwitchUA` on Windows and `$XDG_DATA_HOME/keyswitch-ua` elsewhere.
#[must_use]
pub fn data_dir_from(windows: bool, home: &Path, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    let get = |name: &str| env(name).filter(|value| !value.is_empty());
    if let Some(over) = get("KEYSWITCH_DATA_DIR") {
        return PathBuf::from(over);
    }
    if windows {
        let base = get("LOCALAPPDATA").map_or_else(|| home.join("AppData").join("Local"), PathBuf::from);
        return base.join(APP_DIR_NAME_WINDOWS);
    }
    let base = get("XDG_DATA_HOME").map_or_else(|| home.join(".local").join("share"), PathBuf::from);
    base.join(APP_DIR_NAME_UNIX)
}

#[must_use]
pub fn data_dir() -> PathBuf {
    data_dir_from(cfg!(windows), &home_dir(), &|name| std::env::var(name).ok())
}

fn default_true() -> bool {
    true
}

fn default_language() -> String {
    DEFAULT_LANGUAGE.to_owned()
}

fn default_convert_mode() -> String {
    DEFAULT_CONVERT_MODE.to_owned()
}

fn default_convert_hotkey() -> String {
    if cfg!(target_os = "macos") {
        DEFAULT_CUSTOM_HOTKEY_MACOS.to_owned()
    } else {
        DEFAULT_CUSTOM_HOTKEY_OTHER.to_owned()
    }
}

fn default_excluded_applications() -> Vec<String> {
    DEFAULT_EXCLUDED_APPLICATIONS.iter().map(|s| (*s).to_owned()).collect()
}

/// Complete, minimal user settings stored in `config.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsData {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_true")]
    pub start_hidden: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_convert_mode")]
    pub convert_mode: String,
    #[serde(default = "default_convert_hotkey")]
    pub convert_hotkey: String,
    #[serde(default = "default_excluded_applications")]
    pub excluded_applications: Vec<String>,
}

impl Default for SettingsData {
    fn default() -> Self {
        SettingsData {
            enabled: true,
            language: default_language(),
            autostart: false,
            start_hidden: true,
            close_to_tray: true,
            convert_mode: default_convert_mode(),
            convert_hotkey: default_convert_hotkey(),
            excluded_applications: default_excluded_applications(),
        }
    }
}

impl SettingsData {
    /// Normalize fields to valid values after loading from disk.
    pub fn sanitize(&mut self) {
        if self.language != LANG_UK && self.language != LANG_EN {
            DEFAULT_LANGUAGE.clone_into(&mut self.language);
        }
        if !ALL_CONVERT_MODES.contains(&self.convert_mode.as_str()) {
            DEFAULT_CONVERT_MODE.clone_into(&mut self.convert_mode);
        }
        self.convert_hotkey = self.convert_hotkey.trim().to_owned();
        let mut cleaned = Vec::new();
        for item in &self.excluded_applications {
            let trimmed = item.trim();
            if !trimmed.is_empty() && !cleaned.iter().any(|existing: &String| existing.eq_ignore_ascii_case(trimmed)) {
                cleaned.push(trimmed.to_owned());
            }
        }
        self.excluded_applications = cleaned;
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

type Callbacks = Arc<Mutex<Vec<(u64, SettingsCallback)>>>;

/// Thread-safe JSON settings store with change notifications.
pub struct SettingsStore {
    pub path: PathBuf,
    state: Mutex<SettingsData>,
    callbacks: Callbacks,
    next_callback: Mutex<u64>,
}

impl SettingsStore {
    /// Loads `config.json` from `path` (or `config_dir()/config.json` when `None`).
    #[must_use]
    pub fn new(path: Option<PathBuf>) -> SettingsStore {
        let store = SettingsStore {
            path: path.unwrap_or_else(|| config_dir().join(SETTINGS_FILE_NAME)),
            state: Mutex::new(SettingsData::default()),
            callbacks: Arc::new(Mutex::new(Vec::new())),
            next_callback: Mutex::new(0),
        };
        store.load();
        store
    }

    fn load(&self) {
        if let Ok(raw) = std::fs::read_to_string(&self.path)
            && let Ok(mut parsed) = ks_text::json::loads::<SettingsData>(&raw)
        {
            parsed.sanitize();
            *lock(&self.state) = parsed;
        }
    }

    /// Snapshot of current settings.
    #[must_use]
    pub fn snapshot(&self) -> SettingsData {
        lock(&self.state).clone()
    }

    /// Update settings in memory, persist to disk, and notify subscribers.
    pub fn update<F: FnOnce(&mut SettingsData)>(&self, mutate: F) -> io::Result<SettingsData> {
        let updated = {
            let mut guard = lock(&self.state);
            mutate(&mut guard);
            guard.sanitize();
            guard.clone()
        };
        self.save_data(&updated)?;
        self.notify(&updated);
        Ok(updated)
    }

    /// Reset all settings to defaults and persist.
    pub fn reset(&self) -> io::Result<SettingsData> {
        self.update(|data| *data = SettingsData::default())
    }

    fn save_data(&self, data: &SettingsData) -> io::Result<()> {
        create_parent(&self.path)?;
        let options = ks_text::JsonOptions { ensure_ascii: false, indent: Some(ks_text::Indent::Spaces(2)), ..ks_text::JsonOptions::default() };
        let text = ks_text::json::dumps(data, &options) + "\n";
        let temp = self.path.with_extension("json.tmp");
        write_text(&temp, &text)?;
        std::fs::rename(&temp, &self.path)?;
        Ok(())
    }

    fn notify(&self, data: &SettingsData) {
        let listeners: Vec<SettingsCallback> = lock(&self.callbacks).iter().map(|(_, cb)| Arc::clone(cb)).collect();
        for listener in listeners {
            listener(data);
        }
    }

    /// Subscribe to settings updates.
    pub fn subscribe(&self, callback: SettingsCallback) -> Unsubscribe {
        let id = {
            let mut next = lock(&self.next_callback);
            *next += 1;
            *next
        };
        lock(&self.callbacks).push((id, callback));
        let callbacks = Arc::clone(&self.callbacks);
        Box::new(move || {
            lock(&callbacks).retain(|(held, _)| *held != id);
        })
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn defaults_use_ukrainian_and_double_shift() {
        let data = SettingsData::default();
        assert!(data.enabled);
        assert_eq!(data.language, "uk");
        assert!(!data.autostart);
        assert!(data.start_hidden);
        assert!(data.close_to_tray);
        assert_eq!(data.convert_mode, "double_shift");
        assert_eq!(data.excluded_applications, vec!["keepassxc", "1password", "bitwarden"]);
    }

    #[test]
    fn sanitize_fixes_invalid_values() {
        let mut data = SettingsData {
            language: "fr".to_owned(),
            convert_mode: "bogus".to_owned(),
            excluded_applications: vec!["  Code ".to_owned(), "code".to_owned(), String::new()],
            ..SettingsData::default()
        };
        data.sanitize();
        assert_eq!(data.language, "uk");
        assert_eq!(data.convert_mode, "double_shift");
        assert_eq!(data.excluded_applications, vec!["Code"]);
    }

    #[test]
    fn store_persists_and_reloads() {
        let dir = std::env::temp_dir().join(format!("keyswitch-ua-cfg-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = std::fs::remove_dir_all(&dir);
        let store = SettingsStore::new(Some(path.clone()));
        store
            .update(|s| {
                s.language = "en".to_owned();
                s.autostart = true;
                s.excluded_applications.push("slack".to_owned());
            })
            .expect("save works");
        let reloaded = SettingsStore::new(Some(path));
        let snap = reloaded.snapshot();
        assert_eq!(snap.language, "en");
        assert!(snap.autostart);
        assert!(snap.excluded_applications.contains(&"slack".to_owned()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
