//! Reading a folder and putting it in order.
//!
//! On Windows the size, date and attributes come with the names, in the same call, so a folder
//! is read in one go without opening a single file.
use crate::kind::{self, Kind};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::Path;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub hidden: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListError {
    Missing,
    Denied,
    NotReady,
}

impl ListError {
    pub fn message(self) -> &'static str {
        match self {
            ListError::Missing => "This folder no longer exists",
            ListError::Denied => "Windows doesn't allow opening this folder",
            ListError::NotReady => "This folder can't be read right now",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub by: SortBy,
    pub descending: bool,
    /// Folders stand between the files instead of before them.
    #[serde(default)]
    pub mixed: bool,
}

impl Default for Order {
    fn default() -> Self {
        Order { by: SortBy::Name, descending: false, mixed: false }
    }
}

impl Order {
    /// What a click on a column does: the same column turns around, another starts the way it is
    /// most useful, which is newest and biggest first.
    pub fn clicked(self, by: SortBy) -> Order {
        if self.by == by {
            Order { descending: !self.descending, ..self }
        } else {
            Order { by, descending: matches!(by, SortBy::Modified | SortBy::Size), ..self }
        }
    }
}

/// Everything in a folder, unsorted, hidden files included.
pub fn read(path: &Path) -> Result<Vec<Entry>, ListError> {
    let items = std::fs::read_dir(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => ListError::Missing,
        std::io::ErrorKind::PermissionDenied => ListError::Denied,
        _ => ListError::NotReady,
    })?;
    let mut entries = Vec::with_capacity(64);
    // One unreadable file must not hide the rest of its folder.
    for item in items.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let Ok(meta) = item.metadata() else { continue };
        let (is_dir, hidden) = look(&item, &meta, &name);
        entries.push(Entry {
            is_dir,
            hidden,
            size: if is_dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            kind: if is_dir { Kind::Folder } else { kind::kind_of(&name) },
            name,
        });
    }
    Ok(entries)
}

#[cfg(windows)]
fn look(_: &std::fs::DirEntry, meta: &std::fs::Metadata, _: &str) -> (bool, bool) {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const DIRECTORY: u32 = 0x10;
    let a = meta.file_attributes();
    // The attribute, not `is_dir()`: that says no to junctions and folder links.
    (a & DIRECTORY != 0, a & HIDDEN != 0)
}

#[cfg(not(windows))]
fn look(item: &std::fs::DirEntry, meta: &std::fs::Metadata, name: &str) -> (bool, bool) {
    let is_dir = meta.is_dir() || (meta.is_symlink() && item.path().is_dir());
    (is_dir, name.starts_with('.'))
}

/// The entries to show, in order.
pub fn arrange(entries: &[Entry], order: Order, show_hidden: bool) -> Vec<Entry> {
    let mut shown: Vec<(Vec<Part>, String, Entry)> = entries
        .iter()
        .filter(|e| show_hidden || !e.hidden)
        .map(|e| {
            let label = if order.by == SortBy::Type { kind::type_label(&e.name, e.is_dir) } else { String::new() };
            (name_key(&e.name), label, e.clone())
        })
        .collect();
    shown.sort_by(|(ka, la, a), (kb, lb, b)| {
        let folders = if order.mixed { Ordering::Equal } else { b.is_dir.cmp(&a.is_dir) };
        folders.then_with(|| {
            let main = match order.by {
                SortBy::Name => Ordering::Equal,
                SortBy::Modified => a.modified.cmp(&b.modified),
                SortBy::Type => la.cmp(lb),
                // Folders have no size to go by, so they stay in the order of their names.
                SortBy::Size => a.size.cmp(&b.size),
            };
            let name = || ka.cmp(kb).then_with(|| a.name.cmp(&b.name));
            match order.by {
                SortBy::Name if order.descending => name().reverse(),
                SortBy::Name => name(),
                _ if order.descending => main.reverse().then_with(name),
                _ => main.then_with(name),
            }
        })
    });
    shown.into_iter().map(|(_, _, e)| e).collect()
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// Digits before text, like Explorer. The length without leading zeros comes first, so
    /// numbers of any length compare without being parsed.
    Number(usize, String),
    Text(String),
}

/// `file2` before `file10`, whatever the case.
fn name_key(name: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = name;
    while let Some(first) = rest.chars().next() {
        let digit = first.is_ascii_digit();
        let end = rest.find(|c: char| c.is_ascii_digit() != digit).unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        parts.push(if digit {
            let n = run.trim_start_matches('0');
            Part::Number(n.len(), n.to_string())
        } else {
            Part::Text(run.to_lowercase())
        });
        rest = after;
    }
    parts
}

