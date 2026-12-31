use std::ops::Range;
use std::time::{Duration, Instant};

use eframe::egui::Rect;

use super::{HermuxApp, Moment, ShownEditor, is_near};
use crate::editor::buffer::{Buffer, BufferId};
use crate::language::problems::Problem;
use crate::language::reply::Pending;
use crate::ui::code_assist::{Documentation, show_explanation};

/// Moving the pointer across code should not open anything.
const HOVER_DELAY: Duration = Duration::from_millis(400);

/// The explanation of a word under the pointer or, if asked for with the keyboard, at the cursor.
pub(super) struct ExplanationSession {
    buffer: BufferId,
    moment: Moment,
    word: Range<usize>,
    /// Where the word is. Words at the cursor are where the cursor is.
    word_rect: Option<Rect>,
    since: Instant,
    problems: Vec<Problem>,
    state: ExplanationState,
    popup_rect: Option<Rect>,
}

enum ExplanationState {
    Waiting,
    Asked(Pending<Option<String>>),
    Shown(Documentation),
    Nothing,
}

#[cfg(test)]
impl ExplanationSession {
    pub fn is_shown(&self) -> bool {
        self.popup_rect.is_some()
    }
}

impl HermuxApp {
    pub(in crate::app) fn request_explanation(&mut self) {
        let Some(id) = self.active_assisted_buffer() else {
            return;
        };
        if let Some(buffer) = self.buffers.get(id) {
            let word = buffer.document.word_at(buffer.document.primary().head).range();
            let problems = problems_at(buffer, &word);
            self.code_assist.explanation = Some(ExplanationSession {
                buffer: id,
                moment: Moment::of(buffer),
                word,
                word_rect: None,
                since: Instant::now(),
                problems,
                state: ExplanationState::Waiting,
                popup_rect: None,
            });
            self.ask_for_explanation(buffer_cursor(buffer));
        }
    }

    pub(super) fn update_explanation(&mut self, editor: &ShownEditor) {
        self.follow_pointer(editor);
        self.receive_explanation();
        let Some(session) = &mut self.code_assist.explanation else {
            return;
        };
        let text = match &mut session.state {
            ExplanationState::Shown(text) => Some(text),
            ExplanationState::Waiting => return,
            ExplanationState::Asked(_) | ExplanationState::Nothing if session.problems.is_empty() => return,
            ExplanationState::Asked(_) | ExplanationState::Nothing => None,
        };
        if let Some(word) = session.word_rect.or(editor.response.cursor) {
            let shown = show_explanation(&self.context, &self.theme, word, &session.problems, text);
            session.popup_rect = Some(shown);
        }
    }

    fn follow_pointer(&mut self, editor: &ShownEditor) {
        let Some(buffer) = self.buffers.get(editor.buffer) else {
            return;
        };
        let moment = Moment::of(buffer);
        let (pointer, is_pressed) =
            self.context.input(|input| (input.pointer.hover_pos(), input.pointer.any_pressed()));
        let is_on_popup = |session: &ExplanationSession| {
            pointer.is_some_and(|pointer| session.popup_rect.is_some_and(|rect| is_near(rect, pointer)))
        };
        let hovered = editor.response.hovered.as_ref().filter(|_| !self.code_assist.has_visible_suggestions());
        if let Some(session) = &mut self.code_assist.explanation {
            let is_outdated = session.buffer != editor.buffer || session.moment != moment;
            let is_on_word = hovered.is_some_and(|hovered| hovered.range == session.word);
            let is_kept = is_on_popup(session) || (!is_pressed && (is_on_word || session.word_rect.is_none()));
            if is_outdated || !is_kept {
                self.code_assist.explanation = None;
            } else if is_on_word && session.word_rect.is_some() {
                session.word_rect = hovered.map(|hovered| hovered.rect);
            }
        }
        if let (None, Some(hovered), false) = (&self.code_assist.explanation, hovered, is_pressed) {
            self.code_assist.explanation = Some(ExplanationSession {
                buffer: editor.buffer,
                moment,
                word: hovered.range.clone(),
                word_rect: Some(hovered.rect),
                since: Instant::now(),
                problems: problems_at(buffer, &hovered.range),
                state: ExplanationState::Waiting,
                popup_rect: None,
            });
        }
        let Some(session) = &self.code_assist.explanation else {
            return;
        };
        if matches!(session.state, ExplanationState::Waiting) {
            let remaining = HOVER_DELAY.saturating_sub(session.since.elapsed());
            if remaining.is_zero() {
                self.ask_for_explanation(session.word.start);
            } else {
                self.context.request_repaint_after(remaining);
            }
        }
    }

    fn ask_for_explanation(&mut self, offset: usize) {
        let Some(id) = self.code_assist.explanation.as_ref().map(|session| session.buffer) else {
            return;
        };
        let state = match self.assisted_place(id, offset) {
            Some(place) => {
                self.sync_documents();
                let (reply, pending) = self.new_request();
                place.server.explain(place.at, reply);
                ExplanationState::Asked(pending)
            }
            None => ExplanationState::Nothing,
        };
        if let Some(session) = &mut self.code_assist.explanation {
            session.state = state;
        }
    }

    fn receive_explanation(&mut self) {
        let Some(session) = &mut self.code_assist.explanation else {
            return;
        };
        let ExplanationState::Asked(pending) = &session.state else {
            return;
        };
        let Some(answer) = pending.poll() else {
            return;
        };
        let was_asked_for = session.word_rect.is_none() && session.problems.is_empty();
        session.state = match answer {
            Ok(Some(text)) => ExplanationState::Shown(Documentation::new(&text, &self.theme)),
            answer => {
                if was_asked_for {
                    let problem = answer.err().unwrap_or_else(|| "There is nothing to say about this.".to_owned());
                    self.notifications.info(problem);
                }
                ExplanationState::Nothing
            }
        };
    }
}

fn problems_at(buffer: &Buffer, word: &Range<usize>) -> Vec<Problem> {
    let line = buffer.document.line_of(word.start);
    let text = buffer.document.line_text(line);
    let offset = |byte: usize| buffer.document.line_start(line) + text[..byte].chars().count();
    let mut problems: Vec<Problem> = buffer
        .problems_in_line(line)
        .into_iter()
        .filter(|(range, _)| offset(range.start) < word.end && word.start < offset(range.end))
        .map(|(_, problem)| problem.clone())
        .collect();
    problems.sort_by_key(|problem| problem.severity);
    problems
}

fn buffer_cursor(buffer: &Buffer) -> usize {
    buffer.document.primary().head
}
