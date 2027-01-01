//! Pictures and text for thumbnails and the preview. Everything here is slow and runs in the background.
use crate::show::{self, Pixels};
use flow_core::kind::{self, Thumb};
use gpui::RenderImage;
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, Limits};
use std::collections::HashMap;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub struct Picture {
    pub image: Arc<RenderImage>,
    /// Of the file, not of the smaller picture made from it.
    pub width: u32,
    pub height: u32,
}

/// For the window. The colours are in the order that Windows draws them in.
pub fn drawn(p: Pixels) -> Option<Picture> {
    let (width, height) = (p.width, p.height);
    let pixels = image::RgbaImage::from_raw(width, height, p.bytes)?;
    Some(Picture { image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])), width, height })
}

/// The picture, turned the way the camera was held and no larger than `max` on its longest side.
/// What Flow cannot read itself, Windows may: photos of phones and cameras, for instance.
pub fn picture(path: &Path, max: u32) -> Option<Picture> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    match read(BufReader::new(file), image::ImageFormat::from_path(path).ok()).or_else(|| layered(path)) {
        Some(full) => shrunk(full, max),
        // How large it really is, Windows does not say along with it.
        None => show::thumb(path, max).and_then(drawn).map(|p| Picture { width: 0, height: 0, ..p }),
    }
}
fn read(file: BufReader<std::fs::File>, named: Option<image::ImageFormat>) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(file).with_guessed_format().ok()?;
    if reader.format().is_none() {
        // A TGA has no mark of its own inside, so there the name has to do.
        reader.set_format(named?);
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().ok();
    let mut full = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        full.apply_orientation(turned);
    }
    Some(full)
}
fn shrunk(full: DynamicImage, max: u32) -> Option<Picture> {
    let (width, height) = (full.width(), full.height());
    let small = if width.max(height) > max { full.thumbnail(max, max) } else { full };
    let mut pixels = small.into_rgba8();
    for p in pixels.pixels_mut() {
        // Windows draws blue first.
        p.0.swap(0, 2);
    }
    Some(Picture { image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])), width, height })
}

/// A Photoshop file, as it looks with all its layers. Photoshop keeps that picture at the end.
fn layered(path: &Path) -> Option<DynamicImage> {
    let mut f = BufReader::new(std::fs::File::open(path).ok()?);
    let mut head = [0u8; 26];
    f.read_exact(&mut head).ok()?;
    let short = |at: usize| u16::from_be_bytes([head[at], head[at + 1]]);
    let long = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap());
    let (version, channels, high, wide) = (short(4), short(12) as usize, long(14) as usize, long(18) as usize);
    let (depth, mode) = (short(22), short(24));
    let colours = match mode {
        1 => 1,
        3 => 3,
        _ => return None,
    };
    let known = &head[..4] == b"8BPS" && (version == 1 || version == 2) && depth == 8 && channels >= colours;
    if !known || wide == 0 || high == 0 || channels > 56 || wide.checked_mul(high)? > 1 << 28 {
        return None;
    }
    let big = version == 2;
    let size = |f: &mut BufReader<std::fs::File>, wide: bool| -> Option<u64> {
        let mut b = [0u8; 8];
        f.read_exact(&mut b[if wide { 0 } else { 4 }..]).ok()?;
        Some(u64::from_be_bytes(b))
    };
    for _ in 0..2 {
        let skip = size(&mut f, false)?;
        f.seek(SeekFrom::Current(skip as i64)).ok()?;
    }
    let layers = size(&mut f, big)?;
    let end = f.stream_position().ok()?.checked_add(layers)?;
    let mut clear = false;
    if layers > if big { 10 } else { 6 } && size(&mut f, big)? > 0 {
        let mut n = [0u8; 2];
        f.read_exact(&mut n).ok()?;
        // That is how it says that the first channel after the colours is how solid everything is.
        clear = i16::from_be_bytes(n) < 0 && channels > colours;
    }
    f.seek(SeekFrom::Start(end)).ok()?;
    let mut how = [0u8; 2];
    f.read_exact(&mut how).ok()?;
    let wanted = colours + clear as usize;
    let area = wide * high;
    let mut planes = vec![0u8; area * wanted];
    match how {
        [0, 0] => f.read_exact(&mut planes).ok()?,
        [0, 1] => {
            let each = if big { 4 } else { 2 };
            let mut counts = vec![0u8; high * channels * each];
            f.read_exact(&mut counts).ok()?;
            let mut packed = Vec::new();
            for (row, count) in planes.chunks_exact_mut(wide).zip(counts.chunks_exact(each)) {
                let count = count.iter().fold(0usize, |n, b| n << 8 | *b as usize);
                if count > wide * 2 + 16 {
                    return None;
                }
                packed.resize(count, 0);
                f.read_exact(&mut packed).ok()?;
                unpack(&packed, row);
            }
        }
        _ => return None,
    }
    let plane = |n: usize| &planes[n * area..(n + 1) * area];
    let (r, g, b) = if colours == 3 { (plane(0), plane(1), plane(2)) } else { (plane(0), plane(0), plane(0)) };
    let solid = clear.then(|| plane(colours));
    let mut out = Vec::with_capacity(area * 4);
    for i in 0..area {
        out.extend([r[i], g[i], b[i], solid.map_or(255, |s| s[i])]);
    }
    image::RgbaImage::from_raw(wide as u32, high as u32, out).map(DynamicImage::ImageRgba8)
}
/// Runs of the same byte, and runs of different ones.
fn unpack(mut from: &[u8], to: &mut [u8]) {
    let mut at = 0;
    while let Some((&n, rest)) = from.split_first() {
        from = rest;
        let n = n as i8;
        if n >= 0 {
            let count = (n as usize + 1).min(from.len()).min(to.len() - at);
            to[at..at + count].copy_from_slice(&from[..count]);
            (from, at) = (&from[count..], at + count);
        } else if n != -128 {
            let Some((&b, rest)) = from.split_first() else { return };
            let count = (1 - n as isize) as usize;
            let end = (at + count).min(to.len());
            to[at..end].fill(b);
            (from, at) = (rest, end);
        }
    }
}

