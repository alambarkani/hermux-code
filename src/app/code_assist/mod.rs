//! Help with writing code: suggestions, parameter hints, explanations, definitions, references and quick fixes. The language servers
//! of extensions know the answers. This decides when to ask, and what happens with them.

mod code_actions;
mod definition;
mod explanation;
mod parameters;
mod references;
mod suggestions;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Event, Key, Modifiers, Rect};

use super::HermuxApp;
use crate::editor::buffer::{Buffer, BufferId};
use crate::editor::snippet::SnippetStops;
use crate::language::LanguageServer;
use crate::language::reply::{Pending, Reply};
use crate::language::text::{CodePosition, TextPosition};
use crate::ui::editor::{EditorResponse, editor_id};
use code_actions::CodeActionSession;
use definition::DefinitionSearch;
use explanation::ExplanationSession;
use parameters::ParameterSession;
use references::ReferenceSearch;
use suggestions::{LateDetails, SuggestionSession};

#[derive(Default)]
pub(super) struct CodeAssist {
    suggestions: Option<SuggestionSession>,
    late_details: Option<LateDetails>,
    snippet: Option<(BufferId, SnippetStops)>,
    parameters: Option<ParameterSession>,
    explanation: Option<ExplanationSession>,
    definition: Option<DefinitionSearch>,
    references: Option<ReferenceSearch>,
    code_action: Option<CodeActionSession>,
}

/// The editor of the active group as it was just drawn.
pub(super) struct ShownEditor {
    pub buffer: BufferId,
    pub response: EditorResponse,
}

/// A place in an open file, with the server that understands it.
struct AssistedPlace {
    server: Arc<dyn LanguageServer>,
    at: CodePosition,
}

#[cfg(test)]
impl CodeAssist {
    pub fn suggested_labels(&self) -> Vec<&str> {
        self.suggestions.as_ref().map_or_else(Vec::new, SuggestionSession::labels)
    }

    pub fn shown_parameter(&self) -> Option<&str> {
        self.parameters.as_ref()?.shown_parameter()
    }

    pub fn is_explaining(&self) -> bool {
        self.explanation.as_ref().is_some_and(ExplanationSession::is_shown)
    }
}

impl CodeAssist {
    fn has_visible_suggestions(&self) -> bool {
        self.suggestions.as_ref().is_some_and(SuggestionSession::is_visible)
    }
}

impl HermuxApp {
    /// Takes the keys that belong to an open popup away from the editor.
    pub(super) fn handle_assist_keys(&mut self) {
        let focused = self.context.memory(|memory| memory.focused());
        if focused != Some(editor_id(self.groups.active_index())) {
            return;
        }
        let events = self.context.input_mut(|input| std::mem::take(&mut input.events));
        let remaining = events
            .into_iter()
            .filter(|event| match event {
                Event::Key { key, pressed: true, modifiers: Modifiers::NONE, .. } => !self.handle_assist_key(*key),
                _ => true,
            })
            .collect();
        self.context.input_mut(|input| input.events = remaining);
    }

    fn handle_assist_key(&mut self, key: Key) -> bool {
        if self.code_assist.has_visible_suggestions() {
            return self.handle_suggestion_key(key);
        }
        match key {
            Key::Tab => self.go_to_next_snippet_stop(),
            Key::Escape => {
                self.code_assist.snippet = None;
                let has_parameters = self.code_assist.parameters.take().is_some();
                let has_explanation = self.code_assist.explanation.take().is_some();
                has_parameters || has_explanation
            }
            _ => false,
        }
    }

    fn go_to_next_snippet_stop(&mut self) -> bool {
        let Some((id, stops)) = &mut self.code_assist.snippet else {
            return false;
        };
        let is_active = self.groups.active_tab().and_then(|tab| tab.buffer_id()) == Some(*id);
        let selection = self
            .buffers
            .get_mut(*id)
            .filter(|_| is_active)
            .and_then(|buffer| stops.advance(&buffer.document).map(|selection| (buffer, selection)));
        let Some((buffer, selection)) = selection else {
            self.code_assist.snippet = None;
            return false;
        };
        buffer.document.break_undo_group();
        buffer.document.set_selection(selection);
        if stops.is_finished() {
            self.code_assist.snippet = None;
        }
        true
    }

    /// Reacts to what happened in the editor and draws the popups on top of it.
    pub(super) fn update_code_assist(&mut self) {
        self.add_late_details();
        self.receive_definitions();
        self.receive_references();
        self.poll_code_action();
        let is_covered = self.dialog.is_some() || self.quick_input.is_some() || self.symbol_rename.is_some();
        let Some(editor) = self.shown_editor.take().filter(|_| !is_covered) else {
            self.code_assist.suggestions = None;
            self.code_assist.parameters = None;
            self.code_assist.explanation = None;
            return;
        };
        self.update_explanation(&editor);
        // Pressing the mouse button on a suggestion takes the focus before the click is complete.
        if !editor.response.has_focus && !self.is_pointer_on_suggestions() {
            self.code_assist.suggestions = None;
            self.code_assist.parameters = None;
            return;
        }
        self.update_suggestions(&editor);
        self.update_parameters(&editor);
        if let Some(cursor) = editor.response.cursor {
            self.show_parameters(cursor);
            self.show_suggestions(cursor, editor.response.char_width);
        }
    }

    fn is_pointer_on_suggestions(&self) -> bool {
        let pointer = self.context.input(|input| input.pointer.latest_pos());
        let area = self.code_assist.suggestions.as_ref().and_then(SuggestionSession::popup_rect);
        pointer.zip(area).is_some_and(|(pointer, area)| area.contains(pointer))
    }

    fn assisted_place(&self, id: BufferId, offset: usize) -> Option<AssistedPlace> {
        let buffer = self.buffers.get(id)?;
        let server = self.language_server_for(buffer)?;
        let path: PathBuf = buffer.document.path()?.to_path_buf();
        let (line, column) = buffer.document.line_and_column(offset);
        Some(AssistedPlace { server, at: CodePosition { path, position: TextPosition { line, column } } })
    }

    fn cursor_place(&self, id: BufferId) -> Option<AssistedPlace> {
        self.assisted_place(id, self.buffers.get(id)?.document.primary().head)
    }

    /// Creates a request whose answer draws the window again.
    pub(super) fn new_request<T: Send + 'static>(&self) -> (Reply<T>, Pending<T>) {
        let context = self.context.clone();
        Pending::new(move || context.request_repaint())
    }

    /// The active file, if a language server can help with it. Tells why otherwise.
    pub(super) fn active_assisted_buffer(&mut self) -> Option<BufferId> {
        let id = self.active_buffer_id()?;
        let buffer = self.buffers.get(id)?;
        if self.language_server_for(buffer).is_none() {
            self.notifications.info(self.why_no_language_server(buffer));
            return None;
        }
        if buffer.document.path().is_none() {
            self.notifications.info("Save the file first, so that the language server knows it.");
            return None;
        }
        Some(id)
    }
}

/// The text and cursor that a question was about.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Moment {
    revision: u64,
    cursor: usize,
}

impl Moment {
    fn of(buffer: &Buffer) -> Self {
        Self { revision: buffer.document.revision(), cursor: buffer.document.primary().head }
    }
}

/// Room for the pointer to move from a word to its popup.
fn is_near(rect: Rect, position: eframe::egui::Pos2) -> bool {
    rect.expand(6.0).contains(position)
}
