//! A stand-in for trying the window on Linux. Good enough for that and nothing else.
use super::{Job, Outcome, Picked, Shared};
use flow_core::names;
use flow_core::undo::Done;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub fn run(job: Job, _: isize, shared: Arc<Shared>, _: bool) -> Outcome {
    let mut out = Outcome::default();
    let result = work(job, &shared, &mut out);
    out.error = result.err().map(|e| e.to_string()).or(shared.stopped().then(String::new));
    out
}

fn free(to: &Path, name: &str) -> PathBuf {
    let there: Vec<String> =
        std::fs::read_dir(to).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    to.join(names::unused(name, there.iter().map(String::as_str)))
}
fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy(&e.path(), &to.join(e.file_name()))?;
        }
        return Ok(());
    }
    std::fs::copy(from, to).map(|_| ())
}

fn work(job: Job, shared: &Shared, out: &mut Outcome) -> std::io::Result<()> {
    let slow = std::env::var_os("FLOW_SLOW").is_some();
    let step = |i: usize, n: usize| {
        for k in 0..if slow { 20 } else { 1 } {
            shared.set((i * 20 + k) as u64, (n * 20) as u64);
            if slow {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        shared.stopped()
    };
    match job {
        Job::Copy { from, to } => {
            for (i, f) in from.iter().enumerate() {
                if step(i, from.len()) {
                    break;
                }
                let t = free(&to, &name(f));
                copy(f, &t)?;
                out.made.push(t);
                out.done = Some(Done::Copied(out.made.clone()));
            }
        }
        Job::Move { from, to } => {
            let mut moved = Vec::new();
            for (i, f) in from.iter().enumerate() {
                if step(i, from.len()) {
                    break;
                }
                let t = free(&to, &name(f));
                std::fs::rename(f, &t)?;
                moved.push((f.clone(), t.clone()));
                out.made.push(t);
                out.done = Some(Done::Moved(moved.clone()));
            }
        }
        Job::Recycle(v) => {
            let bin = std::env::temp_dir().join("flow-bin");
            std::fs::create_dir_all(&bin)?;
            let mut moved = Vec::new();
            for f in v {
                let t = free(&bin, &name(&f));
                std::fs::rename(&f, &t)?;
                moved.push((f, t));
            }
            out.done = Some(Done::Recycled(moved));
        }
        Job::Erase(v) => {
            for f in v {
                if f.is_dir() { std::fs::remove_dir_all(f)? } else { std::fs::remove_file(f)? }
            }
        }
        Job::Rename(p, n) => {
            let t = p.with_file_name(n);
            if t.exists() {
                return Err(std::io::Error::other("That name is taken"));
            }
            std::fs::rename(&p, &t)?;
            out.made.push(t.clone());
            out.done = Some(Done::Renamed(p, t));
        }
        Job::NewFolder(p, n) => {
            let t = p.join(n);
            std::fs::create_dir(&t)?;
            out.made.push(t.clone());
            out.done = Some(Done::Created(t));
        }
        Job::Place(v) => {
            for (f, t) in v {
                std::fs::rename(f, &t)?;
                out.made.push(t);
            }
        }
    }
    Ok(())
}

static CLIP: Mutex<Option<(Vec<PathBuf>, bool)>> = Mutex::new(None);
static STAMP: AtomicU32 = AtomicU32::new(0);

pub fn copy_files(paths: &[PathBuf], cut: bool, _: isize) -> bool {
    *CLIP.lock().unwrap() = Some((paths.to_vec(), cut));
    STAMP.fetch_add(1, Ordering::Relaxed);
    true
}
pub fn copied_files(_: isize) -> Option<(Vec<PathBuf>, bool)> {
    CLIP.lock().unwrap().clone()
}
pub fn clear_clipboard(_: isize) {
    *CLIP.lock().unwrap() = None;
    STAMP.fetch_add(1, Ordering::Relaxed);
}
pub fn clipboard_stamp() -> u32 {
    STAMP.load(Ordering::Relaxed)
}
pub fn windows_menu(_: Vec<PathBuf>, _: Option<PathBuf>) -> Picked {
    Picked::Other
}
pub fn properties(_: Vec<PathBuf>) {}
pub fn take_drops(_: isize) {}
pub fn open_with(_: PathBuf) {}
pub fn drag_out(_: &[PathBuf]) {}
