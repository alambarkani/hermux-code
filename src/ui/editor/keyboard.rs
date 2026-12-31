use eframe::egui::{Event, EventFilter, Id, ImeEvent, Key, Modifiers, Ui};

use super::line_layout::TextMetrics;
use super::view_state::EditorViewState;
use crate::editor::buffer::Buffer;
use crate::editor::movement::Motion;
use crate::editor::selection::Selection;

/// Applies typing, cursor keys and clipboard events. Returns whether anything was handled.
pub fn handle(
    ui: &Ui,
    id: Id,
    buffer: &mut Buffer,
    state: &mut EditorViewState,
    metrics: TextMetrics,
    page_rows: usize,
) -> bool {
    let filter = EventFilter {
        tab: true,
        horizontal_arrows: true,
        vertical_arrows: true,
        escape: true,
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
    let events = ui.input(|input| input.filtered_events(&filter));
    let mut handled = false;
    for event in events {
        // Keys that follow an edit in the same frame need to know its rows.
        state.update_rows(ui, &buffer.document, metrics);
        handled |= handle_event(ui, event, buffer, state, page_rows);
    }
    handled
}

fn handle_event(
    ui: &Ui,
    event: Event,
    buffer: &mut Buffer,
    state: &mut EditorViewState,
    page_rows: usize,
) -> bool {
    let document = &mut buffer.document;
    match event {
        Event::Text(text) => {
            let mut characters = text.chars();
            match (characters.next(), characters.next()) {
                (Some(typed), None) => {
                    document.type_char(typed);
                    state.typed = Some(typed);
                }
                _ => document.insert(&text),
            }
            true
        }
        Event::Copy => {
            ui.copy_text(document.copy_text());
            false
        }
        Event::Cut => {
            ui.copy_text(document.cut_text());
            true
        }
        Event::Paste(text) => {
            document.paste(&text);
            true
        }
        Event::Ime(ImeEvent::Preedit { text, .. }) => {
            state.composition = text;
            true
        }
        Event::Ime(ImeEvent::Commit(text)) => {
            state.composition.clear();
            document.insert(&text);
            true
        }
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => handle_key(key, modifiers, buffer, state, page_rows),
        _ => false,
    }
}

fn handle_key(
    key: Key,
    modifiers: Modifiers,
    buffer: &mut Buffer,
    state: &mut EditorViewState,
    page_rows: usize,
) -> bool {
    let document = &mut buffer.document;
    let indentation = buffer.indentation;
    let Modifiers { ctrl, shift, alt, .. } = modifiers;
    if let Some(motion) = motion_for(key, ctrl, alt, page_rows) {
        document.break_undo_group();
        document.move_cursors(motion, shift, &state.rows);
        return true;
    }
    match key {
        Key::Backspace if ctrl => document.delete_word_left(),
        Key::Backspace => document.backspace(indentation),
        Key::Delete if ctrl => document.delete_word_right(),
        Key::Delete => document.delete_forward(),
        Key::Enter if !ctrl && !alt => document.insert_newline(indentation),
        Key::Tab if shift => document.outdent(indentation),
        Key::Tab if !ctrl => document.indent(indentation),
        Key::Escape if state.find.is_open => state.find.close(),
        Key::Escape => {
            let primary = document.primary();
            let selection = if document.selections().len() > 1 {
                primary
            } else {
                Selection::caret(primary.head)
            };
            document.set_selection(selection);
        }
        _ => return false,
    }
    true
}

fn motion_for(key: Key, ctrl: bool, alt: bool, page_rows: usize) -> Option<Motion> {
    if alt {
        return None;
    }
    Some(match (key, ctrl) {
        (Key::ArrowLeft, true) => Motion::WordLeft,
        (Key::ArrowLeft, false) => Motion::Left,
        (Key::ArrowRight, true) => Motion::WordRight,
        (Key::ArrowRight, false) => Motion::Right,
        (Key::ArrowUp, false) => Motion::Up(1),
        (Key::ArrowDown, false) => Motion::Down(1),
        (Key::PageUp, false) => Motion::Up(page_rows),
        (Key::PageDown, false) => Motion::Down(page_rows),
        (Key::Home, true) => Motion::DocumentStart,
        (Key::Home, false) => Motion::LineStart,
        (Key::End, true) => Motion::DocumentEnd,
        (Key::End, false) => Motion::LineEnd,
        _ => return None,
    })
}