/// The next entry whose name starts with what was typed. Repeating one letter walks through all
/// entries that start with it.
pub fn jump(entries: &[Entry], typed: &str, from: Option<usize>) -> Option<usize> {
    let typed = typed.to_lowercase();
    let mut letters = typed.chars();
    let first = letters.next()?;
    let same = typed.chars().count() > 1 && letters.all(|c| c == first);
    let hit = |what: &str, start: usize| {
        (0..entries.len()).map(|i| (start + i) % entries.len()).find(|&i| entries[i].name.to_lowercase().starts_with(what))
    };
    let here = from.unwrap_or(0);
    if typed.chars().count() == 1 {
        return hit(&typed, from.map_or(0, |i| i + 1));
    }
    hit(&typed, here).or_else(|| same.then(|| hit(&first.to_string(), here + 1)).flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn e(name: &str, is_dir: bool, size: u64, age: u64) -> Entry {
        Entry {
            name: name.into(),
            is_dir,
            hidden: name.starts_with('.'),
            size,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age)),
            kind: if is_dir { Kind::Folder } else { kind::kind_of(name) },
        }
    }
    fn names(v: &[Entry]) -> Vec<&str> {
        v.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn numbers_sort_as_numbers_and_folders_lead() {
        let all = [
            e("file10.txt", false, 1, 0),
            e("File2.txt", false, 1, 0),
            e("zeta", true, 0, 0),
            e("file002.txt", false, 1, 0),
            e("1.txt", false, 1, 0),
        ];
        assert_eq!(names(&arrange(&all, Order::default(), false)), ["zeta", "1.txt", "File2.txt", "file002.txt", "file10.txt"]);
    }
    #[test]
    fn huge_numbers_do_not_overflow() {
        let all = [e("99999999999999999999999999.txt", false, 1, 0), e("100000000000000000000000000.txt", false, 1, 0)];
        assert!(names(&arrange(&all, Order::default(), false))[0].starts_with("999"));
    }
    #[test]
    fn hidden_only_when_asked_for() {
        let all = [e(".secret", false, 1, 0), e("a", false, 1, 0)];
        assert_eq!(names(&arrange(&all, Order::default(), false)), ["a"]);
        assert_eq!(arrange(&all, Order::default(), true).len(), 2);
    }
    #[test]
    fn columns() {
        let all = [e("a.txt", false, 5, 10), e("b.txt", false, 50, 5), e("c.txt", false, 1, 1), e("d", true, 0, 9)];
        let by = |by| Order::default().clicked(by);
        assert_eq!(names(&arrange(&all, by(SortBy::Size), false)), ["d", "b.txt", "a.txt", "c.txt"]);
        assert_eq!(names(&arrange(&all, by(SortBy::Modified), false)), ["d", "c.txt", "b.txt", "a.txt"]);
        assert_eq!(names(&arrange(&all, by(SortBy::Size).clicked(SortBy::Size), false)), ["d", "c.txt", "a.txt", "b.txt"]);
        assert_eq!(names(&arrange(&all, by(SortBy::Name), false)), ["d", "c.txt", "b.txt", "a.txt"]);
    }
    #[test]
    fn typing_jumps() {
        let all = [e("Assets", true, 0, 0), e("Builds", true, 0, 0), e("alpha", true, 0, 0), e("bits", true, 0, 0)];
        assert_eq!(jump(&all, "b", None), Some(1));
        assert_eq!(jump(&all, "b", Some(1)), Some(3));
        assert_eq!(jump(&all, "bb", Some(3)), Some(1), "wraps around");
        assert_eq!(jump(&all, "bi", Some(1)), Some(3));
        assert_eq!(jump(&all, "x", Some(1)), None);
        assert_eq!(jump(&[], "b", None), None);
    }
    #[test]
    fn reads_a_real_folder() {
        let dir = std::env::temp_dir().join(format!("flow-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        std::fs::write(dir.join("héllo wörld.txt"), b"12345").unwrap();
        let got = arrange(&read(&dir).unwrap(), Order::default(), true);
        assert_eq!(names(&got), ["inner", "héllo wörld.txt"]);
        assert!(got[0].is_dir && got[1].size == 5 && got[1].modified.is_some());
        assert_eq!(read(&dir.join("gone")), Err(ListError::Missing));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
