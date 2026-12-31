use std::thread;

use crossbeam_channel::{Receiver, bounded};
use eframe::egui::{Context, OutputCommand, RichText, Ui};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use super::ExtensionSection;
use crate::extensions::documents::{DocumentSource, ExtensionDocuments};
use crate::theme::ColorTheme;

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

fn show_markdown(ui: &mut Ui, cache: &mut CommonMarkCache, text: &str) {
    ui.style_mut().interaction.selectable_labels = true;
    ui.spacing_mut().item_spacing.y = 6.0;
    CommonMarkViewer::new().show(ui, cache, text);
    // Whoever wrote the text must not be able to start programs or open files with a link.
    ui.ctx().output_mut(|output| {
        output.commands.retain(|command| match command {
            OutputCommand::OpenUrl(link) => is_web_address(&link.url),
            _ => true,
        });
    });
}

fn is_web_address(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_opened() {
        assert!(is_web_address("https://example.com/a") && is_web_address("http://example.com"));
        for address in ["file:///C:/Windows/notepad.exe", r"C:\Windows\notepad.exe", "docs/other.md", "ms-settings:about"] {
            assert!(!is_web_address(address), "{address}");
        }
    }
}
