//! Names for files and paths typed by hand.
use std::path::{Component, Path, PathBuf};

/// Why Windows would refuse a name, or nothing when it is fine.
pub fn wrong_with(name: &str) -> Option<&'static str> {
    const TAKEN: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    if name.trim().is_empty() {
        return Some("A name can't be empty");
    }
    if name.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()) {
        return Some("A name can't contain  \\ / : * ? \" < > |");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("A name can't end with a dot or a space");
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let port = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.len() == 1 && n != "0" && n.chars().all(|c| c.is_ascii_digit()));
    if TAKEN.contains(&stem.as_str()) || port("COM") || port("LPT") {
        return Some("Windows keeps this name for itself");
    }
    if name.encode_utf16().count() > 255 {
        return Some("This name is too long");
    }
    None
}

/// How much of a name is selected when renaming starts: all but the extension.
pub fn stem_len(name: &str, is_dir: bool) -> usize {
    if is_dir {
        return name.len();
    }
    match name.rfind('.') {
        Some(0) | None => name.len(),
        Some(i) => i,
    }
}

/// `New folder`, or `New folder (2)` when that is taken. Names differ by more than their case.
pub fn unused<'a>(want: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: std::collections::HashSet<String> = taken.map(str::to_lowercase).collect();
    let stem = stem_len(want, false);
    let (stem, ext) = want.split_at(stem);
    std::iter::once(want.to_string())
        .chain((2..).map(|n| format!("{stem} ({n}){ext}")))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_default()
}

/// What was typed or pasted as a path, made into one: quotes, `file:///`, `%APPDATA%`, `~`, and
/// anything without a drive starts from the folder that is open.
pub fn typed_path(typed: &str, here: &Path, home: &Path, var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let mut text = typed.trim().trim_matches('"').trim().to_string();
    if text.is_empty() {
        return None;
    }
    if let Some(rest) = text.strip_prefix("file:///") {
        text = percent_decoded(rest);
        if !cfg!(windows) {
            text.insert(0, '/');
        }
    }
    text = with_vars(&text, var);
    if cfg!(windows) {
        text = text.replace('/', "\\");
        let b = text.as_bytes();
        // `C:` alone means the folder a program happens to be in on C. Nobody types it for that.
        if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            text.push('\\');
        }
    }
    let path = match text.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with(['/', '\\']) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ => here.join(&text),
    };
    Some(tidy(&path))
}

