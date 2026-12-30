use eframe::egui::{Pos2, Rect, pos2};

use super::{Axis, Edge};

const MIN_GROUP_WIDTH: f32 = 160.0;
const MIN_GROUP_HEIGHT: f32 = 90.0;

/// How editor groups divide their area into nested rows and columns.
///
/// Groups are numbered from left to right and top to bottom, in the order of the tree's leaves.
#[derive(Default)]
pub struct SplitLayout {
    root: Node,
}

#[derive(Default)]
enum Node {
    #[default]
    Group,
    Split { axis: Axis, children: Vec<Child> },
}

struct Child {
    /// Size relative to the other children of the same split.
    share: f32,
    node: Node,
}

/// The draggable space between two children of a split.
pub struct Divider {
    pub axis: Axis,
    pub rect: Rect,
    /// The child indices that lead to the child before the divider.
    pub path: Vec<usize>,
    /// Where the child before the divider starts.
    start: f32,
    /// The size that all children of the split share.
    length: f32,
}

#[derive(Default)]
pub struct Arrangement {
    pub groups: Vec<Rect>,
    pub dividers: Vec<Divider>,
}

impl SplitLayout {
    /// Adds a group at an edge of an existing one. Returns the number of the new group.
    pub fn split(&mut self, group: usize, edge: Edge) -> usize {
        self.root.split(group, edge);
        if edge.is_leading() { group } else { group + 1 }
    }

    /// Removes a group, whose space goes to its neighbours. The last group stays.
    pub fn remove(&mut self, group: usize) {
        self.root.remove(group);
    }

    pub fn arrange(&self, area: Rect, gap: f32) -> Arrangement {
        let mut arrangement = Arrangement::default();
        self.root.arrange(area, gap, &mut Vec::new(), &mut arrangement);
        arrangement
    }

    /// Moves a divider to the pointer, as far as the groups next to it allow.
    pub fn move_divider(&mut self, divider: &Divider, pointer: Pos2) {
        let Some((before, parents)) = divider.path.split_last() else {
            return;
        };
        let Some(children) = self.root.children_at(parents) else {
            return;
        };
        let total: f32 = children.iter().map(|child| child.share).sum();
        let Some([first, second]) = children.get_mut(*before..before + 2) else {
            return;
        };
        let (position, thickness, min_size) = match divider.axis {
            Axis::Horizontal => (pointer.x, divider.rect.width(), MIN_GROUP_WIDTH),
            Axis::Vertical => (pointer.y, divider.rect.height(), MIN_GROUP_HEIGHT),
        };
        let share_per_point = total / divider.length.max(1.0);
        let min_share = min_size * share_per_point;
        let available = first.share + second.share;
        if available < 2.0 * min_share {
            return;
        }
        let wanted = (position - thickness / 2.0 - divider.start) * share_per_point;
        first.share = wanted.clamp(min_share, available - min_share);
        second.share = available - first.share;
    }
}

impl Node {
    fn group_count(&self) -> usize {
        match self {
            Self::Group => 1,
            Self::Split { children, .. } => children.iter().map(|child| child.node.group_count()).sum(),
        }
    }

    fn split(&mut self, group: usize, edge: Edge) {
        let Self::Split { axis, children } = self else {
            let children = (0..2).map(|_| Child { share: 1.0, node: Self::Group }).collect();
            *self = Self::Split { axis: edge.axis(), children };
            return;
        };
        let Some((index, group)) = locate(children, group) else {
            return;
        };
        if *axis != edge.axis() || !matches!(children[index].node, Self::Group) {
            children[index].node.split(group, edge);
            return;
        }
        let average = children.iter().map(|child| child.share).sum::<f32>() / children.len() as f32;
        let position = if edge.is_leading() { index } else { index + 1 };
        children.insert(position, Child { share: average, node: Self::Group });
    }

    fn remove(&mut self, group: usize) {
        let Self::Split { children, .. } = self else {
            return;
        };
        let Some((index, group)) = locate(children, group) else {
            return;
        };
        if matches!(children[index].node, Self::Group) {
            children.remove(index);
        } else {
            children[index].node.remove(group);
        }
        if children.len() == 1 {
            *self = children.remove(0).node;
        }
    }

    fn children_at(&mut self, path: &[usize]) -> Option<&mut Vec<Child>> {
        let Self::Split { children, .. } = self else {
            return None;
        };
        match path.split_first() {
            Some((index, rest)) => children.get_mut(*index)?.node.children_at(rest),
            None => Some(children),
        }
    }

