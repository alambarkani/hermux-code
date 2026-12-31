use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{Key, Rect};
use ropey::Rope;

use super::{AssistedPlace, HermuxApp, Moment, ShownEditor};
use crate::editor::buffer::{Buffer, BufferId};
use crate::editor::document::{Document, Edit, EditKind};
use crate::editor::movement::is_word_char;
use crate::editor::selection::Selection;
use crate::editor::snippet::{Snippet, SnippetStops};
use crate::language::LanguageServer;
use crate::language::reply::Pending;
use crate::language::suggestion_filter::{SuggestionMatch, matching_suggestions};
use crate::language::suggestions::{DetailsRequest, Suggestion, SuggestionDetails, SuggestionRequest, Suggestions};
use crate::language::text::{TextEdit, TextPosition};
use crate::ui::code_assist::{Documentation, SuggestionPopup, VISIBLE_ROWS};

/// The suggestions for one word, from its first letter until it is finished.
pub(super) struct SuggestionSession {
    buffer: BufferId,
    word: WordInProgress,
    /// Started by a letter, so without any letters left there is nothing to suggest.
    needs_letters: bool,
    /// What the list was last adapted to.
    seen: Moment,
    server: Arc<dyn LanguageServer>,
    /// Asked for with the keyboard, so having none has to be said.
    is_explicit: bool,
    pending: Option<(Moment, Pending<Suggestions>)>,
    answer: Option<Answer>,
    matches: Vec<SuggestionMatch>,
    selected: usize,
    scrolls_to_selected: bool,
    details: Option<(usize, Pending<SuggestionDetails>)>,
    documentation: Option<(usize, Documentation)>,
    popup_rect: Option<Rect>,
}

struct Answer {
    suggestions: Suggestions,
    moment: Moment,
    line: usize,
}

/// Where the word that is being typed stands.
#[derive(PartialEq, Eq)]
struct WordInProgress {
    line: usize,
    line_count: usize,
    text_before: String,
    start: usize,
}

impl WordInProgress {
    fn at_cursor(document: &Document) -> Self {
        let cursor = document.primary().head;
        let line = document.line_of(cursor);
        let line_start = document.line_start(line);
        let before = document.slice(line_start..cursor);
        let text_before = before.trim_end_matches(is_word_char).to_owned();
        Self {
            line,
            line_count: document.line_count(),
            start: line_start + text_before.chars().count(),
            text_before,
        }
    }
}

/// Details that arrive after their suggestion has already been inserted.
pub(super) struct LateDetails {
    buffer: BufferId,
    pending: Pending<SuggestionDetails>,
    text: Rope,
}

impl SuggestionSession {
    pub fn is_visible(&self) -> bool {
        !self.matches.is_empty()
    }

    pub fn popup_rect(&self) -> Option<Rect> {
        self.popup_rect
    }

    #[cfg(test)]
    pub fn labels(&self) -> Vec<&str> {
        let items = self.answer.as_ref().map_or(&[][..], |answer| &answer.suggestions.items);
        self.matches.iter().map(|found| items[found.index].label.as_str()).collect()
    }

    fn selected_index(&self) -> Option<usize> {
        self.matches.get(self.selected).map(|found| found.index)
    }

    fn selected_suggestion(&self) -> Option<&Suggestion> {
        self.answer.as_ref()?.suggestions.items.get(self.selected_index()?)
    }

    fn select(&mut self, row: usize) {
        self.selected = row;
        self.scrolls_to_selected = true;
    }

    /// Keeps the suggestions that fit what has been typed by now.
    fn filter(&mut self, document: &Document) {
        let Some(answer) = &self.answer else {
            return;
        };
        let cursor = document.primary().head;
        let line_start = document.line_start(answer.line);
        let line = document.slice(line_start..cursor.max(line_start));
        let word_column = self.word.start - line_start;
        let byte = |column: usize| line.char_indices().nth(column).map_or(line.len(), |(byte, _)| byte);
        let word_byte = byte(word_column);
        self.matches = matching_suggestions(&answer.suggestions.items, |suggestion| match suggestion.replaced {
            Some((start, _)) if start.line == answer.line && start.column != word_column => &line[byte(start.column)..],
            _ => &line[word_byte..],
        });
        self.select(0);
    }

