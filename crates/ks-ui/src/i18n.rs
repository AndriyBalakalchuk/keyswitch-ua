//! Interface localization: Ukrainian (`uk`, default) and English (`en`).

use ks_config::constants::{
    LANG_EN, LANG_UK, MODE_CUSTOM, MODE_DOUBLE_CTRL, MODE_DOUBLE_SHIFT, MODE_DOUBLE_SHIFT_L, MODE_DOUBLE_SHIFT_R,
};
use ks_engine::HotkeyProblem;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UiLang {
    #[default]
    Uk,
    En,
}

impl UiLang {
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case(LANG_EN) { Self::En } else { Self::Uk }
    }

    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Uk => LANG_UK,
            Self::En => LANG_EN,
        }
    }
}

pub const LANGUAGE_CHOICES: [(&str, &str); 2] = [(LANG_UK, "Українська"), (LANG_EN, "English")];

#[derive(Clone, Copy, Debug)]
pub struct UiStrings {
    pub app_name: &'static str,
    pub window_title: &'static str,
    pub subtitle: &'static str,
    pub language_label: &'static str,
    pub trigger_label: &'static str,
    pub mode_double_shift: &'static str,
    pub mode_double_shift_l: &'static str,
    pub mode_double_shift_r: &'static str,
    pub mode_double_ctrl: &'static str,
    pub mode_custom: &'static str,
    pub custom_hotkey_label: &'static str,
    pub custom_hotkey_placeholder: &'static str,
    pub apply_button: &'static str,
    pub autostart_label: &'static str,
    pub enabled_label: &'static str,
    pub exclusions_label: &'static str,
    pub exclusions_hint: &'static str,
    pub app_picker_placeholder: &'static str,
    pub add_button: &'static str,
    pub remove_button: &'static str,
    pub save_exclusions_button: &'static str,
    pub updates_label: &'static str,
    pub check_updates_button: &'static str,
    pub install_update_button: &'static str,
    pub updates_privacy_note: &'static str,
    pub update_idle: &'static str,
    pub update_checking: &'static str,
    pub update_current_prefix: &'static str,
    pub update_available_prefix: &'static str,
    pub update_downloading_prefix: &'static str,
    pub update_installing_prefix: &'static str,
    pub update_error_prefix: &'static str,
    pub update_open_release_button: &'static str,
    pub version_prefix: &'static str,
    pub tray_settings: &'static str,
    pub tray_enabled: &'static str,
    pub tray_quit: &'static str,
    pub tray_permission_wait: &'static str,
    pub tray_open_accessibility: &'static str,
    pub permission_banner: &'static str,
    pub quit_button: &'static str,
    pub hotkey_err_empty: &'static str,
    pub hotkey_err_unknown: &'static str,
    pub hotkey_err_modifier_only: &'static str,
    pub hotkey_err_needs_modifier: &'static str,
    pub saved_status: &'static str,
    pub section_general: &'static str,
    pub status_caption: &'static str,
    pub status_on: &'static str,
    pub status_off: &'static str,
    pub status_waiting: &'static str,
}

const UK: UiStrings = UiStrings {
    app_name: "KeySwitch UA",
    window_title: "KeySwitch UA — Налаштування",
    subtitle: "Перемикання останнього слова або виділеного тексту між EN / UA / RU",
    language_label: "Мова інтерфейсу",
    trigger_label: "Клавіша перемикання",
    mode_double_shift: "Подвійний Shift (рекомендовано)",
    mode_double_shift_l: "Подвійний лівий Shift",
    mode_double_shift_r: "Подвійний правий Shift",
    mode_double_ctrl: "Подвійний Ctrl",
    mode_custom: "Власна комбінація",
    custom_hotkey_label: "Комбінація клавіш",
    custom_hotkey_placeholder: "Напр.: Pause або Ctrl+Alt+K",
    apply_button: "Застосувати",
    autostart_label: "Автозапуск разом із системою",
    enabled_label: "Увімкнено",
    exclusions_label: "Програми-виключення",
    exclusions_hint: "У цих програмах розкладка не змінюється (по одному імені на рядок):",
    app_picker_placeholder: "Обрати встановлену програму…",
    add_button: "Додати",
    remove_button: "Видалити",
    save_exclusions_button: "Зберегти виключення",
    updates_label: "Оновлення",
    check_updates_button: "Перевірити оновлення",
    install_update_button: "Встановити оновлення",
    updates_privacy_note: "Без фонових запитів в інтернет — перевірка виконується лише за натисканням кнопки.",
    update_idle: "Оновлення не перевірялись",
    update_checking: "Перевірка оновлень…",
    update_current_prefix: "Встановлено актуальну версію",
    update_available_prefix: "Доступна нова версія",
    update_downloading_prefix: "Завантаження",
    update_installing_prefix: "Встановлення версії",
    update_error_prefix: "Помилка оновлення",
    update_open_release_button: "Відкрити сторінку релізу",
    version_prefix: "Версія",
    tray_settings: "Налаштування…",
    tray_enabled: "Увімкнено",
    tray_quit: "Вихід",
    tray_permission_wait: "Очікування доступу до клавіатури",
    tray_open_accessibility: "Відкрити налаштування доступу…",
    permission_banner: "Увімкніть KeySwitch UA у Системних параметрах → Приватність і безпека: «Універсальний доступ» (Accessibility) і «Контроль вводу» (Input Monitoring).",
    quit_button: "Вийти з програми",
    hotkey_err_empty: "Введіть комбінацію клавіш",
    hotkey_err_unknown: "Невідома клавіша",
    hotkey_err_modifier_only: "Додайте основну клавішу до модифікатора",
    hotkey_err_needs_modifier: "Звичайну літеру потрібно поєднати з Ctrl, Alt або Cmd",
    saved_status: "Збережено",
    section_general: "Основне",
    status_caption: "Поточна розкладка",
    status_on: "Працює",
    status_off: "Призупинено",
    status_waiting: "Немає доступу",
};

