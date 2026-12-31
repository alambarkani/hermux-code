use std::thread;

use crossbeam_channel::{Receiver, bounded};
use eframe::egui::{Context, RichText, Ui};
use egui_commonmark::CommonMarkCache;

use super::ExtensionSection;
use crate::extensions::documents::{DocumentSource, ExtensionDocuments};
use crate::theme::ColorTheme;
use crate::ui::widgets::show_markdown;

type LoadResult = Result<ExtensionDocuments, String>;

/// Shows the readme and the changelog, which are loaded in the background.
#[derive(Default)]
pub struct DocumentsView {
    loading: Option<Loading>,
    cache: CommonMarkCache,
}

struct Loading {
    source: DocumentSource,
    receiver: Receiver<LoadResult>,
    result: Option<LoadResult>,
}

impl Loading {
    fn start(source: DocumentSource, context: Context) -> Self {
        let (sender, receiver) = bounded(1);
        let loaded = source.clone();
        thread::spawn(move || {
            // Nobody listens any more once the tab is closed.
            let _ = sender.send(loaded.load());
            context.request_repaint();
        });
        Self { source, receiver, result: None }
    }

    fn result(&mut self) -> Option<&LoadResult> {
        if self.result.is_none() {
            self.result = self.receiver.try_recv().ok();
        }
        self.result.as_ref()
    }
}

impl DocumentsView {
    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, source: DocumentSource, section: ExtensionSection) {
        if self.loading.as_ref().is_none_or(|loading| loading.source != source) {
            self.loading = Some(Loading::start(source, ui.ctx().clone()));
        }
        let quiet = |text: &str| RichText::new(text).color(theme.color("descriptionForeground"));
        let documents = match self.loading.as_mut().and_then(Loading::result) {
            None => {
                ui.label(quiet("Loading…"));
                return;
            }
            Some(Err(error)) => {
                ui.label(quiet(&format!("This could not be loaded: {error}")));
                return;
            }
            Some(Ok(documents)) => documents,
        };
        let (text, missing) = match section {
            ExtensionSection::Changelog => (&documents.changelog, "This extension has no changelog."),
            _ => (&documents.readme, "This extension has no readme."),
        };
        match text {
            Some(text) => show_markdown(ui, &mut self.cache, text),
            None => {
                ui.label(quiet(missing));
            }
        }
    }
}
