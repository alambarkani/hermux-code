use std::ops::Range;
use std::time::Duration;

use eframe::egui::output::IMEOutput;
use eframe::egui::{Color32, CornerRadius, CursorIcon, Id, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};

use super::line_layout::{LineLayout, TextMetrics};
use super::painting::{TextPainter, VisibleRow, gutter};
use super::scroll_bar::{ScrollBar, ScrollBarMark};
use super::view_state::EditorViewState;
use super::{find_bar, keyboard, minimap};
use crate::editor::buffer::Buffer;
use crate::editor::document::Document;
use crate::editor::highlighter::Span;
use crate::editor::line_wrap::WrapSize;
use crate::editor::movement::is_word_char;
use crate::editor::row_map::Row;
use crate::git::line_diff::LineMarkerKind;
use crate::settings::Settings;
use crate::theme::ColorTheme;
use crate::ui::fonts;
use crate::ui::severity::severity_color;

const SCROLL_BAR_WIDTH: f32 = 14.0;
const BLINK_SECONDS: f64 = 0.53;
/// Longer selections are not searched for other occurrences.
const MAX_OCCURRENCE_CHARS: usize = 200;
/// Narrower views cut wrapped lines off instead of making rows of a few letters.
const MIN_WRAP_COLUMNS: usize = 12;

pub struct EditorResponse {
    pub response: Response,
    pub has_focus: bool,
    /// The sign that was typed in this frame.
    pub typed: Option<char>,
    /// `None` if the cursor is out of view.
    pub cursor: Option<Rect>,
    pub char_width: f32,
    pub hovered: Option<HoveredWord>,
    /// A name was clicked while holding Ctrl.
    pub is_definition_wanted: bool,
}

/// The word under the pointer.
pub struct HoveredWord {
    pub range: Range<usize>,
    pub rect: Rect,
}

/// The keyboard focus id of the editor in a group.
pub fn editor_id(group: usize) -> Id {
    Id::unique(("text-editor", group))
}

struct Areas {
    gutter: Rect,
    text: Rect,
    minimap: Option<Rect>,
    scroll_bar: Rect,
}

impl Areas {
    fn new(rect: Rect, line_count: usize, metrics: TextMetrics, has_minimap: bool) -> Self {
        let digits = line_count.to_string().len().max(3);
        let gutter_width = 18.0 + digits as f32 * metrics.char_width + 20.0;
        let bar_left = rect.right() - SCROLL_BAR_WIDTH;
        let shows_minimap = has_minimap && rect.width() > 500.0;
        let text_right = if shows_minimap { bar_left - minimap::WIDTH } else { bar_left };
        let column = |left: f32, right: f32| {
            Rect::from_min_max(pos2(left, rect.top()), pos2(right.max(left), rect.bottom()))
        };
        Self {
            gutter: column(rect.left(), rect.left() + gutter_width),
            text: column(rect.left() + gutter_width, text_right),
            minimap: shows_minimap.then(|| column(text_right, bar_left)),
            scroll_bar: column(bar_left, rect.right()),
        }
    }

    /// Leaves space at the end of a row for the cursor and for the space after its last word.
    fn wrap_size(&self, metrics: TextMetrics, tab_width: usize) -> WrapSize {
        let columns = (self.text.width() / metrics.char_width) as usize;
        WrapSize { row_width: columns.saturating_sub(2).max(MIN_WRAP_COLUMNS), tab_width }
    }
}

