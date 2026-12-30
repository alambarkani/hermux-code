use std::path::Path;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::CursorShape;
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Event, EventFilter, Id, ImeEvent, Layout, PointerButton, Pos2,
    Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, Role, pos2, vec2,
};

use crate::app::action::Action;
use crate::app::command::Command;
use crate::settings::Settings;
use crate::terminal::input::{encode_key, encode_paste};
use crate::terminal::palette::TerminalPalette;
use crate::terminal::session::{GridSize, TerminalRequest, TerminalSession};
use crate::theme::ColorTheme;
use crate::ui::editor::TextMetrics;
use crate::ui::widgets::icon_button;
use crate::ui::{fonts, icons, style};

const PADDING: f32 = 10.0;

/// The terminals in the panel.
#[derive(Default)]
pub struct TerminalPanel {
    sessions: Vec<TerminalSession>,
    active: usize,
    wants_focus: bool,
}

impl TerminalPanel {
    pub fn focus_id() -> Id {
        Id::unique("terminal")
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn request_focus(&mut self) {
        self.wants_focus = true;
    }

    pub fn open(&mut self, context: &eframe::egui::Context, shell: &str, folder: Option<&Path>) -> anyhow::Result<()> {
        let context = context.clone();
        let session = TerminalSession::start(shell, folder, move || context.request_repaint())?;
        self.sessions.push(session);
        self.active = self.sessions.len() - 1;
        self.wants_focus = true;
        Ok(())
    }

    pub fn close_active(&mut self) {
        if self.active < self.sessions.len() {
            self.close(self.active);
        }
    }

    pub fn clear_active(&self) {
        if let Some(session) = self.sessions.get(self.active) {
            session.clear();
        }
    }

    fn close(&mut self, index: usize) {
        self.sessions.remove(index);
        if self.active > index || self.active >= self.sessions.len() {
            self.active = self.active.saturating_sub(1);
        }
    }

    /// Handles output of all terminals, also of hidden ones.
    /// Returns whether the last terminal has just closed.
    pub fn poll(&mut self, context: &eframe::egui::Context) -> bool {
        let mut closed = Vec::new();
        for (index, session) in self.sessions.iter_mut().enumerate() {
            for request in session.poll() {
                match request {
                    TerminalRequest::CopyToClipboard(text) => context.copy_text(text),
                    TerminalRequest::Closed => closed.push(index),
                }
            }
        }
        closed.dedup();
        for index in closed.iter().rev() {
            self.close(*index);
        }
        !closed.is_empty() && self.sessions.is_empty()
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, settings: &Settings, actions: &mut Vec<Action>) {
        let rect = ui.available_rect_before_wrap();
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), style::PANEL_HEADER_HEIGHT));
        self.show_header(ui, theme, header, actions);
        let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
        let wants_focus = std::mem::take(&mut self.wants_focus);
        if let Some(session) = self.sessions.get_mut(self.active) {
            show_session(ui, theme, settings, session, body, wants_focus);
        }
    }

    fn show_header(&mut self, ui: &mut Ui, theme: &ColorTheme, rect: Rect, actions: &mut Vec<Action>) {
        let mut left = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        left.spacing_mut().item_spacing.x = 0.0;
        left.add_space(4.0);
        let mut closed = None;
        for index in 0..self.sessions.len() {
            let is_active = index == self.active;
            let title = self.sessions[index].label().to_owned();
            let color = if is_active {
                theme.color("panelTitle.activeForeground")
            } else {
                theme.color("panelTitle.inactiveForeground")
            };
            let galley = left
                .painter()
                .layout_no_wrap(title.clone(), fonts::interface(12.5), color);
            let size = vec2(galley.size().x + 42.0, style::PANEL_HEADER_HEIGHT);
            let (tab, response) = left.allocate_exact_size(size, Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_active, &title));
            let painter = left.painter();
            crate::ui::widgets::paint_icon(painter, pos2(tab.left() + 16.0, tab.center().y), icons::TERMINAL, 14.0, color);
            painter.galley(pos2(tab.left() + 28.0, tab.center().y - galley.size().y / 2.0), galley, color);
            if is_active {
                let line = Stroke::new(1.0, theme.color("panelTitle.activeBorder"));
                painter.hline(tab.x_range().shrink(8.0), tab.bottom() - 2.0, line);
            }
            if response.clicked() {
                self.active = index;
                self.wants_focus = true;
            }
            if response.clicked_by(PointerButton::Middle) {
                closed = Some(index);
            }
            if let Some(program) = self.sessions[index].program_title() {
                response.on_hover_text(program);
            }
        }
        if let Some(index) = closed {
            self.close(index);
        }

        let mut right = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
        right.spacing_mut().item_spacing.x = 2.0;
        right.add_space(8.0);
        for (icon, label, command) in [
            (icons::CLOSE, "Hide Panel", Command::TogglePanel),
            (icons::TRASH, "Kill Terminal", Command::CloseTerminal),
            (icons::ADD, "New Terminal", Command::NewTerminal),
        ] {
            if icon_button(&mut right, theme, icon, label).clicked() {
                actions.push(Action::Run(command));
            }
        }
    }
}

