use std::collections::HashMap;

use serde_json::Value;

use super::command::{Command, Scope};
use super::shortcut::{KeyPress, Shortcut};
use crate::settings::ShortcutEntries;

const MAX_NAMED_ENTRIES: usize = 5;

/// The shortcuts that count: the built-in ones with the changes of the user.
pub struct Keymap {
    entries: ShortcutEntries,
    changed: HashMap<Command, Vec<Shortcut>>,
    /// By the first key press, so that most keys are looked up without comparing any shortcut.
    /// Those that go first come first.
    bindings: HashMap<KeyPress, Vec<Binding>>,
    labels: HashMap<Command, String>,
    skipped: Vec<String>,
}

#[derive(Clone, Copy)]
struct Binding {
    command: Command,
    shortcut: Shortcut,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyLookup {
    Run(Command),
    /// The key press starts a two-part shortcut.
    WaitForSecond,
    None,
}

/// Another command that has the same shortcut, or one that starts with it.
#[derive(Debug, PartialEq, Eq)]
pub struct Conflict {
    pub command: Command,
    pub goes_first: bool,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::new(ShortcutEntries::default())
    }
}

impl Keymap {
    pub fn new(entries: ShortcutEntries) -> Self {
        let mut skipped = Vec::new();
        let changed = entries
            .iter()
            .filter_map(|(key, value)| Some((Command::from_file_key(key)?, read_shortcuts(key, value, &mut skipped)?)))
            .collect();
        let unknown = entries.keys().filter(|key| Command::from_file_key(key).is_none());
        skipped.extend(unknown.cloned());
        let mut keymap = Self {
            entries,
            changed,
            bindings: HashMap::new(),
            labels: HashMap::new(),
            skipped,
        };
        keymap.bindings = keymap.collect_bindings();
        keymap.labels = Command::ALL.iter().filter_map(|command| Some((*command, keymap.find_label(*command)?))).collect();
        keymap
    }

    fn collect_bindings(&self) -> HashMap<KeyPress, Vec<Binding>> {
        let mut bindings: HashMap<KeyPress, Vec<Binding>> = HashMap::new();
        for command in Command::ALL.iter().copied().filter(|command| !command.is_handled_by_clipboard()) {
            for shortcut in self.shortcuts(command).iter().copied() {
                bindings.entry(shortcut.first).or_default().push(Binding { command, shortcut });
            }
        }
        for alternatives in bindings.values_mut() {
            alternatives.sort_by_key(|binding| binding.rank());
        }
        bindings
    }

    /// The first shortcut that no other command takes away.
    fn find_label(&self, command: Command) -> Option<String> {
        let is_free = |shortcut: &&Shortcut| !self.conflicts(command, **shortcut).iter().any(|other| other.goes_first);
        self.shortcuts(command).iter().find(is_free).map(|shortcut| shortcut.label())
    }

    pub fn shortcuts(&self, command: Command) -> &[Shortcut] {
        self.changed.get(&command).map_or(command.built_in_shortcuts(), Vec::as_slice)
    }

    pub fn is_changed(&self, command: Command) -> bool {
        self.shortcuts(command) != command.built_in_shortcuts()
    }

    /// The shortcut to show next to a command.
    pub fn label(&self, command: Command) -> Option<&str> {
        self.labels.get(&command).map(String::as_str)
    }

    /// Text for a tooltip, such as `Search (Ctrl+Shift+F)`.
    pub fn with_label(&self, name: &str, command: Command) -> String {
        match self.label(command) {
            Some(shortcut) => format!("{name} ({shortcut})"),
            None => name.to_owned(),
        }
    }

    pub fn find_command(
        &self,
        pending: Option<KeyPress>,
        pressed: KeyPress,
        is_active: impl Fn(Scope) -> bool,
    ) -> KeyLookup {
        let first = pending.unwrap_or(pressed);
        let mut candidates = self
            .bindings
            .get(&first)
            .into_iter()
            .flatten()
            .filter(|binding| is_active(binding.command.scope()));
        let found = match pending {
            Some(_) => candidates.find(|binding| binding.shortcut.second == Some(pressed)),
            None => candidates.next(),
        };
        match found {
            Some(binding) if pending.is_none() && binding.shortcut.second.is_some() => KeyLookup::WaitForSecond,
            Some(binding) => KeyLookup::Run(binding.command),
            None => KeyLookup::None,
        }
    }

    /// Other commands that a shortcut of this command gets in the way of. It may be a new one.
    pub fn conflicts(&self, command: Command, shortcut: Shortcut) -> Vec<Conflict> {
        let rank = Binding { command, shortcut }.rank();
        let others = self.bindings.get(&shortcut.first).into_iter().flatten();
        let mut conflicts: Vec<Conflict> = Vec::new();
        for other in others.filter(|other| other.command != command && other.shortcut.collides_with(shortcut)) {
            if conflicts.iter().all(|known| known.command != other.command) {
                conflicts.push(Conflict { command: other.command, goes_first: other.rank() < rank });
            }
        }
        conflicts
    }