/// Shows a buffer in the remaining space and handles all input for it.
pub fn show(
    ui: &mut Ui,
    id: Id,
    buffer: &mut Buffer,
    state: &mut EditorViewState,
    settings: &Settings,
    theme: &ColorTheme,
) -> EditorResponse {
    let rect = ui.available_rect_before_wrap();
    let metrics = TextMetrics::new(ui, settings.editor_font_size);
    let areas = Areas::new(rect, buffer.document.line_count(), metrics, settings.minimap);
    state.wrap_size = settings.word_wrap.then(|| areas.wrap_size(metrics, buffer.indentation.width));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    ui.painter_at(rect)
        .rect_filled(rect, CornerRadius::ZERO, theme.color("editor.background"));

    if std::mem::take(&mut state.wants_focus) || response.is_pointer_button_down_on() {
        response.request_focus();
    }
    let has_focus = response.has_focus();
    if has_focus {
        let page_rows = (areas.text.height() / metrics.line_height) as usize;
        if keyboard::handle(ui, id, buffer, state, metrics, page_rows.saturating_sub(1).max(1)) {
            state.reveal_nearest();
            state.last_activity = ui.input(|input| input.time);
        }
    }
    if buffer.update_highlighting() {
        ui.request_repaint();
    }
    state.find.refresh(&buffer.document);
    state.update_rows(ui, &buffer.document, metrics);

    handle_wheel(ui, &response, state);
    handle_mouse(ui, &response, buffer, state, metrics, &areas, theme);
    let cursor_x = cursor_x(ui, buffer, state, metrics, theme);
    state.apply_reveal(&buffer.document, metrics, areas.text, cursor_x);
    state.clamp_scroll(metrics, areas.text.width());

    let rows = visible_rows(ui, buffer, state, metrics, areas.text, theme);
    let widest = rows.iter().map(|row| row.layout.width()).fold(0.0, f32::max);
    state.widest_line = state.widest_line.max(widest);

    let cursor_rect = paint_text(ui, buffer, state, settings, theme, metrics, &areas, &rows, has_focus);
    let gutter_painter = ui.painter_at(areas.gutter);
    gutter(&gutter_painter, theme, metrics, areas.gutter, &rows, &state.rows, buffer);
    if let (true, Some(cursor_rect)) = (has_focus, cursor_rect) {
        ui.output_mut(|output| {
            output.ime = Some(IMEOutput {
                purpose: Default::default(),
                rect: areas.text,
                cursor_rect,
                should_interrupt_composition: false,
            });
        });
    }

    if let Some(rect) = areas.minimap {
        minimap::show(ui, id.with("minimap"), rect, buffer, state, metrics, theme);
    }
    show_scroll_bars(ui, id, buffer, state, metrics, &areas, theme, response.contains_pointer());
    if state.find.is_open {
        find_bar::show(ui, id.with("find"), rect, buffer, state, theme);
    }
    ui.advance_cursor_after_rect(rect);
    let hovered = hovered_word(&response, buffer, areas.text, state, metrics, &rows);
    let link = hovered.as_ref().filter(|word| state.has_definitions && is_name(buffer, word));
    let link = link.filter(|_| ui.input(|input| input.modifiers.command_only()));
    if let Some(link) = link {
        ui.set_cursor_icon(CursorIcon::PointingHand);
        let stroke = Stroke::new(1.0, theme.color("editorLink.activeForeground"));
        ui.painter_at(areas.text).hline(link.rect.x_range(), link.rect.bottom() - 2.0, stroke);
    }
    EditorResponse {
        has_focus,
        typed: state.typed.take(),
        cursor: cursor_rect.filter(|cursor| areas.text.intersects(*cursor)),
        char_width: metrics.char_width,
        is_definition_wanted: link.is_some() && response.clicked(),
        hovered,
        response,
    }
}

fn is_name(buffer: &Buffer, word: &HoveredWord) -> bool {
    buffer.document.char_at(word.range.start).is_some_and(|first| is_word_char(first) && !first.is_numeric())
}

fn hovered_word(
    response: &Response,
    buffer: &Buffer,
    area: Rect,
    state: &EditorViewState,
    metrics: TextMetrics,
    rows: &[VisibleRow],
) -> Option<HoveredWord> {
    let pointer = response.hover_pos().filter(|pointer| area.contains(*pointer))?;
    let row = rows.iter().rev().find(|row| row.top <= pointer.y)?;
    let left = area.left() - state.scroll_x;
    let offset = row.range.start + row.layout.column_at(pointer.x - left - row.left);
    let word = buffer.document.word_at(offset).range();
    let (start, end) = (word.start.max(row.range.start), word.end.min(row.range.end));
    if start >= end {
        return None;
    }
    let bottom = row.top + metrics.line_height;
    let rect = Rect::from_min_max(pos2(left + row.x_of(start), row.top), pos2(left + row.x_of(end), bottom));
    rect.contains(pointer).then_some(HoveredWord { range: word, rect })
}

