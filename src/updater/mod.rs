//! Keeps an installed copy up to date by replacing the program, without running an installer.

mod download;
mod installation;
mod release;
mod signature;
#[cfg(test)]
pub mod tests;

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use semver::Version;

use installation::Installation;
use release::ReleaseSource;
pub use release::Release;

const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    /// Nothing newer is known.
    Idle,
    Checking,
    Available(Release),
    Downloading { release: Release, progress: f32 },
    /// The new version is in place and runs from the next start on.
    Installed(Version),
}

/// Something that people should hear about.
#[derive(Debug, PartialEq)]
pub enum UpdateEvent {
    Found { release: Release, is_requested: bool },
    UpToDate,
    CheckFailed(String),
    Installed(Version),
    InstallFailed(String),
}

enum Message {
    Checked(Result<Option<Release>, String>),
    Progress(f32),
    Finished(Result<(), String>),
}

pub struct Updater {
    state: UpdateState,
    source: ReleaseSource,
    /// Missing for copies that were not installed, such as development builds.
    installation: Option<Installation>,
    /// Somebody waits for the result of the running check, even if there is no news.
    is_check_requested: bool,
    checked_at: Option<Instant>,
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Updater {
    pub fn for_this_copy(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let installation = Installation::of_this_program();
        if let Some(installation) = &installation {
            installation.remove_outdated_programs();
        }
        Self::new(ReleaseSource::official(), installation, wake)
    }

    fn new(source: ReleaseSource, installation: Option<Installation>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (sender, receiver) = unbounded();
        Self {
            state: UpdateState::Idle,
            source,
            installation,
            is_check_requested: false,
            checked_at: None,
            sender,
            receiver,
            wake: Arc::new(wake),
        }
    }

    pub fn state(&self) -> &UpdateState {
        &self.state
    }

    pub fn can_install(&self) -> bool {
        self.installation.is_some()
    }

    pub fn download_page(&self) -> String {
        self.source.download_page()
    }

    /// Describes the version that an update brings, or otherwise this one.
    pub fn release_notes_page(&self) -> String {
        let version = match &self.state {
            UpdateState::Available(release) | UpdateState::Downloading { release, .. } => &release.version,
            UpdateState::Installed(version) => version,
            UpdateState::Idle | UpdateState::Checking => &self.source.current_version,
        };
        self.source.release_notes_page(version)
    }

    /// Checks now and then. Returns how long to wait for the next time.
    pub fn check_regularly(&mut self) -> Option<Duration> {
        self.installation.as_ref()?;
        let elapsed = self.checked_at.map(|checked_at| checked_at.elapsed());
        match elapsed.and_then(|elapsed| CHECK_INTERVAL.checked_sub(elapsed)) {
            Some(remaining) => Some(remaining),
            None => {
                self.start_check();
                Some(CHECK_INTERVAL)
            }
        }
    }

    /// Checks because somebody asked, who then also hears that there is nothing new.
    pub fn check_now(&mut self) {
        self.is_check_requested = true;
        self.start_check();
    }

    fn start_check(&mut self) {
        if !matches!(self.state, UpdateState::Idle | UpdateState::Available(_)) {
            return;
        }
        self.state = UpdateState::Checking;
        self.checked_at = Some(Instant::now());
        let source = self.source.clone();
        self.run_in_background(move |_| Message::Checked(source.find_newer_release()));
    }

    /// Downloads the available release and puts it in place of the running program.
    pub fn install(&mut self) {
        let (UpdateState::Available(release), Some(installation)) = (&self.state, &self.installation) else {
            return;
        };
        let (release, installation, source) = (release.clone(), installation.clone(), self.source.clone());
        self.state = UpdateState::Downloading { release: release.clone(), progress: 0.0 };
        self.run_in_background(move |report| {
            let package = source.download(&release, |progress| report(Message::Progress(progress)));
            Message::Finished(package.and_then(|package| installation.replace_program(&package, &release.version)))
        });
    }

    fn run_in_background(&self, work: impl FnOnce(&dyn Fn(Message)) -> Message + Send + 'static) {
        let (sender, wake) = (self.sender.clone(), Arc::clone(&self.wake));
        thread::spawn(move || {
            let report = |message| {
                // Nobody listens any more while the application closes.
                let _ = sender.send(message);
                wake();
            };
            let result = work(&report);
            report(result);
        });
    }

    pub fn poll(&mut self) -> Vec<UpdateEvent> {
        let messages: Vec<Message> = self.receiver.try_iter().collect();
        messages.into_iter().filter_map(|message| self.handle(message)).collect()
    }

    fn handle(&mut self, message: Message) -> Option<UpdateEvent> {
        match message {
            Message::Checked(result) => {
                self.state = UpdateState::Idle;
                let is_requested = std::mem::take(&mut self.is_check_requested);
                match result {
                    Ok(Some(release)) => {
                        self.state = UpdateState::Available(release.clone());
                        Some(UpdateEvent::Found { release, is_requested })
                    }
                    Ok(None) => is_requested.then_some(UpdateEvent::UpToDate),
                    // Being offline is no reason to disturb anybody.
                    Err(error) => is_requested.then_some(UpdateEvent::CheckFailed(error)),
                }
            }
            Message::Progress(current) => {
                if let UpdateState::Downloading { progress, .. } = &mut self.state {
                    *progress = current;
                }
                None
            }
            Message::Finished(result) => {
                let UpdateState::Downloading { release, .. } = std::mem::replace(&mut self.state, UpdateState::Idle)
                else {
                    return None;
                };
                match result {
                    Ok(()) => {
                        self.state = UpdateState::Installed(release.version.clone());
                        Some(UpdateEvent::Installed(release.version))
                    }
                    Err(error) => {
                        self.state = UpdateState::Available(release);
                        Some(UpdateEvent::InstallFailed(error))
                    }
                }
            }
        }
    }

    /// Starts the program again, which is the new version after an update.
    pub fn start_program(&self, paths: &[PathBuf]) -> std::io::Result<()> {
        let program = match &self.installation {
            Some(installation) => installation.program().to_path_buf(),
            None => std::env::current_exe()?,
        };
        Command::new(program).args(paths).spawn().map(|_| ())
    }
}
