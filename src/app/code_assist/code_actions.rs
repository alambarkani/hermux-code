use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::app::HermuxApp;
use crate::app::action::Action;
use crate::app::open_files_snapshot::OpenFilesSnapshot;
use crate::language::LanguageServer;
use crate::language::code_actions::{
    CodeAction, CodeActionKind, CodeActionRequest, CodeActionSteps, EditProposal, ServerHandle,
};
use crate::language::reply::Pending;
use crate::language::text::{FileEdits, TextPosition};
use crate::ui::quick_input::{Choice, QuickInput};

const OUTDATED: &str = "The code has changed in the meantime. Try again.";

/// A quick fix or another change from asking what there is until it is done.
pub(super) struct CodeActionSession {
    server: Arc<dyn LanguageServer>,
    path: PathBuf,
    snapshot: OpenFilesSnapshot,
    step: Step,
}

enum Step {
    Searching(Pending<Vec<CodeAction>>),
    /// The user picks one of them.
    Choosing,
    Resolving(Pending<CodeActionSteps>),
    /// The server runs a command and may propose edits.
    Running(Pending<()>),
}

enum Answer {
    Found(Vec<CodeAction>),
    Resolved(CodeActionSteps),
    Finished,
}

impl Step {
    fn poll(&self) -> Option<Result<Answer, String>> {
        Some(match self {
            Self::Searching(pending) => pending.poll()?.map(Answer::Found),
            Self::Choosing => return None,
            Self::Resolving(pending) => pending.poll()?.map(Answer::Resolved),
            Self::Running(pending) => pending.poll()?.map(|()| Answer::Finished),
        })
    }
}

#[cfg(test)]
impl HermuxApp {
    pub fn is_waiting_for_code_action(&self) -> bool {
        self.code_assist.code_action.as_ref().is_some_and(|session| !matches!(session.step, Step::Choosing))
    }
}

impl HermuxApp {
    /// Looks for fixes and other changes for the selected code, or for where the cursor is.
    pub(in crate::app) fn show_code_actions(&mut self) {
        let Some(id) = self.active_assisted_buffer() else {
            return;
        };
        self.sync_documents();
        let (Some(place), Some(buffer)) = (self.cursor_place(id), self.buffers.get(id)) else {
            return;
        };
        let position = |offset: usize| {
            let (line, column) = buffer.document.line_and_column(offset);
            TextPosition { line, column }
        };
        let selection = buffer.document.primary();
        let (start, end) = (position(selection.start()), position(selection.end()));
        let (reply, pending) = self.new_request();
        let request = CodeActionRequest { path: place.at.path.clone(), start, end };
        place.server.find_code_actions(request, reply);
        self.code_assist.code_action = Some(CodeActionSession {
            server: place.server,
            path: place.at.path,
            snapshot: self.open_files_snapshot(),
            step: Step::Searching(pending),
        });
    }

    pub(super) fn poll_code_action(&mut self) {
        let Some(answer) = self.code_assist.code_action.as_ref().and_then(|session| session.step.poll()) else {
            return;
        };
        let Some(session) = self.code_assist.code_action.take() else {
            return;
        };
        match answer {
            Ok(Answer::Found(actions)) => self.offer_code_actions(session, actions),
            Ok(Answer::Resolved(steps)) => self.carry_out_code_action(session, steps),
            Ok(Answer::Finished) => {}
            Err(error) => self.notifications.info(error),
        }
    }

    fn offer_code_actions(&mut self, mut session: CodeActionSession, actions: Vec<CodeAction>) {
        // Whoever has gone on working does not want to be interrupted.
        let is_elsewhere = self.active_path().as_ref() != Some(&session.path) || self.quick_input.is_some();
        if is_elsewhere || self.have_open_files_changed_since(&session.snapshot) {
            return;
        }
        if actions.is_empty() {
            self.notifications.info("There are no quick fixes here.");
            return;
        }
        session.step = Step::Choosing;
        self.code_assist.code_action = Some(session);
        let choices = actions
            .into_iter()
            .map(|action| Choice {
                label: action.title.clone(),
                detail: kind_label(action.kind).to_owned(),
                action: Action::ChangeCode(action),
            })
            .collect();
        self.quick_input = Some(QuickInput::choices("Select a quick fix or another change", choices));
    }

    pub(in crate::app) fn run_code_action(&mut self, action: CodeAction) {
        let Some(mut session) = self.code_assist.code_action.take() else {
            return;
        };
        if self.have_open_files_changed_since(&session.snapshot) {
            self.notifications.info(OUTDATED);
            return;
        }
        let (reply, pending) = self.new_request();
        session.server.resolve_code_action(ServerHandle { path: session.path.clone(), handle: action.handle }, reply);
        session.step = Step::Resolving(pending);
        self.code_assist.code_action = Some(session);
    }

    fn carry_out_code_action(&mut self, session: CodeActionSession, steps: CodeActionSteps) {
        if self.have_open_files_changed_since(&session.snapshot) {
            self.notifications.info(OUTDATED);
            return;
        }
        if steps.files.is_empty() && steps.command.is_none() {
            self.notifications.info("This changes nothing.");
            return;
        }
        if let Err(error) = self.make_offered_edits(&steps.files) {
            self.notifications.error(error);
            return;
        }
        if let Some(command) = steps.command {
            self.run_command_of(session, command);
        }
    }

    fn run_command_of(&mut self, mut session: CodeActionSession, command: Value) {
        self.sync_documents();
        let (reply, pending) = self.new_request();
        session.server.run_command(ServerHandle { path: session.path.clone(), handle: command }, reply);
        session.snapshot = self.open_files_snapshot();
        session.step = Step::Running(pending);
        self.code_assist.code_action = Some(session);
    }

    /// Makes the edits of a running command, unless the code is no longer what the server knows.
    pub(in crate::app) fn decide_on_edits(&mut self, proposal: EditProposal) {
        let EditProposal { files, reply } = proposal;
        let running = self.code_assist.code_action.as_ref().filter(|session| matches!(session.step, Step::Running(_)));
        if running.is_none_or(|session| self.have_open_files_changed_since(&session.snapshot)) {
            self.notifications.info(OUTDATED);
            reply.send(Err(OUTDATED.to_owned()));
            return;
        }
        let result = self.make_offered_edits(&files);
        if let Err(error) = &result {
            self.notifications.error(error.clone());
        }
        // The server hears about the new text before it goes on.
        self.sync_documents();
        let snapshot = self.open_files_snapshot();
        if let Some(session) = &mut self.code_assist.code_action {
            session.snapshot = snapshot;
        }
        reply.send(result);
    }

    fn make_offered_edits(&mut self, files: &[FileEdits]) -> Result<(), String> {
        if files.is_empty() {
            return Ok(());
        }
        let summary = self.apply_workspace_edit(files)?;
        // Changes in other files would otherwise go unnoticed.
        if summary.file_count > 1 {
            self.notifications.info(format!("Changed {} files.", summary.file_count));
        }
        Ok(())
    }
}

fn kind_label(kind: CodeActionKind) -> &'static str {
    match kind {
        CodeActionKind::QuickFix => "Quick fix",
        CodeActionKind::Refactoring => "Refactoring",
        CodeActionKind::WholeFile => "Whole file",
        CodeActionKind::Other => "",
    }
}
