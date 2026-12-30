# HermuxCode (Rust)

A small, fast code editor for Windows, written in Rust with [egui](https://github.com/emilk/egui). It follows the look and the shortcuts of HermuxCode, the minimalist VS Code fork, but shares no code with it.

## Run

```powershell
cargo run --release
```

Pass a folder or files to open them: `hermux-code.exe C:\my\project`. Without arguments the last session comes back.

## What it does

- Tabs with previews, split editors, multiple cursors, undo history, find and replace
- Docking: drag tabs between groups or to an edge to split, drag the side bar and the terminal panel by their headers, drag the gaps between editors to resize
- Syntax colors for many languages, minimap, breadcrumbs, indentation guides
- Explorer that creates, renames and deletes files (into the Recycle Bin) and follows changes on disk
- Quick open (`Ctrl+P`), command palette (`Ctrl+Shift+P`), symbols (`Ctrl+Shift+O`), search and replace in files
- Git: changes, staging, commits, branches, pull, push, change markers and side-by-side comparison
- Terminals, Hermux Dark and Hermux Light, settings page, session restore

It has no extensions, debugger, notebooks, language servers or autocomplete. Renaming symbols (`F2`) is prepared for language servers, which extensions will bring later. Until then it only explains what is missing.

Settings and the session are stored in `%APPDATA%\HermuxCode-egui`. Set `HERMUX_CONFIG_DIR` to use another folder.

## Code

| Folder | Responsibility |
| --- | --- |
| `src/app` | Connects everything: commands, shortcuts, open files, window layout |
| `src/docking` | Where tabs, editor groups and panels are docked, without any drawing |
| `src/editor` | Text, cursors, undo, search and syntax highlighting, without any drawing |
| `src/language` | What language servers have to provide, and which ones are registered |
| `src/ui` | Everything that is drawn |
| `src/workspace` | File tree, file index, search in files, file watcher |
| `src/git`, `src/terminal`, `src/theme` | Git commands, terminal sessions, color themes |
| `assets` | Fonts, icons, themes and the logo |

Panels never change the application directly. They record an `Action`, which `HermuxApp` carries out after the frame.

## Test

```powershell
cargo test
```

The tests in `src/app/tests` drive the real interface without a window. `cargo test screenshots -- --ignored` renders the main views to `target/screenshots`.
