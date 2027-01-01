use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

pub struct Assets;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn icon(name: &str) -> Option<&'static [u8]> {
            match name {
                $(concat!("icons/", $name, ".svg") => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg"))),)*
                _ => None,
            }
        }
        #[cfg(test)]
        const NAMES: &[&str] = &[$($name),*];
    };
}
icons!(
    "folder",
    "folder-line",
    "image",
    "text",
    "document",
    "file",
    "video",
    "audio",
    "archive",
    "app",
    "home",
    "download",
    "desktop",
    "back",
    "forward",
    "up",
    "close",
    "plus",
    "minimize",
    "maximize",
    "restore",
    "list",
    "grid",
    "panel",
    "settings",
    "sort",
    "sort-down",
    "play",
    "pause",
    "sound",
    "mute",
    "large",
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(icon(path).map(Cow::Borrowed))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_icon_is_there() {
        for name in NAMES {
            assert!(icon(&format!("icons/{name}.svg")).is_some_and(|b| b.starts_with(b"<svg")), "{name}");
        }
    }
}
