//! Pictures and text for thumbnails and the preview. Everything here is slow and runs in the background.
use gpui::RenderImage;
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, Limits};
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub struct Picture {
    pub image: Arc<RenderImage>,
    /// Of the file, not of the smaller picture made from it.
    pub width: u32,
    pub height: u32,
}

/// The picture, turned the way the camera was held and no larger than `max` on its longest side.
pub fn picture(path: &Path, max: u32) -> Option<Picture> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().ok();
    let mut full = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        full.apply_orientation(turned);
    }
    let (width, height) = (full.width(), full.height());
    let small = if width.max(height) > max { full.thumbnail(max, max) } else { full };
    let mut pixels = small.into_rgba8();
    for p in pixels.pixels_mut() {
        // Windows draws blue first.
        p.0.swap(0, 2);
    }
    Some(Picture { image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])), width, height })
}

const TEXT_BYTES: u64 = 64 * 1024;
const TEXT_LINES: usize = 300;
const LINE_CHARS: usize = 400;

/// The start of a text file, or `None` when it is no text after all.
pub fn text(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(TEXT_BYTES).read_to_end(&mut bytes).ok()?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Option<String> {
    let wide = |bytes: &[u8], join: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| join(*b)).collect();
        String::from_utf16_lossy(&units)
    };
    let all = match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ if bytes.contains(&0) => return None,
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.to_string(),
            // Cut in the middle of the last character.
            Err(e) if e.error_len().is_none() => String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
            // An old text file: Latin-1 reads right for most of Western Europe.
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        },
    };
    let lines: Vec<String> =
        all.lines().take(TEXT_LINES).map(|l| l.chars().take(LINE_CHARS).collect::<String>().replace('\t', "    ")).collect();
    Some(lines.join("\n"))
}

/// The time makes a changed picture a new one.
pub type Key = (PathBuf, Option<SystemTime>);

enum Slot {
    Waiting,
    Ready(Arc<RenderImage>),
    Failed,
}

pub const THUMB: u32 = 360;
const AT_ONCE: usize = 3;
const KEPT: usize = 600;
const QUEUE: usize = 200;

/// Thumbnails, made only for what is on screen and newest wish first, so that scrolling fast does
/// not leave a long line of pictures nobody looks at any more.
#[derive(Default)]
pub struct Thumbs {
    slots: HashMap<Key, (u64, Slot)>,
    wanted: Vec<Key>,
    running: usize,
    clock: u64,
}

impl Thumbs {
    pub fn get(&mut self, key: &Key) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        match self.slots.get_mut(key) {
            Some((used, slot)) => {
                *used = self.clock;
                match slot {
                    Slot::Ready(image) => Some(image.clone()),
                    _ => None,
                }
            }
            None => {
                self.slots.insert(key.clone(), (self.clock, Slot::Waiting));
                self.wanted.push(key.clone());
                if self.wanted.len() > QUEUE {
                    let old = self.wanted.remove(0);
                    self.slots.remove(&old);
                }
                None
            }
        }
    }
    /// The next one to make, if there is room for it.
    pub fn next(&mut self) -> Option<Key> {
        if self.running >= AT_ONCE {
            return None;
        }
        let key = self.wanted.pop()?;
        self.running += 1;
        Some(key)
    }
    /// Gives back what was thrown out to make room.
    pub fn done(&mut self, key: Key, image: Option<Arc<RenderImage>>) -> Vec<Arc<RenderImage>> {
        self.running -= 1;
        self.slots.insert(key, (self.clock, image.map_or(Slot::Failed, Slot::Ready)));
        let mut out = Vec::new();
        while self.slots.len() > KEPT {
            let oldest = self
                .slots
                .iter()
                .filter(|(_, (_, s))| !matches!(s, Slot::Waiting))
                .min_by_key(|(_, (used, _))| *used)
                .map(|(k, _)| k.clone());
            let Some(oldest) = oldest else { break };
            if let Some((_, Slot::Ready(image))) = self.slots.remove(&oldest) {
                out.push(image);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_in_all_kinds_of_encodings() {
        assert_eq!(decode(b"a\tb\r\nc").unwrap(), "a    b\nc");
        assert_eq!(decode(&[0xff, 0xfe, b'h', 0, b'i', 0]).unwrap(), "hi");
        assert_eq!(decode("né".as_bytes()).unwrap(), "né");
        assert_eq!(decode(&"né".as_bytes()[..2]).unwrap(), "n", "cut in the middle");
        assert_eq!(decode(&[b'n', 0xe9, b' ']).unwrap(), "né ");
        assert_eq!(decode(&[1, 0, 2]), None);
        assert_eq!(decode(b"").unwrap(), "");
    }
    #[test]
    fn pictures_are_made_small() {
        let file = std::env::temp_dir().join(format!("flow-{}.png", std::process::id()));
        image::RgbImage::from_pixel(800, 400, image::Rgb([255, 0, 10])).save(&file).unwrap();
        let p = picture(&file, 200).unwrap();
        assert_eq!((p.width, p.height), (800, 400));
        assert_eq!(p.image.size(0).width.0, 200);
        assert_eq!(&p.image.as_bytes(0).unwrap()[..4], &[10, 0, 255, 255]);
        std::fs::write(&file, b"not a picture").unwrap();
        assert!(picture(&file, 200).is_none());
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn newest_wish_first_and_not_too_many() {
        let key = |n: usize| (PathBuf::from(n.to_string()), None);
        let mut t = Thumbs::default();
        for n in 0..QUEUE + 5 {
            t.get(&key(n));
        }
        assert_eq!(t.next(), Some(key(QUEUE + 4)));
        t.next();
        t.next();
        assert_eq!(t.next(), None);
        t.done(key(QUEUE + 4), None);
        assert!(t.next().is_some());
        assert_eq!(t.wanted.len() + 4, QUEUE);
    }
}
