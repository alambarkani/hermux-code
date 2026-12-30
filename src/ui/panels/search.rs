use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{Align2, Id, RichText, ScrollArea, Ui};

use super::header;
use crate::app::action::{Action, Location};
use crate::editor::find::SearchQuery;
use crate::theme::ColorTheme;
use crate::ui::widgets::{ListRow, TextInput, highlighted_text, icon_button, toggle_icon_button};
use crate::ui::{fonts, icons, style};
use crate::workspace::text_search::TextSearch;

const TYPING_PAUSE_SECONDS: f64 = 0.3;

/// Searches and replaces text in all files of the folder.
#[derive(Default)]
pub struct SearchPanel {
    pub query: SearchQuery,
    pub replacement: String,
    pub shows_replace: bool,
    pub search: TextSearch,
    wants_focus: bool,
    collapsed: HashSet<PathBuf>,
    started_query: SearchQuery,
    /// When the query last changed, until a search for it has started.
    changed_at: Option<f64>,
    selected: Option<(usize, usize)>,
}

enum Row {
    File(usize),
    Line(usize, usize),
}

impl SearchPanel {
    pub fn open(&mut self, selected_text: Option<String>, with_replace: bool) {
        self.wants_focus = true;
        self.shows_replace |= with_replace;
        if let Some(text) = selected_text {
            self.query.pattern = text;
        }
    }

    /// Searches again, for example after files have changed.
    pub fn restart(&mut self) {
        self.started_query = SearchQuery::default();
        self.changed_at = Some(0.0);
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, root: Option<&std::path::Path>, actions: &mut Vec<Action>) {
        header(ui, theme, "Search", |ui| {
            if icon_button(ui, theme, icons::COLLAPSE_ALL, "Collapse All").clicked() {
                self.collapsed = self.search.results.iter().map(|file| file.path.clone()).collect();
            }
            if icon_button(ui, theme, icons::CLOSE, "Clear Search Results").clicked() {
                self.query.pattern.clear();
                self.search.clear();
            }
            if icon_button(ui, theme, icons::REFRESH, "Refresh").clicked() {
                self.restart();
            }
        });
        self.show_inputs(ui, theme, actions);
        self.start_when_ready(ui, root);
        self.search.poll();
        self.show_summary(ui, theme, root.is_some());
        self.show_results(ui, theme, actions);
    }

    fn show_inputs(&mut self, ui: &mut Ui, theme: &ColorTheme, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            let arrow = if self.shows_replace { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
            if icon_button(ui, theme, arrow, "Toggle Replace").clicked() {
                self.shows_replace = !self.shows_replace;
            }
            let width = ui.available_width() - 10.0;
            let query = &mut self.query;
            let mut pattern = std::mem::take(&mut query.pattern);
            let input = TextInput::new(Id::unique("search-pattern"), &mut pattern, "Search")
                .width(width)
                .trailing_buttons(3)
                .request_focus(std::mem::take(&mut self.wants_focus))
                .show(ui, theme, |ui| {
                    toggle_icon_button(ui, theme, icons::CASE_SENSITIVE, "Match Case", &mut query.matches_case);
                    toggle_icon_button(ui, theme, icons::WHOLE_WORD, "Match Whole Word", &mut query.whole_word);
                    toggle_icon_button(ui, theme, icons::REGEX, "Use Regular Expression", &mut query.is_regex);
                });
            query.pattern = pattern;
            if input.submitted {
                self.restart();
            }
        });
        if self.shows_replace {
            ui.horizontal(|ui| {
                ui.add_space(30.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                let width = ui.available_width() - 34.0;
                TextInput::new(Id::unique("search-replacement"), &mut self.replacement, "Replace")
                    .width(width)
                    .show(ui, theme, |_| {});
                let can_replace = !self.search.results.is_empty() && !self.search.is_running;
                ui.add_enabled_ui(can_replace, |ui| {
                    if icon_button(ui, theme, icons::REPLACE_ALL, "Replace All").clicked() {
                        actions.push(Action::AskToReplaceInFiles);
                    }
                });
            });
        }
    }

