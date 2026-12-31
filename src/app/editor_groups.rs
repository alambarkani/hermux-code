use crate::docking::{Edge, SplitLayout, TabDropTarget, TabPosition};
use crate::editor::buffer::BufferId;
use crate::ui::diff_view::DiffView;
use crate::ui::editor::EditorViewState;
use crate::ui::extension_page::{ExtensionPage, ExtensionSection};
use crate::ui::shortcuts_page::ShortcutsPage;

pub enum TabContent {
    Buffer(BufferId),
    Diff(Box<DiffView>),
    Settings,
    Shortcuts(ShortcutsPage),
    Extension(Box<ExtensionPage>),
}

pub struct Tab {
    pub content: TabContent,
    pub view: EditorViewState,
    pub is_preview: bool,
}

impl Tab {
    pub fn new(content: TabContent) -> Self {
        Self {
            content,
            view: EditorViewState::default(),
            is_preview: false,
        }
    }

    pub fn buffer_id(&self) -> Option<BufferId> {
        match self.content {
            TabContent::Buffer(id) => Some(id),
            _ => None,
        }
    }

    pub fn extension_id(&self) -> Option<&str> {
        match &self.content {
            TabContent::Extension(page) => Some(page.id()),
            _ => None,
        }
    }

    fn shows_same_as(&self, other: &Self) -> bool {
        match (&self.content, &other.content) {
            (TabContent::Buffer(id), TabContent::Buffer(other)) => id == other,
            (TabContent::Diff(diff), TabContent::Diff(other)) => diff.path() == other.path(),
            (TabContent::Settings, TabContent::Settings) => true,
            (TabContent::Shortcuts(_), TabContent::Shortcuts(_)) => true,
            (TabContent::Extension(page), TabContent::Extension(other)) => page.id() == other.id(),
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct EditorGroup {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl EditorGroup {
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    fn find_buffer(&self, id: BufferId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.buffer_id() == Some(id))
    }

    fn remove(&mut self, index: usize) -> Tab {
        let tab = self.tabs.remove(index);
        if self.active > index || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        tab
    }
}

/// The editor areas of the window. There is always at least one.
pub struct EditorGroups {
    /// In the order in which `layout` numbers them.
    groups: Vec<EditorGroup>,
    pub layout: SplitLayout,
    active: usize,
}

impl Default for EditorGroups {
    fn default() -> Self {
        Self {
            groups: vec![EditorGroup::default()],
            layout: SplitLayout::default(),
            active: 0,
        }
    }
}

impl EditorGroups {
    pub fn iter(&self) -> impl Iterator<Item = &EditorGroup> {
        self.groups.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut EditorGroup> {
        self.groups.iter_mut()
    }

    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active_group(&self) -> &EditorGroup {
        &self.groups[self.active]
    }

    pub fn active_group_mut(&mut self) -> &mut EditorGroup {
        &mut self.groups[self.active]
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_group().active_tab()
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.active_group_mut().active_tab_mut()
    }

    pub fn focus(&mut self, group: usize) {
        self.active = group.min(self.groups.len() - 1);
    }

    pub fn activate(&mut self, group: usize, tab: usize) {
        self.focus(group);
        let group = self.active_group_mut();
        if tab < group.tabs.len() {
            group.active = tab;
        }
        self.focus_editor();
    }

    /// Gives the keyboard to the active editor on the next frame.
    pub fn focus_editor(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.view.request_focus();
        }
    }

    /// Shows a buffer in the active group, replacing the preview tab when there is one.
    /// Returns the buffer that lost its last tab.
    pub fn show_buffer(&mut self, id: BufferId, is_preview: bool) -> Option<BufferId> {
        let group = self.active_group_mut();
        if let Some(index) = group.find_buffer(id) {
            group.active = index;
            group.tabs[index].is_preview &= is_preview;
            self.focus_editor();
            return None;
        }
        let mut tab = Tab::new(TabContent::Buffer(id));
        tab.is_preview = is_preview;
        let replaced = self.insert(tab, is_preview);
        self.focus_editor();
        self.released_buffer(&replaced?)
    }

    /// The buffer of a removed tab when no other tab shows it.
    fn released_buffer(&self, removed: &Tab) -> Option<BufferId> {
        removed.buffer_id().filter(|id| !self.is_buffer_visible(*id))
    }

    /// Shows an extension like a previewed file. Returns the buffer that lost its last tab.
    pub fn show_extension(&mut self, id: &str, name: &str, section: ExtensionSection) -> Option<BufferId> {
        let group = self.active_group_mut();
        for (index, tab) in group.tabs.iter_mut().enumerate() {
            if let TabContent::Extension(page) = &mut tab.content
                && page.id() == id
            {
                page.section = section;
                group.active = index;
                return None;
            }
        }
        let page = ExtensionPage::new(id.to_owned(), name.to_owned(), section);
        let mut tab = Tab::new(TabContent::Extension(Box::new(page)));
        tab.is_preview = true;
        let replaced = self.insert(tab, true)?;
        self.released_buffer(&replaced)
    }

    pub fn extension_pages(&mut self) -> impl Iterator<Item = &mut ExtensionPage> {
        self.groups.iter_mut().flat_map(|group| &mut group.tabs).filter_map(|tab| match &mut tab.content {
            TabContent::Extension(page) => Some(&mut **page),
            _ => None,
        })
    }

    pub fn show_settings(&mut self) {
        let group = self.active_group_mut();
        let existing = group
            .tabs
            .iter()
            .position(|tab| matches!(tab.content, TabContent::Settings));
        match existing {
            Some(index) => group.active = index,
            None => {
                self.insert(Tab::new(TabContent::Settings), false);
            }
        }
    }

    /// There is only one of these tabs in all groups, because only one shortcut can be recorded.
    pub fn show_shortcuts(&mut self) {
        let is_shortcuts = |tab: &Tab| matches!(tab.content, TabContent::Shortcuts(_));
        let mut groups = self.groups.iter().enumerate();
        let existing = groups.find_map(|(group, content)| Some((group, content.tabs.iter().position(is_shortcuts)?)));
        match existing {
            Some((group, tab)) => {
                self.focus(group);
                self.active_group_mut().active = tab;
            }
            None => {
                self.insert(Tab::new(TabContent::Shortcuts(ShortcutsPage::default())), false);
            }
        }
    }

    pub fn shows_shortcuts(&self) -> bool {
        let mut shown = self.groups.iter().filter_map(EditorGroup::active_tab);
        shown.any(|tab| matches!(tab.content, TabContent::Shortcuts(_)))
    }

    pub fn show_diff(&mut self, view: DiffView) {
        let group = self.active_group_mut();
        let existing = group.tabs.iter().position(
            |tab| matches!(&tab.content, TabContent::Diff(diff) if diff.path() == view.path()),
        );
        match existing {
            Some(index) => group.active = index,
            None => {
                self.insert(Tab::new(TabContent::Diff(Box::new(view))), false);
            }
        }
    }

    fn insert(&mut self, tab: Tab, replaces_preview: bool) -> Option<Tab> {
        let group = self.active_group_mut();
        let preview = group
            .tabs
            .iter()
            .position(|tab| tab.is_preview)
            .filter(|_| replaces_preview);
        if let Some(index) = preview {
            group.active = index;
            return Some(std::mem::replace(&mut group.tabs[index], tab));
        }
        let index = if group.tabs.is_empty() { 0 } else { group.active + 1 };
        group.tabs.insert(index, tab);
        group.active = index;
        None
    }

    /// Opens the active buffer a second time in a new group at an edge of the active one.
    pub fn split(&mut self, edge: Edge) {
        let Some(id) = self.active_tab().and_then(Tab::buffer_id) else {
            return;
        };
        let mut tab = Tab::new(TabContent::Buffer(id));
        if let Some(current) = self.active_tab() {
            tab.view.copy_scroll_from(&current.view);
        }
        self.insert_group(tab, self.active, edge);
        self.focus_editor();
    }

    fn insert_group(&mut self, tab: Tab, beside: usize, edge: Edge) {
        self.active = self.layout.split(beside, edge);
        let group = EditorGroup { tabs: vec![tab], active: 0 };
        self.groups.insert(self.active, group);
    }

    /// Closes a tab. Returns its buffer when no other tab shows it.
    pub fn close_tab(&mut self, group: usize, tab: usize) -> Option<BufferId> {
        let target = self.groups.get_mut(group)?;
        if tab >= target.tabs.len() {
            return None;
        }
        let closed = target.remove(tab);
        self.remove_empty_groups();
        self.focus_editor();
        self.released_buffer(&closed)
    }

    pub fn close_buffer(&mut self, id: BufferId) {
        for group in &mut self.groups {
            while let Some(index) = group.find_buffer(id) {
                group.remove(index);
            }
        }
        self.remove_empty_groups();
        self.focus_editor();
    }

    fn remove_empty_groups(&mut self) {
        let mut index = 0;
        while index < self.groups.len() {
            if self.groups.len() > 1 && self.groups[index].tabs.is_empty() {
                self.groups.remove(index);
                self.layout.remove(index);
                if self.active > index || self.active >= self.groups.len() {
                    self.active = self.active.saturating_sub(1);
                }
            } else {
                index += 1;
            }
        }
    }

    /// Moves a tab within its group, into another group or into a new one.
    pub fn dock_tab(&mut self, from: TabPosition, target: TabDropTarget) {
        let Some(source) = self.groups.get(from.group).filter(|group| from.tab < group.tabs.len()) else {
            return;
        };
        let is_only_tab = source.tabs.len() == 1;
        match target {
            TabDropTarget::TabBar { group, slot } if group == from.group => self.reorder_tab(from, slot),
            TabDropTarget::Group(group) if group == from.group => return,
            TabDropTarget::NewGroup { beside, .. } if beside == from.group && is_only_tab => return,
            TabDropTarget::TabBar { group, slot } => self.move_to_group(from, group, slot),
            TabDropTarget::Group(group) => self.move_to_group(from, group, usize::MAX),
            TabDropTarget::NewGroup { beside, edge } => {
                if beside >= self.groups.len() {
                    return;
                }
                let mut tab = self.groups[from.group].remove(from.tab);
                tab.is_preview = false;
                self.insert_group(tab, beside, edge);
            }
        }
        self.remove_empty_groups();
        self.focus_editor();
    }

    fn reorder_tab(&mut self, from: TabPosition, slot: usize) {
        let group = &mut self.groups[from.group];
        let tab = group.tabs.remove(from.tab);
        let index = if slot > from.tab { slot - 1 } else { slot }.min(group.tabs.len());
        group.tabs.insert(index, tab);
        group.active = index;
        self.active = from.group;
    }

    /// A group that already shows the same content only brings it to the front.
    fn move_to_group(&mut self, from: TabPosition, target: usize, slot: usize) {
        if target >= self.groups.len() {
            return;
        }
        let mut tab = self.groups[from.group].remove(from.tab);
        tab.is_preview = false;
        let group = &mut self.groups[target];
        if let Some(existing) = group.tabs.iter().position(|other| other.shows_same_as(&tab)) {
            group.tabs[existing].is_preview = false;
            group.active = existing;
        } else {
            let index = slot.min(group.tabs.len());
            group.tabs.insert(index, tab);
            group.active = index;
        }
        self.active = target;
    }

    pub fn cycle(&mut self, forward: bool) {
        let group = self.active_group_mut();
        let count = group.tabs.len();
        if count > 0 {
            let step = if forward { 1 } else { count - 1 };
            group.active = (group.active + step) % count;
            self.focus_editor();
        }
    }

    pub fn is_buffer_visible(&self, id: BufferId) -> bool {
        self.groups.iter().any(|group| group.find_buffer(id).is_some())
    }

    pub fn pin_buffer(&mut self, id: BufferId) {
        for group in &mut self.groups {
            if let Some(index) = group.find_buffer(id) {
                group.tabs[index].is_preview = false;
            }
        }
    }

    pub fn close_tabs_without_buffers(&mut self) {
        for group in &mut self.groups {
            while let Some(index) = group.tabs.iter().position(|tab| tab.buffer_id().is_none()) {
                group.remove(index);
            }
        }
        self.remove_empty_groups();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffers(groups: &EditorGroups) -> Vec<Vec<BufferId>> {
        groups
            .iter()
            .map(|group| group.tabs.iter().filter_map(Tab::buffer_id).collect())
            .collect()
    }

    #[test]
    fn previews_are_replaced_and_pinned_tabs_stay() {
        let mut groups = EditorGroups::default();
        assert_eq!(groups.show_buffer(1, true), None);
        assert_eq!(groups.show_buffer(2, true), Some(1));
        groups.pin_buffer(2);
        assert_eq!(groups.show_buffer(3, true), None);
        assert_eq!(buffers(&groups), [[2, 3]]);
    }

    #[test]
    fn a_split_buffer_is_released_with_its_last_tab() {
        let mut groups = EditorGroups::default();
        groups.show_buffer(1, false);
        groups.split(Edge::Right);
        assert_eq!(groups.active_index(), 1);
        assert_eq!(groups.close_tab(1, 0), None);
        assert_eq!((groups.len(), groups.active_index()), (1, 0));
        assert_eq!(groups.close_tab(0, 0), Some(1));
        assert_eq!(groups.len(), 1);
    }

    fn group_with_tabs(ids: impl IntoIterator<Item = BufferId>) -> EditorGroups {
        let mut groups = EditorGroups::default();
        for id in ids {
            groups.show_buffer(id, false);
        }
        groups
    }

    fn position(group: usize, tab: usize) -> TabPosition {
        TabPosition { group, tab }
    }

    #[test]
    fn tabs_are_reordered_within_their_group() {
        let mut groups = group_with_tabs(1..=3);
        groups.dock_tab(position(0, 0), TabDropTarget::TabBar { group: 0, slot: 2 });
        assert_eq!(buffers(&groups), [[2, 1, 3]]);
        groups.dock_tab(position(0, 2), TabDropTarget::TabBar { group: 0, slot: 0 });
        assert_eq!(buffers(&groups), [[3, 2, 1]]);
        assert_eq!(groups.active_tab().and_then(Tab::buffer_id), Some(3));
    }

    #[test]
    fn tabs_move_into_new_and_existing_groups() {
        let mut groups = group_with_tabs(1..=3);
        groups.dock_tab(position(0, 2), TabDropTarget::NewGroup { beside: 0, edge: Edge::Left });
        assert_eq!(buffers(&groups), [vec![3], vec![1, 2]]);
        assert_eq!(groups.active_index(), 0);
        groups.dock_tab(position(1, 0), TabDropTarget::TabBar { group: 0, slot: 0 });
        assert_eq!(buffers(&groups), [vec![1, 3], vec![2]]);
        groups.dock_tab(position(1, 0), TabDropTarget::Group(0));
        assert_eq!(buffers(&groups), [[1, 3, 2]]);
        assert_eq!(groups.active_tab().and_then(Tab::buffer_id), Some(2));
    }

    #[test]
    fn a_group_that_loses_its_last_tab_disappears() {
        let mut groups = group_with_tabs(1..=1);
        groups.split(Edge::Bottom);
        groups.show_buffer(2, false);
        groups.close_tab(1, 0);
        groups.dock_tab(position(0, 0), TabDropTarget::Group(1));
        assert_eq!(buffers(&groups), [[2, 1]]);
        assert_eq!(groups.active_index(), 0);
        assert_eq!(groups.active_tab().and_then(Tab::buffer_id), Some(1));
    }

    #[test]
    fn moving_a_tab_next_to_its_copy_leaves_one_of_them() {
        let mut groups = group_with_tabs(1..=2);
        groups.split(Edge::Right);
        groups.dock_tab(position(0, 1), TabDropTarget::Group(1));
        assert_eq!(buffers(&groups), [[1], [2]]);
    }

    #[test]
    fn the_only_tab_cannot_split_its_own_group() {
        let mut groups = group_with_tabs(1..=1);
        groups.dock_tab(position(0, 0), TabDropTarget::NewGroup { beside: 0, edge: Edge::Right });
        assert_eq!(buffers(&groups), [[1]]);
    }

    #[test]
    fn closing_a_tab_keeps_the_neighbour_active() {
        let mut groups = EditorGroups::default();
        for id in 1..=3 {
            groups.show_buffer(id, false);
        }
        groups.close_tab(0, 2);
        assert_eq!(groups.active_tab().and_then(Tab::buffer_id), Some(2));
        groups.close_tab(0, 0);
        assert_eq!(groups.active_tab().and_then(Tab::buffer_id), Some(2));
    }
}
