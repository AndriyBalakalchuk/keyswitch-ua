# KeySwitch 0.77.0

## Русский

В этом выпуске KeySwitch занимает меньше памяти и быстрее отвечает на клавиши, а решает всё так же.

### Файлы выпуска

- `KeySwitch-Setup-0.77.0-x64.exe` — установщик для Windows 10/11 x64. Он не подписан сертификатом издателя: SmartScreen покажет предупреждение.
- `KeySwitch-0.77.0-windows-x64.zip` — переносимый архив для Windows x64.
- `KeySwitch-Setup-0.77.0-arm64.exe` — установщик для Windows 11 на ARM. Тоже не подписан сертификатом издателя.
- `KeySwitch-0.77.0-windows-arm64.zip` — переносимый архив для Windows на ARM.
- `KeySwitch-Setup-0.77.0-x86.exe` — установщик для 32-битной Windows 10. Тоже не подписан сертификатом издателя.
- `KeySwitch-0.77.0-windows-x86.zip` — переносимый архив для 32-битной Windows.
- `keyswitch_0.77.0_amd64.deb` — Ubuntu/Xubuntu и Linux Mint 22 (Cinnamon), сеанс X11 или Wayland (GNOME, KDE Plasma 6, sway). Если стоит 0.28.0 или новее, эта версия придёт через обычное обновление системы.
- `KeySwitch-0.77.0-macos-arm64.zip` — Mac на Apple Silicon (M1 и новее), macOS 13 и новее.
- `KeySwitch-0.77.0-macos-x86_64.zip` — Mac на процессоре Intel, macOS 13 и новее.
- `SHA256SUMS` — контрольные суммы всех файлов; сверьте их перед установкой.

Архив для Mac нужен ровно один: сборка для Apple Silicon не запускается на Intel и наоборот.

### Что изменилось

- KeySwitch занимает меньше памяти и быстрее отвечает на клавиши, а решения те же. На Windows программа через минуту после запуска держит 18,8 МиБ вместо 35,7, а пик при запуске — около 51 МиБ вместо 94. На Linux программа, запущенная как после установки, со словарями Hunspell, через минуту после запуска занимает 87 МиБ вместо 108, своей памяти — 48,5 МиБ вместо 69, а пик при запуске — около 112 МиБ вместо 149. Модели движка (так их строят Windows и macOS, без Hunspell) занимают 15,5 МиБ вместо 32,4 и строятся за 0,38 с вместо 0,51; на клавишу движок тратит в среднем 45 мкс вместо 77, а в 99 случаях из 100 — не больше 0,27 мс вместо 0,75. Файлы выпуска стали чуть больше, установщик Windows — на 0,2 % (около 30 КБ), из-за кода, который читает упакованные таблицы моделей.
- Запятая, точка или другой знак, нажатый вместе с пробелом (пробел нажат раньше, чем отпущена клавиша знака), больше не отменяет исправление опечатки или двух заглавных: `привте, ` становится `привет, `, а `ПРивет. ` — `Привет. `, как уже было при смене раскладки на знаке; клавиша отмены возвращает слово как набрано, со знаком и пробелом.
- Поле, которое показывает только буфер ввода (VS Code без режима для экранного диктора или поле браузера, прочитанное раньше, чем оно успело за клавишами), читается раз на слово: клавиши, которые видел движок, заменяют остаток слова, и следующее слово снова читает поле. Раньше ранняя смена раскладки перечитывала такое поле на каждой следующей букве слова и ничего нового в нём не находила.
- Раскладка, с которой пришло окно, больше не считается переключённой вручную. Windows и macOS держат раскладку у каждого окна. Когда о переходе в другое окно программа узнавала по щелчку или по клавише другой программы, а раскладку окна видела чуть позже, она принимала эту раскладку за выбор пользователя: следующее слово оставалось как набрано, с подсказкой «раскладку перед ним переключили вручную». Так же было с первым окном после запуска, если перед ним было открыто окно самой программы, например после обновления.

### Если нужно вернуться на 0.76.1

