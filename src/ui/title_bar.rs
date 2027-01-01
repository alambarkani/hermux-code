use eframe::egui::viewport::ResizeDirection;
use eframe::egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, Id, Layout, MenuBar, Rect, RichText,
    Sense, Stroke, StrokeKind, TextStyle, TextureHandle, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2,
};

use super::widgets::{icon_button, paint_icon};
use super::{fonts, icons, style};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::app::keymap::Keymap;
use crate::theme::ColorTheme;

const WINDOW_BUTTON_WIDTH: f32 = 46.0;
const MENU_PADDING: Vec2 = vec2(8.0, 3.0);
const RESIZE_BORDER: f32 = 5.0;
/// The menus and the command centre share the bar, so the centre hides in narrow windows.
const MIN_COMMAND_CENTER_WIDTH: f32 = 120.0;

type Menu = (&'static str, &'static [&'static [Command]]);

const MENUS: &[Menu] = &[
    (
        "File",
        &[
            &[Command::NewFile],
            &[Command::OpenFile, Command::OpenFolder, Command::OpenRecent],
            &[Command::Save, Command::SaveAs, Command::SaveAll],
            &[Command::OpenSettings, Command::OpenShortcuts, Command::SelectTheme],
            &[Command::OpenExtensionsFolder, Command::ReloadExtensions],
            &[Command::RevertFile, Command::CloseEditor, Command::CloseFolder],
            &[Command::ManageFolderTrust],
            &[Command::Exit],
        ],
    ),
    (
        "Edit",
        &[
            &[Command::Undo, Command::Redo],
            &[Command::Cut, Command::Copy, Command::Paste],
            &[Command::Find, Command::Replace],
            &[Command::FindInFiles, Command::ReplaceInFiles],
            &[Command::ShowSuggestions, Command::ShowParameters, Command::ShowExplanation],
            &[Command::ShowQuickFixes, Command::RenameSymbol, Command::FormatDocument, Command::ToggleLineComment],
        ],
    ),
    (
        "Selection",
        &[
            &[Command::SelectAll, Command::SelectLine],
            &[Command::DuplicateLines, Command::MoveLinesUp, Command::MoveLinesDown, Command::DeleteLines],
            &[Command::AddCursorAbove, Command::AddCursorBelow],
            &[Command::SelectNextOccurrence, Command::SelectAllOccurrences],
        ],
    ),
    (
        "View",
        &[
            &[Command::CommandPalette],
            &[Command::ShowExplorer, Command::FindInFiles, Command::ShowSourceControl, Command::ShowExtensions],
            &[Command::ToggleSidebar, Command::TogglePanel],
            &[Command::SplitEditor, Command::SplitEditorDown],
            &[Command::ToggleWordWrap, Command::ToggleMinimap, Command::ToggleBreadcrumbs],
            &[Command::ToggleFullScreen, Command::ZoomIn, Command::ZoomOut, Command::ResetZoom],
        ],
    ),
    (
        "Go",
        &[
            &[Command::GoBack, Command::GoForward],
            &[Command::QuickOpen, Command::GoToSymbol, Command::GoToDefinition, Command::FindReferences, Command::GoToLine, Command::GoToBracket],
            &[Command::ShowProblems, Command::GoToNextProblem, Command::GoToPreviousProblem],
            &[Command::NextEditor, Command::PreviousEditor],
        ],
    ),
    (
        "Terminal",
        &[&[Command::NewTerminal, Command::ToggleTerminal], &[Command::ClearTerminal, Command::CloseTerminal]],
    ),
    ("Help", &[&[Command::CommandPalette], &[Command::CheckForUpdates, Command::ShowReleaseNotes, Command::OpenCrashLog], &[Command::ShowThirdPartyNotices, Command::ShowAbout]]),
];

pub struct TitleBar<'a> {
    pub theme: &'a ColorTheme,
    pub keymap: &'a Keymap,
    pub logo: &'a TextureHandle,
    pub workspace_name: &'a str,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

impl TitleBar<'_> {
    pub fn show(self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let rect = ui.max_rect();
        handle_window_drag(ui, rect);
        let Self { theme, keymap, .. } = self;
        let row = |ui: &mut Ui, layout| {
            ui.new_child(UiBuilder::new().max_rect(rect).layout(layout))
        };

        let mut left = row(ui, Layout::left_to_right(Align::Center));
        left.add_space(10.0);
        let (logo, _) = left.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        let whole_image = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        left.painter().image(self.logo.id(), logo, whole_image, Color32::WHITE);
        left.add_space(4.0);
        show_menus(&mut left, theme, keymap, actions);
        left.add_space(8.0);
        for (icon, command, is_enabled) in [
            (icons::ARROW_LEFT, Command::GoBack, self.can_go_back),
            (icons::ARROW_RIGHT, Command::GoForward, self.can_go_forward),
        ] {
            left.add_enabled_ui(is_enabled, |ui| command_button(ui, theme, keymap, icon, command, actions));
        }

        let mut right = row(ui, Layout::right_to_left(Align::Center));
        right.spacing_mut().item_spacing.x = 0.0;
        show_window_buttons(&mut right, theme);
        right.add_space(8.0);
        right.spacing_mut().item_spacing.x = 4.0;
        for (icon, command) in [
            (icons::LAYOUT_PANEL, Command::TogglePanel),
            (icons::LAYOUT_SIDEBAR, Command::ToggleSidebar),
        ] {
            command_button(&mut right, theme, keymap, icon, command, actions);
        }
        let free = left.min_rect().right() + 12.0..=right.min_rect().left() - 12.0;
        let tooltip = keymap.with_label("Go to File", Command::QuickOpen);
        if show_command_center(ui, rect, free, self.workspace_name, theme, &tooltip) {
            actions.push(Action::Run(Command::QuickOpen));
        }
    }
}

fn command_button(
    ui: &mut Ui,
    theme: &ColorTheme,
    keymap: &Keymap,
    icon: char,
    command: Command,
    actions: &mut Vec<Action>,
) {
    if icon_button(ui, theme, icon, &keymap.with_label(command.menu_label(), command)).clicked() {
        actions.push(Action::Run(command));
    }
}

fn show_menus(ui: &mut Ui, theme: &ColorTheme, keymap: &Keymap, actions: &mut Vec<Action>) {
    // A menu bar takes all the width it can get, which would leave none for what follows it.
    let mut area = ui.available_rect_before_wrap();
    area.set_width(menus_width(ui));
    let mut bar = ui.new_child(UiBuilder::new().max_rect(area));
    ui.advance_cursor_after_rect(area);
    MenuBar::new().ui(&mut bar, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().button_padding = MENU_PADDING;
        for (name, sections) in MENUS {
            let title = RichText::new(*name).color(theme.color("titleBar.activeForeground"));
            ui.menu_button(title, |ui| {
                ui.set_min_width(260.0);
                for (index, commands) in sections.iter().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    for command in *commands {
                        command_menu_item(ui, keymap, *command, actions);
                    }
                }
            });
        }
    });
}

