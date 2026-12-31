use std::path::Path;

use eframe::egui::{
    Align2, Area, Color32, Context, Id, Key, Margin, Modifiers, Order, ScrollArea, Stroke, Vec2,
};

use super::widgets::{ListRow, TextInput, highlighted_text};
use super::{breadcrumbs, icons, style};
use crate::app::action::{Action, Location};
use crate::app::command::Command;
use crate::app::keymap::Keymap;
use crate::editor::highlighter::Symbol;
use crate::fuzzy::{fuzzy_match, rank};
use crate::theme::ColorTheme;
use crate::workspace::file_index::IndexedFile;

const WIDTH: f32 = 600.0;
const MAX_RESULTS: usize = 100;
const VISIBLE_ROWS: f32 = 14.0;

/// A choice in a fixed list, such as a branch or a theme.
pub struct Choice {
    pub label: String,
    pub detail: String,
    pub action: Action,
}

enum Mode {
    /// Files, or commands, symbols and lines when the text starts with `>`, `@` or `:`.
    Anything,
    Choices { hint: String, choices: Vec<Choice> },
    /// Free text that becomes an action, such as a branch name.
    Prompt { hint: String, finish: fn(String) -> Action },
}

struct Item {
    label: String,
    positions: Vec<usize>,
    detail: String,
    icon: ItemIcon,
    shortcut: Option<String>,
    action: Action,
}

enum ItemIcon {
    None,
    File,
    Symbol(char, Color32),
}

/// What the list can search.
pub struct QuickInputContext<'a> {
    pub keymap: &'a Keymap,
    pub root: Option<&'a Path>,
    pub files: &'a [IndexedFile],
    pub symbols: Vec<(usize, Symbol)>,
    pub line_count: Option<usize>,
}

/// The box at the top of the window that finds files, commands, symbols and more.
pub struct QuickInput {
    mode: Mode,
    text: String,
    items: Vec<Item>,
    searched: Option<(String, usize)>,
    selected: usize,
    is_new: bool,
    scrolls_to_selected: bool,
}

pub enum QuickInputResult {
    Open,
    Dismissed,
    Chosen(Action),
}

impl QuickInput {
    fn new(mode: Mode, text: &str) -> Self {
        Self {
            mode,
            text: text.to_owned(),
            items: Vec::new(),
            searched: None,
            selected: 0,
            is_new: true,
            scrolls_to_selected: false,
        }
    }

    /// `prefix` is empty for files, or one of `>`, `@` and `:`.
    pub fn anything(prefix: &str) -> Self {
        Self::new(Mode::Anything, prefix)
    }

    pub fn choices(hint: &str, choices: Vec<Choice>) -> Self {
        let hint = hint.to_owned();
        Self::new(Mode::Choices { hint, choices }, "")
    }

    pub fn prompt(hint: &str, finish: fn(String) -> Action) -> Self {
        let hint = hint.to_owned();
        Self::new(Mode::Prompt { hint, finish }, "")
    }

