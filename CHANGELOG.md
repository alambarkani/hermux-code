# What's new in HermuxCode

## 1.3.0

- Unity projects no longer need a package. Choose `hermux-code.exe` in Unity under **Edit > Preferences > External Tools**, where it appears as Visual Studio Code. With the C# extension 0.2.0, the project files that Unity writes then load quickly.
- Extensions can set environment variables for their language servers.
- Language servers that are busy no longer keep running after HermuxCode was closed.
- Going to a definition tells when it waits for a language server that is still loading the project.
- The status bar no longer stays at 100% while a language server finishes loading.

## 1.2.0

- Extensions can hide files that only tools need. The Unity extension 0.2.0 hides `.meta` files and generated project files. **Show Hidden Files** in the settings lists them again.
- Renaming or deleting a file or folder can take files along that belong to it. In Unity projects, this keeps the `.meta` files with their files.
- Scripts open at their line from Unity projects without the package for HermuxCode too, instead of with an error about `-g`.

## 1.1.0

- Unity can open scripts and errors in HermuxCode at their line, in the window that already shows the project. It needs the [package for Unity](https://github.com/alambarkani/hermux-extensions/tree/main/unity-package).
- The Unity extension suggests and explains messages such as `Update` and `OnCollisionEnter`, next to what the C# extension suggests.
- Files of Unity's UI Toolkit have colors: `.uxml`, `.uss` and `.tss`.
- Other programs can open a file at a line with `--goto`, and use a running window with `--reuse-window`.
- Extensions can add suggestions and explanations to the language server of another extension.

## 1.0.0

The first stable version. It is the beta 0.12.2 with a new number, so nothing changes if you already use that.

- Extensions made for 1.0 keep working in all versions 1.x. The [documentation](https://github.com/alambarkani/hermux-code/blob/main/docs/extensions.md#what-stays-the-same) says what they can rely on.
- The [marketplace](https://github.com/alambarkani/hermux-marketplace) has extensions for C#, Rust and Discord. With a language extension you get suggestions, errors, definitions, references, renaming, quick fixes, formatting and colors by meaning.
- Updates are signed and install from the status bar. If one does not work, there is a [way back](https://github.com/alambarkani/hermux-code/blob/main/docs/releases.md#going-back-to-the-previous-version).

Good to know:

- HermuxCode is for Windows only and has no debugger.
- The installer is not signed, so Windows may show a warning before it runs.
- Refactorings that create, rename or delete files do not work yet.

## 0.12.2

- Quick fixes, refactorings and formatting by a language server no longer leave stray line ending characters in files, which could happen with C#.

## 0.12.1

- The status bar shows when a language server is loading a project, and how far it is. Until then, colors and suggestions are not exact yet.
- Files that are closed and opened again have their exact colors at once.

## 0.12.0

This is the beta of version 1.0. From here on, only bugs are fixed until 1.0 is ready. Please [report](https://github.com/alambarkani/hermux-code/issues) what does not work.

- Extensions keep working in all versions 1.x. The [documentation](https://github.com/alambarkani/hermux-code/blob/main/docs/extensions.md#what-stays-the-same) says what they can rely on.
- An extension that names a language or a color that HermuxCode does not know now works without it, instead of not at all. **Extensions: Reload Extensions** tells what was ignored.
- **Help: What's New** opens these notes, also for an update before you install it.
- The previous version is kept after an update, as a [way back](https://github.com/alambarkani/hermux-code/blob/main/docs/releases.md#going-back-to-the-previous-version) if the new one does not work.
- **Help: Third-Party Notices** shows the licenses of everything that HermuxCode contains.

## 0.11.0

These features need an extension with a language server, such as Rust:

- Format a file with `Shift+Alt+F`, or whenever you save it with the setting **Format on Save**.
- Quick fixes and refactorings for the cursor or the selection with `Ctrl+.`.
- Find all references to a name with `Shift+F12`. The side bar lists them by file.

Also new:

- Extensions can say which version of HermuxCode they need. Those that need a newer one are not installed, and tell why.
- The numbers next to files in the search and in source control are readable in the dark theme.

## 0.10.0

- Long lines can wrap at the edge of the editor, with `Alt+Z`.
- Keyboard shortcuts can be changed under **Preferences: Open Keyboard Shortcuts** (`Ctrl+K Ctrl+S`).
- Files in UTF-16 and older encodings can be opened, converted and saved. Click the encoding in the status bar.
- The search in files can include or exclude files, with patterns such as `*.rs, src`.
- Chinese, Japanese, Korean and Thai characters are shown.
- Fixed: shortcuts with `Alt` no longer type their letter as well.

## 0.9.0

- Unsaved edits come back after a crash, also in files without a name.
- HermuxCode asks whether you trust a folder before language servers and Git may run programs of it.
- **Help: Open Crash Log** shows why the editor crashed.
- Settings files that cannot be read are kept instead of overwritten.
- Fixed: a folder without open files comes back after a restart.
