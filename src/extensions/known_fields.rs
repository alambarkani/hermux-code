//! Finds fields that the editor does not know. They are ignored, because a newer editor may know
//! them, but whoever writes an extension should hear about typing mistakes.

use serde_json::Value;

const MANIFEST: &[&str] = &[
    "name",
    "version",
    "minimum_editor_version",
    "description",
    "language_servers",
    "background_programs",
    "settings",
    "hidden_files",
    "companion_files",
];
const LANGUAGE_SERVER: &[&str] = &[
    "command",
    "arguments",
    "environment",
    "languages",
    "token_kinds",
    "initialization_options",
    "settings",
    "is_supplement",
];
const BACKGROUND_PROGRAM: &[&str] = &["command", "arguments", "settings"];
const HIDING_RULE: &[&str] = &["with_file", "patterns"];
const COMPANION_RULE: &[&str] = &["with_file", "ending"];
const SETTING: &[&str] = &["key", "title", "description", "default", "choices"];
const CHOICE: &[&str] = &["value", "label"];

pub fn unknown_fields(manifest: &Value) -> Vec<String> {
    let mut unknown = unknown_in(manifest, MANIFEST);
    for server in items(manifest, "language_servers") {
        unknown.extend(unknown_in(server, LANGUAGE_SERVER));
    }
    for program in items(manifest, "background_programs") {
        unknown.extend(unknown_in(program, BACKGROUND_PROGRAM));
    }
    for rule in items(manifest, "hidden_files") {
        unknown.extend(unknown_in(rule, HIDING_RULE));
    }
    for rule in items(manifest, "companion_files") {
        unknown.extend(unknown_in(rule, COMPANION_RULE));
    }
    for setting in items(manifest, "settings") {
        unknown.extend(unknown_in(setting, SETTING));
        for choice in items(setting, "choices") {
            unknown.extend(unknown_in(choice, CHOICE));
        }
    }
    unknown.sort();
    unknown.dedup();
    unknown
}

fn items<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value.get(field).and_then(Value::as_array).into_iter().flatten()
}

fn unknown_in(value: &Value, known: &[&str]) -> Vec<String> {
    let fields = value.as_object().into_iter().flat_map(|object| object.keys());
    fields.filter(|field| !known.contains(&field.as_str())).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fields_are_found_on_every_level_but_not_in_free_settings() {
        let manifest = r#"(
            name: "X", nmae: "", version: "1.0.0", minimum_editor_version: "0.1.0", description: "",
            language_servers: [(
                command: "", comand: "", arguments: [], languages: {"Rust": "rust"}, token_kinds: {"a": "type"},
                initialization_options: {"free": 1}, settings: {"free": {"x": 1}},
                is_supplement: true, environment: {"FREE": ""},
            )],
            background_programs: [(command: "", arguments: [], settings: {"free": 1}, langauges: [])],
            settings: [(key: "", title: "", description: "", default: 1, choices: [(value: "", label: "", icon: "")])],
            hidden_files: [(with_file: "", patterns: [], paterns: [])],
            companion_files: [(with_file: "", ending: "", endings: [])],
        )"#;
        let manifest: Value = ron::from_str(manifest).unwrap();
        assert_eq!(unknown_fields(&manifest), ["comand", "endings", "icon", "langauges", "nmae", "paterns"]);
    }
}
