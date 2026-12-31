use std::ops::Range;

use eframe::egui::Color32;

use super::highlighter::Span;
use crate::language::tokens::Token;
use crate::theme::CodeTheme;

/// Spans of a line in which ranges get other colours, from left to right.
pub struct RecoloredSpans {
    remaining: std::iter::Peekable<std::vec::IntoIter<Span>>,
    done: Vec<Span>,
}

impl RecoloredSpans {
    /// Takes the tokens from left to right.
    pub fn with_tokens(spans: Vec<Span>, tokens: &[Token], theme: &CodeTheme) -> Vec<Span> {
        let mut recolored = Self::new(spans);
        for token in tokens {
            if let Some(color) = theme.kind_color(token.kind) {
                recolored.recolor(token.range.clone(), color);
            }
        }
        recolored.finish()
    }

    fn new(spans: Vec<Span>) -> Self {
        Self {
            done: Vec::with_capacity(spans.len()),
            remaining: spans.into_iter().peekable(),
        }
    }

    fn recolor(&mut self, range: Range<usize>, color: Color32) {
        self.done.extend(std::iter::from_fn(|| self.remaining.next_if(|span| span.end <= range.start)));
        let Some(first) = self.remaining.peek().copied() else {
            return;
        };
        if self.done.last().map_or(0, |span| span.end) < range.start {
            self.done.push(Span { end: range.start, ..first });
        }
        self.done.push(Span { end: range.end, color, ..first });
        while self.remaining.next_if(|span| span.end <= range.end).is_some() {}
    }

    fn finish(mut self) -> Vec<Span> {
        self.done.extend(self.remaining);
        self.done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_may_cross_spans() {
        let span = |end, color| Span { end, color, italic: false, bold: false };
        let (old, new) = (Color32::RED, Color32::BLUE);
        let mut spans = RecoloredSpans::new(vec![span(4, old), span(6, old), span(9, old)]);
        spans.recolor(1..2, new);
        spans.recolor(3..7, new);
        assert_eq!(spans.finish(), [span(1, old), span(2, new), span(3, old), span(7, new), span(9, old)]);
    }
}
