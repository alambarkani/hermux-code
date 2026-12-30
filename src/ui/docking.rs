use eframe::egui::{
    CornerRadius, CursorIcon, DragAndDrop, Id, LayerId, Order, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, vec2,
};

use super::{fonts, style};
use crate::app::action::Action;
use crate::docking::{Axis, Divider, DockPanel, Edge, SplitLayout, TabDropTarget, TabPosition};
use crate::theme::ColorTheme;

/// How close to an edge something has to be dropped, as a share of the area.
const EDGE_REACH: f32 = 0.28;
const PANEL_PREVIEW_SHARE: f32 = 0.28;
const DIVIDER_GRAB_MARGIN: f32 = 2.0;

/// The tab or panel that follows the pointer.
pub fn start_dragging<Item: Send + Sync + 'static>(ui: &Ui, item: Item) {
    DragAndDrop::set_payload(ui.ctx(), item);
}

pub struct Dragged<Item> {
    pub item: Item,
    pub pointer: Pos2,
    /// Whether the item is dropped in this frame.
    pub is_dropped: bool,
}

/// What is being dragged, if it is an `Item`.
pub fn dragged<Item: Copy + Send + Sync + 'static>(ui: &Ui) -> Option<Dragged<Item>> {
    let item = *DragAndDrop::payload::<Item>(ui.ctx())?;
    ui.input(|input| {
        Some(Dragged {
            item,
            pointer: input.pointer.latest_pos()?,
            is_dropped: input.pointer.primary_released(),
        })
    })
}

/// Lets a panel be dragged by an area such as its header. Has to run before the area's own widgets,
/// which stay on top.
pub fn panel_handle(ui: &mut Ui, panel: DockPanel, current: Edge, handle: Rect, actions: &mut Vec<Action>) {
    let id = ui.scope_id().with("dock-handle");
    let response = ui.interact(handle, id, Sense::click_and_drag());
    if response.drag_started_by(PointerButton::Primary) {
        start_dragging(ui, panel);
    }
    response.context_menu(|ui| {
        for edge in panel.allowed_edges().iter().filter(|edge| **edge != current) {
            if ui.button(format!("Move {} {}", panel.label(), destination(*edge))).clicked() {
                actions.push(Action::DockPanel { panel, edge: *edge });
                ui.close();
            }
        }
    });
}

fn destination(edge: Edge) -> &'static str {
    match edge {
        Edge::Left => "Left",
        Edge::Right => "Right",
        Edge::Top => "to Top",
        Edge::Bottom => "to Bottom",
    }
}

/// Shows where a dragged panel would go and docks it there when it is dropped.
/// Dropping a panel on its own area leaves it where it is.
pub fn handle_panel_drop(
    ui: &Ui,
    theme: &ColorTheme,
    area: Rect,
    panel_area: impl Fn(DockPanel) -> Option<Rect>,
    actions: &mut Vec<Action>,
) {
    let Some(Dragged { item: panel, pointer, is_dropped }) = dragged::<DockPanel>(ui) else {
        return;
    };
    show_drag_label(ui, theme, pointer, panel.label());
    if panel_area(panel).is_some_and(|rect| rect.contains(pointer)) {
        return;
    }
    let Some(edge) = Edge::nearest(area, pointer, panel.allowed_edges(), EDGE_REACH) else {
        return;
    };
    show_drop_preview(ui, theme, edge.strip(area, PANEL_PREVIEW_SHARE));
    if is_dropped {
        actions.push(Action::DockPanel { panel, edge });
    }
}

/// Handles a tab over the content of a group: near an edge it splits the group, elsewhere it joins it.
/// The tab bar has drop positions of its own.
pub fn handle_tab_drop(
    ui: &Ui,
    theme: &ColorTheme,
    group: usize,
    tab_count: usize,
    area: Rect,
    actions: &mut Vec<Action>,
) {
    let Some(Dragged { item: from, pointer, is_dropped }) = dragged::<TabPosition>(ui) else {
        return;
    };
    let mut content = area;
    content.set_top(area.top() + style::TAB_HEIGHT);
    if !content.contains(pointer) {
        return;
    }
    let is_own_group = from.group == group;
    if is_own_group && tab_count < 2 {
        return;
    }
    let (target, preview) = match Edge::nearest(content, pointer, &Edge::ALL, EDGE_REACH) {
        Some(edge) => (TabDropTarget::NewGroup { beside: group, edge }, edge.strip(content, 0.5)),
        None if is_own_group => return,
        None => (TabDropTarget::Group(group), content),
    };
    show_drop_preview(ui, theme, preview);
    if is_dropped {
        actions.push(Action::DockTab { from, target });
    }
}

/// Lets the spaces between editor groups be dragged to resize the groups.
pub fn show_dividers(ui: &Ui, theme: &ColorTheme, dividers: &[Divider], layout: &mut SplitLayout) {
    for divider in dividers {
        let id = ui.scope_id().with(("divider", &divider.path));
        let response = ui.interact(divider.rect.expand(DIVIDER_GRAB_MARGIN), id, Sense::drag());
        if response.hovered() || response.dragged() {
            ui.set_cursor_icon(match divider.axis {
                Axis::Horizontal => CursorIcon::ResizeHorizontal,
                Axis::Vertical => CursorIcon::ResizeVertical,
            });
            ui.painter()
                .rect_filled(divider.rect.shrink(1.0), CornerRadius::same(1), theme.color("focusBorder"));
        }
        if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.dragged()) {
            layout.move_divider(divider, pointer);
        }
    }
}

fn show_drop_preview(ui: &Ui, theme: &ColorTheme, area: Rect) {
    ui.painter().rect(
        area.shrink(2.0),
        CornerRadius::same(style::CARD_RADIUS),
        theme.color("list.dropBackground"),
        Stroke::new(1.0, theme.color("focusBorder")),
        StrokeKind::Inside,
    );
}

/// Names the dragged item next to the pointer.
pub fn show_drag_label(ui: &Ui, theme: &ColorTheme, pointer: Pos2, text: &str) {
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("drag-label")));
    let color = theme.color("foreground");
    let galley = painter.layout_no_wrap(text.to_owned(), fonts::interface(12.5), color);
    let padding = vec2(8.0, 4.0);
    let size = galley.size() + 2.0 * padding;
    let window = ui.ctx().viewport_rect();
    let position = (pointer + vec2(14.0, 12.0)).min(window.max - size).max(window.min);
    let rect = Rect::from_min_size(position, size);
    painter.rect(
        rect,
        CornerRadius::same(4),
        theme.color("menu.background"),
        Stroke::new(1.0, theme.color("menu.border")),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + padding, galley, color);
}
