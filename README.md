# KeySwitch UA

[**Українська**](README.md) · [English](README.en.md)

[![GitHub release](https://img.shields.io/github/v/release/AndriyBalakalchuk/keyswitch-ua)](https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/latest)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**KeySwitch UA** — легка, швидка та приватна кросплатформна утиліта для **macOS**, **Windows** та **Linux (X11 і Wayland)**, яка дозволяє однією комбінацією клавіш (за замовчуванням — **подвійний Shift**) перемкнути розкладку **останнього набраного слова** або **виділеного тексту** між встановленими в системі розкладками **EN / UA / RU**.

---

## Можливості

- **Перемикання останнього слова:** набирали текст не в тій розкладці (`ghbdsn` → `привіт`) — натисніть **Shift двічі**, і слово автоматично перенабереться в наступній встановленій розкладці (`EN → UA → RU → EN`).
- **Перемикання виділеного тексту:** виділіть будь-який фрагмент тексту й натисніть **той самий хоткей** — усі виділені символи буде перетворено циклічно на наступну розкладку з пропусканням кроків без змін (наприклад, для однакових у `UA` та `RU` слів).
- **Одинарний Shift не чіпається:** системне перемикання розкладки залишається недоторканим.
- **Гнучкі комбінації клавіш:** у налаштуваннях можна обрати:
  - Подвійний `Shift` (за замовчуванням)
  - Подвійний лівий `Shift`
  - Подвійний правий `Shift`
  - Подвійний `Ctrl`
  - Власну комбінацію (наприклад, `Ctrl+Alt+K` або `Pause`)
- **Виключення програм (blacklist):** у налаштуваннях можна додати програми (зі списку встановлених або вручну), в яких KeySwitch UA не втручається у введення.
- **Робота в системному треї:** за замовчуванням запускається прихованим у треї; клік по іконці відкриває мінімалістичне вікно налаштувань. Без звуків, спливаючих сповіщень, підказок біля курсора та нав'язливого автоперемикання.
- **Дві мови інтерфейсу:** **Українська** (за замовчуванням) та **English**.
- **Автозапуск:** вмикається або вимикається одним перемикачем у налаштуваннях.

---

## Приватність та безпека

- **100% локальна робота:** жодні натиснуті клавіші, слова чи вміст буфера обміну ніколи не передаються в мережу і не зберігаються на диск (немає журналу історії слів).
- **0 фонових мережевих запитів:** додаток не звертається в інтернет у фоні.
- **Захист паролів:** поля паролів автоматично пропускаються через системні API доступності (macOS Accessibility, Windows UI Automation, Linux AT-SPI / GNOME Wayland).
- **Ручні оновлення з перевіркою SHA-256:** перевірка нової версії у GitHub Releases (`AndriyBalakalchuk/keyswitch-ua`) відбувається лише після натискання кнопки **«Перевірити оновлення»** у налаштуваннях, а завантаження та встановлення — лише після явного натискання **«Встановити оновлення»** з перевіркою контрольної суми `SHA256SUMS`.

---

## Встановлення

Готові збірки публікуються на сторінці [GitHub Releases](https://github.com/AndriyBalakalchuk/keyswitch-ua/releases/latest):

| Платформа | Файл | Примітка |
|---|---|---|
| **macOS** (Apple Silicon / Intel, macOS 13+) | `KeySwitch-<ver>-macos-arm64.zip` / `x86_64.zip` | Розпакуйте `KeySwitch.app` у `/Applications` та надайте дозвіл у *Системні параметри → Приватність і безпека → Доступність (Accessibility)*. |
| **Windows** (10/11 x64, ARM64) | `KeySwitch-Setup-<ver>-<arch>.exe` або `KeySwitch-<ver>-windows-<arch>.zip` | Запустіть інсталятор або розпакуйте портативний архів. |
| **Linux** (Ubuntu 24.04+ / Debian, X11 та Wayland) | `keyswitch_<ver>_amd64.deb` | Встановіть через `sudo apt install ./keyswitch_<ver>_amd64.deb`. |

### Особливості Linux (Wayland)

- На **X11** перемикання працює одразу після встановлення.
- На **Wayland** (GNOME, KDE Plasma, sway) для перехоплення клавіш увімкніть доступ до `uinput`/`evdev` командою:
  ```bash
  keyswitch --enable-wayland-input
  ```
  (вимкнути: `keyswitch --disable-wayland-input`). Для GNOME Shell пакет також містить розширення-міст `keyswitch@io.github.andriybalakalchuk.KeySwitchUA`.

---

## Налаштування та файли

| Платформа | Конфігурація (`config.json`) | Діагностичний лог (без слів користувача) |
|---|---|---|
| **macOS** | `~/Library/Application Support/KeySwitchUA/config.json` | `~/Library/Application Support/KeySwitchUA/keyswitch-ua.log` |
| **Windows** | `%APPDATA%\KeySwitchUA\config.json` | `%APPDATA%\KeySwitchUA\keyswitch-ua.log` |
| **Linux** | `~/.config/keyswitch-ua/config.json` | `~/.local/share/keyswitch-ua/keyswitch-ua.log` |

Параметри командного рядка:

- `--hidden` — запустити згорнутим у системний трей;
- `--diagnose` — вивести JSON-діагностику сеансу, доступних розкладок і прав;
- `--version` — показати версію додатку.

---

## Збірка з вихідного коду

Потрібен [Rust toolchain](https://rustup.rs) (edition 2024).

### macOS

```bash
cargo build --release -p ks-mac
# або зібрати .app та .zip:
./packaging/build-rust-macos.sh dist
```

### Windows

```powershell
cargo build --release -p ks-win
# або зібрати інсталятор Inno Setup 6 та портативний zip:
.\packaging\build-rust.ps1 -OutputDirectory dist
```

### Linux

Встановіть залежності збірки (`build-essential`, `libgtk-4-dev`, `libadwaita-1-dev`):

```bash
./run.sh
# або зібрати .deb:
./packaging/build-rust-deb.sh dist
```

### Тести та перевірка коду

```bash
cargo clippy -p ks-cast -p ks-backend -p ks-text -p ks-config -p ks-engine -p ks-updates -p ks-ui --all-targets
cargo test -p ks-cast -p ks-backend -p ks-text -p ks-config -p ks-engine -p ks-updates -p ks-ui
```

---

## Структура репозиторія

- `crates/ks-text` — розкладки клавіатури `us` / `ua` / `ru` та таблиці конвертації символів;
- `crates/ks-backend` — спільний контракт платформних бекендів вводу;
- `crates/ks-config` — налаштування (`config.json`), індикатор розкладки, циклічна конвертація виділення;
- `crates/ks-engine` — легкий ручний рушій (подвійний Shift / власні хоткеї, буфер останнього слова, виключення);
- `crates/ks-updates` — ручна перевірка релізів GitHub та верифікація SHA-256;
- `crates/ks-ui` — локалізація інтерфейсу (`uk` / `en`) та стан іконки трею;
- `crates/ks-mac` — клієнт для macOS (`CGEventTap`, Accessibility, AppKit);
- `crates/ks-win` — клієнт для Windows (`WH_KEYBOARD_LL`, UI Automation, Win32);
- `crates/ks-linux` — клієнт для Linux (X11 / Wayland, AT-SPI, StatusNotifierItem, GTK4 / Libadwaita).

---

## Ліцензія

Поширюється за ліцензією **GNU GPL v3.0 or later** ([LICENSE](LICENSE)).  
Форк проєкту KeySwitch, спрощений і адаптований для підтримки української мови та максимальної приватності.
