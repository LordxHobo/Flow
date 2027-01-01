//! These run against the real thing, so on Windows they fill and empty its Recycle Bin.
use super::*;
use std::path::Path;
use std::sync::atomic::AtomicU32;

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("flow-files-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        // The temporary folder may have a short name such as RUNNER~1.
        let full = std::fs::canonicalize(dir).unwrap();
        Dir(PathBuf::from(full.to_string_lossy().trim_start_matches(r"\\?\").to_string()))
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }
    fn dir(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn go(job: Job) -> Outcome {
    let out = std::thread::spawn(|| run(job, 0, Arc::default(), true)).join().unwrap();
    assert_eq!(out.error, None);
    out
}
fn undo(out: Outcome) -> Outcome {
    go(out.done.expect("something to undo").back().into())
}
fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| format!("{}: {e}", p.display()))
}

#[test]
fn copy_and_back() {
    let d = Dir::new();
    let (a, b) = (d.file("a.txt", "a"), d.dir("tree"));
    d.file("tree/deep/x.txt", "x");
    let to = d.dir("to");
    let out = go(Job::Copy { from: vec![a.clone(), b.clone()], to: to.clone() });
    assert_eq!((read(&to.join("a.txt")).as_str(), read(&to.join("tree/deep/x.txt")).as_str()), ("a", "x"));
    assert_eq!(out.made.len(), 2, "only what was asked for: {out:?}");
    undo(out);
    assert!(!to.join("a.txt").exists() && !to.join("tree").exists());
    assert!(a.exists() && b.join("deep/x.txt").exists());
}

#[test]
fn copy_beside_the_original() {
    let d = Dir::new();
    let a = d.file("a.txt", "a");
    let out = go(Job::Copy { from: vec![a.clone()], to: d.0.clone() });
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 2);
    assert!(out.made[0] != a && out.made[0].exists(), "{out:?}");
    undo(out);
    assert_eq!(read(&a), "a");
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 1);
}

#[test]
fn move_and_back() {
    let d = Dir::new();
    let (a, tree, to) = (d.file("a.txt", "a"), d.dir("tree"), d.dir("to"));
    d.file("tree/x.txt", "x");
    let out = go(Job::Move { from: vec![a.clone(), tree.clone()], to: to.clone() });
    assert!(!a.exists() && !tree.exists() && to.join("a.txt").exists() && to.join("tree/x.txt").exists());
    let back = undo(out);
    assert!(back.made.len() == 2 && a.exists() && tree.join("x.txt").exists() && !to.join("a.txt").exists());
}

#[test]
fn delete_and_back() {
    let d = Dir::new();
    let (a, tree) = (d.file("ä b.txt", "a"), d.dir("tree"));
    d.file("tree/x.txt", "x");
    let out = go(Job::Recycle(vec![a.clone(), tree.clone()]));
    assert!(!a.exists() && !tree.exists());
    match &out.done {
        Some(Done::Recycled(v)) => assert!(v.len() == 2 && v.iter().all(|(_, bin)| bin.exists()), "{v:?}"),
        other => panic!("{other:?}"),
    }
    undo(out);
    assert_eq!((read(&a).as_str(), read(&tree.join("x.txt")).as_str()), ("a", "x"));
}

#[test]
fn erase() {
    let d = Dir::new();
    let tree = d.dir("tree");
    d.file("tree/x.txt", "x");
    let out = go(Job::Erase(vec![tree.clone()]));
    assert!(!tree.exists() && out.done.is_none());
}

#[test]
fn rename_and_back() {
    let d = Dir::new();
    let a = d.file("a.txt", "a");
    let out = go(Job::Rename(a.clone(), "b c.md".into()));
    assert_eq!(out.made, [d.0.join("b c.md")]);
    assert!(!a.exists() && d.0.join("b c.md").exists());
    undo(out);
    assert!(a.exists() && !d.0.join("b c.md").exists());
}

#[cfg(windows)]
#[test]
fn rename_only_the_case() {
    let d = Dir::new();
    let a = d.file("readme.txt", "a");
    go(Job::Rename(a, "README.txt".into()));
    let names: Vec<_> = std::fs::read_dir(&d.0).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["README.txt"]);
}

#[test]
fn new_folder_and_back() {
    let d = Dir::new();
    let out = go(Job::NewFolder(d.0.clone(), "New folder".into()));
    assert_eq!(out.made, [d.0.join("New folder")]);
    assert!(d.0.join("New folder").is_dir());
    undo(out);
    assert!(!d.0.join("New folder").exists());
}

/// Undoing must never take away what was there before.
#[cfg(windows)]
#[test]
fn what_was_merged_or_replaced_is_not_undone() {
    let d = Dir::new();
    let tree = d.dir("tree");
    d.file("tree/new.txt", "new");
    let a = d.file("a.txt", "new");
    let to = d.dir("to");
    d.file("to/tree/old.txt", "old");
    d.file("to/a.txt", "old");
    let out = go(Job::Copy { from: vec![tree, a], to: to.clone() });
    assert_eq!(read(&to.join("a.txt")), "new", "quiet says yes to everything");
    assert!(to.join("tree/old.txt").exists() && to.join("tree/new.txt").exists());
    assert_eq!(out.done, Some(Done::Copied(vec![])), "{out:?}");
}

