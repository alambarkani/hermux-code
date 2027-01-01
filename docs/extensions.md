# Extensions

The Extensions view in the side bar (`Ctrl+Shift+X`) lists what is installed, and what the [marketplace](https://github.com/alambarkani/hermux-marketplace) offers. Click an extension to open its page with its readme, its changelog and its settings. The buttons there and next to its name install, update or uninstall it, and earlier versions go to the Recycle Bin.

Extensions start programs with your permissions, so only install ones that you trust. The editor never loads extensions from the folder that you are working on.

## Writing an extension

An extension is a folder with an `extension.ron`, written in [RON](https://github.com/ron-rs/ron). Put it into the `extensions` folder of the configuration, which **Extensions: Open Extensions Folder** in the command palette opens, and run **Extensions: Reload Extensions**. The folder can also be a link to where you develop the extension. Linked extensions are never updated, and uninstalling them only removes the link.

```text
%APPDATA%\HermuxCode-egui\extensions
└── go
    └── extension.ron
```

The manifest needs a `name` and can have a `description` and a `version` such as `"1.0.0"`. The marketplace requires all three, and [describes how to publish](https://github.com/alambarkani/hermux-marketplace#publish-an-extension).

If the extension needs something that older versions of the editor do not have, say so with `minimum_editor_version: "0.11.0"`. Older editors then neither load nor install it, and tell why. HermuxCode 0.10 and earlier ignore this field.

Languages, token kinds and fields that the editor does not know are ignored. **Extensions: Reload Extensions** names them, so look at its messages after changing a manifest.

The page of the extension shows a `README.md` and a `CHANGELOG.md` next to the manifest, up to 512 KB each. Pictures are not loaded, and only links to web pages open. If there is an update, the page shows the documents of the new version.

## Settings

An extension can offer settings, which its page shows:

```ron
settings: [
    (
        key: "logo",
        title: "Logo",
        description: "The picture that others see.",
        default: "editor",
        choices: [
            (value: "editor", label: "HermuxCode"),
            (value: "file_type", label: "Type of the open file"),
        ],
    ),
    (key: "show_file", title: "File Name", default: true),
],
```

The `default` decides whether the setting is a switch, a number or a text. The optional `choices` turn a text into a list.

All language servers and background programs of the extension receive the values, added to the `settings` that the manifest gives them. A dot in a `key` leads into a group, so `gopls.staticcheck` arrives as `{ "gopls": { "staticcheck": true } }`. A change restarts these programs.

What the user has changed is stored in `extension-settings.json` in the configuration folder. Updates and uninstalling keep it.

## Hidden files

An extension can hide files that only tools need, from the explorer, quick open and the search. This one does it for Unity projects. Needs HermuxCode 1.2.0:

```ron
hidden_files: [
    (
        with_file: "ProjectSettings/ProjectVersion.txt",
        patterns: ["*.meta", "/*.csproj"],
    ),
],
```

It only counts if the open folder, or one above it, contains the file `with_file`. The `patterns` are those of the search: a name matches anywhere, and with a slash in front only at the top of the open folder. Folders can be hidden as well. Users see everything with **Show Hidden Files** in the settings.

## Companion files

Some tools keep a file next to every other one, and lose track if only one of them is renamed. Renaming or deleting `a.png` in the explorer does the same to `a.png.meta` with this. Needs HermuxCode 1.2.0:

```ron
companion_files: [
    (with_file: "ProjectSettings/ProjectVersion.txt", ending: ".meta"),
],
```

The `ending` comes after the whole name, for files as well as folders. If a companion cannot be renamed, for example because the new name is taken, nothing is.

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
| `environment` | Optional environment variables, for example `{ "RULES": "{extension}/rules.json" }`. `{extension}` stands for the folder of the extension. Needs HermuxCode 1.3.0 |
| `languages` | Names as in **Change Language Mode**, each with the [identifier](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocumentItem) that the server expects |
| `token_kinds` | Optional, what the server's own token types mean, see [colors of code](#colors-of-code) |
| `initialization_options` | Optional, sent to the server when it starts |
| `settings` | Optional, for servers that ask for their configuration, grouped by section: `{ "gopls": { "staticcheck": true } }` |
| `is_supplement` | Optional, `true` if the server only adds to what another one knows, see [supplements](#supplements). Needs HermuxCode 1.1.0 |

A server starts with the first open file in one of its languages and works on the open folder, once the user [trusts](../README.md#folder-trust) it. If several extensions support a language, the one whose folder comes first in the alphabet is used, together with all [supplements](#supplements).

HermuxCode asks a server for what it announces to support:

| Feature | When |
| --- | --- |
| Suggestions | While typing a word, after the server's `triggerCharacters`, or with `Ctrl+Space`. `Enter` or `Tab` inserts one, with its import if it has one. `Tab` then visits the places to fill in |
| Parameter hints | After the server's `triggerCharacters` for signatures, or with `Ctrl+Shift+Space` |
| Explanations | With the pointer on a word, or with `Ctrl+K Ctrl+I` |
| Errors and warnings | Whenever the server publishes them. It is told about every saved file if it wants to be. `F8` goes to the next one, `Ctrl+Shift+M` lists those of the project |
| Definitions | With `F12`, or `Ctrl` and a click on a name. `Alt+Left` goes back |
| References | With `Shift+F12`. The side bar lists where the name is used and defined |
| Quick fixes and refactorings | With `Ctrl+.` for the cursor or the selection. Preferred ones come first |
| Formatting | With `Shift+Alt+F`, or before saving if **Format on Save** is on. The server receives the indentation of the file |
| Renaming symbols | With `F2` |
| [Colors of code](#colors-of-code) | Always |

Mere hints are left out, but quick fixes know them.

Saving waits up to two seconds for the formatted text, and then goes on without it. Files are also saved as they are if the server cannot format them, by Auto Save, and when something closes them.

A quick fix can consist of edits, of a command that the server lists in its `executeCommandProvider`, or of both. While such a command runs, the server may change files with `workspace/applyEdit`. It is refused at any other time, and if the code has changed meanwhile. Changes that create, rename or delete files are not supported yet.

Further features start as a method of `LanguageServer` in `src/language/mod.rs`.

Open files reach the server as text, whatever their encoding is on disk. Changes by a server to files that are not open, such as renaming, are refused unless these files are UTF-8, because servers read them as UTF-8.

### Supplements

A framework can have knowledge about a language that the server of the language lacks, such as the methods that Unity calls by their name. A server with `is_supplement: true` adds it: its suggestions and explanations appear together with those of the main server, whichever extension that comes from. Everything else, such as errors, definitions and colors, comes from the main server alone.

Both receive all open files of the language. A supplement also works if no main server is installed, and a slow main server does not hold it back for more than two seconds.

### Colors of code

The language server decides what each word is, and the theme of the editor decides which color that gets. Without a server, HermuxCode only goes by the look of the code: it cannot tell a method from a function, or a mistake from a name.

These are the kinds that have a color, under `semanticTokenColors` in `assets/themes`:

`keyword`, `variable`, `parameter`, `property`, `function`, `method`, `macro`, `type`, `typeParameter`, `namespace`, `constant`, `string`, `number`, `comment`, `operator`, `punctuation`, `decorator`, `label`, `unrecognized`

A language simply never uses the kinds that it does not have, such as `macro`. `unrecognized` is for words that mean nothing in the language, and is the only kind in the plain text color.

The server has to support [semantic tokens](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_semanticTokens) for whole files. Its standard types are understood as they are. If it has types of its own, `token_kinds` explains them:

```ron
token_kinds: {
    "selfKeyword": "keyword",
    "unresolvedReference": "unrecognized",
},
```

Words of other types keep the color that they have without a server.

Servers that load a whole project first can tell so with `$/progress` of the protocol, or with `experimental/serverStatus` like rust-analyzer. The status bar shows it with the name of the extension, such as `Rust: Indexing 45%`.

## Background programs

An extension can run programs of its own next to the editor, which hear what is being worked on. This is how an extension can show it in Discord, for example:

```ron
background_programs: [
    (
        command: "bin/discord-presence",
        settings: { "application_id": "123" },
    ),
],
```

`command` and the optional `arguments` work as for language servers. The optional `settings` are for the program, together with the [settings of the extension](#settings).

A program starts with the editor and receives one line of JSON for each event on its standard input, encoded in UTF-8:

```json
{"event":"start","editorVersion":"0.5.0","settings":{"application_id":"123","show_file":true}}
{"event":"activity","folder":"C:\\shapes","file":"C:\\shapes\\main.rs","language":"Rust"}
```

`activity` follows whenever the open folder or the active file changes. Its values are `null` if there is none, and `file` also for files that were never saved. Programs have to ignore events and fields that they do not know.

The input ends when the editor closes, or when the extension is changed or uninstalled. The program then has two seconds to end. If it ends earlier, the editor shows the last lines of its standard error. Its standard output is ignored.

## What stays the same

Extensions for version 1.0 work in all later versions 1.x. These do not change or disappear:

- All fields that this page describes, and what they mean
- The names of languages, which [this list](../src/extensions/promised_languages.txt) contains, and the kinds of [colors](#colors-of-code)
- The events of background programs with their fields, and how programs are started and ended

New fields, languages, kinds and events can be added. If an extension cannot do without one of them, it needs a `minimum_editor_version`. What should disappear some day first gets a replacement and a note here, and stays until 2.0.

Not part of this promise are the features that a language server can use, which only grow, the source code of the editor, and the files in its configuration folder.

## The marketplace

The editor downloads `v1/marketplace.ron` from the `main` branch of the marketplace's repository once the Extensions view is shown, and again after an hour or with **Extensions: Reload Extensions**. It contains the version of every extension and the checksums of its files, which are compared before anything is installed. Entries that the editor does not understand are left out.

`v1` is the format of the list. New fields can be added to it. If older editors could not read the list any more, it would get a new folder, and the old list would stay. HermuxCode 0.11 and earlier read the same list without a folder.

Unlike updates of the editor, the list is not signed: whoever can push to that repository decides what it offers.

To try another marketplace, serve a copy of the repository and name its address while compiling:

```powershell
$env:HERMUX_MARKETPLACE_URL = "http://127.0.0.1:8000"; cargo run
```
