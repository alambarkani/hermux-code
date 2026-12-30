use std::path::PathBuf;

/// Lines this close count as the same place.
const NEARBY_LINES: usize = 10;
const MAX_PLACES: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

/// Places visited in files, for going back and forward.
#[derive(Default)]
pub struct NavigationHistory {
    places: Vec<Place>,
    current: usize,
}

impl NavigationHistory {
    /// Records where the cursor is. Small movements only update the current place.
    pub fn visit(&mut self, place: Place) {
        if let Some(current) = self.places.get_mut(self.current) {
            if current.path == place.path && current.line.abs_diff(place.line) <= NEARBY_LINES {
                *current = place;
                return;
            }
            self.places.truncate(self.current + 1);
        }
        self.places.push(place);
        if self.places.len() > MAX_PLACES {
            self.places.remove(0);
        }
        self.current = self.places.len() - 1;
    }

    pub fn can_go_back(&self) -> bool {
        self.current > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.current + 1 < self.places.len()
    }

    pub fn go_back(&mut self) -> Option<Place> {
        self.current = self.current.checked_sub(1)?;
        self.places.get(self.current).cloned()
    }

    pub fn go_forward(&mut self) -> Option<Place> {
        if !self.can_go_forward() {
            return None;
        }
        self.current += 1;
        self.places.get(self.current).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(path: &str, line: usize) -> Place {
        Place {
            path: path.into(),
            line,
            column: 0,
        }
    }

    #[test]
    fn history_goes_back_and_forward_and_forgets_the_old_branch() {
        let mut history = NavigationHistory::default();
        for (path, line) in [("a", 1), ("a", 5), ("a", 100), ("b", 0)] {
            history.visit(place(path, line));
        }
        assert_eq!(history.go_back(), Some(place("a", 100)));
        assert_eq!(history.go_back(), Some(place("a", 5)));
        assert_eq!(history.go_back(), None);
        assert_eq!(history.go_forward(), Some(place("a", 100)));
        history.visit(place("c", 0));
        assert!(!history.can_go_forward());
        assert_eq!(history.go_back(), Some(place("a", 100)));
    }
}
