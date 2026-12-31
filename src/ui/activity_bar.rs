use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Layout, Rect, Response, Sense, Ui, WidgetInfo, Role, pos2, vec2,
};

use super::widgets::paint_icon;
use super::{fonts, icons, style};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::app::keymap::Keymap;
use crate::theme::ColorTheme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideView {
    #[default]
    Explorer,
    Search,
    References,
    SourceControl,
    Extensions,
}

/// Draws the icons that switch the side bar. `active` is `None` while the side bar is hidden.
pub fn show(
    ui: &mut Ui,
    theme: &ColorTheme,
    keymap: &Keymap,
    active: Option<SideView>,
    change_count: usize,
    has_references: bool,
    actions: &mut Vec<Action>,
) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let views = [
        (SideView::Explorer, icons::FILES, "Explorer", Command::ShowExplorer, 0),
        (SideView::Search, icons::SEARCH, "Search", Command::FindInFiles, 0),
        (
            SideView::SourceControl,
            icons::SOURCE_CONTROL,
            "Source Control",
            Command::ShowSourceControl,
            change_count,
        ),
        (SideView::Extensions, icons::EXTENSIONS, "Extensions", Command::ShowExtensions, 0),
    ];
    let references = (SideView::References, icons::REFERENCES, "References", Command::ShowReferences, 0);
    for (view, icon, name, command, badge) in views.into_iter().chain(has_references.then_some(references)) {
        let is_active = active == Some(view);
        let response = item(ui, theme, icon, name, is_active, badge);
        if response.on_hover_text(keymap.with_label(name, command)).clicked() {
            actions.push(Action::Run(if is_active { Command::ToggleSidebar } else { command }));
        }
    }
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        for (icon, name, command) in [
            (icons::SETTINGS, "Settings", Command::OpenSettings),
            (icons::COLOR_MODE, "Color Theme", Command::SelectTheme),
        ] {
            let response = item(ui, theme, icon, name, false, 0);
            if response.on_hover_text(keymap.with_label(name, command)).clicked() {
                actions.push(Action::Run(command));
            }
        }
    });
}

fn item(
    ui: &mut Ui,
    theme: &ColorTheme,
    icon: char,
    name: &str,
    is_active: bool,
    badge: usize,
) -> Response {
    let size = vec2(style::ACTIVITY_BAR_WIDTH, 40.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_active, name));
    let painter = ui.painter();
    let tile = rect.shrink2(vec2(6.0, 4.0));
    if is_active {
        painter.rect_filled(tile, CornerRadius::same(5), theme.color("modernActivityBarItem.activeBackground"));
    } else if response.hovered() {
        painter.rect_filled(tile, CornerRadius::same(5), theme.color("modernActivityBarItem.hoverBackground"));
    }
    let color = if is_active || response.hovered() {
        theme.color("activityBar.foreground")
    } else {
        theme.color("activityBar.inactiveForeground")
    };
    paint_icon(painter, rect.center(), icon, 22.0, color);
    if badge > 0 {
        paint_badge(ui, theme, pos2(rect.center().x + 9.0, rect.center().y + 8.0), badge);
    }
    response
}

/// A small pill with a number.
pub fn paint_badge(ui: &Ui, theme: &ColorTheme, center: eframe::egui::Pos2, count: usize) {
    let text = if count > 99 { "99+".to_owned() } else { count.to_string() };
    let galley = ui.painter().layout_no_wrap(text, fonts::semibold(9.5), Color32::PLACEHOLDER);
    let width = (galley.size().x + 8.0).max(16.0);
    let rect = Rect::from_center_size(center, vec2(width, 16.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), theme.color("activityBarBadge.background"));
    let position = Align2::CENTER_CENTER.align_size_within_rect(galley.size(), rect).min;
    ui.painter()
        .galley(position, galley, theme.color("activityBarBadge.foreground"));
}
