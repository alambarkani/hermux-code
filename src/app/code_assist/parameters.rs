use eframe::egui::Rect;

use super::{HermuxApp, Moment, ShownEditor};
use crate::editor::buffer::BufferId;
use crate::language::code_info::ParameterHints;
use crate::language::reply::Pending;
use crate::ui::code_assist::{Documentation, show_parameters};

/// The hints for a call, from its opening bracket until the cursor leaves it.
pub(super) struct ParameterSession {
    buffer: BufferId,
    /// Asked for with the keyboard, so having none has to be said.
    is_explicit: bool,
    moment: Moment,
    pending: Option<Pending<Option<ParameterHints>>>,
    shown: Option<(ParameterHints, Documentation)>,
}

#[cfg(test)]
impl ParameterSession {
    pub fn shown_parameter(&self) -> Option<&str> {
        let (hints, _) = self.shown.as_ref()?;
        Some(&hints.signature[hints.current_parameter.clone()?])
    }
}

impl HermuxApp {
    pub(in crate::app) fn request_parameters(&mut self) {
        if let Some(id) = self.active_assisted_buffer() {
            self.ask_for_parameters(id, true);
        }
    }

    /// Continues with the hints that are shown until the answer arrives.
    fn ask_for_parameters(&mut self, id: BufferId, is_explicit: bool) {
        self.sync_documents();
        let (Some(place), Some(buffer)) = (self.cursor_place(id), self.buffers.get(id)) else {
            return;
        };
        let moment = Moment::of(buffer);
        let (reply, pending) = self.new_request();
        let previous = self.code_assist.parameters.take().filter(|session| session.buffer == id);
        place.server.parameter_hints(place.at, reply);
        self.code_assist.parameters = Some(ParameterSession {
            buffer: id,
            is_explicit,
            moment,
            pending: Some(pending),
            shown: previous.and_then(|session| session.shown),
        });
    }

    /// Accepting a function puts the cursor between its brackets without anybody typing one.
    pub(super) fn start_parameters_in_new_call(&mut self, id: BufferId) {
        let (Some(place), Some(buffer)) = (self.cursor_place(id), self.buffers.get(id)) else {
            return;
        };
        let start = buffer.document.primary().start();
        let before = start.checked_sub(1).and_then(|offset| buffer.document.char_at(offset));
        let is_after = buffer.document.char_at(start) != Some(')');
        if is_after && before.is_some_and(|sign| place.server.typing_triggers().parameters.contains(&sign)) {
            self.ask_for_parameters(id, false);
        }
    }

    pub(super) fn update_parameters(&mut self, editor: &ShownEditor) {
        if let Some(typed) = editor.response.typed
            && let Some(place) = self.cursor_place(editor.buffer)
            && place.server.typing_triggers().parameters.contains(&typed)
        {
            self.ask_for_parameters(editor.buffer, false);
            return;
        }
        let Some(session) = &mut self.code_assist.parameters else {
            return;
        };
        let Some(buffer) = self.buffers.get(session.buffer).filter(|_| session.buffer == editor.buffer) else {
            self.code_assist.parameters = None;
            return;
        };
        let has_moved = session.moment != Moment::of(buffer);
        if let Some(answer) = session.pending.as_ref().and_then(Pending::poll) {
            session.pending = None;
            match answer {
                Ok(Some(hints)) => {
                    let is_shown = session.shown.as_ref().is_some_and(|(shown, _)| *shown == hints);
                    if !is_shown {
                        let documentation = Documentation::new(&hints.documentation, &self.theme);
                        session.shown = Some((hints, documentation));
                    }
                }
                // The server may have refused because of a change, which is asked about below.
                Err(_) if has_moved => {}
                answer => {
                    if session.is_explicit {
                        let problem = answer.err().unwrap_or_else(|| "There is no call around the cursor.".to_owned());
                        self.notifications.info(problem);
                    }
                    self.code_assist.parameters = None;
                    return;
                }
            }
        }
        if has_moved && session.pending.is_none() {
            self.ask_for_parameters(editor.buffer, false);
        }
    }

    pub(super) fn show_parameters(&mut self, cursor: Rect) {
        if let Some((hints, documentation)) =
            self.code_assist.parameters.as_mut().and_then(|session| session.shown.as_mut())
        {
            show_parameters(&self.context, &self.theme, cursor, hints, documentation);
        }
    }
}