    fn receive(&mut self, suggestions: Suggestions, moment: Moment, document: &Document) {
        let chosen = Some(self.selected).filter(|row| *row > 0).and_then(|_| self.selected_suggestion());
        let chosen = chosen.map(|suggestion| suggestion.label.clone());
        self.answer = Some(Answer { suggestions, moment, line: self.word.line });
        self.details = None;
        self.documentation = None;
        self.filter(document);
        let items = self.answer.as_ref().map_or(&[][..], |answer| &answer.suggestions.items);
        let row = self.matches.iter().position(|found| Some(&items[found.index].label) == chosen.as_ref());
        self.select(row.unwrap_or(0));
    }

    fn details_request(&self, index: usize, buffer: &Buffer) -> Option<DetailsRequest> {
        let answer = self.answer.as_ref()?;
        let handle = answer.suggestions.items[index].handle.clone()?;
        // The server only knows the suggestions for its current text.
        let is_current = self.pending.is_none() && answer.moment.revision == buffer.document.revision();
        let path = buffer.document.path()?.to_path_buf();
        is_current.then_some(DetailsRequest { path, handle })
    }
}

impl HermuxApp {
    pub(in crate::app) fn request_suggestions(&mut self) {
        if let Some(id) = self.active_assisted_buffer() {
            self.start_suggestions(id, None, true);
        }
    }

    fn start_suggestions(&mut self, id: BufferId, trigger: Option<char>, is_explicit: bool) {
        self.code_assist.suggestions = None;
        let (Some(place), Some(buffer)) = (self.cursor_place(id), self.buffers.get(id)) else {
            return;
        };
        let session = SuggestionSession {
            buffer: id,
            word: WordInProgress::at_cursor(&buffer.document),
            needs_letters: trigger.is_none() && !is_explicit,
            seen: Moment::of(buffer),
            server: Arc::clone(&place.server),
            is_explicit,
            pending: None,
            answer: None,
            matches: Vec::new(),
            selected: 0,
            scrolls_to_selected: false,
            details: None,
            documentation: None,
            popup_rect: None,
        };
        self.code_assist.suggestions = Some(session);
        self.ask_for_suggestions(place, trigger);
    }

    fn ask_for_suggestions(&mut self, place: AssistedPlace, trigger: Option<char>) {
        self.sync_documents();
        let (reply, pending) = self.new_request();
        if let Some(session) = &mut self.code_assist.suggestions
            && let Some(buffer) = self.buffers.get(session.buffer)
        {
            session.pending = Some((Moment::of(buffer), pending));
            session.server.suggest(SuggestionRequest { at: place.at, trigger }, reply);
        }
    }

    pub(super) fn update_suggestions(&mut self, editor: &ShownEditor) {
        self.follow_typing(editor);
        self.receive_suggestions();
        self.receive_details();
        self.request_details();
    }

