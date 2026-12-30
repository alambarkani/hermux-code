use super::Edge;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabPosition {
    pub group: usize,
    pub tab: usize,
}

/// Where a dragged editor tab is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabDropTarget {
    /// Before the tab that is now at `slot`, or at the end if there is none.
    TabBar { group: usize, slot: usize },
    /// Into the group, after its other tabs.
    Group(usize),
    /// Into a new group next to an existing one.
    NewGroup { beside: usize, edge: Edge },
}
