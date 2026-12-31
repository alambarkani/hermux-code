use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Layout, PointerButton, Rect, Response, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, WidgetInfo, Role, pos2, vec2,
};

use super::widgets::{icon_button, paint_icon};
use super::{docking, fonts, icons, style};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::app::keymap::Keymap;
use crate::docking::{TabDropTarget, TabPosition};
use crate::theme::ColorTheme;

const MAX_TITLE_WIDTH: f32 = 220.0;

/// What a tab shows, prepared by the owner of the documents.
pub struct TabLabel {
    pub title: String,
    pub icon: (char, Color32),
    pub uses_file_icon: bool,
    pub tooltip: String,
    pub change: Option<(&'static str, Color32)>,
    pub is_dirty: bool,
    pub is_preview: bool,
    pub path: Option<std::path::PathBuf>,
}

/// The tabs of an editor group.
pub struct TabBar<'a> {
    pub theme: &'a ColorTheme,
    pub keymap: &'a Keymap,
    pub group: usize,
    pub labels: &'a [TabLabel],
    pub active: usize,
    pub is_group_focused: bool,
}

impl TabBar<'_> {
    pub fn show(self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Self { theme, keymap, group, labels, active, .. } = self;
        let size = vec2(ui.available_width(), style::TAB_HEIGHT);
        let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
        let top_corners = CornerRadius { nw: style::CARD_RADIUS, ne: style::CARD_RADIUS, sw: 0, se: 0 };
        ui.painter()
            .rect_filled(bar, top_corners, theme.color("editorGroupHeader.tabsBackground"));

        let buttons = Rect::from_min_max(pos2(bar.right() - 34.0, bar.top()), bar.max);
        let mut right = ui.new_child(UiBuilder::new().max_rect(buttons).layout(Layout::left_to_right(Align::Center)));
        let split_label = keymap.with_label("Split Editor", Command::SplitEditor);
        if icon_button(&mut right, theme, icons::SPLIT, &split_label).clicked() {
            actions.push(Action::FocusGroup(group));
            actions.push(Action::Run(Command::SplitEditor));
        }

        let tabs = Rect::from_min_max(bar.min, pos2(buttons.left(), bar.bottom()));
        let mut left = ui.new_child(UiBuilder::new().max_rect(tabs));
        ScrollArea::horizontal()
            .id_salt(("tabs", group))
            .scroll_bar_visibility(eframe::egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut left, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let mut rects = Vec::with_capacity(labels.len());
                    for (index, label) in labels.iter().enumerate() {
                        let is_active = index == active;
                        let response = self.show_tab(ui, index, actions);
                        if response.clicked() || response.drag_started() {
                            actions.push(Action::ActivateTab { group, tab: index });
                        }
                        if response.double_clicked() {
                            actions.push(Action::PinTab { group, tab: index });
                        }
                        if response.clicked_by(PointerButton::Middle) {
                            actions.push(Action::CloseTab { group, tab: index });
                        }
                        if response.drag_started_by(PointerButton::Primary) {
                            docking::start_dragging(ui, TabPosition { group, tab: index });
                        }
                        let is_new = ui.data_mut(|data| {
                            let id = ui.scope_id().with("last-active-tab");
                            let previous: Option<usize> = data.get_temp(id);
                            if is_active {
                                data.insert_temp(id, index);
                            }
                            is_active && previous != Some(index)
                        });
                        if is_new {
                            response.scroll_to_me(None);
                        }
                        context_menu(&response, group, index, label, actions);
                        rects.push(response.rect);
                    }
                    handle_drop(ui, theme, group, tabs, &rects, labels, actions);
                });
            });
    }

    fn show_tab(&self, ui: &mut Ui, index: usize, actions: &mut Vec<Action>) -> Response {
        let theme = self.theme;
        let label = &self.labels[index];
        let is_active = index == self.active;
        let color = match &label.change {
            Some((_, color)) => *color,
            None if is_active => theme.color("tab.activeForeground"),
            None => theme.color("tab.inactiveForeground"),
        };
        let mut job = LayoutJob::simple_singleline(label.title.clone(), fonts::interface(13.0), color);
        job.sections[0].format.italics = label.is_preview;
        job.wrap = TextWrapping::truncate_at_width(MAX_TITLE_WIDTH);
        let title = ui.painter().layout_job(job);
        let change_width = if label.change.is_some() { 16.0 } else { 0.0 };
        let width = 34.0 + title.size().x + change_width + 32.0;
        let (rect, response) = ui.allocate_exact_size(vec2(width, style::TAB_HEIGHT), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_active, &label.title));

        let painter = ui.painter();
        if is_active {
            painter.rect_filled(rect, CornerRadius::ZERO, theme.color("tab.activeBackground"));
            let color = if self.is_group_focused {
                theme.color("tab.activeBorderTop")
            } else {
                theme.color("tab.unfocusedActiveBorderTop")
            };
            painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, color));
        } else if response.hovered() {
            painter.rect_filled(rect, CornerRadius::ZERO, theme.color("tab.hoverBackground"));
        }
        painter.vline(rect.right(), rect.y_range(), Stroke::new(1.0, theme.color("tab.border")));

        let middle = rect.center().y;
        let (icon, icon_color) = label.icon;
        if label.uses_file_icon {
            let position = pos2(rect.left() + 18.0, middle);
            painter.text(position, Align2::CENTER_CENTER, icon, fonts::file_icon(20.0), icon_color);
        } else {
            paint_icon(painter, pos2(rect.left() + 18.0, middle), icon, 16.0, icon_color);
        }
        let title_left = rect.left() + 32.0;
        let title_width = title.size().x;
        painter.galley(pos2(title_left, middle - title.size().y / 2.0), title, color);
        if let Some((letter, color)) = label.change {
            let position = pos2(title_left + title_width + 11.0, middle);
            painter.text(position, Align2::CENTER_CENTER, letter, fonts::interface(11.0), color);
        }

        let close_rect = Rect::from_center_size(pos2(rect.right() - 16.0, middle), vec2(20.0, 20.0));
        let close_response = ui
            .interact(close_rect, response.id.with("close"), Sense::click())
            .on_hover_text(self.keymap.with_label("Close", Command::CloseEditor));
        close_response.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, format!("Close {}", label.title))
        });
        let is_hovered = response.contains_pointer();
        if close_response.hovered() {
            ui.painter()
                .rect_filled(close_rect, CornerRadius::same(4), theme.color("list.hoverBackground"));
        }
        let icon = if label.is_dirty && !close_response.hovered() {
            Some(icons::CIRCLE_FILLED)
        } else if is_active || is_hovered {
            Some(icons::CLOSE)
        } else {
            None
        };
        if let Some(icon) = icon {
            paint_icon(ui.painter(), close_rect.center(), icon, 14.0, theme.color("foreground"));
        }
        if close_response.clicked() {
            actions.push(Action::CloseTab { group: self.group, tab: index });
        }
        response.on_hover_text(&label.tooltip)
    }
}