fn show_session(ui: &mut Ui, theme: &ColorTheme, settings: &Settings, session: &mut TerminalSession, rect: Rect, wants_focus: bool) {
    let metrics = TextMetrics::new(ui, settings.terminal_font_size);
    let area = Rect::from_min_max(rect.min + vec2(PADDING, 4.0), rect.max - vec2(PADDING, 4.0));
    if area.width() < metrics.char_width * 2.0 || area.height() < metrics.line_height {
        return;
    }
    session.resize(GridSize {
        columns: (area.width() / metrics.char_width) as usize,
        rows: (area.height() / metrics.line_height) as usize,
        cell_width: metrics.char_width,
        cell_height: metrics.line_height,
    });
    let id = TerminalPanel::focus_id();
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, "Terminal"));
    if wants_focus || response.is_pointer_button_down_on() {
        response.request_focus();
    }
    if response.hovered() {
        ui.set_cursor_icon(CursorIcon::Text);
    }
    if response.contains_pointer() {
        handle_wheel(ui, id, session, metrics);
    }
    handle_selection(ui, &response, session, area, metrics);
    if response.has_focus() {
        handle_keyboard(ui, id, session);
    }
    response.context_menu(|ui| {
        let selected = session.selected_text();
        if ui.add_enabled(selected.is_some(), eframe::egui::Button::new("Copy")).clicked() {
            ui.copy_text(selected.unwrap_or_default());
            ui.close();
        }
        if ui.button("Paste").clicked() {
            ui.memory_mut(|memory| memory.request_focus(id));
            ui.send_viewport_cmd(eframe::egui::ViewportCommand::RequestPaste);
            ui.close();
        }
        if ui.button("Clear").clicked() {
            session.clear();
            ui.close();
        }
    });
    let palette = TerminalPalette::from_theme(theme);
    paint(ui, session, area, metrics, &palette, response.has_focus());
}

fn handle_wheel(ui: &Ui, id: Id, session: &TerminalSession, metrics: TextMetrics) {
    let remainder_id = id.with("wheel");
    let delta = ui.input(|input| input.smooth_scroll_delta().y);
    let total = delta + ui.data(|data| data.get_temp::<f32>(remainder_id)).unwrap_or(0.0);
    let lines = (total / metrics.line_height).trunc();
    ui.data_mut(|data| data.insert_temp(remainder_id, total - lines * metrics.line_height));
    if lines != 0.0 {
        session.scroll(lines as i32);
    }
}

fn handle_selection(ui: &Ui, response: &eframe::egui::Response, session: &TerminalSession, area: Rect, metrics: TextMetrics) {
    let Some(position) = response.interact_pointer_pos() else {
        return;
    };
    let (point, side) = cell_at(session, area, metrics, position);
    if ui.input(|input| input.pointer.primary_pressed()) {
        session.start_selection(point, side, SelectionType::Simple);
    } else if response.triple_clicked() {
        session.start_selection(point, side, SelectionType::Lines);
    } else if response.double_clicked() {
        session.start_selection(point, side, SelectionType::Semantic);
    } else if response.dragged_by(PointerButton::Primary) {
        session.extend_selection(point, side);
    } else if response.clicked() {
        session.clear_selection();
    }
}

fn cell_at(session: &TerminalSession, area: Rect, metrics: TextMetrics, position: Pos2) -> (Point, Side) {
    let relative = position - area.min;
    session.with_term(|term| {
        let column = (relative.x / metrics.char_width).max(0.0);
        let row = (relative.y / metrics.line_height).max(0.0) as usize;
        let row = row.min(term.screen_lines() - 1) as i32;
        let line = Line(row - term.grid().display_offset() as i32);
        let side = if column.fract() < 0.5 { Side::Left } else { Side::Right };
        let column = Column((column as usize).min(term.columns() - 1));
        (Point::new(line, column), side)
    })
}

