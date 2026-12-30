# Flow

A fast file explorer for Windows 11, made to match the [Smooth](https://github.com/fursonek/smooth) taskbar.

Download `Flow.exe` from the latest release and run it. There is nothing to install. It isn't signed, so
Windows may warn about it the first time: **More info**, then **Run anyway**.

**Version 0.1.0 only browses.** It can't copy, move, rename or delete anything yet.

## Shortcuts

| Keys | |
| --- | --- |
| `Ctrl+T` · `Ctrl+W` · `Ctrl+Shift+T` | new tab · close it · open the last closed one again |
| `Ctrl+Tab` · `Ctrl+1` to `Ctrl+9` | next tab · a certain tab (9 is the last) |
| Middle-click | open a folder in a new tab, or close a tab |
| `Alt+Left` · `Alt+Right` · `Alt+Up` | back · forward · up one folder |
| `Backspace` | back |
| `Enter` · `Ctrl+Enter` | open · open the folder in a new tab |
| Any letter | jump to the next name that starts with it |
| `Ctrl+A` · `Shift` or `Ctrl` with a click | select all · select several |
| `Alt+P` | preview panel on or off |
| `Ctrl+H` | hidden files on or off |
| `F5` · `F11` · `Ctrl+,` | read again · full screen · settings |

Drag a folder to the sidebar to pin it. Drag pins and tabs to put them in order.

Settings are kept in `%APPDATA%\Flow\settings.json`.

## How it is built

- `crates/core`: reading folders, sorting, history, settings. No window, all tests.
- `crates/app`: the window, drawn with [GPUI](https://crates.io/crates/gpui), and everything asked of Windows.

`cargo run --release` builds and starts it. That needs Rust and the Visual Studio C++ build tools. GitHub
Actions does the same on every push to `main` and puts `Flow.exe` in the release of that version.

The font is [Inter](https://rsms.me/inter/), under the SIL Open Font License (`crates/app/assets/fonts/OFL.txt`).
