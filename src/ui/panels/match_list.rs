use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{Align2, ScrollArea, Ui, pos2};

use crate::app::action::{Action, Location};
use crate::theme::ColorTheme;
use crate::ui::widgets::{ListRow, highlighted_text};
use crate::ui::{fonts, icons, style};
use crate::workspace::text_search::FileMatches;

/// Shows places in files, grouped by file. A click opens one.
#[derive(Default)]
pub struct MatchList {
    collapsed: HashSet<PathBuf>,
    selected: Option<(usize, usize)>,
}

enum Row {
    File(usize),
    Line(usize, usize),
}

impl MatchList {
    /// Forgets what belonged to earlier results.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn collapse_all(&mut self, files: &[FileMatches]) {
        self.collapsed = files.iter().map(|file| file.path.clone()).collect();
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, id: &str, files: &[FileMatches], actions: &mut Vec<Action>) {
        let mut rows = Vec::new();
        for (file_index, file) in files.iter().enumerate() {
            rows.push(Row::File(file_index));
            if !self.collapsed.contains(&file.path) {
                rows.extend((0..file.lines.len()).map(|line| Row::Line(file_index, line)));
            }
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::vertical().id_salt(id).auto_shrink(false);
        area.show_rows(ui, style::LIST_ROW_HEIGHT, rows.len(), |ui, visible| {
            for row in &rows[visible] {
                match row {
                    Row::File(index) => self.show_file(ui, theme, &files[*index]),
                    Row::Line(file, line) => self.show_line(ui, theme, files, (*file, *line), actions),
                }
            }
        });
    }

    fn show_file(&mut self, ui: &mut Ui, theme: &ColorTheme, file: &FileMatches) {
        let (folder, name) = file.label.rsplit_once('/').unwrap_or(("", &file.label));
        let row = ListRow::new(name, theme.color("sideBar.foreground"))
            .arrow(!self.collapsed.contains(&file.path))
            .file_icon(icons::file_icon(name, theme))
            .detail(folder)
            .badge(file.lines.len().to_string(), theme.color("descriptionForeground"))
            .show(ui, theme);
        if row.response.clicked() {
            let path = file.path.clone();
            if !self.collapsed.remove(&path) {
                self.collapsed.insert(path);
            }
        }
    }

    fn show_line(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        files: &[FileMatches],
        index: (usize, usize),
        actions: &mut Vec<Action>,
    ) {
        let file = &files[index.0];
        let line = &file.lines[index.1];
        let positions: Vec<usize> = line.preview_match.clone().collect();
        let label = highlighted_text(
            &line.preview,
            &positions,
            theme.color("sideBar.foreground"),
            theme.color("list.highlightForeground"),
        );
        let row = ListRow::from_job(label, line.preview.clone())
            .depth(4)
            .selected(self.selected == Some(index))
            .show(ui, theme);
        if row.response.hovered() {
            let rect = row.response.rect;
            ui.painter().text(
                pos2(rect.right() - 8.0, rect.center().y),
                Align2::RIGHT_CENTER,
                line.line + 1,
                fonts::interface(11.0),
                theme.color("descriptionForeground"),
            );
        }
        if row.response.clicked() || row.response.double_clicked() {
            self.selected = Some(index);
            actions.push(Action::OpenFile {
                path: file.path.clone(),
                location: Some(Location {
                    line: line.line,
                    columns: line.columns.clone(),
                }),
                is_preview: !row.response.double_clicked(),
            });
        }
    }
}
