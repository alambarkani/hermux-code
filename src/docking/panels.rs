use serde::{Deserialize, Serialize};

use super::Edge;

/// The parts of the window that can be moved to another edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPanel {
    SideBar,
    Terminal,
}

impl DockPanel {
    pub fn label(self) -> &'static str {
        match self {
            Self::SideBar => "Side Bar",
            Self::Terminal => "Panel",
        }
    }

    /// The side bar shows tall lists, so it only goes to the sides.
    pub fn allowed_edges(self) -> &'static [Edge] {
        match self {
            Self::SideBar => &[Edge::Left, Edge::Right],
            Self::Terminal => &[Edge::Bottom, Edge::Left, Edge::Right, Edge::Top],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PanelPlacement {
    side_bar: Edge,
    terminal: Edge,
}

impl Default for PanelPlacement {
    fn default() -> Self {
        Self {
            side_bar: Edge::Left,
            terminal: Edge::Bottom,
        }
    }
}

impl PanelPlacement {
    pub fn edge(&self, panel: DockPanel) -> Edge {
        match panel {
            DockPanel::SideBar => self.side_bar,
            DockPanel::Terminal => self.terminal,
        }
    }

    pub fn dock(&mut self, panel: DockPanel, edge: Edge) {
        if !panel.allowed_edges().contains(&edge) {
            return;
        }
        match panel {
            DockPanel::SideBar => self.side_bar = edge,
            DockPanel::Terminal => self.terminal = edge,
        }
    }
}
