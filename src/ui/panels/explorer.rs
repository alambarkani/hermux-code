use std::path::{Path, PathBuf};

use eframe::egui::{
    Event, EventFilter, Id, Key, Modifiers, Response, ScrollArea, Sense, Ui, vec2,
};

use super::header;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::git::GitRepository;
use crate::theme::ColorTheme;
use crate::ui::diff_view::change_color;
use crate::ui::widgets::{ListRow, TextInput, icon_button, primary_button};
use crate::ui::{icons, style};
use crate::workspace::file_tree::{FileTree, TreeRow};
use crate::workspace::relative_label;

#[derive(Clone, Debug, PartialEq, Eq)]
enum NameEdit {
    NewFile { parent: PathBuf },
    NewFolder { parent: PathBuf },
    Rename { path: PathBuf },
}

struct NameEditor {
    edit: NameEdit,
    text: String,
    is_new: bool,
}

/// The file tree of the open folder.
#[derive(Default)]
pub struct ExplorerPanel {
    selected: Option<PathBuf>,
    name_editor: Option<NameEditor>,
    scrolls_to_selected: bool,
}

/// A row of the list: a file or folder, or the text field for a new name.
enum Row<'a> {
    Entry(&'a TreeRow),
    NameField { depth: usize },
}

impl ExplorerPanel {
    pub fn select(&mut self, path: &Path) {
        self.selected = Some(path.to_path_buf());
        self.scrolls_to_selected = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        tree: Option<&mut FileTree>,
        repository: Option<&GitRepository>,
        actions: &mut Vec<Action>,
    ) {
        let Some(tree) = tree else {
            show_empty(ui, theme, actions);
            return;
        };
        let name = tree
            .root()
            .file_name()
            .map_or_else(|| tree.root().display().to_string(), |name| name.to_string_lossy().into_owned());
        header(ui, theme, &name, |ui| {
            if icon_button(ui, theme, icons::COLLAPSE_ALL, "Collapse Folders").clicked() {
                tree.collapse_all();
            }
            if icon_button(ui, theme, icons::REFRESH, "Refresh Explorer").clicked() {
                tree.refresh();
            }
            let parent = self.parent_for_new_items(tree);
            if icon_button(ui, theme, icons::NEW_FOLDER, "New Folder…").clicked() {
                self.start_edit(NameEdit::NewFolder { parent: parent.clone() }, tree);
            }
            if icon_button(ui, theme, icons::NEW_FILE, "New File…").clicked() {
                self.start_edit(NameEdit::NewFile { parent }, tree);
            }
        });

        let id = Id::unique("explorer");
        let has_focus = ui.memory(|memory| memory.has_focus(id));
        if has_focus && self.name_editor.is_none() {
            self.handle_keys(ui, id, tree, actions);
        }
        let background = ui.interact(ui.available_rect_before_wrap(), id, Sense::click());
        if background.clicked() {
            background.request_focus();
        }
        self.show_rows(ui, theme, id, tree, repository, actions);
        let root = tree.root().to_path_buf();
        background.context_menu(|ui| self.show_folder_menu(ui, &root, tree, actions));
    }

    fn show_rows(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        id: Id,
        tree: &mut FileTree,
        repository: Option<&GitRepository>,
        actions: &mut Vec<Action>,
    ) {
        let entries = tree.rows().to_vec();
        let rows = self.rows_with_name_field(&entries, tree.root());
        let row_height = style::LIST_ROW_HEIGHT;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical().id_salt("explorer-rows").auto_shrink(false);
        if std::mem::take(&mut self.scrolls_to_selected) {
            let index = entries.iter().position(|row| Some(&row.path) == self.selected.as_ref());
            if let Some(index) = index {
                let visible = ui.available_height();
                area = area.vertical_scroll_offset((index as f32 * row_height - visible / 2.0).max(0.0));
            }
        }
        area.show_rows(ui, row_height, rows.len(), |ui, visible| {
            for row in &rows[visible] {
                match row {
                    Row::NameField { depth } => self.show_name_field(ui, theme, *depth, actions),
                    Row::Entry(entry) => {
                        let response = self.show_entry(ui, theme, entry, repository);
                        if response.clicked() || response.double_clicked() {
                            ui.memory_mut(|memory| memory.request_focus(id));
                            self.selected = Some(entry.path.clone());
                            if !entry.is_directory {
                                actions.push(open_file(&entry.path, !response.double_clicked()));
                            } else if response.clicked() {
                                tree.toggle(&entry.path);
                            }
                        }
                        response.context_menu(|ui| self.show_entry_menu(ui, entry, tree, actions));
                    }
                }
            }
        });
    }