    fn follow_typing(&mut self, editor: &ShownEditor) {
        let Some(buffer) = self.buffers.get(editor.buffer) else {
            return;
        };
        let document = &buffer.document;
        let has_one_cursor = document.selections().len() == 1 && document.primary().is_caret();
        let word = WordInProgress::at_cursor(document);
        let is_in_word = document.primary().head > word.start;
        let now = Moment::of(buffer);
        let is_continued = self.code_assist.suggestions.as_ref().is_some_and(|session| {
            let is_same_word = session.buffer == editor.buffer && session.word == word;
            let has_only_moved = session.seen.revision == now.revision && session.seen.cursor != now.cursor;
            is_same_word && !has_only_moved && (is_in_word || !session.needs_letters)
        });
        if !has_one_cursor || !is_continued {
            self.code_assist.suggestions = None;
        }
        if let Some(typed) = editor.response.typed.filter(|_| has_one_cursor) {
            let is_trigger = self
                .cursor_place(editor.buffer)
                .is_some_and(|place| place.server.typing_triggers().suggestions.contains(&typed));
            let starts_with_digit = document.char_at(word.start).is_some_and(char::is_numeric);
            let is_word = is_word_char(typed) && is_in_word && !starts_with_digit;
            if is_trigger || (is_word && self.code_assist.suggestions.is_none()) {
                self.start_suggestions(editor.buffer, is_trigger.then_some(typed), false);
                return;
            }
        }
        let Some(session) = self.code_assist.suggestions.as_mut().filter(|session| session.seen != now) else {
            return;
        };
        session.seen = now;
        let Some(answer) = &session.answer else {
            return;
        };
        let is_outdated = !answer.suggestions.is_complete;
        session.filter(document);
        // One question at a time, or fast typing would never get to see an answer.
        if is_outdated && session.pending.is_none()
            && let Some(place) = self.cursor_place(editor.buffer)
        {
            self.ask_for_suggestions(place, None);
        }
    }

    fn receive_suggestions(&mut self) {
        let Some(session) = &mut self.code_assist.suggestions else {
            return;
        };
        let Some(answer) = session.pending.as_ref().and_then(|(_, pending)| pending.poll()) else {
            return;
        };
        let (Some((moment, _)), Some(buffer)) = (session.pending.take(), self.buffers.get(session.buffer)) else {
            return;
        };
        let has_moved = moment != Moment::of(buffer);
        let problem = match answer {
            Ok(suggestions) => {
                session.receive(suggestions, moment, &buffer.document);
                (!session.is_visible()).then(|| "No suggestions.".to_owned())
            }
            // An earlier answer is still better than none.
            Err(error) => session.answer.is_none().then_some(error),
        };
        if has_moved {
            // What was typed in the meantime may have other suggestions.
            let id = session.buffer;
            if let Some(place) = self.cursor_place(id) {
                self.ask_for_suggestions(place, None);
            }
        } else if let Some(problem) = problem {
            if session.is_explicit {
                self.notifications.info(problem);
            }
            self.code_assist.suggestions = None;
        }
    }

    fn receive_details(&mut self) {
        let Some(session) = &mut self.code_assist.suggestions else {
            return;
        };
        let Some(details) = session.details.as_ref().and_then(|(_, pending)| pending.poll()) else {
            return;
        };
        if let (Some((index, _)), Some(answer)) = (session.details.take(), &mut session.answer) {
            let suggestion = &mut answer.suggestions.items[index];
            suggestion.handle = None;
            if let Ok(details) = details {
                suggestion.details = details;
                session.documentation = None;
            }
        }
    }

    fn request_details(&mut self) {
        let Some(session) = &self.code_assist.suggestions else {
            return;
        };
        let Some(index) = session.selected_index().filter(|_| session.details.is_none()) else {
            return;
        };
        let request = self.buffers.get(session.buffer).and_then(|buffer| session.details_request(index, buffer));
        if let Some(request) = request {
            let (reply, pending) = self.new_request();
            if let Some(session) = &mut self.code_assist.suggestions {
                session.server.describe_suggestion(request, reply);
                session.details = Some((index, pending));
            }
        }
    }

    pub(super) fn handle_suggestion_key(&mut self, key: Key) -> bool {
        let Some(session) = &mut self.code_assist.suggestions else {
            return false;
        };
        let last = session.matches.len() - 1;
        let selected = session.selected;
        match key {
            Key::ArrowDown => session.select(if selected == last { 0 } else { selected + 1 }),
            Key::ArrowUp => session.select(selected.checked_sub(1).unwrap_or(last)),
            Key::PageDown => session.select((selected + VISIBLE_ROWS).min(last)),
            Key::PageUp => session.select(selected.saturating_sub(VISIBLE_ROWS)),
            Key::Escape => self.code_assist.suggestions = None,
            Key::Tab => self.accept_suggestion(),
            Key::Enter if self.is_selection_already_typed() => {
                self.code_assist.suggestions = None;
                return false;
            }
            Key::Enter => self.accept_suggestion(),
            _ => return false,
        }
        true
    }