fn handle_keyboard(ui: &Ui, id: Id, session: &TerminalSession) {
    let filter = EventFilter {
        tab: true,
        horizontal_arrows: true,
        vertical_arrows: true,
        escape: true,
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
    let mode = session.mode();
    for event in ui.input(|input| input.filtered_events(&filter)) {
        let bytes = match event {
            Event::Text(text) | Event::Ime(ImeEvent::Commit(text)) => text.into_bytes(),
            Event::Paste(text) => encode_paste(&text, mode),
            // Ctrl+C copies a selection. Without one it interrupts the program, as usual.
            Event::Copy => match session.selected_text() {
                Some(text) => {
                    ui.copy_text(text);
                    session.clear_selection();
                    continue;
                }
                None => vec![0x03],
            },
            Event::Cut => vec![0x18],
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => match encode_key(key, modifiers, mode) {
                Some(bytes) => bytes,
                None => continue,
            },
            _ => continue,
        };
        session.clear_selection();
        session.write(bytes);
    }
}

/// Neighbouring cells that look the same and are drawn together.
struct Run {
    row: usize,
    column: usize,
    width: usize,
    text: String,
    foreground: Color32,
    background: Color32,
    flags: Flags,
}

fn paint(ui: &Ui, session: &TerminalSession, area: Rect, metrics: TextMetrics, palette: &TerminalPalette, has_focus: bool) {
    let (runs, cursor) = session.with_term(|term| {
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        let mut runs: Vec<Run> = Vec::new();
        for indexed in content.display_iter {
            let cell = indexed.cell;
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let mut foreground = palette.resolve(cell.fg, content.colors);
            let mut background = palette.resolve(cell.bg, content.colors);
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut foreground, &mut background);
            }
            if cell.flags.contains(Flags::HIDDEN) {
                foreground = background;
            }
            if cell.flags.contains(Flags::DIM) {
                foreground = foreground.gamma_multiply(0.66);
            }
            if content.selection.is_some_and(|selection| selection.contains(indexed.point)) {
                background = background.blend(palette.selection.gamma_multiply(2.0));
            }
            let row = (indexed.point.line.0 + offset) as usize;
            let column = indexed.point.column.0;
            let is_wide = cell.flags.contains(Flags::WIDE_CHAR);
            let width = if is_wide { 2 } else { 1 };
            let flags = cell.flags & (Flags::ITALIC | Flags::ALL_UNDERLINES | Flags::STRIKEOUT);
            // Characters from fallback fonts may be wider, so they start a run of their own
            // and cannot push the rest of the line out of the grid.
            let stands_alone = is_wide || !cell.c.is_ascii();
            let continued = runs.last_mut().filter(|run| {
                run.row == row
                    && run.column + run.width == column
                    && run.foreground == foreground
                    && run.background == background
                    && run.flags == flags
                    && !stands_alone
                    && run.text.is_ascii()
            });
            match continued {
                Some(run) => {
                    run.text.push(cell.c);
                    run.width += 1;
                }
                None => runs.push(Run {
                    row,
                    column,
                    width,
                    text: cell.c.to_string(),
                    foreground,
                    background,
                    flags,
                }),
            }
        }
        let cursor_row = content.cursor.point.line.0 + offset;
        (runs, (content.cursor.shape, cursor_row, content.cursor.point.column.0))
    });

    let painter = ui.painter_at(area.expand(2.0));
    let cell_rect = |row: usize, column: usize, width: usize| {
        Rect::from_min_size(
            area.min + vec2(column as f32 * metrics.char_width, row as f32 * metrics.line_height),
            vec2(width as f32 * metrics.char_width, metrics.line_height),
        )
    };
    for run in &runs {
        let rect = cell_rect(run.row, run.column, run.width);
        if run.background != palette.background {
            painter.rect_filled(rect, CornerRadius::ZERO, run.background);
        }
    }
    for run in runs.iter().filter(|run| !run.text.trim().is_empty() || !run.flags.is_empty()) {
        let rect = cell_rect(run.row, run.column, run.width);
        let font = if run.flags.contains(Flags::ITALIC) {
            fonts::code_italic(metrics.font_size)
        } else {
            fonts::code(metrics.font_size)
        };
        painter.text(rect.left_center(), Align2::LEFT_CENTER, &run.text, font, run.foreground);
        let line = Stroke::new(1.0, run.foreground);
        if run.flags.intersects(Flags::ALL_UNDERLINES) {
            painter.hline(rect.x_range(), rect.bottom() - 2.0, line);
        }
        if run.flags.contains(Flags::STRIKEOUT) {
            painter.hline(rect.x_range(), rect.center().y, line);
        }
    }

    let (shape, row, column) = cursor;
    if shape == CursorShape::Hidden || row < 0 {
        return;
    }
    let rect = cell_rect(row as usize, column, 1);
    if !has_focus {
        let stroke = Stroke::new(1.0, palette.cursor);
        painter.rect_stroke(rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        return;
    }
    match shape {
        CursorShape::Beam => {
            painter.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, palette.cursor);
        }
        CursorShape::Underline => {
            let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max);
            painter.rect_filled(line, 0.0, palette.cursor);
        }
        _ => {
            painter.rect_filled(rect, 0.0, palette.cursor.gamma_multiply(0.6));
        }
    }
}
