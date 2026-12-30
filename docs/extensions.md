# Extensions

An extension is a folder with an `extension.ron`, written in [RON](https://github.com/ron-rs/ron). Put it into the `extensions` folder of the configuration, which **Extensions: Open Extensions Folder** in the command palette opens, and run **Extensions: Reload Extensions**. The Extensions view in the side bar (`Ctrl+Shift+X`) has buttons for both, and lists what is installed or could not be loaded.

```text
%APPDATA%\HermuxCode-egui\extensions
└── go
    └── extension.ron
```

The manifest needs a `name` and can have a `description`.

Extensions start programs with your permissions, so only install ones that you trust. The editor never loads extensions from the folder that you are working on.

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
