use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{Align2, FocusDirection, Id, Key, Modifiers, RichText, ScrollArea, Ui};

use super::{header, hint};
use crate::app::action::{Action, Location};
use crate::editor::find::SearchQuery;
use crate::editor::text_decoding::Decoding;
use crate::theme::ColorTheme;
use crate::ui::widgets::{ListRow, TextInput, highlighted_text, icon_button, toggle_icon_button};
use crate::ui::{fonts, icons, style};
use crate::workspace::file_filter::FileFilter;
use crate::workspace::text_search::TextSearch;

const TYPING_PAUSE_SECONDS: f64 = 0.3;
/// Lines up all fields below the one for the query.
const FIELD_INDENT: f32 = 28.0;
/// Room for one button next to a field.
const FIELD_MARGIN: f32 = 34.0;

const FILTER_HINT: &str = "For example *.rs, src";

const PATTERN_FIELD: &str = "search-pattern";
const REPLACEMENT_FIELD: &str = "search-replacement";
const INCLUDE_FIELD: &str = "search-include";
const EXCLUDE_FIELD: &str = "search-exclude";

/// Searches and replaces text in all files of the folder.
#[derive(Default)]
pub struct SearchPanel {
    pub query: SearchQuery,
    pub filter: FileFilter,
    pub replacement: String,
    pub shows_replace: bool,
    pub search: TextSearch,
    shows_filter: bool,
    wants_focus: bool,
    wants_filter_focus: bool,
    collapsed: HashSet<PathBuf>,
    /// What the results are for, once no start is planned any more.
    requested: Option<SearchRequest>,
    planned_start: Option<f64>,
    selected: Option<(usize, usize)>,
}

/// Everything that decides what a search finds.
#[derive(PartialEq, Eq)]
struct SearchRequest {
    root: Option<PathBuf>,
    query: SearchQuery,
    filter: FileFilter,
    decoding: Decoding,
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

    /// Limits the search to a folder, given relative to the open one.
    pub fn include_only_folder(&mut self, folder_label: &str) {
        self.filter.include_only_folder(folder_label);
        self.shows_filter = true;
    }

    /// Searches again, for example after files have changed.
    pub fn restart(&mut self) {
        self.planned_start = Some(0.0);
    }

    /// Whether the results are complete and belong to the query and the filter in the fields.
    pub fn can_replace(&self) -> bool {
        self.is_up_to_date() && !self.search.is_running && !self.search.results.is_empty()
    }

    fn is_up_to_date(&self) -> bool {
        let is_requested = |request: &SearchRequest| request.query == self.query && request.filter == self.filter;
        self.planned_start.is_none() && self.requested.as_ref().is_some_and(is_requested)
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, root: Option<&Path>, decoding: Decoding, actions: &mut Vec<Action>) {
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
        self.start_when_ready(ui, root, decoding);
        self.search.poll();
        self.show_summary(ui, theme, root.is_some());
        self.show_results(ui, theme, actions);
    }

