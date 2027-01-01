use std::path::Path;

use eframe::egui::{CentralPanel, Frame, Margin, Panel, Rect, Ui, UiBuilder, Vec2, vec2};

use super::HermuxApp;
use super::action::Action;
use super::code_assist::ShownEditor;
use super::buffer_store::BufferStore;
use super::command::Command;
use super::editor_groups::{EditorGroup, Tab, TabContent};
use super::keymap::Keymap;
use crate::docking::{Axis, DockPanel, Edge};
use crate::editor::text_decoding::Decoding;
use crate::git::GitRepository;
use crate::theme::ColorTheme;
use crate::language::problems::Severity;
use crate::ui::activity_bar::{self, SideView};
use crate::ui::diff_view::change_color;
use crate::ui::extension_page::ExtensionContext;
use crate::ui::quick_input::{QuickInputContext, QuickInputResult};
use crate::ui::status_bar::StatusBar;
use crate::ui::tab_bar::{TabBar, TabLabel};
use crate::ui::title_bar::{self, TitleBar, command_menu_item};
use crate::ui::{breadcrumbs, docking, editor, icons, settings_page, style, welcome};
use crate::workspace::relative_label;

impl HermuxApp {
    pub(super) fn show_window(&mut self, ui: &mut Ui) {
        // Panels do not fill the margins around their cards.
        let window_color = self.theme.color("titleBar.activeBackground");
        ui.painter().rect_filled(ui.max_rect(), 0.0, window_color);
        let background = Frame::new().fill(window_color);
        Panel::top("title-bar")
            .exact_size(style::TITLE_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(background)
            .show(ui, |ui| self.show_title_bar(ui));
        Panel::bottom("status-bar")
            .exact_size(style::STATUS_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(background)
            .show(ui, |ui| self.show_status_bar(ui));
        let dock_area = ui.available_rect_before_wrap();
        let mut side_bar_area = self.show_activity_bar(ui, background);
        if self.is_sidebar_visible {
            side_bar_area |= self.show_side_bar_card(ui);
        }
        // The icons have enough space around them, so only cards need a gap to the window's edge.
        let margin = match self.panel_placement.edge(DockPanel::SideBar) {
            Edge::Right => Margin { left: style::CARD_GAP, ..Margin::ZERO },
            _ => Margin { right: style::CARD_GAP, ..Margin::ZERO },
        };
        let mut terminal_area = None;
        CentralPanel::no_frame()
            .frame(background.inner_margin(margin))
            .show(ui, |ui| {
                if self.is_panel_visible {
                    terminal_area = Some(self.show_terminal_card(ui));
                }
                CentralPanel::no_frame().show(ui, |ui| self.show_groups(ui));
            });
        let panel_area = |panel| match panel {
            DockPanel::SideBar => Some(side_bar_area),
            DockPanel::Terminal => terminal_area,
        };
        docking::handle_panel_drop(ui, &self.theme, dock_area, panel_area, &mut self.actions);
        title_bar::handle_window_resize(ui);
    }

    /// The icons are always on the outer side of the side bar. Returns their area.
    fn show_activity_bar(&mut self, ui: &mut Ui, background: Frame) -> Rect {
        let edge = self.panel_placement.edge(DockPanel::SideBar);
        let panel = if edge == Edge::Right { Panel::right("activity-bar") } else { Panel::left("activity-bar") };
        panel
            .exact_size(style::ACTIVITY_BAR_WIDTH)
            .show_separator_line(false)
            .frame(background)
            .show(ui, |ui| {
                docking::panel_handle(ui, DockPanel::SideBar, edge, ui.max_rect(), &mut self.actions);
                let active = self.is_sidebar_visible.then_some(self.side_view);
                let repository = self.folder.as_ref().map(|folder| &folder.repository);
                let changes = repository
                    .and_then(GitRepository::status)
                    .map_or(0, |status| status.change_count());
                let has_references = self.references.is_in_use();
                activity_bar::show(ui, &self.theme, &self.keymap, active, changes, has_references, &mut self.actions);
            })
            .response
            .rect
    }

    /// Returns the area of the side bar.
    fn show_side_bar_card(&mut self, ui: &mut Ui) -> Rect {
        let edge = self.panel_placement.edge(DockPanel::SideBar);
        let gap = style::CARD_GAP;
        let (panel, margin) = match edge {
            Edge::Right => (Panel::right("side-bar"), Margin { left: gap, ..Margin::ZERO }),
            _ => (Panel::left("side-bar"), Margin { right: gap, ..Margin::ZERO }),
        };
        let card = style::card(&self.theme, self.theme.color("sideBar.background"));
        panel
            .default_size(290.0)
            .size_range(180.0..=700.0)
            .resizable(true)
            .show_separator_line(false)
            .frame(card.outer_margin(margin))
            .show(ui, |ui| {
                docking::panel_handle(ui, DockPanel::SideBar, edge, header_area(ui), &mut self.actions);
                self.show_side_bar(ui);
            })
            .response
            .rect
    }

    /// Returns the area of the terminals.
    fn show_terminal_card(&mut self, ui: &mut Ui) -> Rect {
        let edge = self.panel_placement.edge(DockPanel::Terminal);
        let gap = style::CARD_GAP;
        // Widths and heights are remembered separately.
        let (panel, margin) = match edge {
            Edge::Left => (Panel::left("terminal-column"), Margin { right: gap, ..Margin::ZERO }),
            Edge::Right => (Panel::right("terminal-column"), Margin { left: gap, ..Margin::ZERO }),
            Edge::Top => (Panel::top("terminal-panel"), Margin { bottom: gap, ..Margin::ZERO }),
            Edge::Bottom => (Panel::bottom("terminal-panel"), Margin { top: gap, ..Margin::ZERO }),
        };
        let (default_size, min_size, max_size) = match edge.axis() {
            Axis::Horizontal => (420.0, 220.0, ui.available_width() - 200.0),
            Axis::Vertical => (260.0, 90.0, ui.available_height() - 120.0),
        };
        let card = style::card(&self.theme, self.theme.color("terminal.background"));
        panel
            .default_size(default_size)
            .min_size(min_size)
            .max_size(max_size.max(min_size))
            .resizable(true)
            .show_separator_line(false)
            .frame(card.outer_margin(margin))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                docking::panel_handle(ui, DockPanel::Terminal, edge, header_area(ui), &mut self.actions);
                self.terminals.show(ui, &self.theme, &self.settings, &mut self.actions);
            })
            .response
            .rect
    }

