use eframe::egui::ViewportCommand;

use super::HermuxApp;
use super::action::Location;
use crate::running_windows::{FileToOpen, OpenRequest, WindowInbox};
use crate::workspace::is_same_path;

impl HermuxApp {
    /// Without an inbox, the window only misses what others want it to open.
    pub(super) fn open_inbox(&mut self) {
        let context = self.context.clone();
        self.inbox = WindowInbox::open(&self.config.windows_folder(), move || context.request_repaint()).ok();
    }

    pub(super) fn announce_folder(&self) {
        if let Some(inbox) = &self.inbox {
            let _ = inbox.show_folder(self.root());
        }
    }

    pub(super) fn open_requested(&mut self, request: OpenRequest) {
        if let Some(folder) = request.folder {
            let is_open = self.root().is_some_and(|root| is_same_path(root, &folder));
            if !is_open {
                self.open_folder(&folder);
            }
        }
        for FileToOpen { path, place } in request.files {
            let location = place.map(|(line, column)| Location { line, columns: column..column });
            self.open_file(&path, location.as_ref(), false);
        }
    }

    pub(super) fn poll_open_requests(&mut self) {
        let requests = self.inbox.as_ref().map(WindowInbox::poll).unwrap_or_default();
        for request in requests {
            self.open_requested(request);
        }
    }

    /// Minimized windows are not drawn, so they have to be shown before they can open anything.
    pub(super) fn come_forward_for_requests(&self) {
        if !self.inbox.as_ref().is_some_and(WindowInbox::has_requests) {
            return;
        }
        if self.context.input(|input| input.viewport().minimized == Some(true)) {
            self.context.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        self.context.send_viewport_cmd(ViewportCommand::Focus);
    }
}