    fn show_inputs(&mut self, ui: &mut Ui, theme: &ColorTheme, actions: &mut Vec<Action>) {
        self.move_focus_between_fields(ui);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            let arrow = if self.shows_replace { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
            if icon_button(ui, theme, arrow, "Toggle Replace").clicked() {
                self.shows_replace = !self.shows_replace;
            }
            let width = ui.available_width() - FIELD_MARGIN;
            let query = &mut self.query;
            let mut pattern = std::mem::take(&mut query.pattern);
            let input = TextInput::new(Id::unique(PATTERN_FIELD), &mut pattern, "Search")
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
            // Hidden filters still count, which the highlighted button tells.
            let mut is_highlighted = self.filter.is_active();
            if toggle_icon_button(ui, theme, icons::ELLIPSIS, "Toggle File Filters", &mut is_highlighted).clicked() {
                self.shows_filter = !self.shows_filter;
                self.wants_filter_focus = self.shows_filter;
            }
        });
        if self.shows_replace {
            ui.horizontal(|ui| {
                ui.add_space(FIELD_INDENT);
                ui.spacing_mut().item_spacing.x = 2.0;
                let width = ui.available_width() - FIELD_MARGIN;
                TextInput::new(Id::unique(REPLACEMENT_FIELD), &mut self.replacement, "Replace")
                    .width(width)
                    .show(ui, theme, |_| {});
                ui.add_enabled_ui(self.can_replace(), |ui| {
                    if icon_button(ui, theme, icons::REPLACE_ALL, "Replace All").clicked() {
                        actions.push(Action::AskToReplaceInFiles);
                    }
                });
            });
        }
        if self.shows_filter {
            let filter = &mut self.filter;
            let wants_focus = std::mem::take(&mut self.wants_filter_focus);
            let include = TextInput::new(Id::unique(INCLUDE_FIELD), &mut filter.include, FILTER_HINT)
                .request_focus(wants_focus);
            let exclude = TextInput::new(Id::unique(EXCLUDE_FIELD), &mut filter.exclude, FILTER_HINT);
            let is_submitted = show_filter_field(ui, theme, "Files to include", include)
                | show_filter_field(ui, theme, "Files to exclude", exclude);
            if is_submitted {
                self.restart();
            }
        }
    }

    /// Tab skips the buttons between the fields. Shift+Tab stops at all of them, so they stay reachable.
    fn move_focus_between_fields(&self, ui: &Ui) {
        let fields = [
            (PATTERN_FIELD, true),
            (REPLACEMENT_FIELD, self.shows_replace),
            (INCLUDE_FIELD, self.shows_filter),
            (EXCLUDE_FIELD, self.shows_filter),
        ];
        let shown: Vec<Id> = fields
            .into_iter()
            .filter(|(_, is_shown)| *is_shown)
            .map(|(name, _)| Id::unique(name))
            .collect();
        let focused = ui.memory(|memory| memory.focused());
        let next = shown.windows(2).find(|pair| Some(pair[0]) == focused).map(|pair| pair[1]);
        if let Some(next) = next
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Tab))
        {
            ui.memory_mut(|memory| {
                memory.move_focus(FocusDirection::None);
                memory.request_focus(next);
            });
        }
    }

    /// Waits for a short pause in typing before searching.
    fn start_when_ready(&mut self, ui: &Ui, root: Option<&Path>, decoding: Decoding) {
        let now = ui.input(|input| input.time);
        let request = SearchRequest {
            root: root.map(Path::to_path_buf),
            query: self.query.clone(),
            filter: self.filter.clone(),
            decoding,
        };
        if self.requested.as_ref() != Some(&request) {
            self.requested = Some(request);
            let is_due = self.planned_start.is_some_and(|start| start <= now);
            if !is_due {
                self.planned_start = Some(now + TYPING_PAUSE_SECONDS);
            }
        }
        let Some(start) = self.planned_start else {
            return;
        };
        if start > now {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(start - now));
            return;
        }
        self.planned_start = None;
        self.collapsed.clear();
        self.selected = None;
        match root {
            Some(root) => {
                let context = ui.ctx().clone();
                self.search.start(root, &self.query, &self.filter, decoding, move || context.request_repaint());
            }
            None => self.search.clear(),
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
            if self.search.is_running || !self.is_up_to_date() {
                "Searching…"
            } else if self.filter.is_active() {
                "No results found in files that match the filters."
            } else {
                "No results found."
            }
            .to_owned()
        } else {
            let limit = if self.search.hit_limit { " The list was cut off." } else { "" };
            let lines = if matches == 1 { "line" } else { "lines" };
            let file_word = if files == 1 { "file" } else { "files" };
            format!("{matches} {lines} in {files} {file_word}.{limit}")
        };
        hint(ui, theme, &text);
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

/// Returns whether Enter was pressed in the field.
fn show_filter_field(ui: &mut Ui, theme: &ColorTheme, label: &str, input: TextInput) -> bool {
    ui.horizontal(|ui| {
        ui.add_space(FIELD_INDENT);
        ui.spacing_mut().item_spacing.x = 2.0;
        let width = ui.available_width() - FIELD_MARGIN;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let text = RichText::new(label).font(fonts::interface(11.0)).color(theme.color("descriptionForeground"));
            let label = ui.label(text);
            let input = input.width(width).show(ui, theme, |_| {});
            input.response.labelled_by(label.id);
            input.submitted
        })
        .inner
    })
    .inner
}
