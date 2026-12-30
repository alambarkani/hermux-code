use eframe::egui::{Pos2, Response, Ui};

use crate::editor::document::Document;
use crate::editor::selection::Selection;

const MULTI_CLICK_SECONDS: f64 = 0.4;
const MULTI_CLICK_DISTANCE: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Granularity {
    #[default]
    Character,
    Word,
    Line,
}

/// Tracks clicks and drags that select text.
#[derive(Default)]
pub struct MouseSelection {
    click_count: usize,
    last_press: Option<(f64, Pos2)>,
    drag: Option<Drag>,
}

struct Drag {
    /// The part selected by the first press, which stays selected while dragging.
    origin: Selection,
    granularity: Granularity,
    /// Other cursors, kept when adding one with Alt.
    others: Vec<Selection>,
}

impl MouseSelection {
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Updates the selection from the mouse. `offset` is the text position under the pointer.
    /// Returns whether the selection may have changed.
    pub fn update(
        &mut self,
        ui: &Ui,
        response: &Response,
        document: &mut Document,
        offset: Option<usize>,
        selects_lines: bool,
    ) -> bool {
        let (pressed, is_down, time, modifiers, position) = ui.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.time,
                input.modifiers,
                input.pointer.interact_pos(),
            )
        });
        if !is_down {
            self.drag = None;
        }
        let Some(offset) = offset else {
            return false;
        };
        if pressed && response.is_pointer_button_down_on() {
            self.count_click(time, position.unwrap_or_default());
            let granularity = match (selects_lines, self.click_count) {
                (true, _) | (_, 3) => Granularity::Line,
                (_, 2) => Granularity::Word,
                _ => Granularity::Character,
            };
            let origin = if modifiers.shift {
                Selection::caret(document.primary().anchor)
            } else {
                part_at(document, offset, granularity)
            };
            let others = if modifiers.alt && self.click_count == 1 {
                document.selections().to_vec()
            } else {
                Vec::new()
            };
            self.drag = Some(Drag { origin, granularity, others });
            document.break_undo_group();
        } else if !(is_down && response.dragged()) {
            return false;
        }
        let Some(drag) = &self.drag else {
            return false;
        };
        let part = part_at(document, offset, drag.granularity);
        let extended = extend(drag.origin, part);
        let mut selections = drag.others.clone();
        selections.push(extended);
        document.set_selections(selections);
        true
    }

    fn count_click(&mut self, time: f64, position: Pos2) {
        let continues = self.last_press.is_some_and(|(last_time, last_position)| {
            time - last_time < MULTI_CLICK_SECONDS
                && last_position.distance(position) < MULTI_CLICK_DISTANCE
        });
        self.click_count = if continues { self.click_count % 3 + 1 } else { 1 };
        self.last_press = Some((time, position));
    }
}

fn part_at(document: &Document, offset: usize, granularity: Granularity) -> Selection {
    match granularity {
        Granularity::Character => Selection::caret(offset),
        Granularity::Word => document.word_at(offset),
        Granularity::Line => document.line_selection(document.line_of(offset)),
    }
}

/// Covers both parts, with the cursor on the side of the pointer.
fn extend(origin: Selection, part: Selection) -> Selection {
    if part.start() < origin.start() {
        Selection::new(origin.end(), part.start())
    } else {
        Selection::new(origin.start(), part.end().max(origin.end()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_keeps_the_first_part_selected_in_both_directions() {
        let origin = Selection::new(10, 15);
        assert_eq!(extend(origin, Selection::new(20, 24)), Selection::new(10, 24));
        assert_eq!(extend(origin, Selection::new(2, 5)), Selection::new(15, 2));
    }
}
