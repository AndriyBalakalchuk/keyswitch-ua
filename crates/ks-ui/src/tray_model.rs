//! Minimal tray icon state and localized menu entries.

use ks_config::indicator::layout_label_for;

use crate::i18n::{UiLang, strings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    ShowSettings,
    ToggleEngine,
    OpenPermissionSettings,
    QuitApplication,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayState {
    pub group: i64,
    pub layout_codes: Vec<String>,
    pub enabled: bool,
    pub language: UiLang,
    pub awaiting_permission: bool,
}

impl Default for TrayState {
    fn default() -> Self {
        TrayState {
            group: 0,
            layout_codes: vec!["us".to_owned(), "ua".to_owned()],
            enabled: true,
            language: UiLang::Uk,
            awaiting_permission: false,
        }
    }
}

impl TrayState {
    #[must_use]
    pub fn label(&self) -> &'static str {
        if !self.enabled {
            return "||";
        }
        layout_label_for(self.group, &self.layout_codes)
    }

    #[must_use]
    pub fn layout_code(&self) -> &str {
        usize::try_from(self.group)
            .ok()
            .and_then(|idx| self.layout_codes.get(idx))
            .map_or("", String::as_str)
    }

    #[must_use]
    pub fn title(&self) -> String {
        format!("KeySwitch UA — {}", self.label())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MenuEntry {
    pub label: String,
    pub action: Option<TrayAction>,
    pub checked: Option<bool>,
    pub enabled: bool,
    pub separator: bool,
    pub default: bool,
}

fn line(label: &str, action: Option<TrayAction>, checked: Option<bool>, enabled: bool, default: bool) -> MenuEntry {
    MenuEntry { label: label.to_owned(), action, checked, enabled, separator: false, default }
}

fn separator() -> MenuEntry {
    MenuEntry { separator: true, ..MenuEntry::default() }
}

#[must_use]
pub fn menu_entries(state: &TrayState) -> Vec<MenuEntry> {
    let s = strings(state.language);
    if state.awaiting_permission {
        return vec![
            line(s.tray_permission_wait, None, None, false, false),
            line(s.tray_open_accessibility, Some(TrayAction::OpenPermissionSettings), None, true, true),
            separator(),
            line(s.tray_quit, Some(TrayAction::QuitApplication), None, true, false),
        ];
    }
    vec![
        line(s.tray_settings, Some(TrayAction::ShowSettings), None, true, true),
        line(s.tray_enabled, Some(TrayAction::ToggleEngine), Some(state.enabled), true, false),
        separator(),
        line(s.tray_quit, Some(TrayAction::QuitApplication), None, true, false),
    ]
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn builds_minimal_localized_tray_menu() {
        let state = TrayState {
            group: 1,
            layout_codes: vec!["us".to_owned(), "ua".to_owned(), "ru".to_owned()],
            enabled: true,
            language: UiLang::Uk,
            awaiting_permission: false,
        };
        assert_eq!(state.label(), "UA");
        let entries = menu_entries(&state);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].label, "Налаштування…");
        assert_eq!(entries[1].checked, Some(true));
        assert_eq!(entries[3].label, "Вихід");
    }
}