- Windows: выключите в настройках «Автоматически устанавливать обновления» и поставьте поверх `KeySwitch-Setup-0.76.1-<архитектура>.exe` со [страницы выпуска 0.76.1](https://github.com/olegius88/keyswitch/releases/tag/v0.76.1).
- Ubuntu: `sudo apt install --allow-downgrades keyswitch=0.76.1`, затем `sudo apt-mark hold keyswitch`, чтобы система не обновила его снова.
- Mac: замените программу архивом 0.76.1.

### Модель

- Модели те же, что в 0.74.0: контекстная `context-v3-a87b3715a517`, префиксов `prefix-v2-bf3dc28f8567` и намерений `intent-v1-8bccdf50b028`. Изменилось только то, как программа держит их в памяти.

## English

In this release KeySwitch keeps less in memory and answers a key faster, with every decision as before.

### Release files

- `KeySwitch-Setup-0.77.0-x64.exe` — the installer for Windows 10/11 x64. It carries no publisher certificate: SmartScreen will warn about it.
- `KeySwitch-0.77.0-windows-x64.zip` — the portable archive for Windows x64.
- `KeySwitch-Setup-0.77.0-arm64.exe` — the installer for Windows 11 on ARM. It carries no publisher certificate either.
- `KeySwitch-0.77.0-windows-arm64.zip` — the portable archive for Windows on ARM.
- `KeySwitch-Setup-0.77.0-x86.exe` — the installer for 32-bit Windows 10. It carries no publisher certificate either.
- `KeySwitch-0.77.0-windows-x86.zip` — the portable archive for 32-bit Windows.
- `keyswitch_0.77.0_amd64.deb` — Ubuntu/Xubuntu and Linux Mint 22 (Cinnamon), an X11 or Wayland session (GNOME, KDE Plasma 6, sway). With 0.28.0 or newer installed, this version arrives through the usual system update.
- `KeySwitch-0.77.0-macos-arm64.zip` — a Mac on Apple Silicon (M1 and newer), macOS 13 and newer.
- `KeySwitch-0.77.0-macos-x86_64.zip` — a Mac on an Intel processor, macOS 13 and newer.
- `SHA256SUMS` — the checksums of every file; check them before installing.

Exactly one Mac archive is the right one: the Apple Silicon build does not run on Intel and the other way round.

### Changed

- KeySwitch keeps less in memory and answers a key faster, with every decision as before. On Windows the program holds 18.8 MiB a minute after its start instead of 35.7 MiB, and peaks at about 51 MiB while it starts instead of about 94 MiB. On Linux the program, started as installed with its Hunspell dictionaries, holds 87 MiB a minute after its start instead of 108 MiB, 48.5 MiB of memory of its own instead of 69 MiB, and peaks at about 112 MiB while it starts instead of about 149 MiB. The engine's models, as Windows and macOS build them without Hunspell, take 15.5 MiB instead of 32.4 MiB and are built in 0.38 s instead of 0.51 s; the engine takes 45 µs a key on average instead of 77 µs, and no more than 0.27 ms in 99 keys of 100 instead of 0.75 ms. The release files grew a little, the Windows installer by 0.2 % (about 30 KB), with the code that reads the models' packed tables.
- A comma, a full stop or another sign pressed with the space (the space down before the sign's key comes up) no longer cancels the typo correction or the fix of two capitals: `привте, ` becomes `привет, ` and `ПРивет. ` becomes `Привет. `, as a layout correction at a sign already did, and the undo hotkey puts back the word as typed with its sign and space.
- A field that shows only its input buffer (VS Code without its screen reader mode, or a browser field read before it caught up with the keys) is read once a word: the keys the engine saw stand for the rest of the word, and the next word reads the field again. Before, the early layout switch read such a field again at every later letter of the word and found nothing new in it.
- The layout a window comes with is no longer taken for one switched by hand. Windows and macOS keep a layout per window. When the program learned of the move to another window from a click or a key of another program and saw the window's layout a moment later, it took that layout for the user's choice: the next word was left as typed, with the hint that the layout had been switched by hand. The first window after the start was the same when the program's own window had been open before it, as after an update.

### Going back to 0.76.1

- Windows: turn off «Автоматически устанавливать обновления» (install updates automatically) in the settings and install `KeySwitch-Setup-0.76.1-<architecture>.exe` from the [0.76.1 release page](https://github.com/olegius88/keyswitch/releases/tag/v0.76.1).
- Ubuntu: `sudo apt install --allow-downgrades keyswitch=0.76.1`, then `sudo apt-mark hold keyswitch` so that the system does not update it again.
- Mac: replace the program with the 0.76.1 archive.

### Model

- The models are the ones of 0.74.0: the context model `context-v3-a87b3715a517`, the prefix model `prefix-v2-bf3dc28f8567` and the layout-intent model `intent-v1-8bccdf50b028`. Only the way the program keeps them in memory changed.