fn handle_wheel(ui: &Ui, response: &Response, state: &mut EditorViewState) {
    if response.contains_pointer() {
        let delta = ui.input(|input| {
            let delta = input.smooth_scroll_delta();
            let is_sideways = input.modifiers.shift && delta.x == 0.0;
            if is_sideways { Vec2::new(delta.y, 0.0) } else { delta }
        });
        state.scroll_x -= delta.x;
        state.scroll_y -= f64::from(delta.y);
    }
}

fn handle_mouse(
    ui: &Ui,
    response: &Response,
    buffer: &mut Buffer,
    state: &mut EditorViewState,
    metrics: TextMetrics,
    areas: &Areas,
    theme: &ColorTheme,
) {
    let pointer = ui.input(|input| input.pointer.interact_pos());
    if response.hover_pos().is_some_and(|position| areas.text.contains(position)) {
        ui.set_cursor_icon(CursorIcon::Text);
    }
    let Some(position) = pointer else {
        return;
    };
    let is_in_gutter = areas.gutter.contains(position) && !state.mouse.is_dragging();
    let offset = offset_at(ui, buffer, state, metrics, areas.text, position, theme);
    // A right click keeps the selection when it is inside of it.
    if response.secondary_clicked() {
        let is_inside = buffer
            .document
            .selections()
            .iter()
            .any(|selection| !selection.is_caret() && selection.range().contains(&offset));
        if !is_inside {
            let caret = crate::editor::selection::Selection::caret(offset);
            buffer.document.set_selection(caret);
        }
        return;
    }
    let mut mouse = std::mem::take(&mut state.mouse);
    if mouse.update(ui, response, &mut buffer.document, Some(offset), is_in_gutter) {
        state.last_activity = ui.input(|input| input.time);
        let is_outside = position.y < areas.text.top() || position.y > areas.text.bottom();
        if is_outside || position.x > areas.text.right() {
            state.reveal_nearest();
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
    }
    state.mouse = mouse;
}

fn offset_at(
    ui: &Ui,
    buffer: &Buffer,
    state: &EditorViewState,
    metrics: TextMetrics,
    area: Rect,
    position: eframe::egui::Pos2,
    theme: &ColorTheme,
) -> usize {
    let document = &buffer.document;
    let y = f64::from(position.y - area.top()) + state.scroll_y;
    let row = state.rows.row(document, (y / f64::from(metrics.line_height)).max(0.0) as usize);
    let layout = layout_row(ui, buffer, metrics, &row, &buffer.spans(row.line), theme);
    let x = position.x - area.left() + state.scroll_x - row.indent as f32 * metrics.char_width;
    let column = row.columns.start + layout.column_at(x.max(0.0));
    document.offset_at(row.line, column.min(row.last_cursor_column()))
}

fn layout_row(
    ui: &Ui,
    buffer: &Buffer,
    metrics: TextMetrics,
    row: &Row,
    line_spans: &[Span],
    theme: &ColorTheme,
) -> LineLayout {
    let document = &buffer.document;
    let line_start = document.line_start(row.line);
    let text = document.slice(line_start + row.columns.start..line_start + row.columns.end);
    let rope = document.rope();
    let first_byte = rope.char_to_byte(line_start + row.columns.start) - rope.char_to_byte(line_start);
    let spans: Vec<Span> = line_spans
        .iter()
        .filter(|span| span.end > first_byte)
        .map(|span| Span { end: span.end - first_byte, ..*span })
        .collect();
    let default_color = theme.color("editor.foreground");
    LineLayout::new(ui.painter(), metrics, buffer.indentation.width, &text, &spans, default_color)
}

fn cursor_x(ui: &Ui, buffer: &Buffer, state: &EditorViewState, metrics: TextMetrics, theme: &ColorTheme) -> f32 {
    let document = &buffer.document;
    let head = document.primary().head;
    let row = state.rows.row(document, state.rows.row_at(document, head));
    let column = head - document.line_start(row.line) - row.columns.start;
    let layout = layout_row(ui, buffer, metrics, &row, &buffer.spans(row.line), theme);
    row.indent as f32 * metrics.char_width + layout.x_of(column)
}

fn visible_rows(
    ui: &Ui,
    buffer: &Buffer,
    state: &EditorViewState,
    metrics: TextMetrics,
    area: Rect,
    theme: &ColorTheme,
) -> Vec<VisibleRow> {
    let document = &buffer.document;
    let first = state.first_visible_row(metrics);
    let count = (area.height() / metrics.line_height).ceil() as usize + 1;
    let last = (first + count).min(state.rows.row_count());
    let mut spans = Default::default();
    let mut line_of_spans = None;
    (first..last)
        .map(|index| {
            let row = state.rows.row(document, index);
            if line_of_spans != Some(row.line) {
                line_of_spans = Some(row.line);
                spans = buffer.spans(row.line);
            }
            let line_start = document.line_start(row.line);
            let range = line_start + row.columns.start..line_start + row.columns.end;
            VisibleRow {
                text: document.slice(range.clone()),
                layout: layout_row(ui, buffer, metrics, &row, &spans, theme),
                left: row.indent as f32 * metrics.char_width,
                top: state.row_top(area, metrics, index),
                range,
                row,
            }
        })
        .collect()
}

/// Draws everything in the text area and returns where the main cursor is.
#[expect(clippy::too_many_arguments)]
fn paint_text(
    ui: &Ui,
    buffer: &Buffer,
    state: &EditorViewState,
    settings: &Settings,
    theme: &ColorTheme,
    metrics: TextMetrics,
    areas: &Areas,
    rows: &[VisibleRow],
    has_focus: bool,
) -> Option<Rect> {
    let document = &buffer.document;
    let painter = ui.painter_at(areas.text);
    let text = TextPainter {
        painter: &painter,
        theme,
        metrics,
        rows,
        text_left: areas.text.left() - state.scroll_x,
        area: areas.text,
    };
    let primary = document.primary();
    if has_focus && primary.is_caret() {
        text.current_line(document.line_of(primary.head));
    }
    if settings.indent_guides {
        text.indent_guides(buffer.indentation.width);
    }
    paint_occurrences(&text, document);
    let match_color = theme.color("editor.findMatchHighlightBackground");
    let first_offset = rows.first().map_or(0, |row| row.range.start);
    let last_offset = rows.last().map_or(0, |row| row.range.end);
    let matches = state.find.matches();
    let first_match = matches.partition_point(|found| found.end < first_offset);
    for found in matches[first_match..]
        .iter()
        .take_while(|found| found.start <= last_offset)
    {
        let is_current = *found == primary.range();
        let fill = if is_current { theme.color("editor.findMatchBackground") } else { match_color };
        let border = is_current.then(|| theme.color("editor.findMatchBorder"));
        text.range(found, fill, border);
    }
    let selection_color = theme.color("editor.selectionBackground").gamma_multiply(1.8);
    for selection in document.selections() {
        text.range(&selection.range(), selection_color, None);
    }
    if let (true, Some((open, close))) = (has_focus, document.matching_brackets()) {
        for bracket in [open, close] {
            let border = Some(theme.color("editorBracketMatch.border"));
            text.range(&(bracket..bracket + 1), theme.color("editorBracketMatch.background"), border);
        }
    }
    text.text();
    for rows_of_line in rows.chunk_by(|first, second| first.row.line == second.row.line) {
        let line = rows_of_line[0].row.line;
        let line_byte = document.rope().line_to_byte(line);
        let offset = |byte: usize| document.rope().byte_to_char(line_byte + byte);
        for (bytes, problem) in buffer.problems_in_line(line) {
            let range = offset(bytes.start)..offset(bytes.end);
            for row in rows_of_line {
                text.wave(row, &range, severity_color(problem.severity, theme));
            }
        }
    }

    let cursor_rect = text.cursor_rect(primary.head);
    if has_focus {
        paint_cursors(ui, &text, document, state);
    }
    if let (false, Some(cursor)) = (state.composition.is_empty(), cursor_rect) {
        paint_composition(&text, &state.composition, cursor);
    }
    cursor_rect
}

fn paint_occurrences(text: &TextPainter, document: &Document) {
    let primary = document.primary();
    if document.selections().len() > 1 {
        return;
    }
    let is_whole_word = primary.is_caret();
    let selection = if is_whole_word { document.word_at(primary.head) } else { primary };
    if selection.range().len() > MAX_OCCURRENCE_CHARS {
        return;
    }
    let wanted = document.slice(selection.range());
    let is_word = wanted.chars().any(is_word_char);
    if is_word && !wanted.contains('\n') {
        text.occurrences(document, &wanted, &selection.range(), is_whole_word);
    }
}

fn paint_cursors(ui: &Ui, text: &TextPainter, document: &Document, state: &EditorViewState) {
    let elapsed = ui.input(|input| input.time) - state.last_activity;
    let phase = elapsed / BLINK_SECONDS;
    let until_next = (1.0 - phase.fract()) * BLINK_SECONDS;
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(until_next.max(0.02)));
    if phase as u64 % 2 == 1 {
        return;
    }
    let color = text.theme.color("editorCursor.foreground");
    for selection in document.selections() {
        if let Some(rect) = text.cursor_rect(selection.head) {
            text.painter.rect_filled(rect, CornerRadius::ZERO, color);
        }
    }
}