    fn show_title_bar(&mut self, ui: &mut Ui) {
        let name = self.workspace_name();
        TitleBar {
            theme: &self.theme,
            keymap: &self.keymap,
            logo: &self.logo,
            workspace_name: &name,
            can_go_back: self.history.can_go_back(),
            can_go_forward: self.history.can_go_forward(),
        }
        .show(ui, &mut self.actions);
    }

    fn show_status_bar(&mut self, ui: &mut Ui) {
        StatusBar {
            theme: &self.theme,
            repository: self.folder.as_ref().map(|folder| &folder.repository),
            buffer: self.active_buffer_id().and_then(|id| self.buffers.get(id)),
            update: self.updater.state(),
            error_count: self.problems.count(Severity::Error),
            warning_count: self.problems.count(Severity::Warning),
            server_activity: self.server_activities.values().next().map(String::as_str),
            pending_shortcut: self.pending_key.map(|key| key.label()),
        }
        .show(ui, &mut self.actions);
    }

    fn show_side_bar(&mut self, ui: &mut Ui) {
        ui.set_min_size(ui.available_size());
        let (theme, actions) = (&self.theme, &mut self.actions);
        match self.side_view {
            SideView::Explorer => {
                let (tree, repository) = match &mut self.folder {
                    Some(folder) => (Some(&mut folder.tree), Some(&folder.repository)),
                    None => (None, None),
                };
                self.explorer.show(ui, theme, tree, repository, actions);
            }
            SideView::Search => {
                let root = self.folder.as_ref().map(|folder| folder.root.as_path());
                let decoding = Decoding::Detected { fallback: self.settings.fallback_encoding };
                self.search.show(ui, theme, root, decoding, actions);
            }
            SideView::References => self.references.show(ui, theme, actions),
            SideView::SourceControl => {
                let repository = self.folder.as_ref().map(|folder| &folder.repository);
                self.source_control.show(ui, theme, &self.keymap, repository, actions);
            }
            SideView::Extensions => {
                self.marketplace.load_if_outdated();
                let shown = self.groups.active_tab().and_then(Tab::extension_id);
                self.extensions_panel.show(ui, theme, &self.extensions, &self.marketplace, shown, actions);
            }
        }
    }

