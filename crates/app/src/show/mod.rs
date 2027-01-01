//! What Windows itself can show: small pictures of files, the pages of a PDF, and video and sound.
//! Everything that waits runs in the background; the window only takes what is ready.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as system;
#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
use linux as system;
#[cfg(all(test, windows))]
mod tests;

pub use system::{Pdf, facts, icon, thumb};

/// Blue, green, red and how solid, for every pixel.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

/// What Windows knows about a video or a song without playing it.
#[derive(Default)]
pub struct Facts {
    pub seconds: Option<f64>,
    pub pixels: Option<(u32, u32)>,
    pub title: Option<String>,
    pub artist: Option<String>,
}

pub enum Order {
    Play(bool),
    Seek(f64),
    #[cfg_attr(not(windows), allow(dead_code))]
    Volume(f64),
    /// No larger than this, in pixels of the screen.
    Fit(u32, u32),
    Quit,
    /// What the player of Windows says by itself.
    #[cfg_attr(not(windows), allow(dead_code))]
    Event(u32),
}

#[derive(Default)]
pub struct State {
    pub now: f64,
    pub long: f64,
    pub playing: bool,
    pub ended: bool,
    pub failed: bool,
    /// It failed because there is nothing to hear it with.
    pub deaf: bool,
    /// The newest picture, until it is taken.
    pub frame: Option<Pixels>,
}

/// The side of the thread that plays.
pub struct Out {
    state: Arc<Mutex<State>>,
    wake: async_channel::Sender<()>,
}
impl Out {
    fn say(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock().unwrap());
        let _ = self.wake.try_send(());
    }
}

/// Plays one file, on a thread of its own, for as long as this lives.
pub struct Player {
    orders: Sender<Order>,
    state: Arc<Mutex<State>>,
}
impl Player {
    /// The second says when there is something new to see.
    pub fn new(path: PathBuf, sound_only: bool, volume: f64) -> (Self, async_channel::Receiver<()>) {
        let (orders, heard) = channel();
        let (wake, woken) = async_channel::bounded(1);
        let state: Arc<Mutex<State>> = Arc::default();
        let out = Out { state: state.clone(), wake };
        let _ = orders.send(Order::Volume(volume));
        let own = orders.clone();
        let started = std::thread::Builder::new().name("player".into()).spawn(move || {
            if system::play(&path, sound_only, own, &heard, &out).is_none() {
                out.say(|s| {
                    s.failed = true;
                    s.playing = false;
                });
            }
        });
        if started.is_err() {
            state.lock().unwrap().failed = true;
        }
        (Player { orders, state }, woken)
    }
    pub fn tell(&self, order: Order) {
        let _ = self.orders.send(order);
    }
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.tell(Order::Quit);
    }
}

/// All orders that are waiting, without the places that were only passed while pulling the bar.
fn waiting(first: Option<Order>, heard: &Receiver<Order>) -> Vec<Order> {
    let mut all: Vec<Order> = first.into_iter().chain(heard.try_iter()).collect();
    let last = all.iter().rposition(|o| matches!(o, Order::Seek(_)));
    let mut ix = 0;
    all.retain(|o| {
        ix += 1;
        !matches!(o, Order::Seek(_)) || Some(ix - 1) == last
    });
    all
}

/// The size of something within a box, as large as possible but never larger than it is.
pub fn within(size: (u32, u32), fit: (u32, u32)) -> (u32, u32) {
    let (w, h) = (size.0.max(1) as f64, size.1.max(1) as f64);
    let by = (fit.0 as f64 / w).min(fit.1 as f64 / h).min(1.);
    (((w * by).round() as u32).max(1), ((h * by).round() as u32).max(1))
}

/// Not on this computer yet, as with OneDrive: reading it would fetch it.
pub fn away(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const RECALL: u32 = 0x0040_0000 | 0x0004_0000 | 0x1000;
        std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & RECALL != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

#[cfg(test)]
mod common {
    use super::*;
    #[test]
    fn only_the_last_place_counts() {
        let (tell, heard) = channel();
        for o in [Order::Seek(1.), Order::Play(true), Order::Seek(2.), Order::Seek(3.)] {
            tell.send(o).unwrap();
        }
        let all = waiting(Some(Order::Seek(0.)), &heard);
        assert!(matches!(all[..], [Order::Play(true), Order::Seek(3.)]));
    }
    #[test]
    fn fits() {
        assert_eq!(within((1920, 1080), (960, 960)), (960, 540));
        assert_eq!(within((100, 50), (960, 960)), (100, 50));
        assert_eq!(within((0, 0), (10, 10)), (1, 1));
    }
}
