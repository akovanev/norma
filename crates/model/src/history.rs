//! Where the caret has been, for going back and forward: Go → Back and
//! Go → Forward.
//!
//! A place is a path and a position, not an open file: going back may
//! open again a file that has been closed since.

use std::path::{Path, PathBuf};

use crate::buffer::Position;

/// How many places are kept each way. The oldest go first.
const MAX_PLACES: usize = 50;

/// A place in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub position: Position,
}

impl Place {
    pub fn new(path: impl Into<PathBuf>, position: Position) -> Self {
        Self {
            path: path.into(),
            position,
        }
    }

    /// Whether going from one to the other is worth a step: not if they
    /// are on the same line of the same file.
    fn near(&self, other: &Place) -> bool {
        self.path == other.path && self.position.line == other.position.line
    }
}

/// The places left by jumping elsewhere, and those left by going back.
#[derive(Debug, Default)]
pub struct History {
    back: Vec<Place>,
    forward: Vec<Place>,
}

impl History {
    /// Remembers `from`, the place being left by a jump. What was ahead of
    /// it is forgotten, as in a browser.
    pub fn leave(&mut self, from: Place) {
        self.forward.clear();
        if self.back.last().is_some_and(|last| last.near(&from)) {
            self.back.pop();
        }
        push(&mut self.back, from);
    }

    /// The place to go back to from `current`, which can then be gone
    /// forward to. Places on the line of `current` are passed over.
    pub fn back(&mut self, current: Option<Place>) -> Option<Place> {
        step(&mut self.back, &mut self.forward, current)
    }

    /// The place to go forward to from `current`, which can then be gone
    /// back to.
    pub fn forward(&mut self, current: Option<Place>) -> Option<Place> {
        step(&mut self.forward, &mut self.back, current)
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// The places in `old`, or under it if it is a folder, are in `new` now.
    pub fn renamed(&mut self, old: &Path, new: &Path) {
        for place in self.back.iter_mut().chain(&mut self.forward) {
            if let Ok(rest) = place.path.strip_prefix(old) {
                place.path = if rest.as_os_str().is_empty() {
                    new.to_path_buf()
                } else {
                    new.join(rest)
                };
            }
        }
    }

    /// Forgets the places in `path`, or under it if it is a folder.
    pub fn deleted(&mut self, path: &Path) {
        self.back.retain(|place| !place.path.starts_with(path));
        self.forward.retain(|place| !place.path.starts_with(path));
    }
}

fn push(places: &mut Vec<Place>, place: Place) {
    places.push(place);
    if places.len() > MAX_PLACES {
        places.remove(0);
    }
}

/// Takes the newest place from `from` that is not on the line of
/// `current`, and keeps `current` in `to` to come back to.
fn step(from: &mut Vec<Place>, to: &mut Vec<Place>, current: Option<Place>) -> Option<Place> {
    let place = loop {
        let place = from.pop()?;
        if !current.as_ref().is_some_and(|current| current.near(&place)) {
            break place;
        }
    };
    if let Some(current) = current {
        push(to, current);
    }
    Some(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str, line: usize) -> Place {
        Place::new(path, Position::new(line, 0))
    }

    #[test]
    fn back_and_forward_retrace_the_jumps() {
        let mut history = History::default();
        assert!(!history.can_go_back());
        history.leave(at("a", 1));
        history.leave(at("b", 2));
        // Now at c:3.
        assert_eq!(history.back(Some(at("c", 3))), Some(at("b", 2)));
        assert_eq!(history.back(Some(at("b", 2))), Some(at("a", 1)));
        assert_eq!(history.back(Some(at("a", 1))), None);
        assert_eq!(history.forward(Some(at("a", 1))), Some(at("b", 2)));
        assert_eq!(history.forward(Some(at("b", 2))), Some(at("c", 3)));
        assert!(!history.can_go_forward());
    }

    #[test]
    fn a_new_jump_forgets_what_was_ahead() {
        let mut history = History::default();
        history.leave(at("a", 1));
        assert_eq!(history.back(Some(at("b", 1))), Some(at("a", 1)));
        assert!(history.can_go_forward());
        history.leave(at("a", 1));
        assert!(!history.can_go_forward());
    }

    #[test]
    fn places_on_the_same_line_are_one_step() {
        let mut history = History::default();
        history.leave(at("a", 1));
        history.leave(Place::new("a", Position::new(1, 7)));
        history.leave(at("b", 4));
        // From b:4 itself, b:4 is passed over.
        assert_eq!(
            history.back(Some(at("b", 4))),
            Some(Place::new("a", Position::new(1, 7)))
        );
        assert_eq!(history.back(None), None);
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut history = History::default();
        for line in 0..MAX_PLACES + 10 {
            history.leave(at("a", line));
        }
        let mut count = 0;
        while history.back(None).is_some() {
            count += 1;
        }
        assert_eq!(count, MAX_PLACES);
    }

    #[test]
    fn places_follow_renames_and_go_with_deletes() {
        let mut history = History::default();
        history.leave(at("/p/src/a.rs", 1));
        history.leave(at("/p/src/b.rs", 2));
        history.leave(at("/p/notes.txt", 3));
        history.renamed(Path::new("/p/src"), Path::new("/p/lib"));
        history.renamed(Path::new("/p/notes.txt"), Path::new("/p/todo.txt"));
        history.deleted(Path::new("/p/lib/b.rs"));
        assert_eq!(history.back(None), Some(at("/p/todo.txt", 3)));
        assert_eq!(history.back(None), Some(at("/p/lib/a.rs", 1)));
        assert_eq!(history.back(None), None);
    }
}
