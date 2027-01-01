//! What a file is, going by its name alone. Nothing here touches the disk.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Folder,
    Image,
    Video,
    Audio,
    Archive,
    Text,
    Document,
    App,
    Other,
}

/// What the preview panel can show for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    Image,
    Text,
    Pdf,
    Video,
    Audio,
}

/// Where the small picture of a file in the grid comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thumb {
    /// Made from the picture itself.
    Picture,
    /// Its first page.
    Pdf,
    /// Windows, or a program installed there, may know how to make one.
    Windows,
    /// The icon the program brings along.
    Icon,
}

/// The part after the last dot, in lower case. A leading dot does not count: `.gitignore` has none.
pub fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty() && ext.len() <= 12 && !ext.contains(' ')).then(|| ext.to_lowercase())
}

pub fn kind_of(name: &str) -> Kind {
    let Some(ext) = extension(name) else {
        return if is_plain_text_name(name) { Kind::Text } else { Kind::Other };
    };
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "jfif" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tif" | "tiff" | "avif" | "heic" | "heif" | "jxl"
        | "psd" | "psb" | "raw" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "tga" | "dds" | "vtf" => Kind::Image,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "flv" | "mpg" | "mpeg" => Kind::Video,
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "wma" | "aiff" | "mid" => Kind::Audio,
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" | "zst" | "cab" | "iso" | "vpk" => Kind::Archive,
        "exe" | "msi" | "lnk" | "appx" | "msix" | "scr" => Kind::App,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf" | "epub" => Kind::Document,
        e if is_text_extension(e) => Kind::Text,
        _ => Kind::Other,
    }
}

fn is_text_extension(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "log"
            | "csv"
            | "tsv"
            | "json"
            | "jsonc"
            | "xml"
            | "yml"
            | "yaml"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "properties"
            | "rs"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "css"
            | "scss"
            | "less"
            | "html"
            | "htm"
            | "vue"
            | "svelte"
            | "py"
            | "java"
            | "kt"
            | "kts"
            | "swift"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cc"
            | "cs"
            | "go"
            | "rb"
            | "php"
            | "lua"
            | "sql"
            | "sh"
            | "bat"
            | "cmd"
            | "ps1"
            | "gradle"
            | "patch"
            | "diff"
            | "res"
            | "vdf"
            | "srt"
            | "vtt"
            | "ass"
            | "lrc"
            | "gitignore"
            | "dart"
            | "r"
            | "pl"
            | "asm"
            | "glsl"
            | "hlsl"
            | "wgsl"
            | "reg"
            | "url"
            | "lock"
    )
}

fn is_plain_text_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "readme"
            | "license"
            | "licence"
            | "changelog"
            | "makefile"
            | "dockerfile"
            | "notice"
            | "authors"
            | ".gitignore"
            | ".gitattributes"
            | ".editorconfig"
            | ".env"
            | ".npmrc"
            | ".prettierrc"
    )
}

/// Whether, and how, the preview can show this file.
pub fn preview_of(name: &str) -> Option<Preview> {
    match kind_of(name) {
        Kind::Image if extension(name)? == "vtf" => None,
        Kind::Image => Some(Preview::Image),
        Kind::Text => Some(Preview::Text),
        Kind::Video => Some(Preview::Video),
        Kind::Audio => Some(Preview::Audio),
        Kind::Document if extension(name)? == "pdf" => Some(Preview::Pdf),
        _ => None,
    }
}

/// The name without its ending, where the icon and the type already tell what it is.
pub fn short(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() && kind_of(name) != Kind::Other => stem,
        _ => name,
    }
}

pub fn thumb_of(name: &str) -> Option<Thumb> {
    match kind_of(name) {
        Kind::Image => (!matches!(extension(name)?.as_str(), "svg" | "vtf")).then_some(Thumb::Picture),
        Kind::Document if extension(name)? == "pdf" => Some(Thumb::Pdf),
        Kind::Document | Kind::Video | Kind::Audio => Some(Thumb::Windows),
        Kind::App => Some(Thumb::Icon),
        _ => None,
    }
}

/// The text of the Type column.
pub fn type_label(name: &str, is_dir: bool) -> String {
    if is_dir {
        return "Folder".into();
    }
    let Some(ext) = extension(name) else { return "File".into() };
    let known = match ext.as_str() {
        "jpg" | "jpeg" | "jfif" => "JPEG image",
        "md" | "markdown" => "Markdown",
        "txt" => "Text file",
        "exe" => "Application",
        "lnk" | "url" => "Shortcut",
        "msi" => "Installer",
        "dll" => "Library",
        "docx" | "doc" => "Word document",
        "xlsx" | "xls" => "Excel sheet",
        "pptx" | "ppt" => "PowerPoint",
        "js" | "mjs" | "cjs" => "JavaScript",
        "ts" | "tsx" => "TypeScript",
        "py" => "Python",
        "rs" => "Rust",
        "bat" | "cmd" | "ps1" | "sh" => "Script",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let noun = match kind_of(name) {
        Kind::Image => "image",
        Kind::Video => "video",
        Kind::Audio => "audio",
        Kind::Archive => "archive",
        Kind::Document => "document",
        _ => "file",
    };
    format!("{} {noun}", ext.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tell_the_kind() {
        assert_eq!(kind_of("Cover.PNG"), Kind::Image);
        assert_eq!(kind_of("a.tar.gz"), Kind::Archive);
        assert_eq!(kind_of(".gitignore"), Kind::Text);
        assert_eq!(kind_of("README"), Kind::Text);
        assert_eq!(kind_of("no-extension"), Kind::Other);
        assert_eq!(kind_of("0001-Fix.patch"), Kind::Text);
    }
    #[test]
    fn only_what_can_be_shown_has_a_preview() {
        assert_eq!(preview_of("a.jpg"), Some(Preview::Image));
        assert_eq!(preview_of("a.rs"), Some(Preview::Text));
        assert_eq!(preview_of("a.PDF"), Some(Preview::Pdf));
        assert_eq!(preview_of("a.mkv"), Some(Preview::Video));
        assert_eq!(preview_of("a.flac"), Some(Preview::Audio));
        assert_eq!(preview_of("a.zip"), None);
        assert_eq!(preview_of("a.docx"), None);
        assert_eq!(thumb_of("a.docx"), Some(Thumb::Windows));
        assert_eq!(thumb_of("a.exe"), Some(Thumb::Icon));
        assert_eq!(thumb_of("a.svg"), None);
        assert_eq!([short("a.b.mp4"), short(".gitignore"), short("a.qqq"), short("a")], ["a.b", ".gitignore", "a.qqq", "a"]);
    }
    #[test]
    fn labels_read_well() {
        assert_eq!(type_label("a.png", false), "PNG image");
        assert_eq!(type_label("a.jpg", false), "JPEG image");
        assert_eq!(type_label("a.xyz", false), "XYZ file");
        assert_eq!(type_label("a", false), "File");
        assert_eq!(type_label("a.png", true), "Folder");
    }
    #[test]
    fn odd_names_have_no_extension() {
        assert_eq!(extension(".env"), None);
        assert_eq!(extension("ends."), None);
        assert_eq!(extension("Version 1. final draft"), None);
    }
}
