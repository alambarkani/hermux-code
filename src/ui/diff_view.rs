use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use syntect::highlighting::Theme;

use super::editor::{LineLayout, ScrollBar, TextMetrics};
use super::fonts;
use crate::editor::buffer::Buffer;
use crate::editor::document::Document;
use crate::editor::editing::Indentation;
use crate::editor::text_file::{FileFormat, LoadedText};
use crate::git::line_diff::{DiffRow, side_by_side};
use crate::settings::Settings;
use crate::theme::ColorTheme;

/// Identifies the current text of a file without comparing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    Edited(u64),
    OnDisk(Option<std::time::SystemTime>),
}

/// A side-by-side comparison of a file with its last committed version.
pub struct DiffView {
    path: PathBuf,
    /// The compared original text and the version of the current text.
    compared: Option<(String, Version)>,
    original: Buffer,
    current: Buffer,
    rows: Vec<DiffRow>,
    scroll_x: f32,
    scroll_y: f64,
    widest_line: f32,
    /// Jump to the first change once the texts are there.
    shows_first_change: bool,
}

impl DiffView {
    pub fn new(path: PathBuf, theme: &Arc<Theme>, indentation: Indentation) -> Self {
        let empty = || text_buffer(&path, String::new(), theme, indentation);
        Self {
            compared: None,
            original: empty(),
            current: empty(),
            rows: Vec::new(),
            scroll_x: 0.0,
            scroll_y: 0.0,
            widest_line: 0.0,
            shows_first_change: true,
            path,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn title(&self) -> String {
        let name = self.path.file_name().unwrap_or_default();
        format!("{} (Working Tree)", name.to_string_lossy())
    }

    pub fn set_theme(&mut self, theme: &Arc<Theme>) {
        self.original.highlighter.set_theme(Arc::clone(theme));
        self.current.highlighter.set_theme(Arc::clone(theme));
    }

    pub fn is_current(&self, original: &str, version: Version) -> bool {
        self.compared
            .as_ref()
            .is_some_and(|(text, compared)| *compared == version && text == original)
    }

    pub fn update(&mut self, original: &str, current: &str, version: Version, theme: &Arc<Theme>) {
        let indentation = self.current.indentation;
        self.original = text_buffer(&self.path, original.to_owned(), theme, indentation);
        self.current = text_buffer(&self.path, current.to_owned(), theme, indentation);
        self.rows = side_by_side(original, current);
        self.compared = Some((original.to_owned(), version));
        self.widest_line = 0.0;
    }

    pub fn show(&mut self, ui: &mut Ui, id: Id, settings: &Settings, theme: &ColorTheme) {
        let rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.color("editor.background"));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        if self.compared.is_none() {
            super::title_bar::centered_hint(ui, "Loading…", theme);
            return;
        }
        let metrics = TextMetrics::new(ui, settings.editor_font_size);
        let line_height = f64::from(metrics.line_height);
        if std::mem::take(&mut self.shows_first_change) {
            let first = self.rows.iter().position(|row| row.is_changed).unwrap_or(0);
            self.scroll_y = first.saturating_sub(3) as f64 * line_height;
        }
        if self.original.update_highlighting() | self.current.update_highlighting() {
            ui.request_repaint();
        }

        let body = Rect::from_min_max(rect.min, pos2(rect.right() - 14.0, rect.bottom()));
        let view_height = f64::from(rect.height());
        let content_height = self.rows.len() as f64 * line_height;
        if response.contains_pointer() {
            let delta = ui.input(|input| input.smooth_scroll_delta());
            self.scroll_x -= delta.x;
            self.scroll_y -= f64::from(delta.y);
        }
        self.scroll_y = self.scroll_y.clamp(0.0, (content_height - view_height).max(0.0));
        self.scroll_x = self.scroll_x.clamp(0.0, (self.widest_line - body.width() / 3.0).max(0.0));

        let first = (self.scroll_y / line_height) as usize;
        let count = (view_height / line_height).ceil() as usize + 1;
        let last = (first + count).min(self.rows.len());
        let half = body.width() / 2.0;
        for side in [Side::Original, Side::Current] {
            let left = if side == Side::Original { body.left() } else { body.left() + half };
            let area = Rect::from_min_size(pos2(left, body.top()), vec2(half, body.height()));
            self.paint_side(ui, theme, metrics, area, first..last, side);
        }
        let border = Stroke::new(1.0, theme.color("panel.border"));
        ui.painter().vline(body.center().x, body.y_range(), border);

        let bar = ScrollBar {
            id: id.with("scroll"),
            rect: Rect::from_min_max(pos2(body.right(), rect.top()), rect.max),
            is_vertical: true,
            content_length: content_height,
            view_length: view_height,
            marks: &[],
        };
        if let Some(offset) = bar.show(ui, theme, self.scroll_y, response.contains_pointer()) {
            self.scroll_y = offset;
        }
    }

    fn paint_side(
        &mut self,
        ui: &Ui,
        theme: &ColorTheme,
        metrics: TextMetrics,
        area: Rect,
        visible: std::ops::Range<usize>,
        side: Side,
    ) {
        let (buffer, changed_color) = match side {
            Side::Original => (&self.original, theme.color("diffEditor.removedLineBackground")),
            Side::Current => (&self.current, theme.color("diffEditor.insertedLineBackground")),
        };
        let digits = buffer.document.line_count().to_string().len().max(3) as f32;
        let gutter_width = (digits + 2.0) * metrics.char_width;
        let painter = ui.painter_at(area);
        let text_area = Rect::from_min_max(pos2(area.left() + gutter_width, area.top()), area.max);
        let text_painter = painter.with_clip_rect(text_area);
        let gap_color = theme.color("editor.foreground").gamma_multiply(0.04);
        for index in visible {
            let row = &self.rows[index];
            let top = area.top()
                + (index as f64 * f64::from(metrics.line_height) - self.scroll_y) as f32;
            let row_rect = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), metrics.line_height));
            let cell = match side {
                Side::Original => &row.left,
                Side::Current => &row.right,
            };
            let Some((line, text)) = cell else {
                painter.rect_filled(row_rect, CornerRadius::ZERO, gap_color);
                continue;
            };
            if row.is_changed {
                painter.rect_filled(row_rect, CornerRadius::ZERO, changed_color);
            }
            painter.text(
                pos2(text_area.left() - metrics.char_width, top + metrics.line_height / 2.0),
                Align2::RIGHT_CENTER,
                line + 1,
                fonts::code(metrics.font_size),
                theme.color("editorLineNumber.foreground").gamma_multiply(0.7),
            );
            let layout = LineLayout::new(
                &painter,
                metrics,
                buffer.indentation.width,
                text,
                buffer.highlighter.spans(*line),
                theme.color("editor.foreground"),
            );
            self.widest_line = self.widest_line.max(layout.width());
            let position = pos2(text_area.left() - self.scroll_x, top);
            layout.paint(&text_painter, position, metrics.line_height);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Original,
    Current,
}

fn text_buffer(path: &Path, text: String, theme: &Arc<Theme>, indentation: Indentation) -> Buffer {
    let loaded = LoadedText {
        text,
        format: FileFormat::default(),
        modified: None,
    };
    let document = Document::from_loaded(path.to_path_buf(), loaded);
    Buffer::new(0, document, Arc::clone(theme), indentation)
}

/// Colour of a file name by how it differs from the last commit.
pub fn change_color(kind: crate::git::ChangeKind, theme: &ColorTheme) -> Color32 {
    use crate::git::ChangeKind;
    match kind {
        ChangeKind::Modified | ChangeKind::Renamed => theme.color("gitDecoration.modifiedResourceForeground"),
        ChangeKind::Added => theme.color("gitDecoration.addedResourceForeground"),
        ChangeKind::Untracked => theme.color("gitDecoration.untrackedResourceForeground"),
        ChangeKind::Deleted => theme.color("gitDecoration.deletedResourceForeground"),
        ChangeKind::Conflicted => theme.color("gitDecoration.conflictingResourceForeground"),
    }
}
