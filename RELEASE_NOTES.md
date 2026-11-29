# KeySwitch 0.76.1

## Русский

В этом выпуске на Windows исправления в Блокноте Windows 11 намного реже теряются и путаются.

### Файлы выпуска

- `KeySwitch-Setup-0.76.1-x64.exe` — установщик для Windows 10/11 x64. Он не подписан сертификатом издателя: SmartScreen покажет предупреждение.
- `KeySwitch-0.76.1-windows-x64.zip` — переносимый архив для Windows x64.
- `KeySwitch-Setup-0.76.1-arm64.exe` — установщик для Windows 11 на ARM. Тоже не подписан сертификатом издателя.
- `KeySwitch-0.76.1-windows-arm64.zip` — переносимый архив для Windows на ARM.
- `KeySwitch-Setup-0.76.1-x86.exe` — установщик для 32-битной Windows 10. Тоже не подписан сертификатом издателя.
- `KeySwitch-0.76.1-windows-x86.zip` — переносимый архив для 32-битной Windows.
- `keyswitch_0.76.1_amd64.deb` — Ubuntu/Xubuntu и Linux Mint 22 (Cinnamon), сеанс X11 или Wayland (GNOME, KDE Plasma 6, sway). Если стоит 0.28.0 или новее, эта версия придёт через обычное обновление системы.
- `KeySwitch-0.76.1-macos-arm64.zip` — Mac на Apple Silicon (M1 и новее), macOS 13 и новее.
- `KeySwitch-0.76.1-macos-x86_64.zip` — Mac на процессоре Intel, macOS 13 и новее.
- `SHA256SUMS` — контрольные суммы всех файлов; сверьте их перед установкой.

Архив для Mac нужен ровно один: сборка для Apple Silicon не запускается на Intel и наоборот.

### Что изменилось

- Windows: исправления в Блокноте Windows 11 намного реже теряются и путаются. Слово, исправленное на пробеле или знаке, часто выходило частью или пропадало (`нежный.` выходило верно в 17 попытках из 40); слово, исправленное прямо во время набора после другого слова, выходило повтором последней буквы (`привет hello` как `привет llllo`); знак после исправленного слова выходил не тем (`rfr,` как `rfrб`); заглавная буква, которую исправление набирало заново, выходила строчной (`Железных` как `железных`). Теперь исправление стирает старый текст и набирает новый за один раз, когда раскладка уже сменилась; слово, исправленное во время набора, снова набирается клавишами, как в 0.75.1; знак, который есть на какой-нибудь клавише текущей раскладки, набирается этой клавишей, и `пункт 2ю` становится `пункт 2.` без переключения раскладки туда и обратно. Проверка орфографии в Блокноте смотрит на Shift только тогда, когда доходит до клавиши, поэтому там одна клавиша исправления, которой нужен Shift, набирается самим символом; если таких клавиш две, символом идёт знак. В Блокноте на виртуальной машине с Windows 11 `нежный.` вышло верно в 40 попытках из 40, 120 строк таких случаев — в 108 против 46 у 0.76.0, 90 строк со знаками и заглавными — в 56 против 34; в Edge, VS Code и Windows Terminal все 120 строк по-прежнему верны.

### Если нужно вернуться на 0.76.0

- Windows: выключите в настройках «Автоматически устанавливать обновления» и поставьте поверх `KeySwitch-Setup-0.76.0-<архитектура>.exe` со [страницы выпуска 0.76.0](https://github.com/olegius88/keyswitch/releases/tag/v0.76.0).
- Ubuntu: `sudo apt install --allow-downgrades keyswitch=0.76.0`, затем `sudo apt-mark hold keyswitch`, чтобы система не обновила его снова.
- Mac: замените программу архивом 0.76.0.

### Модель

- Модели те же, что в 0.74.0: контекстная `context-v3-a87b3715a517`, префиксов `prefix-v2-bf3dc28f8567` и намерений `intent-v1-8bccdf50b028`.

## English

In this release on Windows corrections in Notepad of Windows 11 are lost or garbled far less often.

### Release files

- `KeySwitch-Setup-0.76.1-x64.exe` — the installer for Windows 10/11 x64. It carries no publisher certificate: SmartScreen will warn about it.
- `KeySwitch-0.76.1-windows-x64.zip` — the portable archive for Windows x64.
- `KeySwitch-Setup-0.76.1-arm64.exe` — the installer for Windows 11 on ARM. It carries no publisher certificate either.
- `KeySwitch-0.76.1-windows-arm64.zip` — the portable archive for Windows on ARM.
- `KeySwitch-Setup-0.76.1-x86.exe` — the installer for 32-bit Windows 10. It carries no publisher certificate either.
- `KeySwitch-0.76.1-windows-x86.zip` — the portable archive for 32-bit Windows.
- `keyswitch_0.76.1_amd64.deb` — Ubuntu/Xubuntu and Linux Mint 22 (Cinnamon), an X11 or Wayland session (GNOME, KDE Plasma 6, sway). With 0.28.0 or newer installed, this version arrives through the usual system update.
- `KeySwitch-0.76.1-macos-arm64.zip` — a Mac on Apple Silicon (M1 and newer), macOS 13 and newer.
- `KeySwitch-0.76.1-macos-x86_64.zip` — a Mac on an Intel processor, macOS 13 and newer.
- `SHA256SUMS` — the checksums of every file; check them before installing.

Exactly one Mac archive is the right one: the Apple Silicon build does not run on Intel and the other way round.

### Changed

- Windows: corrections in Notepad of Windows 11 are lost or garbled far less often. A word converted at its space or sign often came out in part or not at all (`нежный.` came out right in 17 of 40 tries); a word converted while it was typed after another word came out as its last letter repeated (`привет hello` as `привет llllo`); a sign kept after a converted word came out wrong (`rfr,` as `rfrб`); and a capital a correction typed again came out small (`Железных` as `железных`). A correction now erases the old text and types the new one in one go, once the layout has changed; a word converted while it is typed is typed as keys again, as in 0.75.1; a sign the layout in use has on some key is typed by that key, so `пункт 2ю` becomes `пункт 2.` without switching the layout back and forth. Notepad's spell check reads Shift only when it gets to a key, so there one key of a correction that needs Shift is typed as its character; of two such keys, the sign. In Notepad of a Windows 11 virtual machine `нежный.` came out right in 40 of 40 tries, 120 rows of such shapes in 108 against 46 with 0.76.0, and 90 rows of signs and capitals in 56 against 34; in Edge, VS Code and Windows Terminal all 120 rows stay right.

### Going back to 0.76.0

- Windows: turn off «Автоматически устанавливать обновления» (install updates automatically) in the settings and install `KeySwitch-Setup-0.76.0-<architecture>.exe` from the [0.76.0 release page](https://github.com/olegius88/keyswitch/releases/tag/v0.76.0).
- Ubuntu: `sudo apt install --allow-downgrades keyswitch=0.76.0`, then `sudo apt-mark hold keyswitch` so that the system does not update it again.
- Mac: replace the program with the 0.76.0 archive.

### Model

- The models are the ones of 0.74.0: the context model `context-v3-a87b3715a517`, the prefix model `prefix-v2-bf3dc28f8567` and the layout-intent model `intent-v1-8bccdf50b028`.