    pub fn show(&mut self, context: &Context, theme: &ColorTheme, source: &QuickInputContext) -> QuickInputResult {
        self.update_items(source, theme);
        if let Some(result) = self.handle_keys(context) {
            return result;
        }
        let mut clicked = None;
        let frame = style::card(theme, theme.color("quickInput.background"))
            .stroke(Stroke::new(1.0, theme.color("commandCenter.activeBorder")))
            .shadow(context.global_style().visuals.popup_shadow)
            .inner_margin(Margin::same(6));
        let area = Area::new(Id::unique("quick-input"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 6.0))
            .show(context, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(WIDTH.min(context.content_rect().width() - 40.0));
                    let hint = match &self.mode {
                        Mode::Anything => "Search files by name (type > for commands, @ for symbols, : for a line)",
                        Mode::Choices { hint, .. } | Mode::Prompt { hint, .. } => hint,
                    };
                    let is_first_frame = std::mem::take(&mut self.is_new);
                    let id = Id::unique("quick-input-text");
                    let input = TextInput::new(id, &mut self.text, hint).show(ui, theme, |_| {});
                    if is_first_frame {
                        input.response.request_focus();
                        let end = eframe::egui::text::CCursor::new(self.text.chars().count());
                        let mut state = eframe::egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                        state
                            .cursor
                            .set_char_range(Some(eframe::egui::text::CCursorRange::one(end)));
                        state.store(ui.ctx(), id);
                    }
                    if input.response.changed() {
                        self.selected = 0;
                        self.scrolls_to_selected = true;
                        ui.request_repaint();
                    }
                    ui.add_space(4.0);
                    clicked = self.show_items(ui, theme);
                });
            });
        if let Some(index) = clicked {
            return QuickInputResult::Chosen(self.items.swap_remove(index).action);
        }
        let clicked_outside = context.input(|input| {
            input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|position| !area.response.rect.contains(position))
        });
        if clicked_outside {
            QuickInputResult::Dismissed
        } else {
            QuickInputResult::Open
        }
    }

    fn show_items(&mut self, ui: &mut eframe::egui::Ui, theme: &ColorTheme) -> Option<usize> {
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let row_height = style::LIST_ROW_HEIGHT;
        let height = VISIBLE_ROWS.min(self.items.len() as f32) * row_height;
        // Without a minimum, the list stays as small as the popup was for the previous text.
        let mut area = ScrollArea::vertical().min_scrolled_height(height).max_height(height);
        if std::mem::take(&mut self.scrolls_to_selected) {
            // Keeps the selected row near the middle of the list.
            let offset = (self.selected as f32 - VISIBLE_ROWS / 2.0) * row_height;
            area = area.vertical_scroll_offset(offset.max(0.0));
        }
        area.show_rows(ui, row_height, self.items.len(), |ui, rows| {
            for index in rows {
                let item = &self.items[index];
                let label = highlighted_text(
                    &item.label,
                    &item.positions,
                    theme.color("quickInput.foreground"),
                    theme.color("list.highlightForeground"),
                );
                let mut row = ListRow::from_job(label, item.label.clone())
                    .detail(&item.detail)
                    .selected(index == self.selected);
                row = match item.icon {
                    ItemIcon::None => row,
                    ItemIcon::File => row.file_icon(icons::file_icon(&item.label, theme)),
                    ItemIcon::Symbol(icon, color) => row.icon(icon, color),
                };
                let shown = row.show(ui, theme);
                if let Some(shortcut) = &item.shortcut {
                    let rect = shown.response.rect;
                    ui.painter().text(
                        eframe::egui::pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        shortcut,
                        super::fonts::interface(11.5),
                        theme.color("descriptionForeground"),
                    );
                }
                if shown.response.clicked() {
                    clicked = Some(index);
                }
            }
        });
        clicked
    }

    fn handle_keys(&mut self, context: &Context) -> Option<QuickInputResult> {
        let key = |key| context.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        if key(Key::Escape) {
            return Some(QuickInputResult::Dismissed);
        }
        let count = self.items.len();
        if count > 0 {
            let steps = [
                (Key::ArrowDown, 1),
                (Key::ArrowUp, count - 1),
                (Key::PageDown, 10.min(count - 1 - self.selected.min(count - 1))),
                (Key::PageUp, count - 10.min(self.selected)),
            ];
            for (step_key, step) in steps {
                if key(step_key) {
                    self.selected = (self.selected + step) % count;
                    self.scrolls_to_selected = true;
                }
            }
        }
        if key(Key::Enter) {
            if let Mode::Prompt { finish, .. } = &self.mode {
                let text = self.text.trim().to_owned();
                return Some(if text.is_empty() {
                    QuickInputResult::Dismissed
                } else {
                    QuickInputResult::Chosen(finish(text))
                });
            }
            if self.selected < count {
                let item = self.items.swap_remove(self.selected);
                return Some(QuickInputResult::Chosen(item.action));
            }
        }
        None
    }

    fn update_items(&mut self, source: &QuickInputContext, theme: &ColorTheme) {
        let key = (self.text.clone(), source.files.len());
        if self.searched.as_ref() == Some(&key) {
            return;
        }
        self.searched = Some(key);
        self.items = match &self.mode {
            Mode::Prompt { .. } => Vec::new(),
            Mode::Choices { choices, .. } => find_choices(&self.text, choices),
            Mode::Anything => match self.text.chars().next() {
                Some('>') => find_commands(&self.text[1..], source.keymap),
                Some('@') => find_symbols(&self.text[1..], &source.symbols, theme),
                Some(':') => find_line(&self.text[1..], source.line_count).into_iter().collect(),
                _ => find_files(&self.text, source),
            },
        };
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
    }
}

fn find_choices(query: &str, choices: &[Choice]) -> Vec<Item> {
    rank(query, choices.iter().map(|choice| choice.label.as_str()), MAX_RESULTS)
        .into_iter()
        .map(|(index, found)| {
            let choice = &choices[index];
            Item {
                label: choice.label.clone(),
                positions: found.positions,
                detail: choice.detail.clone(),
                icon: ItemIcon::None,
                shortcut: None,
                action: choice.action.clone(),
            }
        })
        .collect()
}

