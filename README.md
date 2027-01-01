# Flow

A fast file explorer for Windows 11, made to match the [Smooth](https://github.com/fursonek/smooth) taskbar.

Download `Flow-Setup.exe` from the latest release and run it. It installs Flow for you alone, without asking for an
administrator. Or take `Flow.exe`, which just runs, from any folder that it may change. Neither is signed, so
Windows may warn about it the first time: **More info**, then **Run anyway**.

After that it keeps itself up to date: it looks for a new release here every few hours, checks what it downloaded, and asks to
restart. That can be turned off in the settings. What changed in each version is in [CHANGELOG.md](CHANGELOG.md).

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
| Drag from an empty spot, or from a row beside its name | select with a box, with `Ctrl` to add |
| `Ctrl+C` · `Ctrl+X` · `Ctrl+V` | copy · cut · paste, also to and from Explorer |
| `Ctrl+Shift+C` | copy the path |
| `F2` · `Ctrl+Shift+N` | rename · new folder |
| `Del` · `Shift+Del` | to the Recycle Bin · delete for good, after asking |
| `Ctrl+Z` | undo a copy, move, rename, delete or new folder |
| `Ctrl+L`, or click beside the path | type or paste a path |
| `Alt+Enter` | properties |
| `Alt+P` | preview panel on or off |
| `Space` | the selected file large; again to close |
| large: `Left` / `Right` | the file before or after it |
| large: `P`, `M`, `Shift+Left` / `Right` | play or pause, sound on or off, 5 seconds back or on |
| `Ctrl+H` | hidden files on or off |
| `F5` · `F11` · `Ctrl+,` | read again · full screen · settings |

Drag a folder between two pins, or to the empty part of the sidebar, to pin it. Drag files onto a folder,
pin, drive or tab to put them in there: that moves them within a drive and copies them to another. Hold
`Ctrl` to copy or `Shift` to move. Drag pins and tabs to put them in order.

Settings are kept in `%APPDATA%\Flow\settings.json`.

## How it is built

- `crates/core`: reading folders, sorting, history, names, undo, settings. No window, all tests.
- `crates/app`: the window, drawn with [GPUI](https://crates.io/crates/gpui), and everything asked of Windows.

`cargo run --release` builds and starts it. That needs Rust and the Visual Studio C++ build tools. GitHub
Actions does the same on every push to `main` and puts `Flow.exe` in the release of that version.

The font is [Inter](https://rsms.me/inter/), under the SIL Open Font License (`crates/app/assets/fonts/OFL.txt`).

What is pushed to `test` is built and tried on Windows without being released: `.github/try.ps1` clicks
through Flow and takes pictures.

The waves in the icon come from [Phosphor Icons](https://phosphoricons.com) (MIT).