    /// Enter should start a new line behind a finished word instead of doing nothing.
    fn is_selection_already_typed(&self) -> bool {
        let Some(session) = &self.code_assist.suggestions else {
            return false;
        };
        let (Some(suggestion), Some(buffer)) = (session.selected_suggestion(), self.buffers.get(session.buffer)) else {
            return false;
        };
        let typed = buffer.document.slice(session.word.start..buffer.document.primary().head);
        let inserts = if suggestion.is_snippet { Snippet::parse(&suggestion.inserted).text } else { suggestion.inserted.clone() };
        // The origin tells about an import, which would be missing.
        inserts == typed && suggestion.origin.is_empty() && suggestion.details.extra_edits.is_empty()
    }

    fn accept_suggestion(&mut self) {
        let Some(mut session) = self.code_assist.suggestions.take() else {
            return;
        };
        let (Some(index), Some(buffer)) = (session.selected_index(), self.buffers.get(session.buffer)) else {
            return;
        };
        let mut late_details = session.details.take().filter(|(described, _)| *described == index).map(|(_, pending)| pending);
        if late_details.is_none()
            && let Some(request) = session.details_request(index, buffer)
        {
            let (reply, pending) = self.new_request();
            session.server.describe_suggestion(request, reply);
            late_details = Some(pending);
        }
        let Some(answer) = session.answer else {
            return;
        };
        let suggestion = &answer.suggestions.items[index];
        let text = &answer.suggestions.text;
        let Some(buffer) = self.buffers.get_mut(session.buffer) else {
            return;
        };
        let stops = insert_suggestion(buffer, suggestion, text, answer.moment.cursor, session.word.start);
        self.code_assist.snippet = stops.map(|stops| (session.buffer, stops));
        let has_no_edits = suggestion.details.extra_edits.is_empty();
        self.code_assist.late_details = late_details
            .filter(|_| has_no_edits)
            .map(|pending| LateDetails { buffer: session.buffer, pending, text: text.clone() });
        self.reveal_cursor_nearest();
        self.groups.focus_editor();
        self.start_parameters_in_new_call(session.buffer);
    }

    /// Adds the import of a suggestion that was accepted before the server had looked it up.
    pub(super) fn add_late_details(&mut self) {
        let Some(answer) = self.code_assist.late_details.as_ref().and_then(|late| late.pending.poll()) else {
            return;
        };
        let (Some(late), Ok(details)) = (self.code_assist.late_details.take(), answer) else {
            return;
        };
        let Some(buffer) = self.buffers.get_mut(late.buffer) else {
            return;
        };
        let document = &mut buffer.document;
        let Some(edits) = moved_edits(&details.extra_edits, &late.text, document.rope()) else {
            return;
        };
        if edits.is_empty() {
            return;
        }
        let cursor = document.primary().start();
        let growth: isize = edits.iter().filter(|edit| edit.range.end <= cursor).map(growth).sum();
        document.apply_keeping_selections(edits);
        if let Some((id, stops)) = &mut self.code_assist.snippet
            && *id == late.buffer
        {
            stops.shift(growth);
        }
        self.reveal_cursor_nearest();
    }

    fn reveal_cursor_nearest(&mut self) {
        if let Some(tab) = self.groups.active_tab_mut() {
            tab.view.reveal_nearest();
        }
    }

