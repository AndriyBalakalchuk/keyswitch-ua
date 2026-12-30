//! Localized presentation state for manual update checks and installation.

use std::fmt::Display;

use ks_updates::{UpdateController, UpdateObserver, UpdatePhase, UpdateSnapshot};

use crate::i18n::{UiLang, strings};

/// UI view state for the Updates section of the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateView {
    pub status_text: String,
    pub check_enabled: bool,
    pub show_install: bool,
    pub install_enabled: bool,
    pub open_release_enabled: bool,
    pub release_url: String,
    pub progress: u64,
}

#[must_use]
pub fn update_view(snapshot: &UpdateSnapshot, lang: UiLang, can_install_in_app: bool) -> UpdateView {
    let s = strings(lang);
    let busy = matches!(snapshot.phase, UpdatePhase::Checking | UpdatePhase::Downloading | UpdatePhase::Installing);
    let status_text = match snapshot.phase {
        UpdatePhase::Idle => s.update_idle.to_owned(),
        UpdatePhase::Checking => s.update_checking.to_owned(),
        UpdatePhase::Current => format!("{} {}", s.update_current_prefix, snapshot.current_version),
        UpdatePhase::Available => format!("{} {}", s.update_available_prefix, snapshot.available_version),
        UpdatePhase::Downloading => format!("{} {}: {}%", s.update_downloading_prefix, snapshot.available_version, snapshot.progress),
        UpdatePhase::Installing => format!("{} {}", s.update_installing_prefix, snapshot.available_version),
        UpdatePhase::Error => format!("{}: {}", s.update_error_prefix, snapshot.message),
    };
    // A release whose update failed is still there, and can be installed again without another check.
    let available = snapshot.phase == UpdatePhase::Available || (snapshot.phase == UpdatePhase::Error && !snapshot.available_version.is_empty());
    UpdateView {
        status_text,
        check_enabled: !busy,
        show_install: available && can_install_in_app,
        install_enabled: available && can_install_in_app,
        open_release_enabled: !snapshot.release_url.is_empty(),
        release_url: snapshot.release_url.clone(),
        progress: snapshot.progress,
    }
}

/// Fallback no-op controller when version parsing or platform updater is unavailable.
pub struct NoUpdates {
    version: String,
}

impl NoUpdates {
    #[must_use]
    pub fn new(version: &str) -> Self {
        NoUpdates { version: version.to_owned() }
    }
}

impl UpdateController for NoUpdates {
    fn snapshot(&self) -> UpdateSnapshot {
        UpdateSnapshot::new(UpdatePhase::Idle, "", self.version.clone())
    }
    fn subscribe(&self, callback: UpdateObserver) {
        callback(&self.snapshot());
    }
    fn check(&self, _automatic: bool, _install_automatically: bool) -> bool {
        false
    }
    fn install_available(&self) -> bool {
        false
    }
    fn installation_failed(&self, _error: &dyn Display) {}
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn shows_install_button_only_when_update_available() {
        let idle = UpdateSnapshot::new(UpdatePhase::Idle, "", "1.0.0");
        let v_idle = update_view(&idle, UiLang::Uk, true);
        assert!(v_idle.check_enabled && !v_idle.show_install);

        let mut avail = UpdateSnapshot::new(UpdatePhase::Available, "", "1.0.0");
        avail.available_version = "1.1.0".to_owned();
        avail.release_url = "https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/tag/v1.1.0".to_owned();
        let v_avail = update_view(&avail, UiLang::En, true);
        assert!(v_avail.check_enabled && v_avail.show_install && v_avail.install_enabled);
        assert_eq!(v_avail.status_text, "New version available 1.1.0");

        // An update that failed can be tried again; a check that failed has nothing to install.
        avail.phase = UpdatePhase::Error;
        let v_failed = update_view(&avail, UiLang::Uk, true);
        assert!(v_failed.check_enabled && v_failed.install_enabled && v_failed.open_release_enabled);
        assert!(!update_view(&avail, UiLang::Uk, false).show_install);
        assert!(!update_view(&UpdateSnapshot::new(UpdatePhase::Error, "", "1.0.0"), UiLang::Uk, true).show_install);
    }
}
