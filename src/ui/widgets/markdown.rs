use eframe::egui::{OutputCommand, Ui};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

pub fn show_markdown(ui: &mut Ui, cache: &mut CommonMarkCache, text: &str) {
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
