//! Folders that were read before. They are shown at once and checked again in the background.
use crate::listing::Entry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Enough for a day of browsing, and bounded so that huge folders do not pile up.
const FOLDERS: usize = 256;
const ENTRIES: usize = 400_000;

#[derive(Default)]
pub struct Cache {
    known: HashMap<PathBuf, (u64, Arc<Vec<Entry>>)>,
    clock: u64,
    total: usize,
}

impl Cache {
    pub fn get(&mut self, path: &Path) -> Option<Arc<Vec<Entry>>> {
        self.clock += 1;
        let (used, entries) = self.known.get_mut(path)?;
        *used = self.clock;
        Some(entries.clone())
    }
    pub fn put(&mut self, path: PathBuf, entries: Arc<Vec<Entry>>) {
        self.clock += 1;
        self.total += entries.len();
        if let Some((_, old)) = self.known.insert(path, (self.clock, entries)) {
            self.total -= old.len();
        }
        while self.known.len() > 1 && (self.known.len() > FOLDERS || self.total > ENTRIES) {
            let Some(oldest) = self.known.iter().min_by_key(|(_, (used, _))| *used).map(|(p, _)| p.clone()) else { break };
            self.forget(&oldest);
        }
    }
    pub fn forget(&mut self, path: &Path) {
        if let Some((_, old)) = self.known.remove(path) {
            self.total -= old.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_used_goes_first() {
        let mut c = Cache::default();
        for i in 0..FOLDERS {
            c.put(format!("/{i}").into(), Arc::default());
        }
        assert!(c.get(Path::new("/0")).is_some());
        c.put("/new".into(), Arc::default());
        assert!(c.get(Path::new("/0")).is_some(), "was just used");
        assert!(c.get(Path::new("/1")).is_none());
        assert_eq!(c.known.len(), FOLDERS);
    }
}