    /// What the file has to contain for a command to have these shortcuts. Entries that could
    /// not be read stay, because they may be mistyped or belong to a newer version.
    pub fn entries_with(&self, command: Command, shortcuts: &[Shortcut]) -> Result<ShortcutEntries, String> {
        let key = command.file_key();
        let mut entries = self.entries.clone();
        let unreadable: Vec<Value> = entries
            .remove(&key)
            .iter()
            .flat_map(listed_values)
            .filter(|value| read_shortcut(value).is_none())
            .cloned()
            .collect();
        let is_built_in = shortcuts == command.built_in_shortcuts();
        // Such a list is taken for a mistake and does not replace the built-in shortcuts.
        if let ([], [first, ..], false) = (shortcuts, unreadable.as_slice(), is_built_in) {
            return Err(format!(
                "{} cannot be left without a shortcut while shortcuts.json has {} for it. Correct or remove that first.",
                command.menu_label(),
                describe(first)
            ));
        }
        let mut values: Vec<Value> = Vec::new();
        if !is_built_in {
            values.extend(shortcuts.iter().map(|shortcut| Value::String(shortcut.label())));
        }
        values.extend(unreadable);
        if !is_built_in || !values.is_empty() {
            entries.insert(key, Value::Array(values));
        }
        Ok(entries)
    }

