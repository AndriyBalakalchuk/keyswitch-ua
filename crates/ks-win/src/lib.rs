//! The Windows platform of KeySwitch UA: keyboard hook, 3-layout switching (EN/UA/RU),
//! selection conversion, UIA password-field detection, tray icon, and Win32 settings window.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(clippy::disallowed_types, clippy::disallowed_macros, clippy::disallowed_methods, reason = "windows_app builds a JSON diagnostic summary")]

pub mod constants;
#[cfg(windows)]
pub mod desktop_app;
pub mod log;
#[cfg(windows)]
pub mod settings_window;
#[cfg(windows)]
pub mod tray;
pub mod tray_icon;
pub use ks_ui::tray_model;
pub mod windows_app;
pub mod windows_backend;
#[cfg(windows)]
pub mod windows_context;
pub mod windows_instance;
pub mod windows_native;
#[cfg(windows)]
pub mod windows_registry;
pub mod windows_system;
pub mod winhttp;
