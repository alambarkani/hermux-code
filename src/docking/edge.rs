use eframe::egui::{Pos2, Rect};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    pub fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Top | Self::Bottom => Axis::Vertical,
        }
    }

    /// Whether something docked here comes before what it is docked to.
    pub fn is_leading(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }

    /// The nearest of the `allowed` edges, if `position` is inside of `area` and at most
    /// `reach` away from that edge. The reach is a share of the area's size.
    pub fn nearest(area: Rect, position: Pos2, allowed: &[Self], reach: f32) -> Option<Self> {
        if !area.contains(position) {
            return None;
        }
        let from_start = (position - area.min) / area.size();
        let distance = |edge: Self| match edge {
            Self::Left => from_start.x,
            Self::Right => 1.0 - from_start.x,
            Self::Top => from_start.y,
            Self::Bottom => 1.0 - from_start.y,
        };
        allowed
            .iter()
            .copied()
            .filter(|edge| distance(*edge) <= reach)
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
    }

    /// The part of `area` next to this edge that takes up `share` of it.
    pub fn strip(self, area: Rect, share: f32) -> Rect {
        let size = area.size() * share;
        let mut strip = area;
        match self {
            Self::Left => strip.set_right(area.left() + size.x),
            Self::Right => strip.set_left(area.right() - size.x),
            Self::Top => strip.set_bottom(area.top() + size.y),
            Self::Bottom => strip.set_top(area.bottom() - size.y),
        }
        strip
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;

    #[test]
    fn the_nearest_allowed_edge_within_reach_is_found() {
        let area = Rect::from_min_max(pos2(100.0, 100.0), pos2(300.0, 200.0));
        let nearest = |x, y, allowed: &[Edge]| Edge::nearest(area, pos2(x, y), allowed, 0.25);
        assert_eq!(nearest(110.0, 150.0, &Edge::ALL), Some(Edge::Left));
        assert_eq!(nearest(290.0, 150.0, &Edge::ALL), Some(Edge::Right));
        assert_eq!(nearest(200.0, 195.0, &Edge::ALL), Some(Edge::Bottom));
        assert_eq!(nearest(200.0, 150.0, &Edge::ALL), None);
        assert_eq!(nearest(90.0, 150.0, &Edge::ALL), None);
        assert_eq!(nearest(110.0, 101.0, &[Edge::Left]), Some(Edge::Left));
    }
}