fn menus_width(ui: &Ui) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    let title_width = |name: &str| {
        let galley = ui.painter().layout_no_wrap(name.to_owned(), font.clone(), Color32::WHITE);
        galley.size().x + 2.0 * MENU_PADDING.x
    };
    MENUS.iter().map(|(name, _)| title_width(name)).sum()
}

/// A menu entry with the command's shortcut on the right.
pub fn command_menu_item(ui: &mut Ui, keymap: &Keymap, command: Command, actions: &mut Vec<Action>) {
    let mut button = Button::new(command.menu_label());
    if let Some(shortcut) = keymap.label(command) {
        button = button.shortcut_text(shortcut);
    }
    if ui.add(button).clicked() {
        actions.push(Action::Run(command));
        ui.close();
    }
}

/// Returns whether it was clicked.
fn show_command_center(
    ui: &mut Ui,
    bar: Rect,
    free: std::ops::RangeInclusive<f32>,
    name: &str,
    theme: &ColorTheme,
    tooltip: &str,
) -> bool {
    let (free_left, free_right) = (*free.start(), *free.end());
    let width = 550.0_f32.min(free_right - free_left);
    if width < MIN_COMMAND_CENTER_WIDTH {
        return false;
    }
    let left = (bar.center().x - width / 2.0).clamp(free_left, free_right - width);
    let rect = Rect::from_min_size(pos2(left, bar.center().y - 12.0), vec2(width, 24.0));
    let response = ui
        .interact(rect, Id::unique("command-center"), Sense::click())
        .on_hover_text(tooltip);
    let is_hovered = response.hovered();
    let border = if is_hovered {
        theme.color("commandCenter.activeBorder")
    } else {
        theme.color("commandCenter.border")
    };
    let fill = if is_hovered {
        theme.color("commandCenter.activeBackground")
    } else {
        theme.color("commandCenter.background")
    };
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    let color = theme.color("commandCenter.foreground");
    let galley = painter.layout_no_wrap(name.to_owned(), fonts::interface(12.5), color);
    let start = rect.center().x - (galley.size().x + 20.0) / 2.0;
    paint_icon(painter, pos2(start + 7.0, rect.center().y), icons::SEARCH, 14.0, color);
    painter.galley(pos2(start + 20.0, rect.center().y - galley.size().y / 2.0), galley, color);
    response.clicked()
}