fn find_commands(query: &str, keymap: &Keymap) -> Vec<Item> {
    rank(query, Command::ALL.iter().map(|command| command.label()), MAX_RESULTS)
        .into_iter()
        .map(|(index, found)| {
            let command = Command::ALL[index];
            Item {
                label: command.label().to_owned(),
                positions: found.positions,
                detail: String::new(),
                icon: ItemIcon::None,
                shortcut: keymap.label(command).map(str::to_owned),
                action: Action::Run(command),
            }
        })
        .collect()
}

fn find_symbols(query: &str, symbols: &[(usize, Symbol)], theme: &ColorTheme) -> Vec<Item> {
    let mut found: Vec<_> = symbols
        .iter()
        .filter_map(|(line, symbol)| Some((line, symbol, fuzzy_match(query, &symbol.name)?)))
        .collect();
    if !query.trim().is_empty() {
        found.sort_by_key(|(_, _, found)| std::cmp::Reverse(found.score));
    }
    found
        .into_iter()
        .map(|(line, symbol, found)| {
            let (icon, color) = breadcrumbs::symbol_icon(symbol.kind, theme);
            Item {
                label: symbol.name.clone(),
                positions: found.positions,
                detail: format!("line {}", line + 1),
                icon: ItemIcon::Symbol(icon, color),
                shortcut: None,
                action: Action::GoTo(Location { line: *line, columns: 0..0 }),
            }
        })
        .collect()
}

/// Understands `12` and `12:5`, counted from one.
fn find_line(text: &str, line_count: Option<usize>) -> Option<Item> {
    let line_count = line_count?;
    let mut numbers = text.split([':', ',']).map(|part| part.trim().parse::<usize>().ok());
    let line = numbers.next().flatten()?.clamp(1, line_count);
    let column = numbers.next().flatten().unwrap_or(1).max(1);
    Some(Item {
        label: format!("Go to line {line} and column {column}"),
        positions: Vec::new(),
        detail: format!("of {line_count} lines"),
        icon: ItemIcon::None,
        shortcut: None,
        action: Action::GoTo(Location {
            line: line - 1,
            columns: column - 1..column - 1,
        }),
    })
}

fn find_files(query: &str, source: &QuickInputContext) -> Vec<Item> {
    if source.root.is_none() {
        return Vec::new();
    }
    // `name:12` opens the file at that line.
    let (query, line) = match query.rsplit_once(':') {
        Some((name, line)) if line.chars().all(|character| character.is_ascii_digit()) => {
            (name, line.parse::<usize>().ok())
        }
        _ => (query, None),
    };
    rank(query, source.files.iter().map(|file| file.label.as_str()), MAX_RESULTS)
        .into_iter()
        .map(|(index, found)| {
            let file = &source.files[index];
            let (folder, name) = file.label.rsplit_once('/').unwrap_or(("", &file.label));
            let name_start = file.label.chars().count() - name.chars().count();
            Item {
                label: name.to_owned(),
                positions: found
                    .positions
                    .iter()
                    .filter_map(|position| position.checked_sub(name_start))
                    .collect(),
                detail: folder.to_owned(),
                icon: ItemIcon::File,
                shortcut: None,
                action: Action::OpenFile {
                    path: file.path.clone(),
                    location: line.map(|line| Location {
                        line: line.saturating_sub(1),
                        columns: 0..0,
                    }),
                    is_preview: false,
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_queries_stay_inside_the_file() {
        let target = |text| match find_line(text, Some(20)).map(|item| item.action) {
            Some(Action::GoTo(location)) => Some((location.line, location.columns.start)),
            _ => None,
        };
        assert_eq!(target("12:5"), Some((11, 4)));
        assert_eq!(target("999"), Some((19, 0)));
        assert_eq!(target("x"), None);
    }

    #[test]
    fn files_can_be_opened_at_a_line() {
        let files = [IndexedFile {
            path: "root/src/main.rs".into(),
            label: "src/main.rs".to_owned(),
        }];
        let source = QuickInputContext {
            keymap: &Keymap::default(),
            root: Some(Path::new("root")),
            files: &files,
            symbols: Vec::new(),
            line_count: None,
        };
        let items = find_files("main:7", &source);
        let Action::OpenFile { location, .. } = &items[0].action else {
            panic!("a file is opened");
        };
        assert_eq!(location.as_ref().map(|location| location.line), Some(6));
        assert_eq!(items[0].positions, [0, 1, 2, 3]);
    }
}
