//! **Buffers**: the notebooks open at once, as Helix's buffers are. One is
//! on the screen; the others wait, each as it was left (its cursor, its
//! scroll, what its prompt showed), in the order they were opened, for
//! `g n` and `g p` (`:bn`, `:bp`) to go through, `Space b` to choose from
//! and `:bc` to close.
//!
//! Nothing here knows of a terminal: it keeps what is open and says which
//! to show. It is generic so that it can be tested with no notebooks.

use std::path::{Path, PathBuf};

/// The notebooks open, in order: the one on the screen's place is empty
/// (it is the screen's), the others are kept here.
pub struct Buffers<T> {
    slots: Vec<Option<T>>,
    /// the place of the one on the screen, when one is (not while the start
    /// screen is shown)
    at: Option<usize>,
}

impl<T> Default for Buffers<T> {
    fn default() -> Self {
        Buffers { slots: Vec::new(), at: None }
    }
}

/// Whether `a` and `b` are the same file, however each is written.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

impl<T> Buffers<T> {
    /// How many are open, the one on the screen with them.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// The place of the one on the screen.
    pub fn at(&self) -> Option<usize> {
        self.at
    }

    /// Each one's file, in order, `current` being the one on the screen's.
    pub fn paths(&self, current: Option<&Path>, path: impl Fn(&T) -> &Path) -> Vec<PathBuf> {
        self.slots
            .iter()
            .filter_map(|s| match s {
                Some(t) => Some(path(t).to_path_buf()),
                None => current.map(Path::to_path_buf),
            })
            .collect()
    }

    /// The place of the one kept for `file`, if one is.
    pub fn find(&self, file: &Path, path: impl Fn(&T) -> &Path) -> Option<usize> {
        self.slots.iter().position(|s| s.as_ref().is_some_and(|t| same_file(path(t), file)))
    }

    /// A newly opened one on the screen: `current`, if one was on it, is
    /// kept, and the new one goes after it.
    pub fn opened(&mut self, current: Option<T>) {
        match (self.at, current) {
            (Some(at), Some(t)) => {
                self.slots[at] = Some(t);
                self.slots.insert(at + 1, None);
                self.at = Some(at + 1);
            }
            // the start screen, or nothing open yet: at the end
            _ => {
                self.slots.push(None);
                self.at = Some(self.slots.len() - 1);
            }
        }
    }

    /// Go to the one at place `to`: `current` (the one on the screen, if
    /// any) is kept, and what was at `to` is given back to be shown.
    pub fn switch(&mut self, to: usize, current: Option<T>) -> Option<T> {
        let next = self.slots.get_mut(to)?.take()?;
        if let (Some(at), Some(t)) = (self.at, current) {
            self.slots[at] = Some(t);
        }
        self.at = Some(to);
        Some(next)
    }

    /// Keep `t` at place `at` again (the one that was on the screen, once
    /// another is shown in its place).
    pub fn put(&mut self, at: usize, t: T) {
        if let Some(slot) = self.slots.get_mut(at) {
            *slot = Some(t);
        }
    }

    /// The one on the screen is gone for good (deleted): no place is kept
    /// for it.
    pub fn forget(&mut self) {
        if let Some(at) = self.at.take() {
            self.slots.remove(at);
        }
    }

    /// The place `by` from the one on the screen, round the ends: `None`
    /// with fewer than two open.
    pub fn step(&self, by: isize) -> Option<usize> {
        let (at, n) = (self.at?, self.slots.len() as isize);
        (n > 1).then(|| (at as isize + by).rem_euclid(n) as usize)
    }

    /// The one on the screen is gone from the screen to the start screen:
    /// kept, to be gone back to.
    pub fn park(&mut self, current: T) {
        match self.at.take() {
            Some(at) => self.slots[at] = Some(current),
            None => self.slots.push(Some(current)),
        }
    }

    /// The one on the screen is closed (or was deleted): the one to show
    /// in its place, the next one or else the last, if any is left.
    pub fn close(&mut self) -> Option<T> {
        let at = self.at.take()?;
        self.slots.remove(at);
        if self.slots.is_empty() {
            return None;
        }
        let to = at.min(self.slots.len() - 1);
        let next = self.slots[to].take();
        self.at = Some(to);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(s: &String) -> &Path {
        Path::new(s.as_str())
    }

    fn shown(b: &Buffers<String>, current: &str) -> Vec<String> {
        b.paths(Some(Path::new(current)), path).iter().map(|p| p.display().to_string()).collect()
    }

    #[test]
    fn notebooks_open_one_after_another_and_are_gone_through_round_the_ends() {
        let mut b = Buffers::default();
        b.opened(None);
        b.opened(Some("A".to_string()));
        b.opened(Some("B".to_string()));
        // C on the screen, after B
        assert_eq!(shown(&b, "C"), ["A", "B", "C"]);
        assert_eq!(b.at(), Some(2));
        // the next is round the end, the first
        let to = b.step(1).expect("more than one open");
        assert_eq!(to, 0);
        assert_eq!(b.switch(to, Some("C".to_string())).as_deref(), Some("A"));
        assert_eq!(shown(&b, "A"), ["A", "B", "C"]);
        // and the one before the first is the last
        assert_eq!(b.step(-1), Some(2));
        // one opened goes after the one on the screen
        b.opened(Some("A".to_string()));
        assert_eq!(shown(&b, "D"), ["A", "D", "B", "C"]);
        // one open already is found by its file
        assert_eq!(b.find(Path::new("B"), path), Some(2));
        assert_eq!(b.find(Path::new("D"), path), None, "the one on the screen is the screen's");
    }

    #[test]
    fn closing_shows_the_next_or_else_the_last_and_one_alone_has_no_next() {
        let mut b = Buffers::default();
        b.opened(None);
        assert_eq!(b.step(1), None, "one open has no next");
        b.opened(Some("A".to_string()));
        b.opened(Some("B".to_string()));
        // C, the last, closed: B shows
        assert_eq!(b.close().as_deref(), Some("B"));
        assert_eq!(shown(&b, "B"), ["A", "B"]);
        b.switch(0, Some("B".to_string()));
        // A, the first, closed: the next, B
        assert_eq!(b.close().as_deref(), Some("B"));
        assert_eq!(shown(&b, "B"), ["B"]);
        assert_eq!(b.close(), None, "none is left");
        assert!(b.is_empty());
    }

    #[test]
    fn the_start_screen_keeps_what_was_open_to_go_back_to() {
        let mut b = Buffers::default();
        b.opened(None);
        b.opened(Some("A".to_string()));
        b.park("B".to_string());
        assert_eq!(b.at(), None);
        assert_eq!(b.paths(None, path), [PathBuf::from("A"), PathBuf::from("B")]);
        // B again, from the start screen
        let i = b.find(Path::new("B"), path).expect("kept");
        assert_eq!(b.switch(i, None).as_deref(), Some("B"));
        // and a new one from the start screen goes at the end
        b.park("B".to_string());
        b.opened(None);
        assert_eq!(b.len(), 3);
        assert_eq!(b.at(), Some(2));
    }
}