fn paint_composition(text: &TextPainter, composition: &str, cursor: Rect) {
    let galley = text.painter.layout_no_wrap(
        composition.to_owned(),
        fonts::code(text.metrics.font_size),
        text.theme.color("editor.foreground"),
    );
    let background = Rect::from_min_size(cursor.min, vec2(galley.size().x, cursor.height()));
    text.painter
        .rect_filled(background, CornerRadius::ZERO, text.theme.color("editorWidget.background"));
    text.painter.galley(cursor.min, galley, Color32::PLACEHOLDER);
}

#[expect(clippy::too_many_arguments)]
fn show_scroll_bars(
    ui: &mut Ui,
    id: Id,
    buffer: &Buffer,
    state: &mut EditorViewState,
    metrics: TextMetrics,
    areas: &Areas,
    theme: &ColorTheme,
    is_hovered: bool,
) {
    let view_height = f64::from(areas.text.height());
    let vertical = ScrollBar {
        id: id.with("vertical-scroll"),
        rect: areas.scroll_bar,
        is_vertical: true,
        content_length: state.max_scroll_y(metrics) + view_height,
        view_length: view_height,
        marks: &overview_marks(buffer, state, theme),
    };
    if let Some(offset) = vertical.show(ui, theme, state.scroll_y, is_hovered) {
        state.scroll_y = offset;
    }
    let bar_height = 12.0;
    let bottom = Rect::from_min_max(
        pos2(areas.text.left(), areas.text.bottom() - bar_height),
        areas.text.max,
    );
    let horizontal = ScrollBar {
        id: id.with("horizontal-scroll"),
        rect: bottom,
        is_vertical: false,
        content_length: if state.wrap_size.is_some() {
            0.0
        } else {
            f64::from(state.widest_line + metrics.char_width * 4.0)
        },
        view_length: f64::from(areas.text.width()),
        marks: &[],
    };
    if let Some(offset) = horizontal.show(ui, theme, f64::from(state.scroll_x), is_hovered) {
        state.scroll_x = offset as f32;
    }
}

