//! What Flow remembers. A plain JSON file that can be edited by hand; a broken or older one
//! falls back to the defaults for whatever is missing.
use crate::listing::Order;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    #[default]
    List,
    Grid,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Off: the preview panel never opens. On: it opens when something is selected that it can show.
    pub preview: bool,
    pub show_hidden: bool,
    pub restore_tabs: bool,
    pub view: View,
    pub order: Order,
    /// `None` until the first start has filled it with the usual folders.
    pub pins: Option<Vec<PathBuf>>,
    pub tabs: Vec<PathBuf>,
    pub active_tab: usize,
    pub window: Option<Place>,
    /// Of what is played, from 0 to 1.
    pub volume: f32,
    pub muted: bool,
    /// Names with their ending: notes.txt instead of notes.
    pub endings: bool,
    /// Less room between the rows of the list.
    pub compact: bool,
    /// New tabs start where you are, instead of at home.
    pub tab_here: bool,
    pub ask_delete: bool,
    /// Fetch new versions by itself.
    pub updates: bool,
    /// The version that was used last, to tell what is new since.
    pub seen: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            preview: true,
            show_hidden: false,
            restore_tabs: true,
            view: View::List,
            order: Order::default(),
            pins: None,
            tabs: Vec::new(),
            active_tab: 0,
            window: None,
            volume: 0.7,
            muted: false,
            endings: true,
            compact: false,
            tab_here: false,
            ask_delete: false,
            updates: true,
            seen: None,
        }
    }
}

pub fn load(file: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(file) else { return Settings::default() };
    match serde_json::from_str(&text) {
        Ok(s) => s,
        Err(_) => {
            // Kept, in case it was edited by hand and has one comma too many.
            let _ = std::fs::copy(file, file.with_extension("broken.json"));
            Settings::default()
        }
    }
}

/// Written beside the old file and then moved over it, so a crash never leaves half a file.
pub fn save(file: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let draft = file.with_extension("tmp");
    std::fs::write(&draft, serde_json::to_vec_pretty(settings)?)?;
    std::fs::rename(draft, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip_and_bad_files() {
        let dir = std::env::temp_dir().join(format!("flow-settings-{}", std::process::id()));
        let file = dir.join("settings.json");
        assert_eq!(load(&file), Settings::default());
        let mut s = Settings { preview: false, view: View::Grid, ..Default::default() };
        s.pins = Some(vec!["/a b/c".into()]);
        save(&file, &s).unwrap();
        save(&file, &s).unwrap();
        assert_eq!(load(&file), s);
        std::fs::write(&file, r#"{"show_hidden":true,"from_the_future":1}"#).unwrap();
        let old = load(&file);
        assert!(old.show_hidden && old.preview, "what is missing keeps its default");
        std::fs::write(&file, "{oops").unwrap();
        assert_eq!(load(&file), Settings::default());
        assert!(dir.join("settings.broken.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
