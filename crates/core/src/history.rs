//! Where a tab has been.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct History {
    at: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}

impl History {
    pub fn new(at: PathBuf) -> Self {
        History { at, back: Vec::new(), forward: Vec::new() }
    }
    pub fn at(&self) -> &Path {
        &self.at
    }
    /// False when already there.
    pub fn go(&mut self, to: PathBuf) -> bool {
        if to == self.at {
            return false;
        }
        self.back.push(std::mem::replace(&mut self.at, to));
        self.forward.clear();
        if self.back.len() > 200 {
            self.back.remove(0);
        }
        true
    }
    /// Gives the folder that was left, so that it can be selected.
    pub fn back(&mut self) -> Option<PathBuf> {
        let to = self.back.pop()?;
        let left = std::mem::replace(&mut self.at, to);
        self.forward.push(left.clone());
        Some(left)
    }
    pub fn forward(&mut self) -> bool {
        let Some(to) = self.forward.pop() else { return false };
        self.back.push(std::mem::replace(&mut self.at, to));
        true
    }
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

/// The name for a tab: the folder's, or the drive's own.
pub fn title(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.to_string_lossy().trim_end_matches('\\').to_string(),
    }
}

/// Each step from the drive down to the folder, or from Home when the folder is in there.
pub fn crumbs(path: &Path, home: &Path) -> Vec<(String, PathBuf)> {
    let mut steps: Vec<(String, PathBuf)> = Vec::new();
    for step in path.ancestors() {
        if step.as_os_str().is_empty() {
            break;
        }
        if step == home {
            steps.push(("Home".into(), step.into()));
            break;
        }
        steps.push((title(step), step.into()));
    }
    steps.reverse();
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward() {
        let mut h = History::new("/a".into());
        assert!(h.go("/a/b".into()) && !h.go("/a/b".into()));
        h.go("/c".into());
        assert_eq!(h.back(), Some("/c".into()));
        assert_eq!(h.at(), Path::new("/a/b"));
        assert!(h.forward() && !h.can_forward());
        h.back();
        h.go("/d".into());
        assert!(!h.can_forward(), "a new way forgets the old one");
        assert!(h.back().is_some() && h.back().is_some() && h.back().is_none());
    }
    #[test]
    fn steps_start_at_home() {
        let names = |p: &str| crumbs(Path::new(p), Path::new("/u/me")).into_iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(names("/u/me/Projects/Flow"), ["Home", "Projects", "Flow"]);
        assert_eq!(names("/u/me"), ["Home"]);
        assert_eq!(names("/x/y"), ["/", "x", "y"]);
    }
    #[cfg(windows)]
    #[test]
    fn drives_have_names() {
        assert_eq!(title(Path::new("C:\\")), "C:");
        let c = crumbs(Path::new("D:\\Games\\TF2"), Path::new("C:\\Users\\me"));
        assert_eq!(c.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["D:", "Games", "TF2"]);
        assert_eq!(c[0].1, PathBuf::from("D:\\"));
    }
}