fn overview_marks(buffer: &Buffer, state: &EditorViewState, theme: &ColorTheme) -> Vec<ScrollBarMark> {
    /// More marks than this could not be told apart anyway.
    const MAX_MARKS: usize = 1000;
    let row_count = state.rows.row_count() as f32;
    let height_above = |line: usize| state.rows.first_row(line) as f32 / row_count;
    let changes = buffer.markers().iter().map(|marker| ScrollBarMark {
        range: height_above(marker.lines.start)..height_above(marker.lines.end),
        color: match marker.kind {
            LineMarkerKind::Added => theme.color("editorOverviewRuler.addedForeground"),
            LineMarkerKind::Modified => theme.color("editorOverviewRuler.modifiedForeground"),
            LineMarkerKind::Deleted => theme.color("editorOverviewRuler.deletedForeground"),
        },
    });
    let matches = state.find.matches().iter().map(|found| {
        let row = state.rows.row_at(&buffer.document, found.start) as f32;
        ScrollBarMark {
            range: row / row_count..(row + 1.0) / row_count,
            color: theme.color("editorOverviewRuler.findMatchForeground"),
        }
    });
    let problems = buffer.problem_lines().map(|(line, severity)| ScrollBarMark {
        range: height_above(line)..height_above(line + 1),
        color: severity_color(severity, theme),
    });
    changes.chain(matches).chain(problems).take(MAX_MARKS).collect()
}
