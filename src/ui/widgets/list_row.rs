use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, TextFormat, Ui, Vec2, WidgetInfo,
    Role, pos2,
};

use super::paint_icon;
use crate::theme::ColorTheme;
use crate::ui::{fonts, style};

const INDENT_WIDTH: f32 = 8.0;
const ICON_COLUMN_WIDTH: f32 = 20.0;

/// One line of a list or tree: optional arrow, icon, label, quiet detail text and a badge.
pub struct ListRow<'a> {
    label: LayoutJob,
    name: String,
    detail: Option<&'a str>,
    icon: Option<(char, FontId, Color32)>,
    arrow: Option<bool>,
    badge: Option<(String, Color32)>,
    depth: usize,
    is_selected: bool,
    actions_width: f32,
}

pub struct RowResponse {
    pub response: Response,
    /// Free space at the right end for buttons that appear on hover.
    pub actions_rect: Rect,
}

impl<'a> ListRow<'a> {
    pub fn new(label: impl Into<String>, color: Color32) -> Self {
        let name = label.into();
        Self::from_job(
            LayoutJob::simple_singleline(name.clone(), fonts::interface(13.0), color),
            name,
        )
    }

    pub fn from_job(label: LayoutJob, name: impl Into<String>) -> Self {
        Self {
            label,
            name: name.into(),
            detail: None,
            icon: None,
            arrow: None,
            badge: None,
            depth: 0,
            is_selected: false,
            actions_width: 0.0,
        }
    }

    pub fn detail(mut self, detail: &'a str) -> Self {
        self.detail = Some(detail);
        self
    }

    pub fn icon(mut self, icon: char, color: Color32) -> Self {
        self.icon = Some((icon, fonts::icon(16.0), color));
        self
    }

    pub fn file_icon(mut self, (icon, color): (char, Color32)) -> Self {
        self.icon = Some((icon, fonts::file_icon(20.0), color));
        self
    }

    pub fn arrow(mut self, is_expanded: bool) -> Self {
        self.arrow = Some(is_expanded);
        self
    }

    pub fn badge(mut self, text: impl Into<String>, color: Color32) -> Self {
        self.badge = Some((text.into(), color));
        self
    }

    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    pub fn selected(mut self, is_selected: bool) -> Self {
        self.is_selected = is_selected;
        self
    }

    /// Reserves room for hover buttons so the text does not run under them.
    pub fn actions(mut self, count: usize) -> Self {
        self.actions_width = count as f32 * 22.0;
        self
    }

    pub fn show(self, ui: &mut Ui, theme: &ColorTheme) -> RowResponse {
        let size = Vec2::new(ui.available_width(), style::LIST_ROW_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(Role::ListBoxOption, true, self.is_selected, &self.name)
        });
        let is_hovered = response.contains_pointer();
        let actions_width = if is_hovered { self.actions_width } else { 0.0 };
        let badge_width = if self.badge.is_some() { 24.0 } else { 4.0 };
        let right = rect.right() - badge_width;
        let actions_rect = Rect::from_min_max(pos2(right - self.actions_width, rect.top()), pos2(right, rect.bottom()));
        if !ui.is_rect_visible(rect) {
            return RowResponse { response, actions_rect };
        }

        let painter = ui.painter_at(rect);
        let highlight = rect.shrink2(Vec2::new(4.0, 0.0));
        if self.is_selected {
            painter.rect_filled(highlight, CornerRadius::same(4), theme.color("list.activeSelectionBackground"));
        } else if is_hovered {
            painter.rect_filled(highlight, CornerRadius::same(4), theme.color("list.hoverBackground"));
        }

        let mut x = rect.left() + 8.0 + self.depth as f32 * INDENT_WIDTH;
        let middle = rect.center().y;
        if let Some(is_expanded) = self.arrow {
            let icon = if is_expanded { crate::ui::icons::CHEVRON_DOWN } else { crate::ui::icons::CHEVRON_RIGHT };
            paint_icon(&painter, pos2(x + 8.0, middle), icon, 16.0, theme.color("icon.foreground"));
            x += ICON_COLUMN_WIDTH;
        }
        if let Some((icon, font, color)) = self.icon {
            painter.text(pos2(x + 8.0, middle), Align2::CENTER_CENTER, icon, font, color);
            x += ICON_COLUMN_WIDTH;
        }
        if let Some((text, color)) = &self.badge {
            let position = pos2(rect.right() - 16.0, middle);
            painter.text(position, Align2::CENTER_CENTER, text, fonts::interface(12.0), *color);
        }

        let text_end = right - actions_width;
        let mut label = self.label;
        label.wrap = TextWrapping::truncate_at_width((text_end - x).max(0.0));
        let galley = painter.layout_job(label);
        let label_width = galley.size().x;
        painter.galley(pos2(x, middle - galley.size().y / 2.0), galley, theme.color("foreground"));
        if let Some(detail) = self.detail {
            let x = x + label_width + 6.0;
            let mut job = LayoutJob::simple_singleline(
                detail.to_owned(),
                fonts::interface(12.0),
                theme.color("descriptionForeground"),
            );
            job.wrap = TextWrapping::truncate_at_width((text_end - x).max(0.0));
            let galley = painter.layout_job(job);
            if text_end - x > 12.0 {
                painter.galley(pos2(x, middle - galley.size().y / 2.0), galley, Color32::PLACEHOLDER);
            }
        }
        RowResponse { response, actions_rect }
    }
}

/// Builds a label where the characters at the given sorted positions stand out.
pub fn highlighted_text(text: &str, positions: &[usize], color: Color32, highlight: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut run = String::new();
    let mut run_is_highlighted = false;
    let mut flush = |run: &mut String, is_highlighted: bool| {
        let (font_id, color) = if is_highlighted {
            (fonts::semibold(13.0), highlight)
        } else {
            (fonts::interface(13.0), color)
        };
        job.append(&std::mem::take(run), 0.0, TextFormat { font_id, color, ..TextFormat::default() });
    };
    for (index, character) in text.chars().enumerate() {
        let is_highlighted = positions.binary_search(&index).is_ok();
        if is_highlighted != run_is_highlighted && !run.is_empty() {
            flush(&mut run, run_is_highlighted);
        }
        run_is_highlighted = is_highlighted;
        run.push(character);
    }
    if !run.is_empty() {
        flush(&mut run, run_is_highlighted);
    }
    job
}
