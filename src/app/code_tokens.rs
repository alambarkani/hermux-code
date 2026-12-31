use crossbeam_channel::{Receiver, unbounded};
use eframe::egui::Context;

use super::HermuxApp;
use crate::language::tokens::{DocumentTokens, TokenReceiver};
use crate::workspace::is_same_path;

/// Collects what the language servers say about open files until the next frame.
pub(super) struct TokenInbox {
    arrived: Receiver<DocumentTokens>,
}

impl TokenInbox {
    pub fn new(context: &Context) -> (TokenReceiver, Self) {
        let (sender, arrived) = unbounded();
        let context = context.clone();
        let receiver: TokenReceiver = std::sync::Arc::new(move |tokens| {
            // Nobody listens any more once the servers have been replaced.
            if sender.send(tokens).is_ok() {
                context.request_repaint();
            }
        });
        (receiver, Self { arrived })
    }
}

impl HermuxApp {
    pub(super) fn poll_tokens(&mut self) {
        let Some(inbox) = &self.token_inbox else {
            return;
        };
        for tokens in inbox.arrived.try_iter() {
            let buffer = self
                .buffers
                .iter_mut()
                .find(|buffer| buffer.document.path().is_some_and(|path| is_same_path(path, &tokens.path)));
            if let Some(buffer) = buffer {
                buffer.set_tokens(tokens);
            }
        }
    }
}
