//! Only for working on Flow itself: stands in for what Windows does, with programs that may be there.
use super::{Facts, Order, Out, Pixels, waiting, within};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

fn read(bytes: &[u8]) -> Option<Pixels> {
    let mut p = image::load_from_memory(bytes).ok()?.into_rgba8();
    p.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(Pixels { width: p.width(), height: p.height(), bytes: p.into_raw() })
}
fn ask(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new(program).args(args).output().ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}
fn still(path: &Path, at: f64, w: u32, h: u32) -> Option<Pixels> {
    let scale = format!("scale={w}:{h}:force_original_aspect_ratio=decrease");
    let at = format!("{at}");
    let args = ["-v", "error", "-ss", &at, "-i", path.to_str()?, "-frames:v", "1", "-vf", &scale, "-f", "image2pipe", "-c:v", "png", "-"];
    read(&ask("ffmpeg", &args)?)
}

pub fn thumb(path: &Path, max: u32) -> Option<Pixels> {
    still(path, 0., max, max)
}
pub fn icon(_: &Path, _: u32) -> Option<Pixels> {
    None
}
pub fn facts(path: &Path) -> Facts {
    let args = ["-v", "error", "-show_entries", "format=duration:stream=width,height", "-of", "default=nk=1:nw=1"];
    let text = path.to_str().and_then(|p| ask("ffprobe", &[&args[..], &[p]].concat())).unwrap_or_default();
    let n: Vec<f64> = String::from_utf8_lossy(&text).lines().filter_map(|l| l.parse().ok()).collect();
    Facts { seconds: n.last().copied(), pixels: (n.len() > 2).then(|| (n[0] as u32, n[1] as u32)), ..Default::default() }
}

pub struct Pdf {
    path: PathBuf,
    pub sizes: Vec<(f32, f32)>,
}
impl Pdf {
    pub fn open(path: &Path) -> Option<Pdf> {
        let text = String::from_utf8(ask("pdfinfo", &["-l", "9999", path.to_str()?])?).ok()?;
        let sizes = text
            .lines()
            .filter(|l| l.starts_with("Page ") && l.contains("size:"))
            .filter_map(|l| {
                let n: Vec<f32> = l.split("size:").nth(1)?.split_whitespace().filter_map(|w| w.parse().ok()).collect();
                Some((*n.first()?, *n.get(1)?))
            })
            .collect();
        Some(Pdf { path: path.to_path_buf(), sizes })
    }
    pub fn page(&self, ix: usize, width: u32) -> Option<Pixels> {
        let (n, width) = ((ix + 1).to_string(), width.to_string());
        read(&ask("pdftoppm", &["-png", "-f", &n, "-l", &n, "-scale-to-x", &width, "-scale-to-y", "-1", self.path.to_str()?])?)
    }
}

pub fn play(path: &Path, sound_only: bool, _: Sender<Order>, heard: &Receiver<Order>, out: &Out) -> Option<()> {
    let facts = facts(path);
    let long = facts.seconds?;
    let (mut now, mut playing, mut fit, mut last) = (0f64, false, (640, 640), Instant::now());
    loop {
        let first = heard.recv_timeout(Duration::from_millis(if playing { 60 } else { 500 })).ok();
        let mut seen = first.is_some();
        for order in waiting(first, heard) {
            match order {
                Order::Play(on) => {
                    if on && now >= long {
                        now = 0.;
                    }
                    playing = on;
                }
                Order::Seek(to) => now = to.clamp(0., long),
                Order::Fit(w, h) => fit = (w, h),
                Order::Quit => return Some(()),
                Order::Volume(_) | Order::Event(_) => {}
            }
        }
        let passed = last.elapsed().as_secs_f64();
        last = Instant::now();
        if playing {
            now += passed;
            playing = now < long;
            now = now.min(long);
            seen = true;
        }
        if seen {
            let frame = facts.pixels.filter(|_| !sound_only).and_then(|size| {
                let (w, h) = within(size, fit);
                still(path, now.min(long - 0.1), w, h)
            });
            out.say(|s| {
                (s.now, s.long, s.playing, s.ended) = (now, long, playing, now >= long);
                s.frame = frame.or(s.frame.take());
            });
        }
    }
}