#[cfg(windows)]
#[test]
fn stopping_stops() {
    let d = Dir::new();
    let from: Vec<PathBuf> = (0..400).map(|i| d.file(&format!("from/{i}.bin"), &"x".repeat(200_000))).collect();
    let to = d.dir("to");
    let shared = Arc::new(Shared::default());
    let (s, t) = (shared.clone(), to.clone());
    let work = std::thread::spawn(move || run(Job::Copy { from, to: t }, 0, s, true));
    while std::fs::read_dir(&to).unwrap().count() < 5 && !work.is_finished() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    shared.stop();
    let out = work.join().unwrap();
    let there = std::fs::read_dir(&to).unwrap().count();
    println!("stopped after {there} of 400: {:?}", out.error);
    assert!(there < 400);
    assert_eq!(out.error.as_deref().unwrap_or_default(), "", "not an error");
    // And what was done until then can still be undone.
    undo(Outcome { error: None, ..out });
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0);
}

/// Starts a job, stops it once `when` is true, and gives what came of it.
#[cfg(windows)]
fn stop_when(job: Job, when: impl Fn(&Shared) -> bool) -> Outcome {
    let shared = Arc::new(Shared::default());
    let s = shared.clone();
    let work = std::thread::spawn(move || run(job, 0, s, true));
    while !when(&shared) && !work.is_finished() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    shared.stop();
    let out = work.join().unwrap();
    println!("stopped at {:.3}: {out:?}", shared.progress());
    assert_eq!(out.error.as_deref(), Some(""), "stopped, and not finished");
    out
}
#[cfg(windows)]
fn files_in(p: &Path) -> usize {
    std::fs::read_dir(p).map_or(0, |d| d.count())
}

#[cfg(windows)]
#[test]
fn stopping_in_one_big_file() {
    let d = Dir::new();
    let big = d.0.join("big.bin");
    std::fs::File::create(&big).unwrap().set_len(6 << 30).unwrap();
    let to = d.dir("to");
    let there = to.join("big.bin");
    let out = stop_when(Job::Copy { from: vec![big.clone()], to: to.clone() }, |s| there.exists() && s.progress() > 0.02);
    println!("left behind: {:?}", there.metadata().map(|m| m.len()));
    assert!(!there.exists(), "half a file is of no use: {out:?}");
    assert!(big.exists() && out.made.is_empty());
}

#[cfg(windows)]
#[test]
fn stopping_in_a_folder() {
    let d = Dir::new();
    for i in 0..400 {
        d.file(&format!("tree/{i}.bin"), &"x".repeat(200_000));
    }
    let (tree, to) = (d.0.join("tree"), d.dir("to"));
    let part = to.join("tree");
    let out = stop_when(Job::Copy { from: vec![tree.clone()], to: to.clone() }, |_| files_in(&part) > 20);
    assert!(part.exists() && files_in(&part) < 400);
    assert_eq!((out.part, out.done.clone()), (1, Some(Done::Copied(vec![part.clone()]))));
    undo(Outcome { error: None, ..out });
    assert!(!part.exists());
    assert_eq!(files_in(&tree), 400);
}

/// To another drive, because within one a folder moves in an instant.
#[cfg(windows)]
#[test]
fn stopping_halfway_to_another_drive() {
    let Some(other) = ["D:\\", "E:\\"].map(PathBuf::from).into_iter().find(|p| std::fs::create_dir(p.join("flow-try")).is_ok()) else {
        println!("no other drive to try it with");
        return;
    };
    let to = Dir(other.join("flow-try"));
    let d = Dir::new();
    for i in 0..400 {
        d.file(&format!("tree/{i}.bin"), &"x".repeat(200_000));
    }
    let (tree, part) = (d.0.join("tree"), to.0.join("tree"));
    let out = stop_when(Job::Move { from: vec![tree.clone()], to: to.0.clone() }, |_| files_in(&part) > 20);
    assert_eq!(out.part, 1);
    println!("{} stayed and {} went", files_in(&tree), files_in(&part));
    let all: std::collections::HashSet<_> =
        [&tree, &part].iter().flat_map(|p| std::fs::read_dir(p).into_iter().flatten().flatten()).map(|e| e.file_name()).collect();
    assert_eq!(all.len(), 400, "nothing is lost");
    undo(Outcome { error: None, ..out });
    assert_eq!(files_in(&tree), 400, "everything is back");
    assert!(!part.exists());
}

#[test]
fn a_missing_file_is_an_error() {
    let d = Dir::new();
    let out = std::thread::spawn({
        let to = d.dir("to");
        let gone = d.0.join("gone.txt");
        || run(Job::Copy { from: vec![gone], to }, 0, Arc::default(), true)
    })
    .join()
    .unwrap();
    assert!(out.error.is_some_and(|e| !e.is_empty()));
}

/// One test, because there is one clipboard.
#[test]
fn clipboard() {
    let d = Dir::new();
    let files = vec![d.file("a.txt", "a"), d.file("ü 日本.txt", "b")];
    let before = clipboard_stamp();
    assert!(copy_files(&files, false, 0));
    assert_ne!(clipboard_stamp(), before);
    assert_eq!(copied_files(0), Some((files.clone(), false)));
    assert!(copy_files(&files, true, 0));
    assert_eq!(copied_files(0), Some((files, true)));
    clear_clipboard(0);
    assert_eq!(copied_files(0), None);
}
