use std::sync::Arc;

use eframe::egui::{Color32, CornerRadius, Id, Mesh, Rect, Sense, Shape, Ui, pos2, vec2};

use super::line_layout::TextMetrics;
use super::view_state::EditorViewState;
use crate::editor::buffer::Buffer;
use crate::theme::ColorTheme;

const LINE_HEIGHT: f32 = 2.5;
const CHAR_WIDTH: f32 = 1.0;
const MAX_COLUMNS: usize = 110;
const TEXT_OPACITY: f32 = 0.6;
pub const WIDTH: f32 = MAX_COLUMNS as f32 * CHAR_WIDTH + 8.0;

#[derive(Clone, Copy, PartialEq)]
struct CacheKey {
    first_line: usize,
    line_count: usize,
    text_revision: u64,
    color_revision: u64,
    is_dark: bool,
}

/// The drawn overview, rebuilt only when the text, its colours or the position change.
#[derive(Default)]
pub struct MinimapCache {
    key: Option<CacheKey>,
    mesh: Arc<Mesh>,
}

pub fn show(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    buffer: &Buffer,
    state: &mut EditorViewState,
    metrics: TextMetrics,
    theme: &ColorTheme,
) {
    let line_count = buffer.document.line_count();
    let fitting_lines = (rect.height() / LINE_HEIGHT) as usize;
    let max_scroll = state.max_scroll_y(metrics);
    let progress = if max_scroll > 0.0 { state.scroll_y / max_scroll } else { 0.0 };
    let first_line = (progress * line_count.saturating_sub(fitting_lines) as f64) as usize;

    let key = CacheKey {
        first_line,
        line_count: fitting_lines.min(line_count - first_line),
        text_revision: buffer.document.revision(),
        color_revision: buffer.color_revision(),
        is_dark: theme.is_dark(),
    };
    if state.minimap.key != Some(key) {
        state.minimap.key = Some(key);
        state.minimap.mesh = Arc::new(build_mesh(buffer, key, theme.color("editor.foreground")));
    }
    let painter = ui.painter_at(rect);
    let mut shape = Shape::Mesh(Arc::clone(&state.minimap.mesh));
    shape.translate(rect.min.to_vec2() + vec2(4.0, 0.0));
    painter.add(shape);

    let line_height = f64::from(metrics.line_height);
    // The overview has one row for each line, also for wrapped ones.
    let top_line = state.rows.lines_above(state.scroll_y / line_height);
    let bottom_row = (state.scroll_y + f64::from(rect.height())) / line_height;
    let shown_lines = state.rows.lines_above(bottom_row) - top_line;
    let slider_top = rect.top() + (top_line - first_line as f64) as f32 * LINE_HEIGHT;
    let slider_height = shown_lines as f32 * LINE_HEIGHT;
    let slider = Rect::from_min_size(pos2(rect.left(), slider_top), vec2(rect.width(), slider_height));

    let response = ui.interact(rect, id, Sense::click_and_drag());
    if let Some(pointer) = response.interact_pointer_pos() {
        let is_pressed = ui.input(|input| input.pointer.any_pressed());
        if is_pressed && !slider.contains(pointer) {
            let line = first_line as f64 + f64::from((pointer.y - rect.top()) / LINE_HEIGHT);
            state.scroll_y = state.rows.rows_above(line) * line_height - f64::from(rect.height()) / 2.0;
        } else if response.dragged() {
            // The slider crosses the visible strip while the view crosses the whole file.
            let strip = (key.line_count as f32 * LINE_HEIGHT).min(rect.height());
            let lines_per_point = line_count as f64 / f64::from(strip.max(1.0));
            let line = top_line + f64::from(response.drag_delta().y) * lines_per_point;
            state.scroll_y = state.rows.rows_above(line) * line_height;
        }
    }
    if response.contains_pointer() || response.dragged() {
        let color = theme.color("minimapSlider.background").gamma_multiply(0.35);
        painter.rect_filled(slider, CornerRadius::ZERO, color);
    }
}

fn build_mesh(buffer: &Buffer, key: CacheKey, default_color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for row in 0..key.line_count {
        let line = key.first_line + row;
        let top = row as f32 * LINE_HEIGHT;
        let text = buffer.document.rope().line(line);
        let spans = buffer.spans(line);
        let mut spans = spans.iter();
        let mut span = spans.next();
        let (mut byte, mut column) = (0, 0);
        let mut run: Option<(usize, Color32)> = None;
        let mut finish = |run: Option<(usize, Color32)>, end: usize| {
            if let Some((start, color)) = run {
                let rect = Rect::from_min_max(
                    pos2(start as f32 * CHAR_WIDTH, top),
                    pos2(end as f32 * CHAR_WIDTH, top + LINE_HEIGHT * 0.65),
                );
                mesh.add_colored_rect(rect, color.gamma_multiply(TEXT_OPACITY));
            }
        };
        for character in text.chars().take(MAX_COLUMNS) {
            while span.is_some_and(|span| span.end <= byte) {
                span = spans.next();
            }
            let color = span.map_or(default_color, |span| span.color);
            if character.is_whitespace() || run.is_some_and(|(_, current)| current != color) {
                finish(run.take(), column);
            }
            if !character.is_whitespace() && run.is_none() {
                run = Some((column, color));
            }
            byte += character.len_utf8();
            column += if character == '\t' { buffer.indentation.width } else { 1 };
            if column >= MAX_COLUMNS {
                break;
            }
        }
        finish(run, column);
    }
    mesh
}
