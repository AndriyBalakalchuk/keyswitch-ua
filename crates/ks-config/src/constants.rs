//! Application-wide configuration constants and defaults.

pub const BYTES_PER_KIBIBYTE: u64 = 1024;
pub const BYTES_PER_MEBIBYTE: u64 = BYTES_PER_KIBIBYTE * BYTES_PER_KIBIBYTE;

/// Application folder name under XDG / AppData.
pub const APP_DIR_NAME_UNIX: &str = "keyswitch-ua";
pub const APP_DIR_NAME_WINDOWS: &str = "KeySwitchUA";
pub const SETTINGS_FILE_NAME: &str = "config.json";
/// What the copy of a settings file that could not be understood is called, beside the file itself.
pub const SETTINGS_BROKEN_SUFFIX: &str = ".broken";
/// How many times the settings file is tried when another program (an antivirus, a backup, a cloud folder) holds it.
pub const SETTINGS_BUSY_ATTEMPTS: u32 = 10;
/// The pause between those tries.
pub const SETTINGS_BUSY_PAUSE: std::time::Duration = std::time::Duration::from_millis(30);

/// Rotation budget for the minimal lifecycle log (`keyswitch-ua.log`).
pub const DEFAULT_LOG_ROTATION: (u64, u64) = (512 * BYTES_PER_KIBIBYTE, 1);

/// Maximum code point of the Basic Multilingual Plane.
pub const BASIC_MULTILINGUAL_PLANE_MAX_CODEPOINT: u32 = 0xFFFF;
/// Maximum number of characters converted in a single selection command.
pub const SELECTION_COMMAND_MAX_CHARACTERS: usize = 1000;
/// Maximum number of keystrokes remembered for the current/last word.
pub const MAX_WORD_STROKES: usize = 256;

/// Supported UI language codes.
pub const LANG_UK: &str = "uk";
pub const LANG_EN: &str = "en";
pub const DEFAULT_LANGUAGE: &str = LANG_UK;

/// Supported conversion trigger modes.
pub const MODE_DOUBLE_SHIFT: &str = "double_shift";
pub const MODE_DOUBLE_SHIFT_L: &str = "double_shift_l";
pub const MODE_DOUBLE_SHIFT_R: &str = "double_shift_r";
pub const MODE_DOUBLE_CTRL: &str = "double_ctrl";
pub const MODE_CUSTOM: &str = "custom";
pub const DEFAULT_CONVERT_MODE: &str = MODE_DOUBLE_SHIFT;

pub const ALL_CONVERT_MODES: [&str; 5] = [
    MODE_DOUBLE_SHIFT,
    MODE_DOUBLE_SHIFT_L,
    MODE_DOUBLE_SHIFT_R,
    MODE_DOUBLE_CTRL,
    MODE_CUSTOM,
];

/// Default custom hotkey when switching to custom mode on macOS vs Windows/Linux.
pub const DEFAULT_CUSTOM_HOTKEY_MACOS: &str = "Ctrl+Alt+K";
pub const DEFAULT_CUSTOM_HOTKEY_OTHER: &str = "Pause";

/// Default excluded applications (password managers).
pub const DEFAULT_EXCLUDED_APPLICATIONS: [&str; 3] = ["keepassxc", "1password", "bitwarden"];

/// Default inter-key pause (ms) for remote-control windows on Windows.
pub const DEFAULT_REMOTE_KEY_INTERVAL_MS: i64 = 15;
