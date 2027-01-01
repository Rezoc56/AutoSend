# AutoSend

Стабильная версия — **2.0**

AutoSend — простая программа для автоматической вставки и отправки текста. Версия 2.0 — нативная Windows-программа на Rust: один исполняемый файл `AutoSend.exe` (~7 МБ), без Python и без установки.

## Что нового в 2.0

* Программа переписана на Rust (egui/eframe): нативный интерфейс, единый исполняемый файл, без Python и внешних библиотек.
* Добавлен режим **«Вставка (мгновенно)»** (по умолчанию): весь текст отправляется одним пакетом через `SendInput` — без буфера обмена, `Ctrl+V` и паузы между символами. В режиме «По символам» текст вводится по одному символу, как раньше.
* Добавлена отправка по **удержанию клавиши активации**: короткое нажатие отправляет текст один раз, удержание дольше 0,5 с включает бесконечную повторную отправку до отпускания клавиши.
* Добавлен ползунок **«Интервал повтора»** рядом с «Задержкой перед отправкой»: регулирует скорость повторной отправки при удержании (0–5 с, 0 — максимально быстро).
* Захват клавиши активации теперь работает и при активном окне AutoSend; `F8` и `Ctrl+Enter` работают в любом окне.
* Поддерживаются комбинации клавиш (`Ctrl+Shift+A`, `Alt+F5`, `Win+...`); захват отменяется по `Esc`.
* Компактная нижняя часть окна: кнопка «Запустить / Остановить» и строка подсказки прижаты к низу, уведомления показываются там же.
* Исправлена проверка обновлений: нативный TLS (SChannel), зеркала jsDelivr и поддержка системного прокси Windows; основной адрес — `version.txt` в репозитории GitHub.
* Настройки в JSON сохраняют все параметры, включая `input` и `hold_interval`; старый `settings.txt` и старые `settings.json` подхватываются автоматически.
* Улучшена надёжность: отмена задержки и ввода мгновенная, отправка в другое окно при потере фокуса отменяется с уведомлением, повреждённый файл настроек не затирается, запись настроек атомарная.
* Сохранены возможности версии 1.5: режим «По очереди (строка = нажатие)», глобальная клавиша **F8**, счётчик отправок, счётчик символов и непустых строк, «Случайность задержки» (±30%), «Поверх всех окон», режимы «Текст + Enter» / «Только текст».

## Функционал

AutoSend — простая программа для автоматической вставки и отправки текста.

Принцип работы:

1. Введите необходимый текст.
2. Выберите клавишу активации.
3. Запустите программу.
4. Нажмите выбранную клавишу в любом приложении, где доступен ввод текста.

После нажатия выбранной клавиши программа автоматически вставит заранее подготовленный текст.

Если выбран режим **«Текст + Enter»**, сообщение будет автоматически отправляться сразу после вставки текста. Клавишу активации можно удерживать: короткое нажатие отправляет текст один раз, а удержание дольше 0,5 с запускает повторную отправку с выбранным интервалом, пока клавиша не будет отпущена.

Дополнительно:

* **F8** — глобальный запуск и остановка (работает, даже когда окно программы не в фокусе).
* **Ctrl+Enter** — запуск и остановка, когда окно AutoSend активно.
* **«По очереди»** — каждая непустая строка отправляется отдельным нажатием, после последней строки отправка начинается заново.
* **«Случайность задержки»** — разброс задержки ±30%.
* **«Поверх всех окон»** — окно всегда остаётся видимым поверх других.
* **«Вставка (мгновенно)» / «По символам»** — выбор способа ввода текста.

## Информация, которая может быть полезна

* Программа может работать без подключения к интернету.
* Интернет используется только для проверки наличия обновлений (`version.txt` с GitHub; при недоступности используются зеркала jsDelivr). Кнопка «Обновить» открывает страницу `https://rezocstudio.com/autosend.php`.
* Для сохранения настроек программа создаёт файл:

`C:\Users\Имя Пользователя\AppData\Roaming\Rezoc Studio\AutoSend\settings.json`

В данном файле сохраняются:

* выбранная клавиша активации;
* введённый текст;
* задержка перед отправкой;
* интервал повтора при удержании;
* режим отправки;
* способ ввода;
* остальные опции (по очереди, случайность задержки, поверх всех окон).

Благодаря этому настройки не требуется вводить заново после каждого запуска программы. При первом запуске старый файл `settings.txt` из версий 1.x автоматически переносится в `settings.json`.

Полезно знать:

* Если целевое приложение запущено от имени администратора, запустите AutoSend также от имени администратора — иначе Windows заблокирует ввод (UIPI), и программа покажет уведомление.
* Клавиша **F8** перехватывается глобально, пока AutoSend запущен. Не запускайте две копии программы одновременно.
* AutoSend никогда не отправляет текст в собственное окно — при активном окне AutoSend показывается подсказка.
* В режиме «Вставка (мгновенно)» буфер обмена не используется. При удержании клавиши с интервалом 0 скорость отправки ограничена только обработкой ввода целевой программой; если она не успевает, часть символов может теряться — увеличьте «Интервал повтора» или «Задержку перед отправкой».
* Ввод выполняется через `SendInput` реальными скан-кодами раскладки; для символов вне раскладки (другая раскладка, эмодзи, AltGr-символы) используется `KEYEVENTF_UNICODE`. Некоторые игры и античиты могут блокировать `SendInput`.

## Установка (простая)

1. Скачайте готовый исполняемый файл `AutoSend.exe`.
2. Запустите программу.

