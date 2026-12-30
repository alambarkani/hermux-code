use std::str::FromStr;

use eframe::egui::Color32;
use serde::Deserialize;
use syntect::highlighting::{
    Color, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
};

use super::color_theme::parse_hex_color;

/// One `tokenColors` entry of a VS Code theme.
#[derive(Deserialize)]
pub struct TokenColorRule {
    #[serde(default)]
    scope: ScopeList,
    settings: TokenStyle,
}

#[derive(Default, Deserialize)]
#[serde(untagged)]
enum ScopeList {
    Many(Vec<String>),
    One(String),
    #[default]
    None,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenStyle {
    foreground: Option<String>,
    font_style: Option<String>,
}

/// Converts VS Code token rules into the theme type the syntax highlighter understands.
pub fn build_syntax_theme(rules: &[TokenColorRule], foreground: Color32) -> Theme {
    let scopes = rules
        .iter()
        .filter_map(|rule| {
            let selector = match &rule.scope {
                ScopeList::Many(scopes) => scopes.join(", "),
                ScopeList::One(scope) => scope.clone(),
                ScopeList::None => return None,
            };
            Some(ThemeItem {
                scope: ScopeSelectors::from_str(&selector).ok()?,
                style: StyleModifier {
                    foreground: rule
                        .settings
                        .foreground
                        .as_deref()
                        .and_then(parse_hex_color)
                        .map(to_syntect_color),
                    background: None,
                    font_style: rule.settings.font_style.as_deref().map(parse_font_style),
                },
            })
        })
        .collect();
    Theme {
        settings: ThemeSettings {
            foreground: Some(to_syntect_color(foreground)),
            ..ThemeSettings::default()
        },
        scopes,
        ..Theme::default()
    }
}

fn parse_font_style(value: &str) -> FontStyle {
    value
        .split_whitespace()
        .fold(FontStyle::empty(), |style, word| match word {
            "bold" => style | FontStyle::BOLD,
            "italic" => style | FontStyle::ITALIC,
            "underline" => style | FontStyle::UNDERLINE,
            _ => style,
        })
}

fn to_syntect_color(color: Color32) -> Color {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    Color { r, g, b, a }
}
