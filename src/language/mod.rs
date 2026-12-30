//! The connection to language servers. The editor has none itself: extensions will register them.

pub mod rename;

use std::sync::Arc;

use rename::{RenameReply, RenameRequest};

/// Understands the code of one or more languages. Methods must not block: answers go to the
/// reply, from any thread.
pub trait LanguageServer: Send + Sync {
    /// Takes names as in the language picker, for example `Rust`.
    fn supports(&self, language: &str) -> bool;

    fn rename(&self, request: RenameRequest, reply: RenameReply);
}

#[derive(Default)]
pub struct LanguageServers {
    servers: Vec<Arc<dyn LanguageServer>>,
}

impl LanguageServers {
    #[cfg_attr(not(test), expect(dead_code, reason = "extensions will call this"))]
    pub fn register(&mut self, server: Arc<dyn LanguageServer>) {
        self.servers.push(server);
    }

    pub fn for_language(&self, language: &str) -> Option<Arc<dyn LanguageServer>> {
        self.servers.iter().find(|server| server.supports(language)).cloned()
    }
}