const EN: UiStrings = UiStrings {
    app_name: "KeySwitch UA",
    window_title: "KeySwitch UA — Settings",
    subtitle: "Convert last typed word or selected text across EN / UA / RU",
    language_label: "Interface language",
    trigger_label: "Conversion shortcut",
    mode_double_shift: "Double Shift (recommended)",
    mode_double_shift_l: "Double Left Shift",
    mode_double_shift_r: "Double Right Shift",
    mode_double_ctrl: "Double Ctrl",
    mode_custom: "Custom shortcut",
    custom_hotkey_label: "Shortcut",
    custom_hotkey_placeholder: "e.g. Pause or Ctrl+Alt+K",
    apply_button: "Apply",
    autostart_label: "Launch at login",
    enabled_label: "Enabled",
    exclusions_label: "Excluded applications",
    exclusions_hint: "Layout conversion is disabled inside these apps (one per line):",
    app_picker_placeholder: "Pick an installed application…",
    add_button: "Add",
    remove_button: "Remove",
    save_exclusions_button: "Save exclusions",
    updates_label: "Updates",
    check_updates_button: "Check for updates",
    install_update_button: "Install update",
    updates_privacy_note: "No background network requests — updates are checked only when you click the button.",
    update_idle: "Not checked yet",
    update_checking: "Checking for updates…",
    update_current_prefix: "You have the latest version",
    update_available_prefix: "New version available",
    update_downloading_prefix: "Downloading",
    update_installing_prefix: "Installing version",
    update_error_prefix: "Update failed",
    update_open_release_button: "Open release page",
    version_prefix: "Version",
    tray_settings: "Settings…",
    tray_enabled: "Enabled",
    tray_quit: "Quit",
    tray_permission_wait: "Waiting for keyboard permission",
    tray_open_accessibility: "Open Privacy Settings…",
    permission_banner: "Allow KeySwitch UA in System Settings → Privacy & Security under both Accessibility and Input Monitoring.",
    quit_button: "Quit",
    hotkey_err_empty: "Enter a shortcut",
    hotkey_err_unknown: "Unknown key",
    hotkey_err_modifier_only: "Add a main key to the modifier",
    hotkey_err_needs_modifier: "Combine a regular letter with Ctrl, Alt, or Cmd",
    saved_status: "Saved",
    section_general: "General",
    status_caption: "Current layout",
    status_on: "Active",
    status_off: "Paused",
    status_waiting: "No access yet",
};

#[must_use]
pub fn strings(lang: UiLang) -> &'static UiStrings {
    match lang {
        UiLang::Uk => &UK,
        UiLang::En => &EN,
    }
}

#[must_use]
pub fn trigger_choices(lang: UiLang) -> [(&'static str, &'static str); 5] {
    let s = strings(lang);
    [
        (MODE_DOUBLE_SHIFT, s.mode_double_shift),
        (MODE_DOUBLE_SHIFT_L, s.mode_double_shift_l),
        (MODE_DOUBLE_SHIFT_R, s.mode_double_shift_r),
        (MODE_DOUBLE_CTRL, s.mode_double_ctrl),
        (MODE_CUSTOM, s.mode_custom),
    ]
}

#[must_use]
pub fn hotkey_problem_text(lang: UiLang, problem: HotkeyProblem) -> &'static str {
    let s = strings(lang);
    match problem {
        HotkeyProblem::Empty => s.hotkey_err_empty,
        HotkeyProblem::UnknownKey => s.hotkey_err_unknown,
        HotkeyProblem::ModifierOnly => s.hotkey_err_modifier_only,
        HotkeyProblem::PlainLetterNeedsModifier => s.hotkey_err_needs_modifier,
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_ukrainian_and_switches_to_english() {
        assert_eq!(UiLang::from_code("uk"), UiLang::Uk);
        assert_eq!(UiLang::from_code(""), UiLang::Uk);
        assert_eq!(UiLang::from_code("en"), UiLang::En);
        assert_eq!(strings(UiLang::Uk).check_updates_button, "Перевірити оновлення");
        assert_eq!(strings(UiLang::En).check_updates_button, "Check for updates");
    }
}
