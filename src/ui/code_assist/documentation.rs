use eframe::egui::text::LayoutJob;
use eframe::egui::{Label, TextFormat, Ui};
use egui_commonmark::CommonMarkCache;

use crate::editor::highlighter::highlight_text;
use crate::theme::ColorTheme;
use crate::ui::fonts;
use crate::ui::widgets::show_markdown;

const CODE_SIZE: f32 = 12.5;
const FENCE: &str = "```";

/// Markdown whose code has the colours of the editor.
pub struct Documentation {
    parts: Vec<Part>,
    cache: CommonMarkCache,
}

enum Part {
    Text(String),
    Code(LayoutJob),
}

impl Documentation {
    pub fn new(markdown: &str, theme: &ColorTheme) -> Self {
        let parts = split_code(markdown)
            .into_iter()
            .map(|section| match section {
                Section::Text(text) => Part::Text(text),
                Section::Code { language, code } => Part::Code(colored_code(&code, &language, theme)),
            })
            .collect();
        Self { parts, cache: CommonMarkCache::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn show(&mut self, ui: &mut Ui) {
        for (index, part) in self.parts.iter().enumerate() {
            ui.push_id(index, |ui| match part {
                Part::Text(text) => show_markdown(ui, &mut self.cache, text),
                Part::Code(code) => {
                    ui.add(Label::new(code.clone()).selectable(true).wrap());
                }
            });
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Section {
    Text(String),
    Code { language: String, code: String },
}

fn split_code(markdown: &str) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut lines = markdown.lines();
    let mut text: Vec<&str> = Vec::new();
    let finish_text = |text: &mut Vec<&str>, sections: &mut Vec<Section>| {
        let joined = std::mem::take(text).join("\n");
        if !joined.trim().is_empty() {
            sections.push(Section::Text(joined));
        }
    };
    while let Some(line) = lines.next() {
        let Some(info) = line.trim_start().strip_prefix(FENCE) else {
            text.push(line);
            continue;
        };
        finish_text(&mut text, &mut sections);
        let code: Vec<&str> = lines.by_ref().take_while(|line| !line.trim_start().starts_with(FENCE)).collect();
        // Such as `rust,no_run`.
        let language = info.split([',', ' ']).next().unwrap_or_default().to_owned();
        sections.push(Section::Code { language, code: code.join("\n") });
    }
    finish_text(&mut text, &mut sections);
    sections
}

fn colored_code(code: &str, language: &str, theme: &ColorTheme) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut append = |text: &str, color| {
        let format = TextFormat { font_id: fonts::code(CODE_SIZE), color, ..TextFormat::default() };
        job.append(text, 0.0, format);
    };
    for (index, (line, spans)) in highlight_text(code, language, &theme.code).into_iter().enumerate() {
        let plain = theme.color("editor.foreground");
        if index > 0 {
            append("\n", plain);
        }
        let mut start = 0;
        for span in spans {
            let end = span.end.min(line.len());
            append(&line[start..end], span.color);
            start = end;
        }
        append(&line[start..], plain);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_separated_from_text() {
        let code = |language: &str, code: &str| Section::Code { language: language.to_owned(), code: code.to_owned() };
        assert_eq!(
            split_code("\n```rust,ignore\nfn a()\n\nb\n```\n\nText `x`\nmore\n```\nopen"),
            [code("rust", "fn a()\n\nb"), Section::Text("\nText `x`\nmore".to_owned()), code("", "open")]
        );
        assert!(split_code("\n \n").is_empty());
    }
}
