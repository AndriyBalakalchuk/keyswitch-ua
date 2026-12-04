//! Shared UI localization (Ukrainian default + English), minimal tray menu, and manual update view model.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![forbid(unsafe_code)]

pub mod i18n;
pub mod tray_model;
pub mod update_view;

pub use i18n::{UiLang, UiStrings, strings};
pub use tray_model::{MenuEntry, TrayAction, TrayState, menu_entries};
pub use update_view::{NoUpdates, UpdateView, update_view};
