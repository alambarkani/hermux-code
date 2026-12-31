//! Settings that extensions offer in their manifest, and what the user has chosen for them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One setting as the manifest describes it. The default decides which kind of values it takes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SettingDefinition {
    /// Dots lead into groups, such as `gopls.staticcheck`.
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub default: Value,
    /// If there are any, only these texts are allowed.
    #[serde(default)]
    pub choices: Vec<SettingChoice>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SettingChoice {
    pub value: String,
    pub label: String,
}

impl SettingDefinition {
    pub fn check(&self) -> Result<(), String> {
        if !matches!(self.default, Value::Bool(_) | Value::Number(_) | Value::String(_)) {
            return Err(format!("the default of the setting \"{}\" has to be true, false, a number or a text", self.key));
        }
        if !self.accepts(&self.default) {
            return Err(format!("the default of the setting \"{}\" is not one of its choices", self.key));
        }
        Ok(())
    }

    fn accepts(&self, value: &Value) -> bool {
        let is_same_kind = std::mem::discriminant(value) == std::mem::discriminant(&self.default);
        is_same_kind && (self.choices.is_empty() || self.choices.iter().any(|choice| *value == choice.value.as_str()))
    }
}

/// What the user has changed, by the folder name of the extension. It is stored apart from the
/// extensions, so that updates keep it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExtensionSettings {
    changed: BTreeMap<String, BTreeMap<String, Value>>,
}

impl ExtensionSettings {
    /// Falls back to the default for values that a newer version of the extension no longer takes.
    pub fn value<'a>(&'a self, extension: &str, definition: &'a SettingDefinition) -> &'a Value {
        self.changed
            .get(extension)
            .and_then(|values| values.get(&definition.key))
            .filter(|value| definition.accepts(value))
            .unwrap_or(&definition.default)
    }

    pub fn set(&mut self, extension: &str, definition: &SettingDefinition, value: Value) {
        let values = self.changed.entry(extension.to_owned()).or_default();
        if value == definition.default {
            values.remove(&definition.key);
        } else {
            values.insert(definition.key.clone(), value);
        }
        if values.is_empty() {
            self.changed.remove(extension);
        }
    }

    pub fn reset(&mut self, extension: &str) {
        self.changed.remove(extension);
    }

    pub fn is_changed(&self, extension: &str) -> bool {
        self.changed.contains_key(extension)
    }

    /// Adds the settings of an extension to those that the manifest gives one of its programs.
    pub fn apply(&self, extension: &str, definitions: &[SettingDefinition], fixed: &Value) -> Value {
        let mut settings = fixed.clone();
        for definition in definitions {
            insert(&mut settings, &definition.key, self.value(extension, definition).clone());
        }
        settings
    }
}

fn insert(settings: &mut Value, key: &str, value: Value) {
    if !settings.is_object() {
        *settings = Value::Object(Map::new());
    }
    match key.split_once('.') {
        Some((group, rest)) => insert(&mut settings[group], rest, value),
        None => settings[key] = value,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn definition(key: &str, default: Value, choices: &[&str]) -> SettingDefinition {
        let choices = choices.iter().map(|value| SettingChoice { value: (*value).to_owned(), label: String::new() });
        SettingDefinition {
            key: key.to_owned(),
            title: String::new(),
            description: String::new(),
            default,
            choices: choices.collect(),
        }
    }

    #[test]
    fn programs_get_fixed_default_and_changed_values() {
        let definitions = [definition("show", json!(true), &[]), definition("server.level", json!(1), &[])];
        let mut settings = ExtensionSettings::default();
        settings.set("a", &definitions[1], json!(3));
        let fixed = json!({"id": "x", "server": {"mode": "fast"}});
        let expected = json!({"id": "x", "show": true, "server": {"mode": "fast", "level": 3}});
        assert_eq!(settings.apply("a", &definitions, &fixed), expected);
        assert_eq!(settings.apply("b", &definitions, &Value::Null), json!({"show": true, "server": {"level": 1}}));
        assert_eq!(settings.apply("b", &[], &Value::Null), Value::Null);
    }

    #[test]
    fn only_real_changes_are_kept() {
        let show = definition("show", json!(true), &[]);
        let mut settings = ExtensionSettings::default();
        settings.set("a", &show, json!(false));
        assert!(settings.is_changed("a"));
        settings.set("a", &show, json!(true));
        assert_eq!(settings, ExtensionSettings::default());
        settings.set("a", &show, json!(false));
        settings.reset("a");
        assert!(!settings.is_changed("a"));
    }

    #[test]
    fn values_that_no_longer_fit_are_ignored() {
        let mut settings = ExtensionSettings::default();
        settings.set("a", &definition("logo", json!("old"), &[]), json!("gone"));
        let logo = definition("logo", json!("new"), &["new", "other"]);
        assert_eq!(settings.value("a", &logo), &json!("new"));
        assert_eq!(settings.value("a", &definition("logo", json!(1), &[])), &json!(1));
    }

    #[test]
    fn unusable_definitions_are_refused() {
        assert!(definition("a", json!("x"), &["x"]).check().is_ok());
        assert!(definition("a", json!("x"), &["y"]).check().is_err());
        assert!(definition("a", json!([1]), &[]).check().is_err());
        assert!(definition("a", Value::Null, &[]).check().is_err());
    }
}
