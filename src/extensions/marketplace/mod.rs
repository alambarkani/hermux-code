//! Lists the extensions of the marketplace, and installs and removes them in the background.

mod installation;
mod listing;
mod source;
#[cfg(test)]
pub mod tests;

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use semver::Version;

use super::Extension;
use super::documents::DocumentSource;
pub use listing::ListedExtension;
pub use source::MarketplaceSource;

const RELOAD_INTERVAL: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Debug, PartialEq)]
pub enum MarketplaceEvent {
    Installed { name: String, version: Version },
    Removed { name: String },
    /// The message says what could not be done.
    Failed(String),
}

enum Message {
    Listed(Result<Vec<ListedExtension>, String>),
    Finished(MarketplaceEvent),
}

pub struct Marketplace {
    source: MarketplaceSource,
    extensions_folder: PathBuf,
    extensions: Vec<ListedExtension>,
    /// Why the list could not be loaded the last time.
    error: Option<String>,
    is_loading: bool,
    loaded_at: Option<Instant>,
    /// One extension is installed or removed at a time.
    is_changing_extensions: bool,
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Marketplace {
    pub fn official(extensions_folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::new(MarketplaceSource::official(), extensions_folder, wake)
    }

    fn new(source: MarketplaceSource, extensions_folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (sender, receiver) = unbounded();
        Self {
            source,
            extensions_folder,
            extensions: Vec::new(),
            error: None,
            is_loading: false,
            loaded_at: None,
            is_changing_extensions: false,
            sender,
            receiver,
            wake: Arc::new(wake),
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_loading(&self) -> bool {
        self.is_loading
    }

    pub fn is_changing_extensions(&self) -> bool {
        self.is_changing_extensions
    }

    pub fn find(&self, id: &str) -> Option<&ListedExtension> {
        self.extensions.iter().find(|listed| listed.id == id)
    }

    /// The documents of the offered version.
    pub fn documents_of(&self, extension: &ListedExtension) -> DocumentSource {
        DocumentSource::Marketplace { source: self.source.clone(), extension: extension.clone() }
    }

    /// Extensions whose folder does not exist yet.
    pub fn not_installed<'a>(&'a self, is_installed: impl Fn(&str) -> bool + 'a) -> impl Iterator<Item = &'a ListedExtension> {
        self.extensions.iter().filter(move |listed| !is_installed(&listed.id))
    }

    /// A newer version of an installed extension that this editor can use.
    pub fn update_for(&self, installed: &Extension) -> Option<&ListedExtension> {
        self.newer_version_of(installed).filter(|listed| listed.obstacle().is_none())
    }

    /// A newer version of an installed extension that needs a newer editor.
    pub fn unusable_update_for(&self, installed: &Extension) -> Option<&ListedExtension> {
        self.newer_version_of(installed).filter(|listed| listed.obstacle().is_some())
    }

    /// Linked extensions and those without a version are maintained by hand.
    fn newer_version_of(&self, installed: &Extension) -> Option<&ListedExtension> {
        let version = installed.version.as_ref().filter(|_| !installed.is_linked)?;
        self.find(&installed.folder_name()).filter(|listed| listed.version > *version)
    }

    /// Loads the list when it is needed for the first time, and again after a while.
    pub fn load_if_outdated(&mut self) {
        if self.loaded_at.is_none_or(|loaded_at| loaded_at.elapsed() > RELOAD_INTERVAL) {
            self.reload();
        }
    }

    pub fn reload(&mut self) {
        if self.is_loading {
            return;
        }
        self.is_loading = true;
        self.loaded_at = Some(Instant::now());
        let source = self.source.clone();
        self.run_in_background(move || Message::Listed(source.load_listing()));
    }

    /// Installs an extension or replaces its earlier version.
    pub fn install(&mut self, extension: ListedExtension) {
        let (source, folder) = (self.source.clone(), self.extensions_folder.clone());
        self.change_extensions(move || {
            let result = source
                .download_files(&extension)
                .and_then(|files| installation::install(&folder, &extension.id, &files));
            match result {
                Ok(()) => MarketplaceEvent::Installed { name: extension.name, version: extension.version },
                Err(error) => MarketplaceEvent::Failed(format!("{} could not be installed: {error}", extension.name)),
            }
        });
    }

    pub fn remove(&mut self, extension: &Extension) {
        let (name, folder) = (extension.name.clone(), extension.folder().to_path_buf());
        self.change_extensions(move || match installation::remove(&folder) {
            Ok(()) => MarketplaceEvent::Removed { name },
            Err(error) => MarketplaceEvent::Failed(format!("{name} could not be uninstalled: {error}")),
        });
    }

    fn change_extensions(&mut self, change: impl FnOnce() -> MarketplaceEvent + Send + 'static) {
        if !self.is_changing_extensions {
            self.is_changing_extensions = true;
            self.run_in_background(move || Message::Finished(change()));
        }
    }

    fn run_in_background(&self, work: impl FnOnce() -> Message + Send + 'static) {
        let (sender, wake) = (self.sender.clone(), Arc::clone(&self.wake));
        thread::spawn(move || {
            // Nobody listens any more while the application closes.
            let _ = sender.send(work());
            wake();
        });
    }

    pub fn poll(&mut self) -> Vec<MarketplaceEvent> {
        let messages: Vec<Message> = self.receiver.try_iter().collect();
        messages.into_iter().filter_map(|message| self.handle(message)).collect()
    }

    fn handle(&mut self, message: Message) -> Option<MarketplaceEvent> {
        match message {
            Message::Listed(result) => {
                self.is_loading = false;
                // After a failure, the earlier list is still better than none.
                self.error = result.map(|extensions| self.extensions = extensions).err();
                None
            }
            Message::Finished(event) => {
                self.is_changing_extensions = false;
                Some(event)
            }
        }
    }
}