    /// Waits for a short pause in typing before searching.
    fn start_when_ready(&mut self, ui: &Ui, root: Option<&std::path::Path>) {
        let now = ui.input(|input| input.time);
        if self.query != self.started_query && self.changed_at.is_none() {
            self.changed_at = Some(now);
        }
        let typed = ui.input(|input| input.events.iter().any(|event| matches!(event, eframe::egui::Event::Text(_))));
        if typed && self.changed_at.is_some_and(|time| time > 0.0) {
            self.changed_at = Some(now);
        }
        let Some(changed_at) = self.changed_at else {
            return;
        };
        let remaining = TYPING_PAUSE_SECONDS - (now - changed_at);
        if remaining > 0.0 && changed_at > 0.0 {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(remaining));
            return;
        }
        self.changed_at = None;
        self.started_query = self.query.clone();
        self.collapsed.clear();
        self.selected = None;
        if let Some(root) = root {
            let context = ui.ctx().clone();
            self.search.start(root, &self.query, move || context.request_repaint());
        }
    }

    fn show_summary(&self, ui: &mut Ui, theme: &ColorTheme, has_folder: bool) {
        let (files, matches) = (self.search.results.len(), self.search.match_count());
        let text = if !has_folder {
            "Open a folder to search in its files.".to_owned()
        } else if let Some(error) = &self.search.error {
            error.clone()
        } else if self.query.is_empty() {
            return;
        } else if matches == 0 {
            if self.search.is_running { "Searching…" } else { "No results found." }.to_owned()
        } else {
            let limit = if self.search.hit_limit { " The list was cut off." } else { "" };
            let lines = if matches == 1 { "line" } else { "lines" };
            let file_word = if files == 1 { "file" } else { "files" };
            format!("{matches} {lines} in {files} {file_word}.{limit}")
        };
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(text).font(fonts::interface(12.0)).color(theme.color("descriptionForeground")));
        });
    }

    fn show_results(&mut self, ui: &mut Ui, theme: &ColorTheme, actions: &mut Vec<Action>) {
        let mut rows = Vec::new();
        for (file_index, file) in self.search.results.iter().enumerate() {
            rows.push(Row::File(file_index));
            if !self.collapsed.contains(&file.path) {
                rows.extend((0..file.lines.len()).map(|line| Row::Line(file_index, line)));
            }
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::vertical().id_salt("search-results").auto_shrink(false);
        area.show_rows(ui, style::LIST_ROW_HEIGHT, rows.len(), |ui, visible| {
            for row in &rows[visible] {
                match row {
                    Row::File(index) => self.show_file(ui, theme, *index),
                    Row::Line(file, line) => self.show_line(ui, theme, *file, *line, actions),
                }
            }
        });
    }

    fn show_file(&mut self, ui: &mut Ui, theme: &ColorTheme, index: usize) {
        let file = &self.search.results[index];
        let (folder, name) = file.label.rsplit_once('/').unwrap_or(("", &file.label));
        let row = ListRow::new(name, theme.color("sideBar.foreground"))
            .arrow(!self.collapsed.contains(&file.path))
            .file_icon(icons::file_icon(name, theme))
            .detail(folder)
            .badge(file.lines.len().to_string(), theme.color("badge.foreground"))
            .show(ui, theme);
        if row.response.clicked() {
            let path = file.path.clone();
            if !self.collapsed.remove(&path) {
                self.collapsed.insert(path);
            }
        }
    }

    fn show_line(&mut self, ui: &mut Ui, theme: &ColorTheme, file_index: usize, line_index: usize, actions: &mut Vec<Action>) {
        let file = &self.search.results[file_index];
        let line = &file.lines[line_index];
        let positions: Vec<usize> = line.preview_match.clone().collect();
        let label = highlighted_text(
            &line.preview,
            &positions,
            theme.color("sideBar.foreground"),
            theme.color("list.highlightForeground"),
        );
        let row = ListRow::from_job(label, line.preview.clone())
            .depth(4)
            .selected(self.selected == Some((file_index, line_index)))
            .show(ui, theme);
        if row.response.hovered() {
            let rect = row.response.rect;
            ui.painter().text(
                eframe::egui::pos2(rect.right() - 8.0, rect.center().y),
                Align2::RIGHT_CENTER,
                line.line + 1,
                fonts::interface(11.0),
                theme.color("descriptionForeground"),
            );
        }
        if row.response.clicked() || row.response.double_clicked() {
            self.selected = Some((file_index, line_index));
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