fn is_maximized(ui: &Ui) -> bool {
    ui.input(|input| input.viewport().maximized.unwrap_or(false))
}

fn handle_window_drag(ui: &mut Ui, rect: Rect) {
    let response = ui.interact(rect, Id::unique("title-bar"), Sense::click_and_drag());
    if response.double_clicked() {
        let maximized = is_maximized(ui);
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if response.drag_started_by(eframe::egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn show_window_buttons(ui: &mut Ui, theme: &ColorTheme) {
    let maximized = is_maximized(ui);
    let close_hover = Color32::from_rgb(0xC4, 0x2B, 0x1C);
    let quiet_hover = theme.color("list.hoverBackground");
    let (toggle_icon, toggle_label) = if maximized {
        (icons::WINDOW_RESTORE, "Restore")
    } else {
        (icons::WINDOW_MAXIMIZE, "Maximize")
    };
    let buttons = [
        (icons::WINDOW_CLOSE, "Close", close_hover, ViewportCommand::Close),
        (toggle_icon, toggle_label, quiet_hover, ViewportCommand::Maximized(!maximized)),
        (icons::WINDOW_MINIMIZE, "Minimize", quiet_hover, ViewportCommand::Minimized(true)),
    ];
    for (icon, label, hover, command) in buttons {
        let size = vec2(WINDOW_BUTTON_WIDTH, style::TITLE_BAR_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, label)
        });
        if response.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, hover);
        }
        let color = if response.hovered() && label == "Close" {
            Color32::WHITE
        } else {
            theme.color("foreground")
        };
        paint_icon(ui.painter(), rect.center(), icon, 16.0, color);
        if response.clicked() {
            ui.ctx().send_viewport_cmd(command);
        }
    }
}

/// Lets the borderless window be resized by its edges. Has to run before other input is handled.
pub fn handle_window_resize(ui: &mut Ui) {
    let is_fullscreen = ui.input(|input| input.viewport().fullscreen.unwrap_or(false));
    if is_maximized(ui) || is_fullscreen {
        return;
    }
    let rect = ui.ctx().viewport_rect();
    let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    let west = pointer.x < rect.left() + RESIZE_BORDER;
    let east = pointer.x > rect.right() - RESIZE_BORDER;
    let north = pointer.y < rect.top() + RESIZE_BORDER;
    let south = pointer.y > rect.bottom() - RESIZE_BORDER;
    let (direction, cursor) = match (north, south, west, east) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (true, _, _, true) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (_, true, true, _) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (ResizeDirection::North, CursorIcon::ResizeNorth),
        (_, true, ..) => (ResizeDirection::South, CursorIcon::ResizeSouth),
        (_, _, true, _) => (ResizeDirection::West, CursorIcon::ResizeWest),
        (_, _, _, true) => (ResizeDirection::East, CursorIcon::ResizeEast),
        _ => return,
    };
    ui.set_cursor_icon(cursor);
    if ui.input(|input| input.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

/// Text centred in an area, used by empty panels.
pub fn centered_hint(ui: &Ui, text: &str, theme: &ColorTheme) {
    ui.painter().text(
        ui.max_rect().center(),
        Align2::CENTER_CENTER,
        text,
        fonts::interface(13.0),
        theme.color("descriptionForeground"),
    );
}
