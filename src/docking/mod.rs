//! Where things are docked in the window, without any drawing.

mod edge;
mod panels;
mod split_layout;
mod tabs;

pub use edge::{Axis, Edge};
pub use panels::{DockPanel, PanelPlacement};
pub use split_layout::{Divider, SplitLayout};
pub use tabs::{TabDropTarget, TabPosition};
