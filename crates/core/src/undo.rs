//! What can be taken back, and how.
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// New files that were not there before. What was replaced or merged is left out: taking that
    /// back would throw away more than was added.
    Copied(Vec<PathBuf>),
    /// From where, and where it is now.
    Moved(Vec<(PathBuf, PathBuf)>),
    Renamed(PathBuf, PathBuf),
    /// Where it was, and where it lies in the Recycle Bin.
    Recycled(Vec<(PathBuf, PathBuf)>),
    Created(PathBuf),
}

/// The work that takes something back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Back {
    /// To the Recycle Bin, never for good.
    Recycle(Vec<PathBuf>),
    /// From, to.
    Move(Vec<(PathBuf, PathBuf)>),
}

impl Done {
    pub fn is_empty(&self) -> bool {
        match self {
            Done::Copied(v) => v.is_empty(),
            Done::Moved(v) | Done::Recycled(v) => v.is_empty(),
            Done::Renamed(..) | Done::Created(_) => false,
        }
    }
    pub fn back(self) -> Back {
        match self {
            Done::Copied(made) => Back::Recycle(made),
            Done::Created(made) => Back::Recycle(vec![made]),
            Done::Moved(v) | Done::Recycled(v) => Back::Move(v.into_iter().map(|(was, is)| (is, was)).collect()),
            Done::Renamed(was, is) => Back::Move(vec![(is, was)]),
        }
    }
    /// For the menu: "Undo delete".
    pub fn word(&self) -> &'static str {
        match self {
            Done::Copied(_) => "copy",
            Done::Moved(_) => "move",
            Done::Renamed(..) => "rename",
            Done::Recycled(_) => "delete",
            Done::Created(_) => "new folder",
        }
    }
}

/// Each has a number, so that a button about one thing never takes back another.
#[derive(Default)]
pub struct Undo {
    all: Vec<(u64, Done)>,
    next: u64,
}

impl Undo {
    pub fn push(&mut self, done: Done) -> Option<u64> {
        if done.is_empty() {
            return None;
        }
        self.next += 1;
        self.all.push((self.next, done));
        if self.all.len() > 50 {
            self.all.remove(0);
        }
        Some(self.next)
    }
    pub fn pop(&mut self) -> Option<Done> {
        self.all.pop().map(|d| d.1)
    }
    pub fn take(&mut self, number: u64) -> Option<Done> {
        let at = self.all.iter().position(|d| d.0 == number)?;
        Some(self.all.remove(at).1)
    }
    pub fn last(&self) -> Option<&Done> {
        self.all.last().map(|d| &d.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_has_a_way_back() {
        let p = |s: &str| PathBuf::from(s);
        let mut u = Undo::default();
        u.push(Done::Copied(vec![]));
        assert_eq!(u.last(), None, "nothing done, nothing to undo");
        u.push(Done::Recycled(vec![(p("/a/x"), p("/bin/$R1"))]));
        u.push(Done::Renamed(p("/a/old"), p("/a/new")));
        assert_eq!(u.pop().unwrap().back(), Back::Move(vec![(p("/a/new"), p("/a/old"))]));
        assert_eq!(u.last().unwrap().word(), "delete");
        assert_eq!(u.pop().unwrap().back(), Back::Move(vec![(p("/bin/$R1"), p("/a/x"))]));
        assert_eq!(Done::Copied(vec![p("/b")]).back(), Back::Recycle(vec![p("/b")]));
    }
    #[test]
    fn a_button_undoes_its_own() {
        let mut u = Undo::default();
        let first = u.push(Done::Created("/a".into())).unwrap();
        u.push(Done::Created("/b".into()));
        assert_eq!(u.take(first), Some(Done::Created("/a".into())));
        assert_eq!(u.take(first), None, "only once");
        assert_eq!(u.pop(), Some(Done::Created("/b".into())));
    }
}