/// Marks the place between two tabs where a dragged tab would go.
fn handle_drop(
    ui: &Ui,
    theme: &ColorTheme,
    group: usize,
    bar: Rect,
    tabs: &[Rect],
    labels: &[TabLabel],
    actions: &mut Vec<Action>,
) {
    let Some(dragged) = docking::dragged::<TabPosition>(ui) else {
        return;
    };
    let from = dragged.item;
    if let Some(label) = labels.get(from.tab).filter(|_| from.group == group) {
        docking::show_drag_label(ui, theme, dragged.pointer, &label.title);
    }
    if !bar.contains(dragged.pointer) {
        return;
    }
    let slot = tabs.iter().filter(|tab| tab.center().x < dragged.pointer.x).count();
    let stays_in_place = from.group == group && (slot == from.tab || slot == from.tab + 1);
    if stays_in_place {
        return;
    }
    let edge = tabs.get(slot).map(Rect::left).or_else(|| tabs.last().map(Rect::right));
    if let Some(x) = edge {
        let marker = Stroke::new(2.0, theme.color("focusBorder"));
        ui.painter().vline(x.max(bar.left() + 1.0), bar.y_range(), marker);
    }
    if dragged.is_dropped {
        let target = TabDropTarget::TabBar { group, slot };
        actions.push(Action::DockTab { from, target });
    }
}

fn context_menu(response: &Response, group: usize, tab: usize, label: &TabLabel, actions: &mut Vec<Action>) {
    response.context_menu(|ui| {
        let mut entry = |ui: &mut Ui, text: &str, action: Action| {
            if ui.button(text).clicked() {
                actions.push(action);
                ui.close();
            }
        };
        entry(ui, "Close", Action::CloseTab { group, tab });
        entry(ui, "Close Others", Action::CloseOtherTabs { group, tab });
        if label.is_preview {
            entry(ui, "Keep Open", Action::PinTab { group, tab });
        }
        if let Some(path) = &label.path {
            ui.separator();
            entry(ui, "Copy Path", Action::CopyText(path.display().to_string()));
            entry(ui, "Reveal in Explorer View", Action::RevealInExplorer(path.clone()));
            entry(ui, "Reveal in File Explorer", Action::RevealInFileManager(path.clone()));
        }
    });
}
