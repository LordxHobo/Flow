//! Everything that changes files. On Windows it is Windows that does the work (`windows.rs`), so
//! the Recycle Bin, name conflicts, locked files and administrator prompts are what one is used to.
//! Every job runs on a thread of its own.
use flow_core::undo::{Back, Done};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[cfg(windows)]
#[path = "windows.rs"]
mod imp;
#[cfg(not(windows))]
#[path = "linux.rs"]
mod imp;

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Copy {
        from: Vec<PathBuf>,
        to: PathBuf,
    },
    Move {
        from: Vec<PathBuf>,
        to: PathBuf,
    },
    /// To the Recycle Bin.
    Recycle(Vec<PathBuf>),
    /// For good.
    Erase(Vec<PathBuf>),
    Rename(PathBuf, String),
    NewFolder(PathBuf, String),
    /// Each to its own place. Only for undoing.
    Place(Vec<(PathBuf, PathBuf)>),
}

impl From<Back> for Job {
    fn from(back: Back) -> Job {
        match back {
            Back::Recycle(v) => Job::Recycle(v),
            Back::Move(v) => Job::Place(v),
        }
    }
}

/// What the window and a running job tell each other.
#[derive(Default)]
pub struct Shared {
    /// In thousandths.
    progress: AtomicU32,
    stop: AtomicBool,
}
impl Shared {
    pub fn progress(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / 1000.
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    fn set(&self, done: u64, all: u64) {
        if let Some(p) = (done * 1000).checked_div(all) {
            self.progress.store(p.min(1000) as u32, Ordering::Relaxed);
        }
    }
}

#[derive(Debug, Default)]
pub struct Outcome {
    /// What can be undone. After a stop or an error that is the part that was done.
    pub done: Option<Done>,
    /// Where things are now, to select them.
    pub made: Vec<PathBuf>,
    pub error: Option<String>,
    /// How many of those are not complete, because it was stopped: folders, as a rule.
    pub part: usize,
}

/// `owner` is the window that questions belong to. `quiet` answers them all by itself, for tests.
pub fn run(job: Job, owner: isize, shared: Arc<Shared>, quiet: bool) -> Outcome {
    imp::run(job, owner, shared, quiet)
}

pub use imp::{clear_clipboard, clipboard_stamp, copied_files, copy_files, drag_out, open_with, properties, take_drops, windows_menu};

/// What was picked in the Windows menu that Flow has to do itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    Rename,
    Other,
}

#[cfg(test)]
mod tests;
