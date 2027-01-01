use std::path::PathBuf;

use eframe::egui::OpenUrl;

use super::HermuxApp;
use super::action::{Action, AfterQuitting};
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::updater::{Release, UpdateEvent, UpdateState};

impl HermuxApp {
    pub(super) fn poll_updates(&mut self) {
        if self.settings.check_for_updates
            && let Some(wait) = self.updater.check_regularly()
        {
            self.context.request_repaint_after(wait);
        }
        for event in self.updater.poll() {
            self.report_update(event);
        }
    }

    fn report_update(&mut self, event: UpdateEvent) {
        match event {
            UpdateEvent::Found { release, is_requested: true } => self.offer_update(&release),
            UpdateEvent::Found { release, is_requested: false } => self.notifications.info(format!(
                "HermuxCode {} is available. Install it from the status bar, or read \"Help: What's New\" first.",
                release.version
            )),
            UpdateEvent::UpToDate => self
                .notifications
                .info(format!("HermuxCode {} is the latest version.", env!("CARGO_PKG_VERSION"))),
            UpdateEvent::CheckFailed(error) => {
                self.notifications.error(format!("Could not check for updates: {error}"));
            }
            UpdateEvent::Installed(version) => self.notifications.info(format!(
                "HermuxCode {version} is installed. Restart from the status bar, or keep working and use it next time."
            )),
            UpdateEvent::InstallFailed(error) => {
                self.notifications.error(format!("The update could not be installed: {error}"));
            }
        }
    }

    pub(super) fn check_for_updates(&mut self) {
        match self.updater.state() {
            UpdateState::Installed(_) => self.restart(),
            UpdateState::Downloading { .. } => self.notifications.info("The update is being downloaded."),
            UpdateState::Idle | UpdateState::Checking | UpdateState::Available(_) => self.updater.check_now(),
        }
    }

    fn offer_update(&mut self, release: &Release) {
        let current = env!("CARGO_PKG_VERSION");
        let (detail, choice) = if self.updater.can_install() {
            (
                format!("You have {current}. The update is installed while you keep working."),
                DialogChoice::new("Update", Action::InstallUpdate),
            )
        } else {
            (
                format!("You have {current}. This copy was not installed, so it cannot update itself."),
                DialogChoice::new("Open Download Page", Action::OpenDownloadPage),
            )
        };
        self.dialog = Some(Dialog {
            title: format!("HermuxCode {} is available", release.version),
            detail,
            choices: vec![choice, DialogChoice::new("What's New", Action::OpenReleaseNotes), DialogChoice::cancel()],
        });
    }

    pub(super) fn open_download_page(&self) {
        self.context.open_url(OpenUrl::new_tab(self.updater.download_page()));
    }

    pub(super) fn open_release_notes(&self) {
        self.context.open_url(OpenUrl::new_tab(self.updater.release_notes_page()));
    }

    /// Closes the window and starts the program again, after asking about unsaved changes.
    pub(super) fn restart(&mut self) {
        self.finish_waiting_saves();
        if self.buffers.unsaved().is_empty() {
            self.quit(AfterQuitting::Restart);
        } else {
            self.ask_to_save_before_quitting(AfterQuitting::Restart);
        }
    }

    pub(super) fn start_again(&self) {
        // Without a restored session, the open files have to be named.
        let paths: Vec<PathBuf> = if self.settings.restore_session {
            Vec::new()
        } else {
            let files = self.session.open_files.iter().map(|file| file.path.clone());
            self.session.folder.iter().cloned().chain(files).collect()
        };
        // The window is already gone, so there is nowhere to report a failure.
        let _ = self.updater.start_program(&paths);
    }
}