    fn rows_with_name_field<'a>(&self, entries: &'a [TreeRow], root: &Path) -> Vec<Row<'a>> {
        let mut rows: Vec<Row> = Vec::with_capacity(entries.len() + 1);
        let edit = self.name_editor.as_ref().map(|editor| &editor.edit);
        let new_item_parent = match edit {
            Some(NameEdit::NewFile { parent } | NameEdit::NewFolder { parent }) => Some(parent.as_path()),
            _ => None,
        };
        if new_item_parent == Some(root) {
            rows.push(Row::NameField { depth: 0 });
        }
        for entry in entries {
            if matches!(edit, Some(NameEdit::Rename { path }) if *path == entry.path) {
                rows.push(Row::NameField { depth: entry.depth });
                continue;
            }
            rows.push(Row::Entry(entry));
            if new_item_parent == Some(entry.path.as_path()) {
                rows.push(Row::NameField { depth: entry.depth + 1 });
            }
        }
        rows
    }

    fn show_entry(&self, ui: &mut Ui, theme: &ColorTheme, entry: &TreeRow, repository: Option<&GitRepository>) -> Response {
        let change = repository.and_then(|repository| repository.change_of(&entry.path));
        let has_changes_inside =
            entry.is_directory && repository.is_some_and(|repository| repository.folder_has_changes(&entry.path));
        let color = match change {
            Some(kind) => change_color(kind, theme),
            None if has_changes_inside => theme.color("gitDecoration.modifiedResourceForeground"),
            None => theme.color("sideBar.foreground"),
        };
        let mut row = ListRow::new(&entry.name, color)
            .depth(entry.depth)
            .selected(self.selected.as_ref() == Some(&entry.path));
        row = if entry.is_directory {
            row.arrow(entry.is_expanded)
        } else {
            // Files line up with the names of folders, which have an arrow instead of an icon.
            row.file_icon(icons::file_icon(&entry.name, theme))
        };
        if let (Some(kind), false) = (change, entry.is_directory) {
            row = row.badge(kind.letter(), color);
        }
        row.show(ui, theme).response
    }

    fn show_name_field(&mut self, ui: &mut Ui, theme: &ColorTheme, depth: usize, actions: &mut Vec<Action>) {
        let Some(editor) = &mut self.name_editor else {
            return;
        };
        let is_first_frame = std::mem::take(&mut editor.is_new);
        let input = ui
            .horizontal(|ui| {
                ui.add_space(26.0 + depth as f32 * 8.0);
                let width = ui.available_width() - 8.0;
                TextInput::new(Id::unique("explorer-name"), &mut editor.text, "Name")
                    .width(width)
                    .request_focus(is_first_frame)
                    .show(ui, theme, |_| {})
            })
            .inner;
        let is_cancelled = ui.input(|input| input.key_pressed(Key::Escape));
        let is_finished = input.submitted || (input.response.lost_focus() && !is_first_frame);
        if !is_cancelled && !is_finished {
            return;
        }
        let Some(NameEditor { edit, text, .. }) = self.name_editor.take() else {
            return;
        };
        let name = text.trim().to_owned();
        if is_cancelled || name.is_empty() {
            return;
        }
        actions.push(match edit {
            NameEdit::NewFile { parent } => Action::CreateFile { parent, name },
            NameEdit::NewFolder { parent } => Action::CreateFolder { parent, name },
            NameEdit::Rename { path } => {
                if path.file_name().is_some_and(|current| *current == *name) {
                    return;
                }
                Action::Rename { path, name }
            }
        });
    }

    fn start_edit(&mut self, edit: NameEdit, tree: &mut FileTree) {
        let text = match &edit {
            NameEdit::Rename { path } => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            NameEdit::NewFile { parent } | NameEdit::NewFolder { parent } => {
                if parent != tree.root() {
                    tree.expand(parent);
                }
                String::new()
            }
        };
        self.name_editor = Some(NameEditor { edit, text, is_new: true });
    }

    /// New items go into the selected folder, or next to the selected file.
    fn parent_for_new_items(&self, tree: &mut FileTree) -> PathBuf {
        let root = tree.root().to_path_buf();
        let selected = tree
            .rows()
            .iter()
            .find(|row| Some(&row.path) == self.selected.as_ref());
        match selected {
            Some(row) if row.is_directory => row.path.clone(),
            Some(row) => row.path.parent().map_or(root, Path::to_path_buf),
            None => root,
        }
    }

    fn show_folder_menu(&mut self, ui: &mut Ui, folder: &Path, tree: &mut FileTree, actions: &mut Vec<Action>) {
        if ui.button("New File…").clicked() {
            self.start_edit(NameEdit::NewFile { parent: folder.to_path_buf() }, tree);
            ui.close();
        }
        if ui.button("New Folder…").clicked() {
            self.start_edit(NameEdit::NewFolder { parent: folder.to_path_buf() }, tree);
            ui.close();
        }
        ui.separator();
        menu_action(ui, "Reveal in File Explorer", Action::RevealInFileManager(folder.to_path_buf()), actions);
        menu_action(ui, "Open in Terminal", Action::OpenTerminalIn(folder.to_path_buf()), actions);
        ui.separator();
        menu_action(ui, "Find in Folder…", Action::FindInFolder(folder.to_path_buf()), actions);
    }

    fn show_entry_menu(&mut self, ui: &mut Ui, entry: &TreeRow, tree: &mut FileTree, actions: &mut Vec<Action>) {
        self.selected = Some(entry.path.clone());
        if entry.is_directory {
            self.show_folder_menu(ui, &entry.path, tree, actions);
        } else {
            menu_action(ui, "Open", open_file(&entry.path, false), actions);
            menu_action(ui, "Reveal in File Explorer", Action::RevealInFileManager(entry.path.clone()), actions);
        }
        ui.separator();
        menu_action(ui, "Copy Path", Action::CopyText(entry.path.display().to_string()), actions);
        let relative = relative_label(Some(tree.root()), &entry.path);
        menu_action(ui, "Copy Relative Path", Action::CopyText(relative), actions);
        ui.separator();
        if ui.button("Rename…").clicked() {
            self.start_edit(NameEdit::Rename { path: entry.path.clone() }, tree);
            ui.close();
        }
        menu_action(ui, "Delete", Action::AskToDelete(entry.path.clone()), actions);
    }

    fn handle_keys(&mut self, ui: &Ui, id: Id, tree: &mut FileTree, actions: &mut Vec<Action>) {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
        let pressed: Vec<Key> = ui.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    Event::Key { key, pressed: true, modifiers, .. } if *modifiers == Modifiers::NONE => Some(*key),
                    _ => None,
                })
                .collect()
        });
        for key in pressed {
            let rows = tree.rows().to_vec();
            let current = rows
                .iter()
                .position(|row| Some(&row.path) == self.selected.as_ref());
            let Some(index) = current else {
                if let Some(first) = rows.first() {
                    self.selected = Some(first.path.clone());
                }
                continue;
            };
            let row = &rows[index];
            let mut go_to = |target: Option<&TreeRow>| {
                if let Some(target) = target {
                    self.selected = Some(target.path.clone());
                    self.scrolls_to_selected = true;
                }
            };
            match key {
                Key::ArrowDown => go_to(rows.get(index + 1)),
                Key::ArrowUp => go_to(index.checked_sub(1).and_then(|above| rows.get(above))),
                Key::ArrowRight if row.is_directory && !row.is_expanded => tree.expand(&row.path),
                Key::ArrowRight => go_to(rows.get(index + 1)),
                Key::ArrowLeft if row.is_expanded => tree.toggle(&row.path),
                Key::ArrowLeft => go_to(rows[..index].iter().rev().find(|above| above.depth < row.depth)),
                Key::Enter | Key::Space if row.is_directory => tree.toggle(&row.path),
                Key::Enter | Key::Space => actions.push(open_file(&row.path, key == Key::Space)),
                Key::F2 => self.start_edit(NameEdit::Rename { path: row.path.clone() }, tree),
                Key::Delete => actions.push(Action::AskToDelete(row.path.clone())),
                _ => {}
            }
        }
    }
}

fn open_file(path: &Path, is_preview: bool) -> Action {
    Action::OpenFile {
        path: path.to_path_buf(),
        location: None,
        is_preview,
    }
}

fn menu_action(ui: &mut Ui, label: &str, action: Action, actions: &mut Vec<Action>) {
    if ui.button(label).clicked() {
        actions.push(action);
        ui.close();
    }
}

fn show_empty(ui: &mut Ui, theme: &ColorTheme, actions: &mut Vec<Action>) {
    header(ui, theme, "Explorer", |_| {});
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 12.0);
            ui.label("You have not opened a folder yet.");
            ui.add_space(8.0);
            let size = vec2(ui.available_width(), 28.0);
            if primary_button(ui, theme, "Open Folder", size).clicked() {
                actions.push(Action::Run(Command::OpenFolder));
            }
        });
    });
}
