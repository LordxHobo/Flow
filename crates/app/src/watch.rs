//! Says when the folder on screen changes. Starting to watch can take a while on a network drive,
//! so it happens on a thread of its own.
use notify::{RecursiveMode, Watcher as _};
use std::path::PathBuf;
use std::sync::mpsc;

pub struct Watcher {
    look: mpsc::Sender<PathBuf>,
}

impl Watcher {
    pub fn new() -> (Self, async_channel::Receiver<PathBuf>) {
        let (look, looks) = mpsc::channel::<PathBuf>();
        let (tell, changes) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("watch".into())
            .spawn(move || {
                // Replaced for every folder; dropping the old one ends its watch.
                let mut _watching = None;
                while let Ok(mut path) = looks.recv() {
                    // Only the last of several quick changes matters.
                    while let Ok(newer) = looks.try_recv() {
                        path = newer;
                    }
                    _watching = None;
                    let (tell, folder) = (tell.clone(), path.clone());
                    let made = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                        // Reading a file is no change. An error, such as too many changes at once, may hide one.
                        if !event.is_ok_and(|e| e.kind.is_access()) {
                            let _ = tell.try_send(folder.clone());
                        }
                    });
                    if let Ok(mut w) = made
                        && w.watch(&path, RecursiveMode::NonRecursive).is_ok()
                    {
                        _watching = Some(w);
                    }
                }
            })
            .expect("a thread for watching folders");
        (Watcher { look }, changes)
    }
    pub fn watch(&self, path: PathBuf) {
        let _ = self.look.send(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[test]
    fn hears_a_new_file() {
        let dir = std::env::temp_dir().join(format!("flow-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (w, changes) = Watcher::new();
        w.watch(dir.clone());
        std::thread::sleep(Duration::from_millis(400));
        std::fs::write(dir.join("new.txt"), "hi").unwrap();
        let start = Instant::now();
        while changes.is_empty() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(changes.try_recv().unwrap(), dir);
        drop(w);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
