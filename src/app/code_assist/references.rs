use std::path::Path;

use crate::app::HermuxApp;
use crate::editor::movement::is_word_char;
use crate::language::locations::CodeLocation;
use crate::language::reply::Pending;
use crate::ui::activity_bar::SideView;
use crate::workspace::relative_label;
use crate::workspace::text_search::{FileMatches, LineMatch};

/// Waits for the places that use a name.
pub(super) type ReferenceSearch = Pending<Vec<CodeLocation>>;

impl HermuxApp {
    pub(in crate::app) fn find_references(&mut self) {
        let Some(id) = self.active_assisted_buffer() else {
            return;
        };
        self.sync_documents();
        let (Some(place), Some(buffer)) = (self.cursor_place(id), self.buffers.get(id)) else {
            return;
        };
        let word = buffer.document.word_at(buffer.document.primary().head);
        let name = buffer.document.slice(word.range());
        if name.is_empty() || !name.chars().all(is_word_char) {
            self.notifications.info("Put the cursor on a name to find its references.");
            return;
        }
        let (reply, pending) = self.new_request();
        place.server.find_references(place.at, reply);
        self.code_assist.references = Some(pending);
        self.references.start(name);
        self.show_side_view(SideView::References);
    }

    /// Goes back to what was found last.
    pub(in crate::app) fn show_references(&mut self) {
        if self.references.is_in_use() {
            self.show_side_view(SideView::References);
        } else {
            self.notifications.info("Put the cursor on a name and use \"Find All References\" first.");
        }
    }

    pub(super) fn receive_references(&mut self) {
        let Some(answer) = self.code_assist.references.as_ref().and_then(Pending::poll) else {
            return;
        };
        self.code_assist.references = None;
        self.references.finish(answer.map(|locations| group_by_file(locations, self.root())));
    }

    pub(in crate::app) fn close_references(&mut self) {
        self.code_assist.references = None;
        self.references.clear();
        if self.side_view == SideView::References {
            self.side_view = SideView::Explorer;
        }
    }
}

fn group_by_file(mut locations: Vec<CodeLocation>, root: Option<&Path>) -> Vec<FileMatches> {
    locations.sort_by(|a, b| (&a.path, a.start).cmp(&(&b.path, b.start)));
    locations
        .chunk_by(|a, b| a.path == b.path)
        .map(|places| FileMatches {
            path: places[0].path.clone(),
            label: relative_label(root, &places[0].path),
            lines: places.iter().map(line_match).collect(),
        })
        .collect()
}

fn line_match(location: &CodeLocation) -> LineMatch {
    let line_length = location.line_text.chars().count();
    let ends_on_line = location.end.line == location.start.line;
    let end = if ends_on_line { location.end.column } else { line_length };
    let start = location.start.column.min(line_length);
    LineMatch::new(location.start.line, start..end.clamp(start, line_length), &location.line_text)
}
