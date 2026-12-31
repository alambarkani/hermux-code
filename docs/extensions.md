# Extensions

The Extensions view in the side bar (`Ctrl+Shift+X`) lists what is installed, and what the [marketplace](https://github.com/alambarkani/hermux-marketplace) offers. Click an extension there to install it. The buttons of an installed one update or uninstall it, and earlier versions go to the Recycle Bin.

Extensions start programs with your permissions, so only install ones that you trust. The editor never loads extensions from the folder that you are working on.

## Writing an extension

An extension is a folder with an `extension.ron`, written in [RON](https://github.com/ron-rs/ron). Put it into the `extensions` folder of the configuration, which **Extensions: Open Extensions Folder** in the command palette opens, and run **Extensions: Reload Extensions**. The folder can also be a link to where you develop the extension. Linked extensions are never updated, and uninstalling them only removes the link.

```text
%APPDATA%\HermuxCode-egui\extensions
└── go
    └── extension.ron
```

The manifest needs a `name` and can have a `description` and a `version` such as `"1.0.0"`. The marketplace requires all three, and [describes how to publish](https://github.com/alambarkani/hermux-marketplace#publish-an-extension).

## Language servers

HermuxCode does not understand code by itself. Extensions connect it to language servers, which speak the [Language Server Protocol](https://microsoft.github.io/language-server-protocol/). This one uses `gopls`, which has to be installed separately:

```ron
(
    name: "Go",
    language_servers: [
        (
            command: "gopls",
            languages: { "Go": "go" },
        ),
    ],
)
```

| Field | Meaning |
| --- | --- |
| `command` | A program in the `PATH`, or with a slash, a path inside of the extension such as `bin/server` |
| `arguments` | Optional list of arguments, for example `["--stdio"]` |
| `languages` | Names as in **Change Language Mode**, each with the [identifier](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocumentItem) that the server expects |
| `initialization_options` | Optional, sent to the server when it starts |
| `settings` | Optional, for servers that ask for their configuration, grouped by section: `{ "gopls": { "staticcheck": true } }` |

A server starts with the first open file in one of its languages and works on the open folder. If several extensions support a language, the one whose folder comes first in the alphabet is used.

Language servers are used for renaming symbols (`F2`) so far. Further features start as a method of `LanguageServer` in `src/language/mod.rs`.

## Background programs

An extension can run programs of its own next to the editor, which hear what is being worked on. This is how an extension can show it in Discord, for example:

```ron
background_programs: [
    (
        command: "bin/discord-presence",
        settings: { "show_file": true },
    ),
],
```

`command` and the optional `arguments` work as for language servers. The optional `settings` are for the program.

A program starts with the editor and receives one line of JSON for each event on its standard input, encoded in UTF-8:

```json
{"event":"start","editorVersion":"0.4.0","settings":{"show_file":true}}
{"event":"activity","folder":"C:\\shapes","file":"C:\\shapes\\main.rs","language":"Rust"}
```

`activity` follows whenever the open folder or the active file changes. Its values are `null` if there is none, and `file` also for files that were never saved. Programs have to ignore events and fields that they do not know.

The input ends when the editor closes, or when the extension is changed or uninstalled. The program then has two seconds to end. If it ends earlier, the editor shows the last lines of its standard error. Its standard output is ignored.

## The marketplace

The editor downloads `marketplace.ron` from the `main` branch of the marketplace's repository once the Extensions view is shown, and again after an hour or with **Extensions: Reload Extensions**. It contains the version of every extension and the checksums of its files, which are compared before anything is installed. Unlike updates of the editor, the list is not signed: whoever can push to that repository decides what it offers.

To try another marketplace, serve a copy of the repository and name its address while compiling:

```powershell
$env:HERMUX_MARKETPLACE_URL = "http://127.0.0.1:8000"; cargo run
```
