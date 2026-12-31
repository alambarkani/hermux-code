use std::collections::HashMap;
use std::sync::LazyLock;

use eframe::egui::Color32;
use serde::Deserialize;

use crate::theme::{ColorTheme, parse_hex_color};

/// Characters of the Codicons font, the icon set used by VS Code.
macro_rules! codicons {
    ($($name:ident = $code:literal),* $(,)?) => {
        $(pub const $name: char = $code;)*
    };
}

codicons! {
    ADD = '\u{ea60}',
    ARROW_DOWN = '\u{ea9a}',
    ARROW_LEFT = '\u{ea9b}',
    ARROW_RIGHT = '\u{ea9c}',
    ARROW_UP = '\u{eaa1}',
    CASE_SENSITIVE = '\u{eab1}',
    CHECK = '\u{eab2}',
    CHEVRON_DOWN = '\u{eab4}',
    CHEVRON_RIGHT = '\u{eab6}',
    CIRCLE_FILLED = '\u{ea71}',
    CLOSE = '\u{ea76}',
    CLOUD_DOWNLOAD = '\u{eac2}',
    COLLAPSE_ALL = '\u{eac5}',
    COLOR_MODE = '\u{eac6}',
    DISCARD = '\u{eae2}',
    ELLIPSIS = '\u{ea7c}',
    ERROR = '\u{ea87}',
    INFO = '\u{ea74}',
    KEYBOARD = '\u{ea65}',
    WARNING = '\u{ea6c}',
    EXTENSIONS = '\u{eae6}',
    FILES = '\u{eaf0}',
    FOLDER_OPENED = '\u{eaf7}',
    GIT_BRANCH = '\u{ec6f}',
    GO_TO_FILE = '\u{ea94}',
    LAYOUT_PANEL = '\u{ebf2}',
    LAYOUT_SIDEBAR = '\u{ebf3}',
    NEW_FILE = '\u{ea7f}',
    NEW_FOLDER = '\u{ea80}',
    REFRESH = '\u{eb37}',
    REGEX = '\u{eb38}',
    REMOVE = '\u{eb3b}',
    REPLACE = '\u{eb3d}',
    REPLACE_ALL = '\u{eb3c}',
    SEARCH = '\u{ea6d}',
    REFERENCES = '\u{eb36}',
    SETTINGS = '\u{eb51}',
    SHIELD = '\u{eb53}',
    SOURCE_CONTROL = '\u{ea68}',
    SPLIT = '\u{eb56}',
    SYMBOL_CLASS = '\u{eb5b}',
    SYMBOL_CONSTANT = '\u{eb5d}',
    SYMBOL_FIELD = '\u{eb5f}',
    SYMBOL_KEYWORD = '\u{eb62}',
    SYMBOL_METHOD = '\u{ea8c}',
    SYMBOL_MISC = '\u{eb63}',
    SYMBOL_NAMESPACE = '\u{ea8b}',
    SYMBOL_SNIPPET = '\u{eb66}',
    SYMBOL_VARIABLE = '\u{ea88}',
    SYNC = '\u{ea77}',
    TERMINAL = '\u{ea85}',
    TRASH = '\u{ea81}',
    WHOLE_WORD = '\u{eb7e}',
    WINDOW_CLOSE = '\u{eab8}',
    WINDOW_MAXIMIZE = '\u{eab9}',
    WINDOW_MINIMIZE = '\u{eaba}',
    WINDOW_RESTORE = '\u{eabb}',
}

#[derive(Deserialize)]
struct FileIconSet {
    default: String,
    icons: HashMap<String, FileIconDefinition>,
    extensions: HashMap<String, String>,
    names: HashMap<String, String>,
}

#[derive(Deserialize)]
struct FileIconDefinition {
    glyph: char,
    dark: String,
    light: String,
}

static FILE_ICONS: LazyLock<FileIconSet> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/icons/seti-icons.json"))
        .expect("the bundled icon list is valid JSON")
});

/// The icon for a file name. Longer extensions such as `d.ts` win over shorter ones.
pub fn file_icon(file_name: &str, theme: &ColorTheme) -> (char, Color32) {
    let name = file_name.to_lowercase();
    let by_extension = || {
        name.match_indices('.')
            .find_map(|(dot, _)| FILE_ICONS.extensions.get(&name[dot + 1..]))
    };
    let id = FILE_ICONS
        .names
        .get(&name)
        .or_else(|| FILE_ICONS.extensions.get(&name))
        .or_else(by_extension)
        .unwrap_or(&FILE_ICONS.default);
    let icon = &FILE_ICONS.icons[id];
    let color = if theme.is_dark() { &icon.dark } else { &icon.light };
    (icon.glyph, parse_hex_color(color).unwrap_or(Color32::GRAY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

    #[test]
    fn known_files_get_their_own_icon() {
        let theme = ColorTheme::load(ThemeKind::HermuxDark);
        let default = file_icon("unknown.zzz", &theme);
        for name in ["main.rs", "app.test.ts", "Dockerfile", "readme.md"] {
            assert_ne!(file_icon(name, &theme), default, "{name}");
        }
    }
}