/// Takes out `.` and `..` without asking the disk.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn with_vars(text: &str, var: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%').and_then(|end| Some((var(&after[..end]).filter(|_| end > 0)?, end))) {
            Some((value, end)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

fn percent_decoded(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Dropping moves within a drive and copies to another, like Explorer.
pub fn same_drive(a: &Path, b: &Path) -> bool {
    let root = |p: &Path| match p.components().next() {
        Some(Component::Prefix(p)) => p.as_os_str().to_string_lossy().to_uppercase(),
        _ => String::new(),
    };
    root(a) == root(b)
}

/// A folder cannot go into itself or anything in it.
pub fn swallows_itself(from: &[PathBuf], to: &Path) -> bool {
    from.iter().any(|f| to.starts_with(f))
}

/// What dropping something would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Copy,
    Move,
    Nothing,
}

/// Ctrl always copies and Shift always moves. Some programs give out files only to be copied.
pub fn drop_kind(from: &[PathBuf], to: &Path, ctrl: bool, shift: bool, may_move: bool) -> Drop {
    if from.is_empty() || swallows_itself(from, to) {
        return Drop::Nothing;
    }
    if ctrl || !may_move || (!shift && !from.iter().all(|f| same_drive(f, to))) {
        return Drop::Copy;
    }
    if from.iter().all(|f| f.parent() == Some(to)) { Drop::Nothing } else { Drop::Move }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_names() {
        for bad in ["", "  ", "a/b", "a:b", "what?", "dot.", "space ", "con", "NUL.txt", "com1", "a\tb"] {
            assert!(wrong_with(bad).is_some(), "{bad:?}");
        }
        for good in ["a", ".gitignore", "CON artist", "com10", "com0", "é è 日本", "a.b.c", "50%"] {
            assert_eq!(wrong_with(good), None, "{good:?}");
        }
    }
    #[test]
    fn free_names() {
        assert_eq!(unused("New folder", ["a"].into_iter()), "New folder");
        assert_eq!(unused("New folder", ["new FOLDER", "New folder (2)"].into_iter()), "New folder (3)");
        assert_eq!(unused("a.txt", ["a.txt"].into_iter()), "a (2).txt");
    }
    #[test]
    fn extension_is_left_alone() {
        assert_eq!(stem_len("photo.jpg", false), 5);
        assert_eq!(stem_len(".env", false), 4);
        assert_eq!(stem_len("v1.2 files", true), 10);
    }
    #[test]
    fn typed_paths() {
        let var = |v: &str| (v.eq_ignore_ascii_case("data")).then(|| if cfg!(windows) { "D:\\Data".into() } else { "/data".into() });
        let go = |t: &str| {
            let (here, home) = if cfg!(windows) { ("C:\\here", "C:\\Users\\me") } else { ("/here", "/home/me") };
            typed_path(t, here.as_ref(), home.as_ref(), var).map(|p| {
                p.to_string_lossy()
                    .replace('\\', "/")
                    .replace("C:/here", "/here")
                    .replace("C:/Users/me", "/home/me")
                    .replace("D:/Data", "/data")
            })
        };
        let is = |t: &str, p: &str| assert_eq!(go(t).as_deref(), Some(p), "{t:?}");
        is("sub", "/here/sub");
        is("\"sub dir\"", "/here/sub dir");
        is("..", if cfg!(windows) { "C:/" } else { "/" });
        is("%DATA%/x", "/data/x");
        is("100%", "/here/100%");
        is("%nope%", "/here/%nope%");
        is("~", "/home/me");
        is("~/x", "/home/me/x");
        assert_eq!(go("   "), None);
    }
    #[cfg(windows)]
    #[test]
    fn typed_on_windows() {
        let go = |t: &str| typed_path(t, "C:\\here".as_ref(), "C:\\Users\\me".as_ref(), |_| None).unwrap();
        assert_eq!(go("d:"), PathBuf::from("d:\\"));
        assert_eq!(go("file:///C:/My%20Files/a.txt"), PathBuf::from("C:\\My Files\\a.txt"));
        assert_eq!(go("\\\\server\\share\\x"), PathBuf::from("\\\\server\\share\\x"));
        assert!(!same_drive("C:\\a".as_ref(), "D:\\a".as_ref()) && same_drive("c:\\a".as_ref(), "C:\\b".as_ref()));
    }
    #[test]
    fn what_a_drop_does() {
        let (f, to) = ([PathBuf::from("/a/x.png")], Path::new("/b"));
        assert_eq!(drop_kind(&f, to, false, false, true), Drop::Move);
        assert_eq!(drop_kind(&f, to, true, false, true), Drop::Copy);
        assert_eq!(drop_kind(&f, to, false, false, false), Drop::Copy, "only given out to be copied");
        assert_eq!(drop_kind(&f, "/a".as_ref(), false, false, true), Drop::Nothing, "is there already");
        assert_eq!(drop_kind(&f, "/a".as_ref(), true, false, true), Drop::Copy);
        assert_eq!(drop_kind(&["/b".into()], "/b/c".as_ref(), false, false, true), Drop::Nothing);
    }
    #[cfg(windows)]
    #[test]
    fn another_drive_means_copy() {
        let f = [PathBuf::from("D:\\x.png")];
        assert_eq!(drop_kind(&f, "C:\\b".as_ref(), false, false, true), Drop::Copy);
        assert_eq!(drop_kind(&f, "C:\\b".as_ref(), false, true, true), Drop::Move);
        assert_eq!(drop_kind(&f, "d:\\b".as_ref(), false, false, true), Drop::Move);
    }
    #[test]
    fn folders_do_not_eat_themselves() {
        assert!(swallows_itself(&["/a/b".into()], "/a/b/c".as_ref()));
        assert!(swallows_itself(&["/a/b".into()], "/a/b".as_ref()));
        assert!(!swallows_itself(&["/a/b".into()], "/a/bc".as_ref()));
    }
}
