use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

use super::code_theme::CodeTheme;
use super::syntax_theme::{TokenColorRule, build_syntax_theme};
use crate::language::tokens::TokenKind;

const HERMUX_DARK: &str = include_str!("../../assets/themes/hermux-dark.json");
const HERMUX_LIGHT: &str = include_str!("../../assets/themes/hermux-light.json");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeKind {
    #[default]
    #[serde(rename = "Hermux Dark")]
    HermuxDark,
    #[serde(rename = "Hermux Light")]
    HermuxLight,
}

impl ThemeKind {
    pub const ALL: [Self; 2] = [Self::HermuxDark, Self::HermuxLight];

    pub fn label(self) -> &'static str {
        match self {
            Self::HermuxDark => "Hermux Dark",
            Self::HermuxLight => "Hermux Light",
        }
    }
}

/// The JSON layout of a VS Code colour theme.
#[derive(Deserialize)]
struct ThemeFile {
    colors: HashMap<String, String>,
    #[serde(rename = "tokenColors")]
    token_colors: Vec<TokenColorRule>,
    #[serde(rename = "semanticTokenColors")]
    kind_colors: HashMap<TokenKind, String>,
}

/// Interface and syntax colours, addressed by their VS Code names such as `editor.background`.
pub struct ColorTheme {
    pub kind: ThemeKind,
    colors: HashMap<String, Color32>,
    pub code: Arc<CodeTheme>,
}

impl ColorTheme {
    pub fn load(kind: ThemeKind) -> Self {
        let source = match kind {
            ThemeKind::HermuxDark => HERMUX_DARK,
            ThemeKind::HermuxLight => HERMUX_LIGHT,
        };
        let file: ThemeFile = serde_json::from_str(source).expect("bundled themes are valid JSON");
        let colors: HashMap<String, Color32> = file
            .colors
            .into_iter()
            .filter_map(|(name, value)| Some((name, parse_hex_color(&value)?)))
            .collect();
        let kind_colors = file
            .kind_colors
            .into_iter()
            .filter_map(|(kind, value)| Some((kind, parse_hex_color(&value)?)))
            .collect();
        let syntax = build_syntax_theme(&file.token_colors, colors["editor.foreground"]);
        Self {
            kind,
            code: Arc::new(CodeTheme::new(syntax, kind_colors)),
            colors,
        }
    }

    pub fn is_dark(&self) -> bool {
        self.kind == ThemeKind::HermuxDark
    }

    /// Looks up a colour. Names missing from the theme fall back to the general foreground.
    pub fn color(&self, name: &str) -> Color32 {
        self.colors
            .get(name)
            .copied()
            .unwrap_or_else(|| self.colors["foreground"])
    }
}

/// Parses `#RGB`, `#RRGGBB` and `#RRGGBBAA`.
pub fn parse_hex_color(value: &str) -> Option<Color32> {
    let digits = value.strip_prefix('#')?;
    let channel = |index: usize| u8::from_str_radix(digits.get(index..index + 2)?, 16).ok();
    match digits.len() {
        3 => {
            let short = |index: usize| {
                let digit = u8::from_str_radix(digits.get(index..=index)?, 16).ok()?;
                Some(digit * 17)
            };
            Some(Color32::from_rgb(short(0)?, short(1)?, short(2)?))
        }
        6 => Some(Color32::from_rgb(channel(0)?, channel(2)?, channel(4)?)),
        8 => Some(Color32::from_rgba_unmultiplied(
            channel(0)?,
            channel(2)?,
            channel(4)?,
            channel(6)?,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_parse_in_every_length() {
        assert_eq!(parse_hex_color("#fff"), Some(Color32::WHITE));
        assert_eq!(parse_hex_color("#F2A900"), Some(Color32::from_rgb(242, 169, 0)));
        assert_eq!(
            parse_hex_color("#F2A90080"),
            Some(Color32::from_rgba_unmultiplied(242, 169, 0, 128))
        );
        assert_eq!(parse_hex_color("red"), None);
    }

    #[test]
    fn both_themes_color_every_kind_of_token() {
        for theme in ThemeKind::ALL.map(ColorTheme::load) {
            let missing: Vec<_> = TokenKind::all().filter(|kind| theme.code.kind_color(*kind).is_none()).collect();
            assert_eq!(missing, [], "{}", theme.kind.label());
        }
    }

    /// Every colour name used in the source has to exist, or it silently shows as plain text colour.
    #[test]
    fn both_themes_define_every_color_the_interface_uses() {
        let usage = regex::Regex::new(r#"\.color\(\s*"(?<name>[^"]+)""#).unwrap();
        let mut missing = Vec::new();
        let themes = ThemeKind::ALL.map(ColorTheme::load);
        for entry in ignore::Walk::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).flatten() {
            let Ok(source) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            for capture in usage.captures_iter(&source) {
                for theme in &themes {
                    if !theme.colors.contains_key(&capture["name"]) {
                        missing.push(format!("{}: {}", theme.kind.label(), &capture["name"]));
                    }
                }
            }
        }
        assert_eq!(missing, Vec::<String>::new());
    }
}
