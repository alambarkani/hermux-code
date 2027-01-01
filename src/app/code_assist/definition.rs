use std::time::{Duration, Instant};

use crate::app::HermuxApp;
use crate::app::action::{Action, Location};
use crate::editor::buffer::BufferId;
use crate::language::locations::CodeLocation;
use crate::language::reply::Pending;
use crate::language::text::TextPosition;
use crate::ui::quick_input::{Choice, QuickInput};
use crate::workspace::is_same_path;

use super::Moment;

/// After this time, people wonder whether their click was noticed.
const SILENT_WAIT: Duration = Duration::from_secs(1);

/// A jump that waits for the language server.
pub(super) struct DefinitionSearch {
    buffer: BufferId,
    moment: Moment,
    pending: Pending<Vec<CodeLocation>>,
    /// When to tell what it waits for, unless that has happened.
    explanation_due: Option<Instant>,
}

impl HermuxApp {
    pub(in crate::app) fn go_to_definition(&mut self) {
        let Some(id) = self.active_assisted_buffer() else {
            return;
        };
        self.sync_documents();
        let (Some(place), Some(buffer)) = (self.cursor_place(id), self.buffers.get(id)) else {
            return;
        };
        let (reply, pending) = self.new_request();
        place.server.find_definitions(place.at, reply);
        self.code_assist.definition = Some(DefinitionSearch {
            buffer: id,
            moment: Moment::of(buffer),
            pending,
            explanation_due: Some(Instant::now() + SILENT_WAIT),
        });
        self.context.request_repaint_after(SILENT_WAIT);
    }

    fn explain_slow_definition(&mut self) {
        let Some(search) = &mut self.code_assist.definition else {
            return;
        };
        if let Some(activity) = self.server_activities.values().next()
            && search.explanation_due.take_if(|due| *due <= Instant::now()).is_some()
        {
            self.notifications.info(format!("The definition opens as soon as the language server is ready. {activity}"));
        }
    }

    pub(super) fn receive_definitions(&mut self) {
        let Some(answer) = self.code_assist.definition.as_ref().and_then(|search| search.pending.poll()) else {
            self.explain_slow_definition();
            return;
        };
        let Some(search) = self.code_assist.definition.take() else {
            return;
        };
        let Some(buffer) = self.buffers.get(search.buffer) else {
            return;
        };
        // Whoever has gone on working does not want to be taken elsewhere.
        if self.active_buffer_id() != Some(search.buffer) || search.moment != Moment::of(buffer) {
            return;
        }
        let definitions = match answer {
            Ok(definitions) => definitions,
            Err(error) => {
                self.notifications.info(error);
                return;
            }
        };
        let (line, column) = buffer.document.line_and_column(search.moment.cursor);
        let cursor = TextPosition { line, column };
        let is_here = |definition: &CodeLocation| {
            let is_same_file = buffer.document.path().is_some_and(|path| is_same_path(path, &definition.path));
            is_same_file && (definition.start..=definition.end).contains(&cursor)
        };
        match &definitions[..] {
            [] => self.notifications.info("No definition found."),
            [definition] if is_here(definition) => self.notifications.info("This is the definition."),
            [definition] => self.actions.push(open(definition)),
            _ => self.quick_input = Some(QuickInput::choices("Select a definition", choices(&definitions))),
        }
    }
}

fn open(definition: &CodeLocation) -> Action {
    let TextPosition { line, column } = definition.start;
    Action::OpenFile {
        path: definition.path.clone(),
        location: Some(Location { line, columns: column..column }),
        is_preview: true,
    }
}

fn choices(definitions: &[CodeLocation]) -> Vec<Choice> {
    definitions
        .iter()
        .map(|definition| {
            let file = definition.path.file_name().unwrap_or_default().to_string_lossy();
            Choice {
                label: definition.line_text.trim().to_owned(),
                detail: format!("{file}:{}", definition.start.line + 1),
                action: open(definition),
            }
        })
        .collect()
}