/// The picture in a video or the cover of a song.
pub fn still(path: &Path, max: u32) -> Option<Picture> {
    show::thumb(path, max).and_then(drawn).or_else(|| {
        if show::away(path) {
            return None;
        }
        let bytes = cover(&mut BufReader::new(std::fs::File::open(path).ok()?))?;
        shrunk(image::load_from_memory(&bytes).ok()?, max)
    })
}
/// From the newer kind of tags in an MP3, which Windows does not look into.
fn cover(from: &mut impl Read) -> Option<Vec<u8>> {
    let long = |b: &[u8], bits: u32| b.iter().fold(0usize, |n, b| n << bits | *b as usize);
    let mut head = [0u8; 10];
    from.read_exact(&mut head).ok()?;
    if &head[..3] != b"ID3" || !matches!(head[3], 3 | 4) {
        return None;
    }
    let (bits, size) = (if head[3] == 4 { 7 } else { 8 }, long(&head[6..], 7));
    let mut tag = Vec::new();
    from.take(size.min(64 << 20) as u64).read_to_end(&mut tag).ok()?;
    let mut rest = &tag[..];
    if head[5] & 0x40 != 0 {
        // More about the tag itself. Only the newer kind counts these four bytes along.
        let more = long(rest.get(..4)?, bits) + if head[3] == 4 { 0 } else { 4 };
        rest = rest.get(more..)?;
    }
    let mut found: Option<Vec<u8>> = None;
    while rest.len() > 10 && rest[0] != 0 {
        let (name, size, flags) = (&rest[..4], long(&rest[4..8], bits), rest[9]);
        let Some(body) = rest[10..].get(..size) else { break };
        rest = &rest[10 + size..];
        if name != b"APIC" || (head[3] == 4 && flags & 0x0c != 0) {
            continue;
        }
        let mut body = body.to_vec();
        if head[3] == 4 && flags & 1 != 0 {
            body.drain(..4.min(body.len()));
        }
        if head[5] & 0x80 != 0 || (head[3] == 4 && flags & 2 != 0) {
            // A zero was put after every 0xff, for players from long ago.
            let mut last = 0;
            body.retain(|b| {
                let keep = !(last == 0xff && *b == 0);
                last = *b;
                keep
            });
        }
        let Some(kind) = body.iter().skip(1).position(|b| *b == 0).map(|n| n + 2) else { continue };
        let wide = matches!(body[0], 1 | 2);
        let Some(words) = body.get(kind + 1..) else { continue };
        let end = if wide {
            words.as_chunks::<2>().0.iter().position(|c| *c == [0, 0]).map(|n| n * 2 + 2)
        } else {
            words.iter().position(|b| *b == 0).map(|n| n + 1)
        };
        let Some(end) = end else { continue };
        let picture = words[end..].to_vec();
        // 3 is the front.
        if body[kind] == 3 {
            return Some(picture);
        }
        found.get_or_insert(picture);
    }
    found
}

