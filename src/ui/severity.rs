use eframe::egui::Color32;

use super::icons;
use crate::language::problems::Severity;
use crate::theme::ColorTheme;

pub fn severity_color(severity: Severity, theme: &ColorTheme) -> Color32 {
    theme.color(match severity {
        Severity::Error => "editorError.foreground",
        Severity::Warning => "editorWarning.foreground",
        Severity::Information => "editorInfo.foreground",
    })
}

pub fn severity_icon(severity: Severity) -> char {
    match severity {
        Severity::Error => icons::ERROR,
        Severity::Warning => icons::WARNING,
        Severity::Information => icons::INFO,
    }
}
