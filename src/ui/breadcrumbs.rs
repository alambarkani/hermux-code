use std::path::Path;

use eframe::egui::{Align, Align2, Color32, CornerRadius, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::widgets::paint_icon;
use super::{fonts, icons};
use crate::app::action::{Action, Location};
use crate::app::command::Command;
use crate::editor::buffer::Buffer;
use crate::editor::highlighter::SymbolKind;
use crate::theme::ColorTheme;
use crate::workspace::relative_label;

pub const HEIGHT: f32 = 22.0;

/// Shows the path of the file and the declarations around the cursor.
pub fn show(ui: &mut Ui, theme: &ColorTheme, root: Option<&Path>, buffer: &Buffer, actions: &mut Vec<Action>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme.color("breadcrumb.background"));
    let mut ui = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(12.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    ui.shrink_clip_rect(rect);
    ui.spacing_mut().item_spacing.x = 0.0;

    let title = buffer.document.title();
    let label = buffer
        .document
        .path()
        .map_or_else(|| title.clone(), |path| relative_label(root, path));
    let parts: Vec<&str> = label.split('/').filter(|part| !part.is_empty()).collect();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            separator(&mut ui, theme);
        }
        let is_file = index + 1 == parts.len();
        let icon = is_file.then(|| {
            let (icon, color) = icons::file_icon(part, theme);
            (icon, color, true)
        });
        if segment(&mut ui, theme, part, icon)
            && let Some(path) = buffer.document.path()
        {
            actions.push(Action::RevealInExplorer(path.to_path_buf()));
        }
    }
    let line = buffer.document.line_of(buffer.document.primary().head);
    for (symbol_line, symbol) in buffer.enclosing_symbols(line) {
        separator(&mut ui, theme);
        let (icon, color) = symbol_icon(symbol.kind, theme);
        if segment(&mut ui, theme, &symbol.name, Some((icon, color, false))) {
            let is_current = symbol_line == line;
            actions.push(if is_current {
                Action::Run(Command::GoToSymbol)
            } else {
                Action::GoTo(Location { line: symbol_line, columns: 0..0 })
            });
        }
    }
}

pub fn symbol_icon(kind: SymbolKind, theme: &ColorTheme) -> (char, Color32) {
    match kind {
        SymbolKind::Function => (icons::SYMBOL_METHOD, theme.color("terminal.ansiMagenta")),
        SymbolKind::Type => (icons::SYMBOL_CLASS, theme.color("terminal.ansiYellow")),
        SymbolKind::Module => (icons::SYMBOL_NAMESPACE, theme.color("terminal.ansiBlue")),
        SymbolKind::Heading => (icons::SYMBOL_NAMESPACE, theme.color("terminal.ansiCyan")),
    }
}

fn separator(ui: &mut Ui, theme: &ColorTheme) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, HEIGHT), Sense::hover());
    paint_icon(ui.painter(), rect.center(), icons::CHEVRON_RIGHT, 14.0, theme.color("breadcrumb.foreground"));
}

fn segment(ui: &mut Ui, theme: &ColorTheme, text: &str, icon: Option<(char, Color32, bool)>) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), fonts::interface(12.5), Color32::PLACEHOLDER);
    let icon_width = if icon.is_some() { 18.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(icon_width + galley.size().x, HEIGHT), Sense::click());
    let color = if response.hovered() {
        theme.color("breadcrumb.focusForeground")
    } else {
        theme.color("breadcrumb.foreground")
    };
    let middle = rect.center().y;
    if let Some((icon, color, is_file_icon)) = icon {
        let center = pos2(rect.left() + 7.0, middle);
        if is_file_icon {
            ui.painter()
                .text(center, Align2::CENTER_CENTER, icon, fonts::file_icon(18.0), color);
        } else {
            paint_icon(ui.painter(), center, icon, 14.0, color);
        }
    }
    let text_rect = Rect::from_min_size(
        pos2(rect.left() + icon_width, middle - galley.size().y / 2.0),
        galley.size(),
    );
    ui.painter().galley(text_rect.min, galley, color);
    response.clicked()
}