/// The small picture of any file, for the grid.
pub fn small(path: &Path) -> Option<Picture> {
    let how = kind::thumb_of(&path.file_name()?.to_string_lossy())?;
    if how != Thumb::Icon && show::away(path) {
        // Windows may have a small one without fetching the file.
        return show::thumb(path, THUMB).and_then(drawn);
    }
    match how {
        Thumb::Picture => picture(path, THUMB),
        Thumb::Pdf => show::Pdf::open(path)?.page(0, 240).and_then(drawn),
        Thumb::Windows => still(path, THUMB),
        Thumb::Icon => show::icon(path, 96).and_then(drawn),
    }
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
    fn covers_of_songs() {
        let frame = |kind: u8, flags: u8, data: &[u8]| {
            let mut body = if flags & 1 != 0 { vec![0, 0, 0, 9] } else { Vec::new() };
            body.extend([1]);
            body.extend(b"image/png\0");
            body.push(kind);
            body.extend([0xfe, 0xff]);
            // Written the way the flag says.
            body.extend(if flags & 2 != 0 { &[0][..] } else { &[] });
            body.extend([0, b'x', 0, 0]);
            body.extend(data);
            let mut all = b"APIC".to_vec();
            all.extend([0, 0, (body.len() >> 7) as u8, body.len() as u8 & 0x7f, 0, flags]);
            all.extend(body);
            all
        };
        let tag = |frames: &[Vec<u8>]| {
            let all = frames.concat();
            let mut tag = b"ID3\x04\0\0\0\0".to_vec();
            tag.extend([(all.len() >> 7) as u8, all.len() as u8 & 0x7f]);
            tag.extend(all);
            tag
        };
        let read = |tag: Vec<u8>| cover(&mut &tag[..]);
        assert_eq!(read(tag(&[frame(0, 0, b"back"), frame(3, 0, b"front")])).unwrap(), b"front");
        assert_eq!(read(tag(&[frame(0, 3, &[0xff, 0, 1])])).unwrap(), [0xff, 1]);
        assert_eq!(read(tag(&[])), None);
        // Cut off anywhere, it must not fall over.
        let whole = tag(&[frame(3, 1, b"front")]);
        (0..whole.len()).for_each(|n| drop(read(whole[..n].to_vec())));
    }
    #[test]
    fn photoshop() {
        let file = std::env::temp_dir().join(format!("flow-{}.psd", std::process::id()));
        // 3 wide, 2 high, red and half see-through; packed, with one layer that says so.
        let mut b = b"8BPS\0\x01\0\0\0\0\0\0\0\x04\0\0\0\x02\0\0\0\x03\0\x08\0\x03".to_vec();
        b.extend([0, 0, 0, 0, 0, 0, 0, 4, 9, 9, 9, 9]);
        b.extend([0, 0, 0, 10, 0, 0, 0, 2, 0xff, 0xff, 0, 0, 0, 0]);
        b.extend([0, 1]);
        b.extend([0, 2].repeat(8));
        for v in [200u8, 0, 0, 128] {
            b.extend([0xfe, v, 0xfe, v]);
        }
        std::fs::write(&file, &b).unwrap();
        let p = picture(&file, 200).unwrap();
        assert_eq!((p.width, p.height), (3, 2));
        assert_eq!(&p.image.as_bytes(0).unwrap()[20..], &[0, 0, 200, 128]);
        b.truncate(b.len() - 3);
        std::fs::write(&file, &b).unwrap();
        assert!(picture(&file, 200).is_none(), "cut off");
        std::fs::remove_file(file).unwrap();
        let mut row = [0; 5];
        unpack(&[1, 7, 8, 0x80, 0xff, 9, 5, 1], &mut row);
        assert_eq!(row, [7, 8, 9, 9, 1]);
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
