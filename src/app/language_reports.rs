use std::sync::Arc;

use crossbeam_channel::{Receiver, unbounded};
use eframe::egui::Context;

use super::HermuxApp;
use crate::language::activity::ServerActivity;
use crate::language::code_actions::{EditProposal, EditProposalReceiver};
use crate::language::problems::{FileProblems, ProblemReceiver};
use crate::language::tokens::{DocumentTokens, TokenReceiver};
use crate::workspace::is_same_path;

/// Collects what the language servers say without being asked, until the next frame.
pub(super) struct LanguageReports {
    tokens: Receiver<DocumentTokens>,
    problems: Receiver<FileProblems>,
    edits: Receiver<EditProposal>,
    activities: Receiver<ServerActivity>,
}

/// Where the language servers send their reports.
pub(super) struct ReportReceivers {
    pub tokens: TokenReceiver,
    pub problems: ProblemReceiver,
    pub edits: EditProposalReceiver,
    pub activities: Arc<dyn Fn(ServerActivity) + Send + Sync>,
}

impl LanguageReports {
    pub fn new(context: &Context) -> (ReportReceivers, Self) {
        let (send_tokens, tokens) = inbox(context);
        let (send_problems, problems) = inbox(context);
        let (propose_edits, edits) = inbox(context);
        let (send_activities, activities) = inbox(context);
        let receivers = ReportReceivers {
            tokens: send_tokens,
            problems: send_problems,
            edits: propose_edits,
            activities: send_activities,
        };
        (receivers, Self { tokens, problems, edits, activities })
    }
}

fn inbox<T: Send + 'static>(context: &Context) -> (Arc<dyn Fn(T) + Send + Sync>, Receiver<T>) {
    let (sender, arrived) = unbounded();
    let context = context.clone();
    let receive = move |report| {
        // Nobody listens any more once the servers have been replaced.
        if sender.send(report).is_ok() {
            context.request_repaint();
        }
    };
    (Arc::new(receive), arrived)
}

impl HermuxApp {
    pub(super) fn poll_language_reports(&mut self) {
        let Some(reports) = &self.language_reports else {
            return;
        };
        for tokens in reports.tokens.try_iter() {
            let buffer = self
                .buffers
                .iter_mut()
                .find(|buffer| buffer.document.path().is_some_and(|path| is_same_path(path, &tokens.path)));
            if let Some(buffer) = buffer {
                buffer.set_tokens(tokens);
            }
        }
        for problems in reports.problems.try_iter() {
            self.problems.replace(problems);
        }
        for ServerActivity { server, activity } in reports.activities.try_iter() {
            match activity {
                Some(activity) => self.server_activities.insert(server, activity),
                None => self.server_activities.remove(&server),
            };
        }
        let proposals: Vec<EditProposal> = reports.edits.try_iter().collect();
        self.update_problems_in_buffers();
        for proposal in proposals {
            self.decide_on_edits(proposal);
        }
    }
}