    fn arrange(&self, area: Rect, gap: f32, path: &mut Vec<usize>, arrangement: &mut Arrangement) {
        let Self::Split { axis, children } = self else {
            arrangement.groups.push(area);
            return;
        };
        let (area_start, area_length) = match axis {
            Axis::Horizontal => (area.left(), area.width()),
            Axis::Vertical => (area.top(), area.height()),
        };
        let section = |start: f32, length: f32| match axis {
            Axis::Horizontal => Rect::from_min_max(pos2(start, area.top()), pos2(start + length, area.bottom())),
            Axis::Vertical => Rect::from_min_max(pos2(area.left(), start), pos2(area.right(), start + length)),
        };
        let total: f32 = children.iter().map(|child| child.share).sum();
        let length = (area_length - gap * (children.len() - 1) as f32).max(0.0);
        let mut start = area_start;
        for (index, child) in children.iter().enumerate() {
            let child_length = length * child.share / total;
            path.push(index);
            child.node.arrange(section(start, child_length), gap, path, arrangement);
            if index + 1 < children.len() {
                arrangement.dividers.push(Divider {
                    axis: *axis,
                    rect: section(start + child_length, gap),
                    path: path.clone(),
                    start,
                    length,
                });
            }
            path.pop();
            start += child_length + gap;
        }
    }
}

/// Finds the child that contains a group, and the group's number inside of that child.
fn locate(children: &[Child], mut group: usize) -> Option<(usize, usize)> {
    for (index, child) in children.iter().enumerate() {
        let count = child.node.group_count();
        if group < count {
            return Some((index, group));
        }
        group -= count;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: f32 = 10.0;

    fn area() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1010.0, 610.0))
    }

    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect::from_min_max(pos2(left, top), pos2(right, bottom))
    }

    #[test]
    fn groups_are_numbered_in_reading_order() {
        let mut layout = SplitLayout::default();
        assert_eq!(layout.split(0, Edge::Right), 1);
        assert_eq!(layout.split(0, Edge::Top), 0);
        assert_eq!(
            layout.arrange(area(), GAP).groups,
            [
                rect(0.0, 0.0, 500.0, 300.0),
                rect(0.0, 310.0, 500.0, 610.0),
                rect(510.0, 0.0, 1010.0, 610.0),
            ]
        );
    }

    #[test]
    fn splits_in_one_direction_share_the_space_equally() {
        let mut layout = SplitLayout::default();
        layout.split(0, Edge::Right);
        layout.split(1, Edge::Right);
        let widths = layout.arrange(area(), GAP).groups.into_iter().map(|rect| rect.width().round());
        assert_eq!(widths.collect::<Vec<_>>(), [330.0; 3]);
    }

    #[test]
    fn removed_groups_leave_their_space_to_the_others() {
        let mut layout = SplitLayout::default();
        layout.split(0, Edge::Right);
        layout.split(1, Edge::Bottom);
        layout.remove(1);
        assert_eq!(
            layout.arrange(area(), GAP).groups,
            [rect(0.0, 0.0, 500.0, 610.0), rect(510.0, 0.0, 1010.0, 610.0)]
        );
        layout.remove(0);
        layout.remove(0);
        assert_eq!(layout.arrange(area(), GAP).groups, [area()]);
    }

    #[test]
    fn dividers_follow_the_pointer_and_keep_a_minimum_size() {
        let mut layout = SplitLayout::default();
        layout.split(0, Edge::Right);
        layout.split(1, Edge::Bottom);
        let mut drag = |axis, pointer| {
            let arrangement = layout.arrange(area(), GAP);
            let divider = arrangement.dividers.iter().find(|divider| divider.axis == axis).unwrap();
            layout.move_divider(divider, pointer);
            layout.arrange(area(), GAP).groups
        };
        let groups = drag(Axis::Horizontal, pos2(305.0, 0.0));
        assert_eq!((groups[0].right().round(), groups[1].left().round()), (300.0, 310.0));
        let groups = drag(Axis::Vertical, pos2(0.0, 205.0));
        assert_eq!((groups[1].bottom().round(), groups[2].top().round()), (200.0, 210.0));
        let groups = drag(Axis::Horizontal, pos2(-50.0, 0.0));
        assert_eq!(groups[0].width().round(), MIN_GROUP_WIDTH);
    }
}
