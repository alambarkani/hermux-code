use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use eframe::egui::Color32;

use crate::theme::ColorTheme;

/// Turns terminal colours into the colours of the current theme.
pub struct TerminalPalette {
    ansi: [Color32; 16],
    pub foreground: Color32,
    pub background: Color32,
    pub cursor: Color32,
    pub selection: Color32,
}

impl TerminalPalette {
    pub fn from_theme(theme: &ColorTheme) -> Self {
        Self {
            ansi: [
                theme.color("terminal.ansiBlack"),
                theme.color("terminal.ansiRed"),
                theme.color("terminal.ansiGreen"),
                theme.color("terminal.ansiYellow"),
                theme.color("terminal.ansiBlue"),
                theme.color("terminal.ansiMagenta"),
                theme.color("terminal.ansiCyan"),
                theme.color("terminal.ansiWhite"),
                theme.color("terminal.ansiBrightBlack"),
                theme.color("terminal.ansiBrightRed"),
                theme.color("terminal.ansiBrightGreen"),
                theme.color("terminal.ansiBrightYellow"),
                theme.color("terminal.ansiBrightBlue"),
                theme.color("terminal.ansiBrightMagenta"),
                theme.color("terminal.ansiBrightCyan"),
                theme.color("terminal.ansiBrightWhite"),
            ],
            foreground: theme.color("terminal.foreground"),
            background: theme.color("terminal.background"),
            cursor: theme.color("terminalCursor.foreground"),
            selection: theme.color("terminal.selectionBackground"),
        }
    }

    /// `overrides` are colours that the running program changed itself.
    pub fn resolve(&self, color: Color, overrides: &Colors) -> Color32 {
        match color {
            Color::Spec(rgb) => to_color32(rgb),
            Color::Indexed(index) => overrides[index as usize]
                .map_or_else(|| self.indexed(index), to_color32),
            Color::Named(name) => overrides[name].map_or_else(|| self.named(name), to_color32),
        }
    }

    fn named(&self, name: NamedColor) -> Color32 {
        match name {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::DimForeground => self.foreground.gamma_multiply(0.6),
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimBlack
            | NamedColor::DimRed
            | NamedColor::DimGreen
            | NamedColor::DimYellow
            | NamedColor::DimBlue
            | NamedColor::DimMagenta
            | NamedColor::DimCyan
            | NamedColor::DimWhite => {
                let index = name as usize - NamedColor::DimBlack as usize;
                self.ansi[index].gamma_multiply(0.6)
            }
            basic => self.ansi[basic as usize],
        }
    }

    /// The standard 256 colours: 16 theme colours, a 6×6×6 cube and 24 greys.
    fn indexed(&self, index: u8) -> Color32 {
        match index {
            0..=15 => self.ansi[index as usize],
            16..=231 => {
                let index = index - 16;
                let level = |step: u8| if step == 0 { 0 } else { 55 + step * 40 };
                Color32::from_rgb(level(index / 36), level(index / 6 % 6), level(index % 6))
            }
            232..=255 => Color32::from_gray(8 + (index - 232) * 10),
        }
    }
}

fn to_color32(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}
