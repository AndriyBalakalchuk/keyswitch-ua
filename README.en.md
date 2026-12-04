# KeySwitch UA

[Українська](README.md) · [**English**](README.en.md)

[![GitHub release](https://img.shields.io/github/v/release/AndriyBalakalchuk/keyswitch-ua)](https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/latest)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**KeySwitch UA** is a lightweight, fast, privacy-first cross-platform utility for **macOS**, **Windows**, and **Linux (X11 & Wayland)** that converts the **last typed word** or **currently selected text** cyclically across your installed **EN / UA / RU** keyboard layouts using a single shortcut (**Double Shift** by default).

---

## Features

- **Convert last typed word:** typed a word in the wrong layout (`ghbdsn` → `привіт`)? Tap **Shift twice** and the word is re-typed in the next installed layout (`EN → UA → RU → EN`).
- **Convert selected text:** select any text and press the **same shortcut** to convert all selected characters cyclically across installed layouts, automatically skipping no-op steps (e.g. words identical in Ukrainian and Russian).
- **Single Shift left untouched:** standard OS layout switching is never intercepted.
- **Configurable trigger shortcut:** choose in Settings between:
  - Double `Shift` (default)
  - Double Left `Shift`
  - Double Right `Shift`
  - Double `Ctrl`
  - Custom shortcut (e.g. `Ctrl+Alt+K` or `Pause`)
- **Application exclusions (blacklist):** pick installed apps or add process/app names manually so KeySwitch UA never interferes inside excluded apps.
- **Tray-first minimal UX:** starts hidden in the system tray by default; clicking the tray icon opens a compact single-window Settings UI. No sounds, no notifications, no floating caret hints, and no intrusive auto-switching.
- **Bilingual UI:** **Ukrainian** (default) and **English**.
- **Autostart toggle:** enable or disable launch at login directly in Settings.

---

## Privacy & Security

- **100% local processing:** no keystrokes, typed words, or clipboard contents are ever transmitted over the network or written to disk (zero word-history files).
- **Zero background network traffic:** the app makes no background HTTP requests.
- **Password field protection:** password inputs are automatically skipped via OS accessibility APIs (macOS Accessibility, Windows UI Automation, Linux AT-SPI / GNOME Wayland).
- **Manual SHA-256 verified updates:** GitHub Releases (`AndriyBalakalchuk/keyswitch-ua`) are checked only when you explicitly click **Check for updates**, and packages are downloaded and verified against `SHA256SUMS` only when you click **Install update**.

---

## Installation

Prebuilt packages are published on [GitHub Releases](https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/latest):

| Platform | Asset | Notes |
|---|---|---|
| **macOS** (Apple Silicon / Intel, macOS 13+) | `KeySwitch-<ver>-macos-arm64.zip` / `x86_64.zip` | Extract `KeySwitch.app` to `/Applications` and allow it in *System Settings → Privacy & Security* under both **Accessibility** and **Input Monitoring**. |
| **Windows** (10/11 x64, ARM64) | `KeySwitch-Setup-<ver>-<arch>.exe` or `KeySwitch-<ver>-windows-<arch>.zip` | Run the installer or unpack the portable archive. |
| **Linux** (Ubuntu 24.04+ / Debian, X11 & Wayland) | `keyswitch_<ver>_amd64.deb` | Install with `sudo apt install ./keyswitch_<ver>_amd64.deb`. |

### First launch on macOS

Builds are signed with the project's own certificate, not an Apple Developer ID, so macOS asks for confirmation on the first launch: open `KeySwitch.app` with **Open** from its context menu (or *System Settings → Privacy & Security → Open Anyway*). Then grant **Accessibility** and **Input Monitoring**: without the second, macOS withholds key presses from the app and double Shift has nothing to convert. Updates are signed with the same certificate, so the permissions survive updates.

### Linux Wayland Notes

- On **X11**, switching works immediately out of the box.
- On **Wayland** (GNOME, KDE Plasma, sway), grant `uinput`/`evdev` input access with:
  ```bash
  keyswitch --enable-wayland-input
  ```
  (revoke with `keyswitch --disable-wayland-input`). The `.deb` package also ships the GNOME Shell bridge extension `keyswitch@io.github.andriybalakalchuk.KeySwitchUA`.

---

## Configuration & Files

| Platform | Settings (`config.json`) | Diagnostic log (never logs user text) |
|---|---|---|
| **macOS** | `~/Library/Application Support/KeySwitchUA/config.json` | `~/Library/Application Support/KeySwitchUA/keyswitch-ua.log` |
| **Windows** | `%APPDATA%\KeySwitchUA\config.json` | `%APPDATA%\KeySwitchUA\keyswitch-ua.log` |
| **Linux** | `~/.config/keyswitch-ua/config.json` | `~/.local/share/keyswitch-ua/keyswitch-ua.log` |

CLI flags:

- `--hidden` — start minimized to the system tray;
- `--diagnose` — print a JSON diagnostic report (session type, active layouts, permissions);
- `--version` — print the application version.

---

## Building from Source

Requires the [Rust toolchain](https://rustup.rs) (Rust 2024 edition).

### macOS

```bash
cargo build --release -p ks-mac
# or build .app bundle + .zip archive:
./packaging/build-rust-macos.sh dist
```

### Windows

```powershell
cargo build --release -p ks-win
# or build Inno Setup 6 installer + portable zip:
.\packaging\build-rust.ps1 -OutputDirectory dist
```

### Linux

Install GTK4 / Libadwaita development libraries (`build-essential`, `libgtk-4-dev`, `libadwaita-1-dev`):

```bash
./run.sh
# or build the Debian package:
./packaging/build-rust-deb.sh dist
```

### Tests & Linting

```bash
cargo clippy -p ks-cast -p ks-backend -p ks-text -p ks-config -p ks-engine -p ks-updates -p ks-ui --all-targets
cargo test -p ks-cast -p ks-backend -p ks-text -p ks-config -p ks-engine -p ks-updates -p ks-ui
```

---

## Releases & CI

Every push to `main` is a new version for every platform. The [`ci.yml`](.github/workflows/ci.yml) workflow numbers the build `MAJOR.MINOR.<run number>` (`MAJOR.MINOR` from `Cargo.toml`, plus the repository variable `BUILD_OFFSET`, 0 by default), builds macOS (arm64 & x86_64), Windows (x64 & arm64) and Linux (.deb), and publishes release `v<version>` with `SHA256SUMS`, where the built-in update check finds it. Pull requests are built and tested only.

### macOS signing (keeps permissions across updates)

macOS ties the Accessibility permission to the app's signature. To give every version the same one, create a certificate once and add it to the repository secrets:

```bash
./packaging/macos-signing-certificate.sh          # writes ~/KeySwitchUA-signing
gh secret set MACOS_CERTIFICATE_P12 -R AndriyBalakalchuk/keyswitch-ua < ~/KeySwitchUA-signing/KeySwitchUA-signing.p12.base64
gh secret set MACOS_CERTIFICATE_PASSWORD -R AndriyBalakalchuk/keyswitch-ua < ~/KeySwitchUA-signing/password.txt
```

Keep the `.p12` and its password safe and never commit them: a new certificate means one more permission prompt on every Mac. Without the secrets, builds are signed ad hoc with a requirement on the bundle identifier `io.github.andriybalakalchuk.KeySwitchUA` only. A Developer ID `.p12` goes into the same secrets; with the `MACOS_NOTARY_*` secrets the builds are notarized too.

### Icons

The app icon is [`resources/keyswitch.svg`](resources/keyswitch.svg), the macOS menu bar icon [`resources/keyswitch-tray.svg`](resources/keyswitch-tray.svg). After changing an SVG, regenerate the `.icns`, `.ico` and tray PNG (on macOS):

```bash
./packaging/icons/make-icons.sh
```

---

## Workspace Layout

- `crates/ks-text` — `us` / `ua` / `ru` keyboard layouts and character mapping tables;
- `crates/ks-backend` — cross-platform input backend traits and types;
- `crates/ks-config` — typed settings (`config.json`), tray layout indicator, cyclic selection conversion;
- `crates/ks-engine` — lightweight manual conversion engine (Double Shift / custom hotkeys, last-word buffer, app exclusions);
- `crates/ks-updates` — manual GitHub Releases checker with SHA-256 package verification;
- `crates/ks-ui` — UI localization (`uk` / `en`) and tray state model;
- `crates/ks-mac` — macOS app (`CGEventTap`, Accessibility, AppKit);
- `crates/ks-win` — Windows app (`WH_KEYBOARD_LL`, UI Automation, Win32);
- `crates/ks-linux` — Linux app (X11 / Wayland, AT-SPI, StatusNotifierItem, GTK4 / Libadwaita).

---

## License

Licensed under the **GNU GPL v3.0 or later** ([LICENSE](LICENSE)).  
Forked from KeySwitch and streamlined for Ukrainian support, simplicity, and strict privacy.
