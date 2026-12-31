use std::path::Path;

use super::HermuxApp;
use crate::extensions::background_program::Activity;

impl HermuxApp {
    /// Tells the background programs of extensions what is being worked on.
    pub(super) fn update_background_programs(&mut self) {
        if self.background_programs.is_empty() {
            return;
        }
        let activity = self.current_activity();
        self.background_programs.tell(activity);
        for failure in self.background_programs.failures() {
            self.notifications.error(failure);
        }
    }

    fn current_activity(&self) -> Activity {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let buffer = self.active_buffer_id().and_then(|id| self.buffers.get(id));
        Activity {
            folder: self.root().map(text),
            file: buffer.and_then(|buffer| buffer.document.path()).map(text),
            language: buffer.map(|buffer| buffer.highlighter.syntax_name().to_owned()),
        }
    }
}