    fn show_groups(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let arrangement = self.groups.layout.arrange(area, f32::from(style::CARD_GAP));
        for (index, rect) in arrangement.groups.iter().enumerate() {
            let mut group_ui = ui.new_child(UiBuilder::new().id_salt(("group", index)).max_rect(*rect));
            group_ui.shrink_clip_rect(*rect);
            style::card(&self.theme, self.theme.color("editor.background")).show(&mut group_ui, |ui| {
                ui.set_min_size((rect.size() - vec2(2.0, 2.0)).max(Vec2::ZERO));
                self.show_group(ui, index);
            });
        }
        for (index, (group, rect)) in self.groups.iter().zip(&arrangement.groups).enumerate() {
            docking::handle_tab_drop(ui, &self.theme, index, group.tabs.len(), *rect, &mut self.actions);
        }
        docking::show_dividers(ui, &self.theme, &arrangement.dividers, &mut self.groups.layout);
    }

    fn show_group(&mut self, ui: &mut Ui, index: usize) {
        let is_focused = index == self.groups.active_index();
        let shown_tab = self.groups.iter().nth(index).and_then(|group| group.active_tab());
        let shown_buffer = shown_tab.and_then(Tab::buffer_id).and_then(|id| self.buffers.get(id));
        let has_definitions = shown_buffer.is_some_and(|buffer| self.language_server_for(buffer).is_some());
        let root = self.folder.as_ref().map(|folder| folder.root.clone());
        let repository = self.folder.as_ref().map(|folder| &folder.repository);
        let Some(group) = self.groups.iter_mut().nth(index) else {
            return;
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        if group.tabs.is_empty() {
            let recent = &self.session.recent_folders;
            welcome::show(ui, &self.theme, &self.keymap, &self.logo, root.is_some(), recent, &mut self.actions);
            return;
        }
        let labels = tab_labels(group, &self.buffers, repository, root.as_deref(), &self.theme);
        TabBar {
            theme: &self.theme,
            keymap: &self.keymap,
            group: index,
            labels: &labels,
            active: group.active,
            is_group_focused: is_focused,
        }
        .show(ui, &mut self.actions);

        let Some(tab) = group.active_tab_mut() else {
            return;
        };
        let id = editor::editor_id(index);
        match &mut tab.content {
            TabContent::Settings => settings_page::show(ui, &self.theme, &self.settings, &mut self.actions),
            TabContent::Shortcuts(page) => {
                page.show(ui, &self.theme, &self.keymap, self.shortcut_recording.as_ref(), &mut self.actions);
            }
            TabContent::Extension(page) => {
                let context = ExtensionContext {
                    installed: &self.extensions,
                    marketplace: &self.marketplace,
                    settings: &self.extension_settings,
                };
                page.show(ui, &self.theme, &context, &mut self.actions);
            }
            TabContent::Diff(diff) => diff.show(ui, id, &self.settings, &self.theme),
            TabContent::Buffer(buffer_id) => {
                let Some(buffer) = self.buffers.get_mut(*buffer_id) else {
                    return;
                };
                if self.settings.breadcrumbs {
                    breadcrumbs::show(ui, &self.theme, root.as_deref(), buffer, &mut self.actions);
                }
                if buffer.has_disk_conflict {
                    show_conflict_bar(ui, *buffer_id, &mut self.actions);
                }
                tab.view.has_definitions = has_definitions;
                let shown = editor::show(ui, id, buffer, &mut tab.view, &self.settings, &self.theme);
                if shown.has_focus && !is_focused {
                    self.actions.push(Action::FocusGroup(index));
                }
                if shown.is_definition_wanted {
                    self.actions.push(Action::Run(Command::GoToDefinition));
                }
                shown.response.context_menu(|ui| show_editor_menu(ui, &self.keymap, &mut self.actions));
                if shown.has_focus || is_focused {
                    self.shown_editor = Some(ShownEditor { buffer: *buffer_id, response: shown });
                }
            }
        }
    }

    pub(super) fn show_overlays(&mut self) {
        if let Some(mut input) = self.quick_input.take() {
            let buffer = self.active_buffer_id().and_then(|id| self.buffers.get(id));
            let source = QuickInputContext {
                keymap: &self.keymap,
                root: self.folder.as_ref().map(|folder| folder.root.as_path()),
                files: self.folder.as_ref().map_or(&[], |folder| folder.index.files().as_slice()),
                symbols: buffer.map_or_else(Vec::new, |buffer| {
                    buffer
                        .highlighter
                        .symbols()
                        .map(|(line, symbol)| (line, symbol.clone()))
                        .collect()
                }),
                line_count: buffer.map(|buffer| buffer.document.line_count()),
            };
            match input.show(&self.context, &self.theme, &source) {
                QuickInputResult::Open => self.quick_input = Some(input),
                QuickInputResult::Dismissed => self.groups.focus_editor(),
                QuickInputResult::Chosen(action) => {
                    self.groups.focus_editor();
                    self.actions.push(action);
                }
            }
        }
        self.update_code_assist();
        self.show_rename_box();
        if let Some(mut dialog) = self.dialog.take() {
            match dialog.show(&self.context, &self.theme) {
                Some(choice) => {
                    self.actions.extend(choice.action);
                    self.groups.focus_editor();
                }
                None => self.dialog = Some(dialog),
            }
        }
        self.notifications.show(&self.context, &self.theme);
    }
}

/// The row at the top of a panel by which it can be dragged.
fn header_area(ui: &Ui) -> Rect {
    let area = ui.available_rect_before_wrap();
    Rect::from_min_size(area.min, vec2(area.width(), style::PANEL_HEADER_HEIGHT))
}

fn tab_labels(
    group: &EditorGroup,
    buffers: &BufferStore,
    repository: Option<&GitRepository>,
    root: Option<&Path>,
    theme: &ColorTheme,
) -> Vec<TabLabel> {
    group
        .tabs
        .iter()
        .map(|tab| match &tab.content {
            TabContent::Settings => TabLabel {
                title: "Settings".to_owned(),
                icon: (icons::SETTINGS, theme.color("icon.foreground")),
                uses_file_icon: false,
                tooltip: "Settings".to_owned(),
                change: None,
                is_dirty: false,
                is_preview: false,
                path: None,
            },
            TabContent::Shortcuts(_) => TabLabel {
                title: "Keyboard Shortcuts".to_owned(),
                icon: (icons::KEYBOARD, theme.color("icon.foreground")),
                uses_file_icon: false,
                tooltip: "Keyboard Shortcuts".to_owned(),
                change: None,
                is_dirty: false,
                is_preview: false,
                path: None,
            },
            TabContent::Extension(page) => TabLabel {
                title: page.name().to_owned(),
                icon: (icons::EXTENSIONS, theme.color("icon.foreground")),
                uses_file_icon: false,
                tooltip: format!("Extension {}", page.name()),
                change: None,
                is_dirty: false,
                is_preview: tab.is_preview,
                path: None,
            },
            TabContent::Diff(diff) => TabLabel {
                icon: icons::file_icon(&diff.path().to_string_lossy(), theme),
                uses_file_icon: true,
                tooltip: relative_label(root, diff.path()),
                change: None,
                is_dirty: false,
                is_preview: false,
                path: Some(diff.path().to_path_buf()),
                title: diff.title(),
            },
            TabContent::Buffer(id) => {
                let document = buffers.get(*id).map(|buffer| &buffer.document);
                let title = document.map_or_else(String::new, |document| document.title());
                let path = document.and_then(|document| document.path());
                let change = path.and_then(|path| repository?.change_of(path));
                TabLabel {
                    icon: icons::file_icon(&title, theme),
                    uses_file_icon: true,
                    tooltip: path.map_or_else(|| title.clone(), |path| path.display().to_string()),
                    change: change.map(|kind| (kind.letter(), change_color(kind, theme))),
                    is_dirty: document.is_some_and(|document| document.is_dirty()),
                    is_preview: tab.is_preview,
                    path: path.map(Path::to_path_buf),
                    title,
                }
            }
        })
        .collect()
}

fn show_conflict_bar(ui: &mut Ui, id: crate::editor::buffer::BufferId, actions: &mut Vec<Action>) {
    Frame::new().inner_margin(Margin::symmetric(12, 4)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("This file changed on disk while you were editing it.");
            if ui.button("Reload from Disk").clicked() {
                actions.push(Action::ReloadBuffer(id));
            }
            if ui.button("Overwrite with My Version").clicked() {
                actions.push(Action::OverwriteFile(id));
            }
        });
    });
}

fn show_editor_menu(ui: &mut Ui, keymap: &Keymap, actions: &mut Vec<Action>) {
    ui.set_min_width(240.0);
    let sections: [&[Command]; 4] = [
        &[Command::Cut, Command::Copy, Command::Paste],
        &[Command::GoToDefinition, Command::FindReferences, Command::ShowExplanation],
        &[Command::ShowQuickFixes, Command::RenameSymbol, Command::FormatDocument, Command::SelectNextOccurrence, Command::ToggleLineComment, Command::GoToSymbol],
        &[Command::GitShowChanges, Command::CommandPalette],
    ];
    for (index, commands) in sections.into_iter().enumerate() {
        if index > 0 {
            ui.separator();
        }
        for command in commands {
            command_menu_item(ui, keymap, *command, actions);
        }
    }
}
