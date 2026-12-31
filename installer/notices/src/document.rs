use std::collections::BTreeSet;
use std::fmt::Write;

const INTRODUCTION: &str = "\
Third-party notices of HermuxCode

HermuxCode itself is available under the MIT license. It contains the work of others, listed here with
their licenses. The numbers refer to the license texts at the end of this file.

This file is generated. To update it, run `cargo run --package notices` in the source code.
";

pub struct Component {
    pub name: String,
    pub license: String,
    pub source: String,
    pub authors: Vec<String>,
    pub texts: Vec<String>,
}

/// Contains every license text only once, however many components share it.
#[derive(Default)]
pub struct Document {
    components: String,
    texts: Vec<String>,
}

impl Document {
    pub fn add(&mut self, component: Component) {
        let numbers: BTreeSet<usize> = component.texts.iter().map(|text| self.number_of(normalized(text))).collect();
        let numbers: Vec<String> = numbers.iter().map(usize::to_string).collect();
        let entry = &mut self.components;
        let _ = writeln!(entry, "\n{}\n  License: {}", component.name, component.license);
        let _ = writeln!(entry, "  Source: {}", component.source);
        if !component.authors.is_empty() {
            let _ = writeln!(entry, "  Authors: {}", component.authors.join(", "));
        }
        let _ = writeln!(entry, "  Texts: {}", numbers.join(", "));
    }

    fn number_of(&mut self, text: String) -> usize {
        let index = self.texts.iter().position(|known| *known == text).unwrap_or_else(|| {
            self.texts.push(text);
            self.texts.len() - 1
        });
        index + 1
    }

    pub fn into_text(self) -> String {
        let mut document = format!("{INTRODUCTION}{}", self.components);
        for (index, text) in self.texts.iter().enumerate() {
            let _ = write!(document, "\n{}\nText {}\n\n{text}\n", "=".repeat(80), index + 1);
        }
        document
    }
}

fn normalized(text: &str) -> String {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_texts_are_written_once() {
        let component = |name: &str, texts: &[&str]| Component {
            name: name.to_owned(),
            license: "MIT".to_owned(),
            source: "https://example.com".to_owned(),
            authors: Vec::new(),
            texts: texts.iter().map(|text| text.to_string()).collect(),
        };
        let mut document = Document::default();
        document.add(component("a", &["one\r\ntwo  \r\n"]));
        document.add(component("b", &["three", "\u{feff}one\ntwo"]));
        let text = document.into_text();
        assert_eq!(text.matches("one\ntwo\n").count(), 1);
        assert!(text.contains("b\n  License: MIT\n  Source: https://example.com\n  Texts: 1, 2\n"));
    }
}
