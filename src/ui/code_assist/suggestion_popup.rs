use eframe::egui::{Align2, Color32, Context, Margin, Rect, ScrollArea, pos2};

use super::{Documentation, popup_area, popup_frame};
use crate::language::suggestion_filter::SuggestionMatch;
use crate::language::suggestions::{Suggestion, SuggestionKind};
use crate::language::tokens::TokenKind;
use crate::theme::ColorTheme;
use crate::ui::widgets::{ListRow, highlighted_text};
use crate::ui::{icons, style};

pub const VISIBLE_ROWS: usize = 10;
const WIDTH: f32 = 460.0;
const DOCUMENTATION_WIDTH: f32 = 380.0;
const MARGIN: i8 = 4;
/// How far the labels are from the edge, so that they line up with the typed word.
const LABEL_INSET: f32 = 33.0;

/// The list of suggestions below the cursor.
pub struct SuggestionPopup<'a> {
    pub suggestions: &'a [Suggestion],
    pub matches: &'a [SuggestionMatch],
    pub selected: usize,
    pub scrolls_to_selected: bool,
    pub documentation: Option<&'a mut Documentation>,
}

pub struct ShownSuggestions {
    /// The list together with the documentation next to it.
    pub rect: Rect,
    pub clicked_row: Option<usize>,
}

impl SuggestionPopup<'_> {
    /// Takes the place of the typed word below which the list appears.
    pub fn show(self, context: &Context, theme: &ColorTheme, word: Rect) -> ShownSuggestions {
        let height = self.matches.len().min(VISIBLE_ROWS) as f32 * style::LIST_ROW_HEIGHT;
        let screen = context.content_rect();
        let fits_below = word.bottom() + height + 16.0 < screen.bottom();
        let left = word.left() - LABEL_INSET;
        let (corner, pivot) = if fits_below {
            (pos2(left, word.bottom() + 2.0), Align2::LEFT_TOP)
        } else {
            (pos2(left, word.top() - 2.0), Align2::LEFT_BOTTOM)
        };
        let shown = popup_area("suggestions", corner, pivot).show(context, |ui| {
            popup_frame(context, theme)
                .fill(theme.color("editorSuggestWidget.background"))
                .inner_margin(Margin::same(MARGIN))
                .show(ui, |ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut area = ScrollArea::vertical().min_scrolled_height(height).max_height(height);
                    if self.scrolls_to_selected {
                        let offset = self.selected as f32 - (VISIBLE_ROWS / 2) as f32;
                        area = area.vertical_scroll_offset((offset * style::LIST_ROW_HEIGHT).max(0.0));
                    }
                    let mut clicked = None;
                    area.show_rows(ui, style::LIST_ROW_HEIGHT, self.matches.len(), |ui, rows| {
                        for row in rows {
                            let found = &self.matches[row];
                            if show_row(ui, theme, &self.suggestions[found.index], found, row == self.selected) {
                                clicked = Some(row);
                            }
                        }
                    });
                    clicked
                })
                .inner
        });
        let mut rect = shown.response.rect;
        if let Some(documentation) = self.documentation.filter(|documentation| !documentation.is_empty()) {
            rect = rect.union(show_documentation(context, theme, rect, documentation));
        }
        ShownSuggestions { rect, clicked_row: shown.inner }
    }
}

fn show_row(
    ui: &mut eframe::egui::Ui,
    theme: &ColorTheme,
    suggestion: &Suggestion,
    found: &SuggestionMatch,
    is_selected: bool,
) -> bool {
    let color = theme.color("editorSuggestWidget.foreground");
    let label = highlighted_text(&suggestion.label, &found.positions, color, theme.color("list.highlightForeground"));
    let detail = format!("{}  {}", suggestion.origin, suggestion.signature);
    let (icon, icon_color) = icon_of(suggestion.kind, theme);
    ListRow::from_job(label, suggestion.label.clone())
        .detail(detail.trim())
        .icon(icon, icon_color)
        .selected(is_selected)
        .show(ui, theme)
        .response
        .clicked()
}

fn show_documentation(context: &Context, theme: &ColorTheme, list: Rect, documentation: &mut Documentation) -> Rect {
    let has_room_right = list.right() + DOCUMENTATION_WIDTH + 30.0 < context.content_rect().right();
    let (corner, pivot) = if has_room_right {
        (pos2(list.right() + 4.0, list.top()), Align2::LEFT_TOP)
    } else {
        (pos2(list.left() - 4.0, list.top()), Align2::RIGHT_TOP)
    };
    let max_height = VISIBLE_ROWS as f32 * style::LIST_ROW_HEIGHT;
    popup_area("suggestion-documentation", corner, pivot)
        .show(context, |ui| {
            popup_frame(context, theme).show(ui, |ui| {
                ui.set_width(DOCUMENTATION_WIDTH);
                ScrollArea::vertical().max_height(max_height).min_scrolled_height(max_height).show(ui, |ui| documentation.show(ui));
            });
        })
        .response
        .rect
}

fn icon_of(kind: SuggestionKind, theme: &ColorTheme) -> (char, Color32) {
    let (icon, token) = match kind {
        SuggestionKind::Function => (icons::SYMBOL_METHOD, TokenKind::Function),
        SuggestionKind::Method => (icons::SYMBOL_METHOD, TokenKind::Method),
        SuggestionKind::Variable => (icons::SYMBOL_VARIABLE, TokenKind::Variable),
        SuggestionKind::Property => (icons::SYMBOL_FIELD, TokenKind::Property),
        SuggestionKind::Type => (icons::SYMBOL_CLASS, TokenKind::Type),
        SuggestionKind::Namespace => (icons::SYMBOL_NAMESPACE, TokenKind::Namespace),
        SuggestionKind::Constant => (icons::SYMBOL_CONSTANT, TokenKind::Constant),
        SuggestionKind::Keyword => (icons::SYMBOL_KEYWORD, TokenKind::Keyword),
        SuggestionKind::Snippet => (icons::SYMBOL_SNIPPET, TokenKind::Macro),
        SuggestionKind::Other => (icons::SYMBOL_MISC, TokenKind::Punctuation),
    };
    (icon, theme.code.kind_color(token).unwrap_or_else(|| theme.color("icon.foreground")))
}
