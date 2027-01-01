use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::atomic_file;
use crate::docking::PanelPlacement;
use crate::editor::editing::Indentation;
use crate::editor::text_encoding::TextEncoding;
use crate::extensions::settings::ExtensionSettings;
use crate::theme::ThemeKind;
use crate::workspace::trust::FolderTrust;

const CONFIG_FOLDER_VARIABLE: &str = "HERMUX_CONFIG_DIR";
const CONFIG_FOLDER_NAME: &str = "HermuxCode-egui";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub theme: ThemeKind,
    pub editor_font_size: f32,
    pub terminal_font_size: f32,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub detect_indentation: bool,
    pub word_wrap: bool,
    pub minimap: bool,
    pub breadcrumbs: bool,
    pub indent_guides: bool,
    pub auto_save: bool,
    pub format_on_save: bool,
    pub trim_trailing_whitespace: bool,
    /// For files that are neither UTF-8 nor UTF-16.
    #[serde(deserialize_with = "code_page_or_default")]
    pub fallback_encoding: TextEncoding,
    /// Program for new terminals. Empty means the system default.
    pub terminal_shell: String,
    /// Those that extensions hide.
    pub show_hidden_files: bool,
    pub restore_session: bool,
    pub check_for_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeKind::default(),
            editor_font_size: 14.0,
            terminal_font_size: 14.0,
            tab_size: 4,
            insert_spaces: true,
            detect_indentation: true,
            word_wrap: false,
            minimap: true,
            breadcrumbs: true,
            indent_guides: true,
            auto_save: false,
            format_on_save: false,
            trim_trailing_whitespace: false,
            fallback_encoding: TextEncoding::WESTERN,
            terminal_shell: String::new(),
            show_hidden_files: false,
            restore_session: true,
            check_for_updates: true,
        }
    }
}

impl Settings {
    pub fn indentation(&self) -> Indentation {
        Indentation {
            uses_spaces: self.insert_spaces,
            width: self.tab_size.clamp(1, 16),
        }
    }

    fn clamped(mut self) -> Self {
        self.editor_font_size = self.editor_font_size.clamp(6.0, 60.0);
        self.terminal_font_size = self.terminal_font_size.clamp(6.0, 60.0);
        self.tab_size = self.tab_size.clamp(1, 16);
        self
    }
}

/// What was open when the app closed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Session {
    pub folder: Option<PathBuf>,
    pub recent_folders: Vec<PathBuf>,
    pub open_files: Vec<OpenFile>,
    pub active_file: Option<PathBuf>,
    pub is_sidebar_hidden: bool,
    pub is_panel_visible: bool,
    pub panel_placement: PanelPlacement,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenFile {
    pub path: PathBuf,
    pub line: usize,
    /// Only if the user has picked one.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "known_encoding")]
    pub encoding: Option<TextEncoding>,
}

/// Ignores unknown names, which would otherwise make the whole file unreadable.
fn known_encoding<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<TextEncoding>, D::Error> {
    let name = serde_json::Value::deserialize(deserializer)?;
    Ok(name.as_str().and_then(TextEncoding::from_name))
}

fn code_page_or_default<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TextEncoding, D::Error> {
    let encoding = known_encoding(deserializer)?.filter(|encoding| encoding.is_code_page());
    Ok(encoding.unwrap_or(TextEncoding::WESTERN))
}

impl Session {
    const MAX_RECENT_FOLDERS: usize = 10;

    pub fn remember_folder(&mut self, folder: &Path) {
        self.recent_folders.retain(|recent| recent != folder);
        self.recent_folders.insert(0, folder.to_path_buf());
        self.recent_folders.truncate(Self::MAX_RECENT_FOLDERS);
        self.folder = Some(folder.to_path_buf());
    }
}

/// What `shortcuts.json` has for each command, including entries that nobody can read.
pub type ShortcutEntries = BTreeMap<String, Value>;

/// Reads and writes the JSON files in the user's configuration folder.
pub struct ConfigStore {
    folder: PathBuf,
}

impl ConfigStore {
    pub fn for_user() -> Self {
        let folder = std::env::var_os(CONFIG_FOLDER_VARIABLE)
            .map(PathBuf::from)
            .or_else(|| Some(dirs::config_dir()?.join(CONFIG_FOLDER_NAME)))
            .unwrap_or_else(|| PathBuf::from(CONFIG_FOLDER_NAME));
        Self { folder }
    }

