use eframe::egui::Ui;

use super::match_list::MatchList;
use super::{header, hint};
use crate::app::action::Action;
use crate::theme::ColorTheme;
use crate::ui::icons;
use crate::ui::widgets::icon_button;
use crate::workspace::text_search::FileMatches;

/// Lists where a name is used, until it is closed or another name is looked for.
#[derive(Default)]
pub struct ReferencesPanel {
    /// Empty while nothing has been looked for.
    name: String,
    state: State,
    list: MatchList,
}

#[derive(Default)]
enum State {
    #[default]
    Searching,
    Found(Vec<FileMatches>),
    Failed(String),
}

impl ReferencesPanel {
    pub fn start(&mut self, name: String) {
        *self = Self { name, ..Self::default() };
    }

    pub fn finish(&mut self, result: Result<Vec<FileMatches>, String>) {
        self.state = match result {
            Ok(files) => State::Found(files),
            Err(error) => State::Failed(error),
        };
    }

    /// Whoever was asked will not answer any more.
    pub fn give_up(&mut self) {
        if matches!(self.state, State::Searching) {
            self.state = State::Failed("The language server was stopped.".to_owned());
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_in_use(&self) -> bool {
        !self.name.is_empty()
    }

    #[cfg(test)]
    pub fn files(&self) -> &[FileMatches] {
        match &self.state {
            State::Found(files) => files,
            _ => &[],
        }
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, actions: &mut Vec<Action>) {
        header(ui, theme, "References", |ui| {
            if icon_button(ui, theme, icons::CLOSE, "Close References").clicked() {
                actions.push(Action::CloseReferences);
            }
            if icon_button(ui, theme, icons::COLLAPSE_ALL, "Collapse All").clicked() {
                let Self { state: State::Found(files), list, .. } = self else {
                    return;
                };
                list.collapse_all(files);
            }
        });
        hint(ui, theme, &self.summary());
        if let State::Found(files) = &self.state {
            self.list.show(ui, theme, "references", files, actions);
        }
    }

    fn summary(&self) -> String {
        let name = &self.name;
        match &self.state {
            State::Searching => format!("Looking for {name}…"),
            State::Failed(error) => error.clone(),
            State::Found(files) if files.is_empty() => format!("No references to {name} found."),
            State::Found(files) => {
                let places: usize = files.iter().map(|file| file.lines.len()).sum();
                let place_word = if places == 1 { "place" } else { "places" };
                let file_word = if files.len() == 1 { "file" } else { "files" };
                format!("{name} is in {places} {place_word} in {} {file_word}.", files.len())
            }
        }
    }
}
