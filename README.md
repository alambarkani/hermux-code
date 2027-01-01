# HermuxCode

A small, fast code editor for Windows, written in Rust with [egui](https://github.com/emilk/egui). It follows the look and the shortcuts of the original HermuxCode, a minimalist VS Code fork, but shares no code with it.

## Install

Open the `.msi` of the [latest release](https://github.com/alambarkani/hermux-code/releases/latest). After that, new versions are installed from inside the editor. See [what's new](CHANGELOG.md), and [Releases](docs/releases.md) for how updates work, how to go back to the previous version and how to publish one.

## Run from source

```powershell
cargo run --release
```

Pass a folder or files to open them: `hermux-code.exe C:\my\project`. Without arguments the last session comes back.

Other programs can open a file at a line and a column with `--goto`. With `--reuse-window`, everything opens in the window that already shows the folder, or that shows a folder with the file if none is named:

```powershell
hermux-code.exe --reuse-window C:\my\project --goto C:\my\project\main.rs:12:5
```

## What it does

- Tabs with previews, split editors, multiple cursors, undo history, find and replace
- Docking: drag tabs between groups or to an edge to split, drag the side bar and the terminal panel by their headers, drag the gaps between editors to resize
- Syntax colors for many languages, word wrap (`Alt+Z`), minimap, breadcrumbs, indentation guides
- Explorer that creates, renames and deletes files (into the Recycle Bin) and follows changes on disk
- Quick open (`Ctrl+P`), command palette (`Ctrl+Shift+P`), symbols (`Ctrl+Shift+O`), search and replace in files, with patterns such as `*.rs, src` for the files to include or exclude
- Git: changes, staging, commits, branches, pull, push, change markers and side-by-side comparison
- [Extensions](docs/extensions.md) that connect language servers, used for errors and warnings in the code (`F8`, `Ctrl+Shift+M`), suggestions while typing (`Ctrl+Space`), parameter hints, explanations under the pointer, going to definitions (`F12` or `Ctrl` and a click), finding all references (`Shift+F12`), quick fixes (`Ctrl+.`), formatting (`Shift+Alt+F`, or when saving), colors by meaning and renaming symbols (`F2`), or run in the background, with pages for their readme, changelog and settings, installed from a [marketplace](https://github.com/alambarkani/hermux-marketplace) in the side bar (`Ctrl+Shift+X`)
- Terminals, Hermux Dark and Hermux Light, settings page, session restore
- [Keyboard shortcuts](#keyboard-shortcuts) that you can change (`Ctrl+K Ctrl+S`)
- Files in UTF-8, UTF-16 and [older encodings](#encodings), which keep their encoding when they are saved
- [Unity](https://github.com/alambarkani/hermux-extensions/tree/main/unity): opens scripts from Unity at their line, suggests its messages, and colors UI Toolkit files (`.uxml`, `.uss`)
- Unsaved edits, also in files without a name, come back after a crash
- Asks before language servers and Git may run programs of a [folder you have not trusted](#folder-trust)

It has no debugger or notebooks, and comes without any language servers.

Settings and the session are stored in `%APPDATA%\HermuxCode-egui`. Set `HERMUX_CONFIG_DIR` to use another folder. It also has:

- `backups`: copies of unsaved edits, written every two seconds and deleted once they are saved or discarded. If restored edits ever keep the editor from starting, move this folder away.
- `shortcuts.json`: the [keyboard shortcuts](#keyboard-shortcuts) that you have changed.
- `folder-trust.json`: which folders you trust, and which not.
- `windows`: where running windows receive what other programs want them to open. Each deletes its folder when it closes.
- `crash.log`: why the editor crashed, also under **Help: Open Crash Log**. Error messages can contain parts of your text. The file stays on your computer.
- `settings.broken.json`: your settings file, if it could not be read when a setting was changed. `shortcuts.broken.json` is the same for your shortcuts.

## Keyboard shortcuts

**Preferences: Open Keyboard Shortcuts** lists all commands, and lets you change, add, remove and reset their shortcuts. What differs from the built-in shortcuts is stored in `shortcuts.json`, which you can also edit yourself:

```json
{ "toggleWordWrap": ["Alt+W"], "save": ["Ctrl+S", "Ctrl+K Ctrl+W"], "zoomIn": [] }
```

A list replaces all built-in shortcuts of its command, and an empty one removes them. Point at a command on the page to see its name in the file. A shortcut is one key press or two in a row, and starts with `Ctrl`, `Alt` or a function key. If two commands have the same shortcut, yours goes before a built-in one. The keys for Cut, Copy and Paste are fixed.

## Encodings

HermuxCode recognizes UTF-8 and UTF-16. Older encodings cannot be told apart for sure, so all other files are read in the **Fallback Encoding** from the settings (`fallbackEncoding` in `settings.json`, for example `"Windows-1251"`). It starts out as Windows-1252, also if the name in the file is unknown.

Click the encoding in the status bar to read the file again in another one, or to convert it. An encoding that you pick for reading stays with the file until you close its editor, also across restarts.

Text never gets lost silently: files with bytes that do not fit their encoding only open if you pick one, and saving them asks first. Characters that an encoding cannot store are not replaced. The file stays as it is, and you can save it as UTF-8 instead.

Search in files recognizes encodings in the same way, but does not know which ones you have picked for single files.

## Folder trust

Opening a project can run code from it: language servers run build scripts, and the settings of a Git repository can name programs. So HermuxCode asks once for every folder. The answer also counts for the folders inside of it, and **File: Manage Folder Trust…** changes it.

Without trust, no file of the folder reaches a language server, and Git is turned off. Without an open folder, language servers only get files from folders that you trust. Terminals always work and run what you type, but your shell may itself call Git to show the branch.

## Code

| Folder | Responsibility |
| --- | --- |
| `src/app` | Connects everything: commands, shortcuts, open files, window layout |
| `src/docking` | Where tabs, editor groups and panels are docked, without any drawing |
| `src/editor` | Text, cursors, undo, search and syntax highlighting, without any drawing |
| `src/extensions` | Reads the manifests of installed extensions, and installs new ones from the marketplace |
| `src/http` | What the updater and the marketplace need for downloads |
| `src/running_windows` | Hands over files to a window that is already open |
| `src/recovery` | Backups of unsaved edits, and finding those that a crash left behind |
| `src/language` | What language servers have to provide, and the protocol client in `lsp` |
| `src/updater` | Finds, downloads and installs new versions |
| `src/ui` | Everything that is drawn |
| `src/workspace` | File tree, file index, search in files, file watcher |
| `src/git`, `src/terminal`, `src/theme` | Git commands, terminal sessions, color themes |
| `assets` | Fonts, icons, themes and the logo |
| `installer` | The Windows installer, the script that builds a release, and the programs that sign it and collect the licenses in it |

Panels never change the application directly. They record an `Action`, which `HermuxApp` carries out after the frame.

## Test

```powershell
cargo test
```

The tests in `src/app/tests` drive the real interface without a window. `cargo test screenshots -- --ignored` renders the main views to `target/screenshots`, and `cargo test gopls -- --ignored` renames, formats and refactors with a real language server. `cargo test rust_analyzer -- --ignored` checks colors, errors, suggestions, parameter hints, explanations, definitions, references, quick fixes and formatting with rust-analyzer. `cargo test csharp_ls -- --ignored` does the same with csharp-ls, from the C# extension in `hermux-extensions`, and `cargo test unity_messages -- --ignored` together with the Unity extension.

GitHub runs `cargo test` for every push and pull request.

## License

[MIT](LICENSE). The fonts, icons and libraries that HermuxCode contains have licenses of their own, which are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), in the folder of the installed program and under **Help: Third-Party Notices**.

That file is generated. After changing a dependency, a font or an icon, run `cargo run --package notices` and commit the result. `cargo test --workspace` fails if it is outdated.
