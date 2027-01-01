//! Which entries are selected, by name, so that a selection survives sorting and changes on disk.
use crate::listing::Entry;
use std::collections::HashSet;

#[derive(Clone, Debug, Default)]
pub struct Selection {
    names: HashSet<String>,
    /// Where the keyboard is.
    cursor: Option<String>,
    /// Where a range starts.
    anchor: Option<String>,
}

impl Selection {
    pub fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }
    pub fn len(&self) -> usize {
        self.names.len()
    }
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
    pub fn cursor(&self, entries: &[Entry]) -> Option<usize> {
        let name = self.cursor.as_ref()?;
        entries.iter().position(|e| e.name == *name)
    }
    /// The entry the preview is about: the only one selected.
    pub fn single<'a>(&self, entries: &'a [Entry]) -> Option<&'a Entry> {
        if self.names.len() != 1 {
            return None;
        }
        entries.iter().find(|e| self.names.contains(&e.name))
    }
    pub fn only(&mut self, name: &str) {
        self.names = HashSet::from([name.to_string()]);
        self.cursor = Some(name.into());
        self.anchor = Some(name.into());
    }
    pub fn toggle(&mut self, name: &str) {
        if !self.names.remove(name) {
            self.names.insert(name.into());
        }
        self.cursor = Some(name.into());
        self.anchor = Some(name.into());
    }
    /// From where the range started to here.
    pub fn extend(&mut self, entries: &[Entry], to: usize) {
        let Some(end) = entries.get(to) else { return };
        let start = self.anchor.as_ref().and_then(|a| entries.iter().position(|e| e.name == *a)).unwrap_or(to);
        self.names = entries[start.min(to)..=start.max(to)].iter().map(|e| e.name.clone()).collect();
        self.cursor = Some(end.name.clone());
        self.anchor = Some(entries[start].name.clone());
    }
    pub fn all(&mut self, entries: &[Entry]) {
        self.names = entries.iter().map(|e| e.name.clone()).collect();
    }
    pub fn names(&self) -> Vec<String> {
        self.names.iter().cloned().collect()
    }
    pub fn set(&mut self, names: Vec<String>) {
        self.cursor = names.first().cloned();
        self.anchor = self.cursor.clone();
        self.names = names.into_iter().collect();
    }
    pub fn clear(&mut self) {
        *self = Selection::default();
    }
    /// Drops what is no longer there.
    pub fn keep(&mut self, entries: &[Entry]) {
        if self.names.is_empty() {
            return;
        }
        let there: HashSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        self.names.retain(|n| there.contains(n.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Kind;

    fn list(names: &[&str]) -> Vec<Entry> {
        names
            .iter()
            .map(|n| Entry { name: n.to_string(), is_dir: false, hidden: false, size: 0, modified: None, kind: Kind::Other })
            .collect()
    }
    #[test]
    fn ranges_turn_around_their_start() {
        let l = list(&["a", "b", "c", "d"]);
        let mut s = Selection::default();
        s.only("b");
        s.extend(&l, 3);
        assert_eq!(s.len(), 3);
        s.extend(&l, 0);
        assert!(s.has("a") && s.has("b") && !s.has("c"));
        assert_eq!(s.cursor(&l), Some(0));
    }
    #[test]
    fn gone_files_are_let_go() {
        let mut s = Selection::default();
        s.all(&list(&["a", "b"]));
        s.keep(&list(&["b"]));
        assert_eq!(s.single(&list(&["b"])).map(|e| e.name.as_str()), Some("b"));
        s.toggle("b");
        assert!(s.is_empty());
    }
}