    #[cfg(test)]
    pub fn in_folder(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn settings_path(&self) -> PathBuf {
        self.folder.join("settings.json")
    }

    pub fn shortcuts_path(&self) -> PathBuf {
        self.folder.join("shortcuts.json")
    }

    pub fn extensions_folder(&self) -> PathBuf {
        self.folder.join("extensions")
    }

    fn extension_settings_path(&self) -> PathBuf {
        self.folder.join("extension-settings.json")
    }

    fn folder_trust_path(&self) -> PathBuf {
        self.folder.join("folder-trust.json")
    }

    pub fn backups_folder(&self) -> PathBuf {
        self.folder.join("backups")
    }

    pub fn windows_folder(&self) -> PathBuf {
        self.folder.join("windows")
    }

    pub fn crash_log_path(&self) -> PathBuf {
        self.folder.join("crash.log")
    }

    pub fn third_party_notices_path(&self) -> PathBuf {
        self.folder.join("THIRD-PARTY-NOTICES.txt")
    }

    fn session_path(&self) -> PathBuf {
        self.folder.join("session.json")
    }

    /// Returns the defaults when the file is missing, and an error message when it is broken.
    pub fn load_settings(&self) -> (Settings, Option<String>) {
        match read_json::<Settings>(&self.settings_path()) {
            Ok(settings) => (settings.unwrap_or_default().clamped(), None),
            Err(error) => (
                Settings::default(),
                Some(format!("Your settings file could not be read, so defaults are used. Changing a setting \
                     keeps your file as settings.broken.json. {error}")),
            ),
        }
    }

    /// Returns no changes when the file is missing, and an error message when it is broken.
    pub fn load_shortcuts(&self) -> (ShortcutEntries, Option<String>) {
        match read_json(&self.shortcuts_path()) {
            Ok(entries) => (entries.unwrap_or_default(), None),
            Err(error) => (
                ShortcutEntries::default(),
                Some(format!("Your shortcuts file could not be read, so the built-in shortcuts are used. Changing \
                     a shortcut keeps your file as shortcuts.broken.json. {error}")),
            ),
        }
    }

    pub fn save_shortcuts(&self, entries: &ShortcutEntries) -> Result<()> {
        self.write_json(&self.shortcuts_path(), entries)
    }

    /// Returns no changes when the file is missing, and an error message when it is broken.
    pub fn load_extension_settings(&self) -> (ExtensionSettings, Option<String>) {
        match read_json(&self.extension_settings_path()) {
            Ok(settings) => (settings.unwrap_or_default(), None),
            Err(error) => (
                ExtensionSettings::default(),
                Some(format!("The settings of extensions could not be read, so defaults are used: {error}")),
            ),
        }
    }

    pub fn save_extension_settings(&self, settings: &ExtensionSettings) -> Result<()> {
        self.write_json(&self.extension_settings_path(), settings)
    }

    /// Trusts nothing when the file is missing, and returns an error message when it is broken.
    pub fn load_folder_trust(&self) -> (FolderTrust, Option<String>) {
        match read_json(&self.folder_trust_path()) {
            Ok(trust) => (trust.unwrap_or_default(), None),
            Err(error) => (
                FolderTrust::default(),
                Some(format!("The list of trusted folders could not be read, so you are asked again: {error}")),
            ),
        }
    }

    pub fn save_folder_trust(&self, trust: &FolderTrust) -> Result<()> {
        self.write_json(&self.folder_trust_path(), trust)
    }

    pub fn load_session(&self) -> Session {
        read_json(&self.session_path()).ok().flatten().unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.write_json(&self.settings_path(), settings)
    }

    pub fn save_session(&self, session: &Session) -> Result<()> {
        self.write_json(&self.session_path(), session)
    }

    fn write_json<T: Serialize + DeserializeOwned>(&self, path: &Path, value: &T) -> Result<()> {
        fs::create_dir_all(&self.folder)?;
        if read_json::<T>(path).is_err() {
            fs::copy(path, path.with_extension("broken.json"))?;
        }
        atomic_file::replace(path, &serde_json::to_vec_pretty(value)?)?;
        Ok(())
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_fill_in_missing_values() {
        let folder = tempfile::tempdir().unwrap();
        let store = ConfigStore {
            folder: folder.path().join("config"),
        };
        assert_eq!(store.load_settings(), (Settings::default(), None));
        let changed = Settings {
            theme: ThemeKind::HermuxLight,
            tab_size: 2,
            ..Settings::default()
        };
        store.save_settings(&changed).unwrap();
        assert_eq!(store.load_settings(), (changed, None));
        fs::write(store.settings_path(), r#"{"tabSize": 8, "editorFontSize": 900}"#).unwrap();
        let (partial, error) = store.load_settings();
        assert_eq!((partial.tab_size, partial.editor_font_size, error), (8, 60.0, None));
        for (name, encoding) in [("\"windows-1251\"", "Windows-1251"), ("\"?\"", "Windows-1252"), ("7", "Windows-1252")] {
            fs::write(store.settings_path(), format!(r#"{{"tabSize": 2, "fallbackEncoding": {name}}}"#)).unwrap();
            let (settings, error) = store.load_settings();
            assert_eq!((settings.tab_size, settings.fallback_encoding.name(), error), (2, encoding, None));
        }
        fs::write(store.settings_path(), "{").unwrap();
        assert!(store.load_settings().1.is_some());
        store.save_settings(&Settings::default()).unwrap();
        assert_eq!(store.load_settings(), (Settings::default(), None));
        assert_eq!(fs::read_to_string(folder.path().join("config/settings.broken.json")).unwrap(), "{");
    }

    #[test]
    fn sessions_of_earlier_versions_and_with_unknown_encodings_are_read() {
        let files = r#"{"openFiles": [{"path": "a", "line": 1}, {"path": "b", "line": 2, "encoding": "?"},
            {"path": "c", "line": 3, "encoding": "KOI8-R"}]}"#;
        let session: Session = serde_json::from_str(files).unwrap();
        let encodings: Vec<_> = session.open_files.iter().map(|file| file.encoding).collect();
        assert_eq!(encodings, [None, None, TextEncoding::from_name("KOI8-R")]);
        assert_eq!(serde_json::from_value::<Session>(serde_json::to_value(&session).unwrap()).unwrap(), session);
    }

    #[test]
    fn recent_folders_are_unique_and_newest_first() {
        let mut session = Session::default();
        for folder in ["a", "b", "a"] {
            session.remember_folder(Path::new(folder));
        }
        assert_eq!(session.recent_folders, [Path::new("a"), Path::new("b")]);
    }
}
