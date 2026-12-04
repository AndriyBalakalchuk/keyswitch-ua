//! The macOS platform of KeySwitch UA: Quartz event tap, input sources (EN / UA / RU),
//! pasteboard selection conversion, password-field detection, menu bar item, and settings window.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(clippy::disallowed_types, clippy::disallowed_macros, clippy::disallowed_methods, reason = "macos_app builds a small JSON diagnostic summary")]

pub mod constants;
pub mod macos_app;
pub mod macos_backend;
pub mod macos_context;
pub mod macos_main_thread;
pub mod macos_system;
pub mod macos_tray_native;
pub mod macos_update;

#[cfg(target_os = "macos")]
pub mod desktop_app;
#[cfg(target_os = "macos")]
pub mod macos_native;
#[cfg(target_os = "macos")]
pub mod macos_objc;
#[cfg(target_os = "macos")]
pub mod settings_window;
