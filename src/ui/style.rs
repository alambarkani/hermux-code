use eframe::egui::style::{ScrollStyle, WidgetVisuals};
use eframe::egui::{
    Color32, Context, CornerRadius, Frame, Margin, Stroke, TextStyle, Theme, Vec2, Visuals,
};

use super::fonts;
use crate::theme::ColorTheme;

pub const TITLE_BAR_HEIGHT: f32 = 36.0;
pub const ACTIVITY_BAR_WIDTH: f32 = 44.0;
pub const STATUS_BAR_HEIGHT: f32 = 28.0;
pub const TAB_HEIGHT: f32 = 33.0;
pub const PANEL_HEADER_HEIGHT: f32 = 32.0;
pub const LIST_ROW_HEIGHT: f32 = 22.0;
/// Space between the cards that make up the window.
pub const CARD_GAP: i8 = 4;
pub const CARD_RADIUS: u8 = 6;

/// Applies the theme's colours to every built-in widget.
pub fn apply(context: &Context, theme: &ColorTheme) {
    let base = if theme.is_dark() { Theme::Dark } else { Theme::Light };
    context.set_theme(base);
    context.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, fonts::interface(11.0)),
            (TextStyle::Body, fonts::interface(13.0)),
            (TextStyle::Button, fonts::interface(13.0)),
            (TextStyle::Heading, fonts::semibold(20.0)),
            (TextStyle::Monospace, fonts::code(13.0)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(6.0, 4.0);
        style.spacing.button_padding = Vec2::new(8.0, 3.0);
        style.spacing.menu_margin = Margin::same(4);
        style.spacing.scroll = ScrollStyle {
            bar_width: 10.0,
            floating_width: 4.0,
            foreground_color: true,
            ..ScrollStyle::floating()
        };
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.5;
        style.visuals = visuals(theme);
    });
}

fn visuals(theme: &ColorTheme) -> Visuals {
    let mut visuals = if theme.is_dark() { Visuals::dark() } else { Visuals::light() };
    let foreground = theme.color("foreground");
    let border = theme.color("widget.border");
    let widget = |fill: Color32, stroke: Color32, text: Color32| WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::new(1.0, stroke),
        corner_radius: CornerRadius::same(4),
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    };
    let button = theme.color("button.secondaryBackground");
    let button_hover = theme.color("button.secondaryHoverBackground");
    let button_border = theme.color("button.secondaryBorder");
    visuals.widgets.noninteractive = widget(Color32::TRANSPARENT, border, foreground);
    visuals.widgets.inactive = widget(button, button_border, foreground);
    visuals.widgets.hovered = widget(button_hover, button_border, foreground);
    visuals.widgets.active = widget(button_hover, theme.color("focusBorder"), foreground);
    visuals.widgets.open = widget(button_hover, button_border, foreground);
    visuals.selection.bg_fill = theme.color("editor.findMatchBackground");
    visuals.selection.stroke = Stroke::new(1.0, foreground);
    visuals.text_cursor.stroke = Stroke::new(2.0, theme.color("editorCursor.foreground"));
    visuals.hyperlink_color = theme.color("textLink.foreground");
    visuals.weak_text_color = Some(theme.color("descriptionForeground"));
    visuals.extreme_bg_color = theme.color("input.background");
    visuals.text_edit_bg_color = Some(theme.color("input.background"));
    visuals.error_fg_color = theme.color("errorForeground");
    visuals.warn_fg_color = theme.color("list.warningForeground");
    visuals.panel_fill = theme.color("titleBar.activeBackground");
    visuals.window_fill = theme.color("menu.background");
    visuals.window_stroke = Stroke::new(1.0, theme.color("menu.border"));
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals
}

/// A rounded, bordered area. The window is a row of these on a plain background.
pub fn card(theme: &ColorTheme, fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, theme.color("surface.border")))
        .corner_radius(CornerRadius::same(CARD_RADIUS))
}

pub fn input_frame(theme: &ColorTheme, is_focused: bool) -> Frame {
    let border = if is_focused {
        theme.color("focusBorder")
    } else {
        theme.color("input.border")
    };
    Frame::new()
        .fill(theme.color("input.background"))
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 3))
}
