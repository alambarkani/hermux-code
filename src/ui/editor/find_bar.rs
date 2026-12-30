use eframe::egui::{Align, Id, Key, Layout, Margin, Modifiers, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2};

use super::view_state::EditorViewState;
use crate::editor::buffer::Buffer;
use crate::theme::ColorTheme;
use crate::ui::widgets::{TextInput, icon_button, toggle_icon_button};
use crate::ui::{icons, style};

const WIDTH: f32 = 430.0;
const INPUT_WIDTH: f32 = 240.0;

/// Draws the find and replace box in the top right corner of the editor.
pub fn show(ui: &mut Ui, id: Id, area: Rect, buffer: &mut Buffer, state: &mut EditorViewState, theme: &ColorTheme) {
    let height = if state.find.shows_replace { 68.0 } else { 38.0 };
    let width = WIDTH.min(area.width() - 24.0);
    let rect = Rect::from_min_size(pos2(area.right() - width - 16.0, area.top() + 4.0), vec2(width, height));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    // Clicks between the buttons must not reach the text below.
    ui.interact(rect, id.with("background"), eframe::egui::Sense::click_and_drag());
    style::card(theme, theme.color("editorWidget.background"))
        .stroke(Stroke::new(1.0, theme.color("editorWidget.border")))
        .inner_margin(Margin::same(4))
        .show(&mut ui, |ui| {
            ui.set_min_size(rect.size() - vec2(10.0, 10.0));
            ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
            let is_editing = find_row(ui, id, buffer, state, theme)
                | (state.find.shows_replace && replace_row(ui, id, buffer, state, theme));
            if is_editing && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
                state.find.close();
                state.request_focus();
            }
        });
}

fn find_row(ui: &mut Ui, id: Id, buffer: &mut Buffer, state: &mut EditorViewState, theme: &ColorTheme) -> bool {
    ui.horizontal(|ui| {
        let find = &mut state.find;
        let arrow = if find.shows_replace { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
        if icon_button(ui, theme, arrow, "Toggle Replace").clicked() {
            find.shows_replace = !find.shows_replace;
        }
        let wants_focus = std::mem::take(&mut find.wants_focus);
        let query = &mut find.query;
        let mut pattern = std::mem::take(&mut query.pattern);
        let input = TextInput::new(id.with("pattern"), &mut pattern, "Find")
            .width(INPUT_WIDTH)
            .trailing_buttons(3)
            .request_focus(wants_focus)
            .show(ui, theme, |ui| {
                toggle_icon_button(ui, theme, icons::CASE_SENSITIVE, "Match Case", &mut query.matches_case);
                toggle_icon_button(ui, theme, icons::WHOLE_WORD, "Match Whole Word", &mut query.whole_word);
                toggle_icon_button(ui, theme, icons::REGEX, "Use Regular Expression", &mut query.is_regex);
            });
        query.pattern = pattern;
        find.refresh(&buffer.document);

        let count = find.matches().len();
        let status = match (&find.error, find.current_index(&buffer.document)) {
            (Some(_), _) => "Invalid".to_owned(),
            _ if find.query.is_empty() || count == 0 => "No results".to_owned(),
            (_, Some(index)) => format!("{index} of {count}"),
            (_, None) => format!("? of {count}"),
        };
        let color = if find.error.is_some() || (count == 0 && !find.query.is_empty()) {
            theme.color("errorForeground")
        } else {
            theme.color("editorWidget.foreground")
        };
        ui.add_sized(vec2(72.0, 22.0), eframe::egui::Label::new(RichText::new(status).color(color).size(12.0)));

        let goes_back = ui.input(|input| input.modifiers.shift);
        let mut direction = None;
        let submitted = input.response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if submitted || input.submitted {
            direction = Some(!goes_back);
        }
        if icon_button(ui, theme, icons::ARROW_UP, "Previous Match (Shift+Enter)").clicked() {
            direction = Some(false);
        }
        if icon_button(ui, theme, icons::ARROW_DOWN, "Next Match (Enter)").clicked() {
            direction = Some(true);
        }
        if input.response.changed() && !find.query.is_empty() {
            // Search from the start of the current match, so typing more does not skip ahead.
            let start = buffer.document.primary().start();
            buffer.document.set_selection(crate::editor::selection::Selection::caret(start));
            direction = Some(true);
        }
        if let Some(forward) = direction {
            find.go_to_match(&mut buffer.document, forward);
            find.wants_focus |= !input.response.has_focus();
            state.reveal_centered();
        }
        if icon_button(ui, theme, icons::CLOSE, "Close (Escape)").clicked() {
            state.find.close();
            state.request_focus();
        }
        // egui drops the focus before the Escape key arrives here.
        input.response.has_focus() || input.response.lost_focus()
    })
    .inner
}

fn replace_row(ui: &mut Ui, id: Id, buffer: &mut Buffer, state: &mut EditorViewState, theme: &ColorTheme) -> bool {
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        let input = TextInput::new(id.with("replacement"), &mut state.find.replacement, "Replace")
            .width(INPUT_WIDTH)
            .show(ui, theme, |_| {});
        let replaces_one = icon_button(ui, theme, icons::REPLACE, "Replace (Enter)").clicked();
        if replaces_one || input.submitted {
            state.find.replace_current(&mut buffer.document);
            state.reveal_centered();
        }
        if icon_button(ui, theme, icons::REPLACE_ALL, "Replace All").clicked() {
            state.find.replace_all(&mut buffer.document);
            state.find.wants_focus = true;
        }
        // egui drops the focus before the Escape key arrives here.
        input.response.has_focus() || input.response.lost_focus()
    })
    .inner
}
