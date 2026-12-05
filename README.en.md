# KeySwitch UA

[Українська](README.md) · [**English**](README.en.md)

[![GitHub release](https://img.shields.io/github/v/release/AndriyBalakalchuk/keyswitch-ua)](https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/latest)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

Typed `ghbdsn` instead of `привіт`? Tap **Shift** twice and the word is retyped in the right layout.

**KeySwitch UA** is a small, free app for **macOS**, **Windows** and **Linux (X11 and Wayland)**. It switches the **last typed word** or the **selected text** between the **EN / UA / RU** keyboard layouts installed on your system. It runs entirely on your computer, sends nothing over the network, and never switches anything on its own without your command.

---

## Features

- **Last word.** Tap Shift twice and the word you just typed is retyped in the next layout: `EN → UA → RU → EN`. Tap again to keep cycling.
- **Selected text.** Select some text and press the same shortcut. The whole selection is converted, skipping layouts where the text would look the same (for example, words spelled identically in UA and RU).
- **A single Shift works as usual.** Single presses and the system's own layout switching are left alone.
- **Your own shortcut.** Choose double `Shift` (default), double left or right `Shift`, double `Ctrl`, or a custom combination (for example `Ctrl+Alt+K` or `Pause`).
- **App exclusions.** List apps where KeySwitch UA should stay out of the way: pick them from your installed apps or type a name.
- **Nothing extra.** It lives in the system tray (the menu bar on macOS). No sounds, notifications, hints next to the cursor, or automatic switching.
- **Interface in Ukrainian and English.**
- **Launch at login** with a single switch in Settings.

---

## Installation

Download the file for your system from the [latest release](https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/latest):

| System | File | How to install |
|---|---|---|
| **macOS 13+** (Apple Silicon) | `KeySwitch-<version>-macos-arm64.zip` | Unzip and move `KeySwitch.app` to Applications (`/Applications`). |
| **macOS 13+** (Intel) | `KeySwitch-<version>-macos-x86_64.zip` | Same. |
| **Windows 10/11** (x64 or ARM64) | `KeySwitch-Setup-<version>-<arch>.exe` | Run the installer. A portable archive `KeySwitch-<version>-windows-<arch>.zip` is also available. |
| **Linux** (Ubuntu 24.04+ / Debian) | `keyswitch_<version>_amd64.deb` | `sudo apt install ./keyswitch_<version>_amd64.deb` |

Not sure which Mac you have? Open  → About This Mac: if it says Chip Apple M1/M2/M3…, get `arm64`; if it says Processor Intel, get `x86_64`.

### First launch on macOS

1. The app is signed with the project's own certificate rather than an Apple Developer ID, so macOS will first warn about an unidentified developer. Open `KeySwitch.app` from the context menu (right-click → **Open**), or click **Open Anyway** in *System Settings → Privacy & Security*.
2. Grant two permissions in *System Settings → Privacy & Security*:
   - **Accessibility**, so the app can retype text and recognize password fields;
   - **Input Monitoring**, so the app can hear key presses. Without it, double Shift does nothing.

Updates are signed with the same certificate, so you won't need to grant the permissions again after updating.

### Linux: X11 and Wayland

- On **X11** the app works right after installation.
- On **Wayland** (GNOME, KDE Plasma, sway) the system doesn't let apps hear the keyboard without a separate permission. Turn it on once with:
  ```bash
  keyswitch --enable-wayland-input
  ```
  To turn it off: `keyswitch --disable-wayland-input`. For GNOME Shell the package also installs the `keyswitch@io.github.andriybalakalchuk.KeySwitchUA` extension, which tells the app the current layout and the active window.

---

## How to use it

1. Start KeySwitch UA. Its icon appears in the tray (or the macOS menu bar).
2. Type as usual. If a word comes out in the wrong layout, tap **Shift** twice right away.
3. To fix a longer piece of text, select it and press the same shortcut. Each further press moves the selection to the next layout.
4. Click the icon to open Settings: shortcut, exclusions, interface language, launch at login, updates.

### Where it won't work

- **Password fields** are skipped on purpose.
- **Excluded apps** that you added in Settings.
- **Selected text in terminals** (Terminal, iTerm2, Windows Terminal and others): the paste would land on the command line instead of over the selection.
- **Selections longer than 1000 characters or spanning several lines** are left unchanged.

Some apps (browsers, Electron apps such as Slack, Telegram and VS Code) don't tell the system which text is selected. In those, KeySwitch UA briefly copies the selection through the clipboard, converts it, pastes the result, and puts back whatever was on the clipboard before.

---

## Privacy

- **Everything happens on your computer.** Key presses, words and clipboard contents are never sent over the network or written to disk. There is no history of what you typed.
- **No background network requests.** The app goes online only when you press the update button yourself.
- **Password fields are skipped**, based on the system accessibility services (macOS Accessibility, Windows UI Automation, Linux AT-SPI).
- **The diagnostic log** holds only technical events, never typed words or clipboard contents.

## Updates

The app doesn't update itself. In Settings, press **Check for updates** and it will look at [GitHub Releases](https://github.com/AndriyBalakalchuk/keyswitch-ua/releases). If there is a new version, **Install update** downloads it, checks it against `SHA256SUMS`, and installs it. New versions come out often, with every fix.

---

## Something not working?

Open an [issue](https://github.com/AndriyBalakalchuk/keyswitch-ua/issues) and include:

- your system and its version (on Linux, also X11 or Wayland);
- the app where switching didn't work (for example, "Google Chrome, search box");
- what you did and what happened.

The diagnostic output and the diagnostic log help a lot (neither contains your words):

| System | Diagnostics | Log |
|---|---|---|
| **macOS** | `/Applications/KeySwitch.app/Contents/MacOS/KeySwitch --diagnose` | `~/Library/Application Support/KeySwitchUA/keyswitch-ua.log` |
| **Windows** | `"%LOCALAPPDATA%\Programs\KeySwitchUA\KeySwitch.exe" --diagnose > diagnose.txt` (the result goes to `diagnose.txt`) | `%APPDATA%\KeySwitchUA\keyswitch-ua.log` |
| **Linux** | `keyswitch --diagnose` | `~/.local/share/keyswitch-ua/keyswitch-ua.log` |

### Settings file and command-line options

Settings are stored in `config.json`:

- **macOS:** `~/Library/Application Support/KeySwitchUA/config.json`
- **Windows:** `%APPDATA%\KeySwitchUA\config.json`
- **Linux:** `~/.config/keyswitch-ua/config.json`

Command-line options:

- `--hidden` — start minimized to the tray;
- `--diagnose` — print diagnostics: session, detected layouts, granted permissions;
- `--version` — print the version.

---

## For developers

The app is written in Rust. Building it needs the [Rust toolchain](https://rustup.rs) (edition 2024).

```bash
# macOS: the binary, or a ready .app and .zip
cargo build --release -p ks-mac
./packaging/build-rust-macos.sh dist

# Linux: needs build-essential, libgtk-4-dev, libadwaita-1-dev
./run.sh                               # build and run
./packaging/build-rust-deb.sh dist     # build the .deb
```

```powershell
# Windows: the binary, or the installer (needs Inno Setup 6) and a portable zip
cargo build --release -p ks-win
.\packaging\build-rust.ps1 -OutputDirectory dist
```

Tests and lints:

```bash
cargo clippy -p ks-cast -p ks-backend -p ks-text -p ks-config -p ks-engine -p ks-updates -p ks-ui --all-targets
cargo test -p ks-cast -p ks-backend -p ks-text -p ks-config -p ks-engine -p ks-updates -p ks-ui
```

The platform crates (`ks-mac`, `ks-win`, `ks-linux`) are tested on their own systems.

### Repository layout

| Crate | What it does |
|---|---|
| `ks-text` | The `us` / `ua` / `ru` layouts and character conversion tables |
| `ks-engine` | The engine: shortcuts, last word, exclusions |
| `ks-config` | Settings, layout indicator, selected-text conversion |
| `ks-backend` | The shared interface of the platform input backends |
| `ks-updates` | GitHub release checks and SHA-256 verification |
| `ks-ui` | Interface translations (`uk` / `en`) and the tray icon state |
| `ks-mac` | macOS: `CGEventTap`, Accessibility, AppKit |
| `ks-win` | Windows: `WH_KEYBOARD_LL`, UI Automation, Win32 |
| `ks-linux` | Linux: X11 / Wayland, AT-SPI, StatusNotifierItem, GTK4 / Libadwaita |

Pull requests are welcome. Every PR is built and tested automatically on all three systems.

---

## License

[GNU GPL v3.0 or later](LICENSE).
KeySwitch UA is a fork of KeySwitch, simplified and adapted for Ukrainian and for maximum privacy.
