//! KeySwitch UA on Linux: X11 & Wayland backends (EN/UA/RU), AT-SPI password-field detection,
//! StatusNotifierItem tray, and minimal GTK4/libadwaita settings window.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(clippy::disallowed_types, clippy::disallowed_macros, clippy::disallowed_methods, reason = "linux_app builds a JSON diagnostic summary")]

pub mod atspi_bus;
pub mod atspi_context;
pub mod cinnamon_native;
pub mod constants;
pub mod desktop_backend;
pub mod gtk_app;
pub mod gtk_window;
pub use ks_updates::http_curl;
pub mod keysym_names;
pub mod keysym_table;
pub mod linux_app;
pub mod platform;
pub mod system;
pub mod system_keys;
pub mod system_keys_native;
pub mod tray;
pub mod wayland_access;
pub mod wayland_backend;
pub mod wayland_constants;
pub mod wayland_desktop;
pub mod wayland_helper;
pub mod wayland_native;
pub mod x11_backend;
pub mod x11_native;
pub mod xkb_keymap;
