use std::ops::Range;

use eframe::egui::Color32;
use syntect::highlighting::{Highlighter as SyntectHighlighter, Style};
use syntect::parsing::Scope;

use super::code_words::CodeRole;
use super::highlighter::Span;

pub fn color_of(style: Style) -> Color32 {
    Color32::from_rgb(style.foreground.r, style.foreground.g, style.foreground.b)
}

/// The theme's colours for roles that the syntax does not mark.
pub struct RoleColors {
    keyword: Color32,
    variable: Color32,
    function: Color32,
    type_name: Color32,
    constant: Color32,
    punctuation: Color32,
    unrecognized: Color32,
}

impl RoleColors {
    pub fn new(highlighter: &SyntectHighlighter) -> Self {
        let color = |scope: &str| {
            let scope = Scope::new(scope).expect("scope names are valid");
            color_of(highlighter.style_for_stack(&[scope]))
        };
        Self {
            keyword: color("keyword"),
            variable: color("variable"),
            function: color("entity.name.function"),
            type_name: color("entity.name.type"),
            constant: color("constant"),
            punctuation: color("punctuation"),
            unrecognized: color_of(highlighter.get_default()),
        }
    }

    pub fn color(&self, role: CodeRole) -> Color32 {
        match role {
            CodeRole::Keyword => self.keyword,
            CodeRole::Variable => self.variable,
            CodeRole::Function => self.function,
            CodeRole::Type => self.type_name,
            CodeRole::Constant => self.constant,
            CodeRole::Punctuation => self.punctuation,
            CodeRole::Unrecognized => self.unrecognized,
        }
    }
}

/// Spans of a line in which ranges get other colours, from left to right.
pub struct RecoloredSpans {
    remaining: std::iter::Peekable<std::vec::IntoIter<Span>>,
    done: Vec<Span>,
}

impl RecoloredSpans {
    pub fn new(spans: Vec<Span>) -> Self {
        Self {
            done: Vec::with_capacity(spans.len()),
            remaining: spans.into_iter().peekable(),
        }
    }

    pub fn recolor(mut self, range: Range<usize>, color: Color32) -> Self {
        self.done.extend(std::iter::from_fn(|| self.remaining.next_if(|span| span.end <= range.start)));
        let Some(span) = self.remaining.peek().copied() else {
            return self;
        };
        let start = self.done.last().map_or(0, |span| span.end);
        if start < range.start {
            self.done.push(Span { end: range.start, ..span });
        }
        self.done.push(Span { end: range.end, color, ..span });
        self.remaining.next_if(|span| span.end <= range.end);
        self
    }

    pub fn finish(mut self) -> Vec<Span> {
        self.done.extend(self.remaining);
        self.done
    }
}