    pub(super) fn show_suggestions(&mut self, cursor: Rect, char_width: f32) {
        let Some(session) = self.code_assist.suggestions.as_mut().filter(|session| session.is_visible()) else {
            return;
        };
        let (Some(answer), Some(buffer)) = (&session.answer, self.buffers.get(session.buffer)) else {
            return;
        };
        let index = session.matches[session.selected].index;
        if session.documentation.as_ref().is_none_or(|(shown, _)| *shown != index) {
            let text = &answer.suggestions.items[index].details.documentation;
            session.documentation = Some((index, Documentation::new(text, &self.theme)));
        }
        let typed_length = buffer.document.primary().head - session.word.start;
        let word = cursor.translate(eframe::egui::vec2(-(typed_length as f32) * char_width, 0.0));
        let popup = SuggestionPopup {
            suggestions: &answer.suggestions.items,
            matches: &session.matches,
            selected: session.selected,
            scrolls_to_selected: std::mem::take(&mut session.scrolls_to_selected),
            documentation: session.documentation.as_mut().map(|(_, documentation)| documentation),
        };
        let shown = popup.show(&self.context, &self.theme, word);
        session.popup_rect = Some(shown.rect);
        if let Some(row) = shown.clicked_row {
            session.selected = row;
            self.accept_suggestion();
        }
    }
}

/// Inserts the text of a suggestion together with its other changes, as one step to undo.
fn insert_suggestion(
    buffer: &mut Buffer,
    suggestion: &Suggestion,
    suggested_for: &Rope,
    suggested_at: usize,
    word_start: usize,
) -> Option<SnippetStops> {
    let document = &mut buffer.document;
    let cursor = document.primary().head;
    let replaced = suggestion
        .replaced
        .and_then(|(start, end)| {
            let (start, end) = (offset_in(suggested_for, start)?, offset_in(suggested_for, end)?);
            // The word may have grown since, but only in front of the cursor.
            let behind_cursor = end.saturating_sub(suggested_at);
            let end = (cursor + behind_cursor).min(document.rope().len_chars());
            (start <= cursor).then_some(start..end)
        })
        .unwrap_or(word_start..cursor);
    let indentation = document.indentation(document.line_of(cursor));
    let text = suggestion
        .inserted
        .replace("\r\n", "\n")
        .replace('\t', &buffer.indentation.unit())
        .replace('\n', &format!("\n{indentation}"));
    let snippet = if suggestion.is_snippet { Snippet::parse(&text) } else { Snippet::plain(text) };

    let extra_edits = moved_edits(&suggestion.details.extra_edits, suggested_for, document.rope())
        .filter(|edits| edits.iter().all(|edit| edit.range.end <= replaced.start || edit.range.start >= replaced.end))
        .unwrap_or_default();
    let growth_before: isize = extra_edits.iter().filter(|edit| edit.range.end <= replaced.start).map(growth).sum();
    let start = replaced.start.saturating_add_signed(growth_before);
    let first_stop = &snippet.stops[0];
    let selection = Selection::new(start + first_stop.start, start + first_stop.end);
    let mut edits = extra_edits;
    edits.push(Edit::new(replaced, snippet.text));
    document.apply(edits, EditKind::Other, Some(vec![selection]));
    SnippetStops::new(start, &snippet.stops, document)
}

/// Finds the places of edits again after the text has changed somewhere else. `None` if one of
/// them is lost.
fn moved_edits(edits: &[TextEdit], old: &Rope, new: &Rope) -> Option<Vec<Edit>> {
    edits
        .iter()
        .map(|edit| {
            let range = offset_in(old, edit.start)?..offset_in(old, edit.end)?;
            Some(Edit::new(moved_range(range, old, new)?, edit.text.replace("\r\n", "\n")))
        })
        .collect()
}

fn moved_range(range: Range<usize>, old: &Rope, new: &Rope) -> Option<Range<usize>> {
    if range.end <= new.len_chars() && old.slice(..range.end) == new.slice(..range.end) {
        return Some(range);
    }
    let growth = new.len_chars() as isize - old.len_chars() as isize;
    let start = range.start.checked_add_signed(growth)?;
    (old.slice(range.start..) == new.slice(start..)).then(|| start..start + range.len())
}

fn offset_in(text: &Rope, position: TextPosition) -> Option<usize> {
    let offset = text.try_line_to_char(position.line).ok()? + position.column;
    (offset <= text.len_chars()).then_some(offset)
}

fn growth(edit: &Edit) -> isize {
    edit.text.chars().count() as isize - edit.range.len() as isize
}