    /// Names the entries of the file that have no effect.
    pub fn describe_skipped(&self) -> Option<String> {
        if self.skipped.is_empty() {
            return None;
        }
        let named = &self.skipped[..self.skipped.len().min(MAX_NAMED_ENTRIES)];
        let more = match self.skipped.len() - named.len() {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        Some(format!("Some entries of shortcuts.json were skipped: {}{more}.", named.join(", ")))
    }
}

impl Binding {
    /// Lower goes first: what the user has set, then shortcuts that need no second key press.
    fn rank(&self) -> (bool, bool, usize) {
        let is_built_in = self.command.built_in_shortcuts().contains(&self.shortcut);
        (is_built_in, self.shortcut.second.is_some(), self.command as usize)
    }
}

/// Returns nothing when the entry has no effect.
fn read_shortcuts(key: &str, value: &Value, skipped: &mut Vec<String>) -> Option<Vec<Shortcut>> {
    if Command::from_file_key(key).is_some_and(Command::is_handled_by_clipboard) {
        skipped.push(key.to_owned());
        return None;
    }
    let mut shortcuts = Vec::new();
    let mut has_unreadable = false;
    for listed in listed_values(value) {
        match read_shortcut(listed) {
            Some(shortcut) if shortcuts.contains(&shortcut) => {}
            Some(shortcut) => shortcuts.push(shortcut),
            None => {
                has_unreadable = true;
                skipped.push(format!("{} for {key}", describe(listed)));
            }
        }
    }
    (!shortcuts.is_empty() || !has_unreadable).then_some(shortcuts)
}

/// A single value counts like a list with only that value.
fn listed_values(value: &Value) -> &[Value] {
    match value {
        Value::Array(values) => values,
        single => std::slice::from_ref(single),
    }
}

fn read_shortcut(value: &Value) -> Option<Shortcut> {
    Shortcut::parse(value.as_str()?).filter(|shortcut| shortcut.problem().is_none())
}

fn describe(value: &Value) -> String {
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Key;
    use serde_json::json;

    use crate::app::shortcut::{after_ctrl_k, alt, ctrl};

    fn keymap(entries: Value) -> Keymap {
        Keymap::new(serde_json::from_value(entries).unwrap())
    }

    fn run_everywhere(keymap: &Keymap, shortcut: Shortcut) -> KeyLookup {
        keymap.find_command(None, shortcut.first, |_| true)
    }

    #[test]
    fn two_part_shortcuts_need_both_presses() {
        let keymap = Keymap::default();
        let (first, second) = (ctrl(Key::K).first, ctrl(Key::O).first);
        assert_eq!(keymap.find_command(None, first, |_| true), KeyLookup::WaitForSecond);
        assert_eq!(keymap.find_command(Some(first), second, |_| true), KeyLookup::Run(Command::OpenFolder));
        assert_eq!(keymap.find_command(None, second, |_| true), KeyLookup::Run(Command::OpenFile));
    }

    #[test]
    fn terminals_keep_keys_that_shells_use() {
        let keymap = Keymap::default();
        let in_terminal = |scope| scope == Scope::Always;
        assert_eq!(keymap.find_command(None, ctrl(Key::Z).first, in_terminal), KeyLookup::None);
        let toggle = ctrl(Key::Backtick).first;
        assert_eq!(keymap.find_command(None, toggle, in_terminal), KeyLookup::Run(Command::ToggleTerminal));
    }

    #[test]
    fn entries_replace_the_built_in_shortcuts_of_their_command() {
        let keymap = keymap(json!({ "toggleWordWrap": ["alt+w"], "save": ["Ctrl+S", "Ctrl+K Ctrl+W"], "zoomIn": [] }));
        assert_eq!(run_everywhere(&keymap, alt(Key::W)), KeyLookup::Run(Command::ToggleWordWrap));
        assert_eq!(run_everywhere(&keymap, alt(Key::Z)), KeyLookup::None);
        assert_eq!(run_everywhere(&keymap, ctrl(Key::Plus)), KeyLookup::None);
        assert_eq!(keymap.label(Command::ToggleWordWrap), Some("Alt+W"));
        assert_eq!(keymap.label(Command::ZoomIn), None);
        // The user's Ctrl+K Ctrl+W goes before the built-in one of Close All Editors.
        let (first, second) = (ctrl(Key::K).first, ctrl(Key::W).first);
        assert_eq!(keymap.find_command(Some(first), second, |_| true), KeyLookup::Run(Command::Save));
        assert_eq!(keymap.label(Command::CloseAllEditors), None);
        assert!(keymap.is_changed(Command::ZoomIn) && !keymap.is_changed(Command::ZoomOut));
        assert_eq!(keymap.describe_skipped(), None);
    }

    #[test]
    fn shortcuts_of_the_user_go_before_built_in_ones() {
        let keymap = keymap(json!({ "gitPush": ["Ctrl+P"], "gitPull": ["Ctrl+S Ctrl+P"], "gitFetch": ["Ctrl+K"] }));
        assert_eq!(run_everywhere(&keymap, ctrl(Key::P)), KeyLookup::Run(Command::GitPush));
        assert_eq!(run_everywhere(&keymap, ctrl(Key::S)), KeyLookup::WaitForSecond);
        assert_eq!(run_everywhere(&keymap, ctrl(Key::K)), KeyLookup::Run(Command::GitFetch));
        assert_eq!(keymap.label(Command::QuickOpen), None);
        let conflict = |command, goes_first| vec![Conflict { command, goes_first }];
        assert_eq!(keymap.conflicts(Command::QuickOpen, ctrl(Key::P)), conflict(Command::GitPush, true));
        assert_eq!(keymap.conflicts(Command::GitPush, ctrl(Key::P)), conflict(Command::QuickOpen, false));
        assert_eq!(keymap.conflicts(Command::Save, ctrl(Key::S)), conflict(Command::GitPull, true));
        assert_eq!(keymap.conflicts(Command::SelectTheme, after_ctrl_k(ctrl(Key::T))), conflict(Command::GitFetch, true));
        assert_eq!(keymap.conflicts(Command::Find, ctrl(Key::F)), []);
    }

    #[test]
    fn unreadable_entries_are_named_and_kept() {
        let entries = json!({
            "flyToTheMoon": ["Ctrl+M"], "cut": ["Ctrl+Q"], "save": ["Ctrl+Alt+S", "Hyper+S", 7], "undo": ["u"],
        });
        let keymap = keymap(entries);
        let message = keymap.describe_skipped().unwrap();
        for part in ["flyToTheMoon", "cut", "\"Hyper+S\" for save", "7 for save", "\"u\" for undo"] {
            assert!(message.contains(part), "{message}");
        }
        assert_eq!(keymap.label(Command::Save), Some("Ctrl+Alt+S"));
        assert_eq!(keymap.label(Command::Undo), Some("Ctrl+Z"));

        let changed = keymap.entries_with(Command::Save, &[ctrl(Key::S)]).unwrap();
        assert_eq!(changed["save"], json!(["Hyper+S", 7]));
        assert_eq!(changed["flyToTheMoon"], json!(["Ctrl+M"]));
        assert_eq!(Keymap::new(changed).label(Command::Save), Some("Ctrl+S"));
        assert!(keymap.entries_with(Command::Save, &[]).unwrap_err().contains("Hyper+S"));
    }

    #[test]
    fn only_differences_from_the_built_in_shortcuts_are_written() {
        let keymap = keymap(json!({ "find": ["Alt+F"] }));
        assert!(keymap.entries_with(Command::Find, &[ctrl(Key::F)]).unwrap().is_empty());
        let without_undo = keymap.entries_with(Command::Undo, &[]).unwrap();
        assert_eq!(json!(without_undo), json!({ "find": ["Alt+F"], "undo": [] }));
    }
}