## Установка (из исходного кода)

### Требования

* Windows 10/11 x64.
* Rust stable (edition 2024; проверено на 1.101) с тулчейном `stable-x86_64-pc-windows-msvc`.
* Visual Studio Build Tools с компонентами C++ (MSVC).

### Сборка

```bash
cd autosend-rust
cargo build --release
```

После завершения сборки готовый файл будет находиться здесь:

`target\release\AutoSend.exe`

### Запуск программы (отладка)

```bash
cargo run
```

В debug-сборке открывается дополнительное консольное окно; release-сборка собрана без консоли.

### Проверки

```bash
cargo test
cargo clippy
```

---

# AutoSend

Stable version — **2.0**

AutoSend is a simple utility for automatic text insertion and sending. Version 2.0 is a native Windows application written in Rust: a single `AutoSend.exe` (~7 MB), no Python, no installation required.

## What's New in Version 2.0

* Rewritten in Rust (egui/eframe): native interface, single executable, no Python or external libraries.
* Added the **"Paste (instant)"** input method (default): the whole text is sent in one `SendInput` batch — no clipboard, no `Ctrl+V`, no pauses between characters. "By characters" types the text one character at a time, as before.
* Added **hold-to-repeat** for the activation key: a short tap sends the text once; holding the key for more than 0.5 s starts continuous re-sending until the key is released.
* Added a **"Repeat interval"** slider next to "Delay before sending" to control the hold-repeat speed (0–5 s, 0 = as fast as possible).
* Activation key capture now works while the AutoSend window itself is focused; `F8` and `Ctrl+Enter` work in any window.
* Key combinations are supported (`Ctrl+Shift+A`, `Alt+F5`, `Win+...`); `Esc` cancels capture.
* Compact bottom area: the Start / Stop button and the hint line are pinned to the bottom, notifications are shown there too.
* Fixed update checking: native TLS (SChannel), jsDelivr mirrors and Windows system proxy support; the primary source is still `version.txt` in the GitHub repository.
* JSON settings keep all options, including `input` and `hold_interval`; the old `settings.txt` and older `settings.json` files are imported automatically.
* Improved reliability: delay and input are cancelled instantly, sending is aborted with a notice if focus is lost, a corrupted settings file is never overwritten silently, settings are saved atomically.
* All version 1.5 features are kept: "Sequential (line = press)" mode, global **F8** hotkey, sent counter, character and non-empty line counter, "Randomize delay" (±30%), "Always on top", "Text + Enter" / "Text only" modes.

## Features

AutoSend is a simple utility for automatic text insertion and sending.

How it works:

1. Enter the desired text.
2. Select an activation key.
3. Start the program.
4. Press the selected key in any application where text input is available.

The program will automatically insert the predefined text.

If the **"Text + Enter"** mode is selected, the message is automatically sent right after the text is inserted. The activation key can also be held down: a short tap sends the text once, while holding it for more than 0.5 s repeats sending at the configured interval until the key is released.

Additional features:

* **F8** — global start/stop (works even when the program window is not focused).
* **Ctrl+Enter** — start/stop while the AutoSend window is focused.
* **Sequential** — each non-empty line is sent on a separate press, looping back to the first line after the last one.
* **Randomize delay** — ±30% delay variation.
* **Always on top** — the window stays above other windows.
* **Paste (instant) / By characters** — choose how the text is entered.

## Additional Information

* The program can work without an internet connection.
* Internet access is only used to check for software updates (`version.txt` from GitHub, with jsDelivr mirrors as a fallback). The "Update" button opens `https://rezocstudio.com/autosend.php`.
* The program creates the following file:

`C:\Users\Username\AppData\Roaming\Rezoc Studio\AutoSend\settings.json`

This file stores:

* the selected activation key;
* the entered text;
* the delay before sending;
* the hold repeat interval;
* the sending mode;
* the input method;
* the remaining options (sequential, randomize delay, always on top).

This allows the program to restore settings automatically on the next launch. On first launch, the old `settings.txt` from versions 1.x is migrated to `settings.json` automatically.

Good to know:

* If the target application is running as administrator, run AutoSend as administrator too — otherwise Windows blocks input (UIPI) and the program shows a notice.
* **F8** is captured globally while AutoSend is running. Do not run two copies of the program at once.
* AutoSend never sends text into its own window — a hint is shown when the AutoSend window is focused.
* The "Paste (instant)" mode does not use the clipboard. With a hold interval of 0 the repeat speed is limited only by how fast the target application processes input; if it cannot keep up, some characters may be lost — increase the "Repeat interval" or "Delay before sending".
* Input is injected with `SendInput` using real keyboard scan codes; characters missing from the active layout (another layout, emoji, AltGr symbols) fall back to `KEYEVENTF_UNICODE`. Some games and anti-cheat systems may block `SendInput`.

## Installation (Easy)

1. Download the prebuilt `AutoSend.exe` file.
2. Run the program.

## Installation (From Source Code)

### Requirements

* Windows 10/11 x64.
* Rust stable (edition 2024; tested with 1.101) with the `stable-x86_64-pc-windows-msvc` toolchain.
* Visual Studio Build Tools with C++ (MSVC) components.

### Building

```bash
cd autosend-rust
cargo build --release
```

After compilation, the executable file will be located here:

`target\release\AutoSend.exe`

### Running the Program (Debug)

```bash
cargo run
```

Debug builds open an additional console window; the release build is compiled without a console.

### Checks

```bash
cargo test
cargo clippy
```
