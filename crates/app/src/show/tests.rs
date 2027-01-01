//! On a real Windows, with files that ffmpeg made.
use super::*;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

pub static NO_CARD: AtomicBool = AtomicBool::new(false);

fn dir() -> PathBuf {
    let dir = std::env::temp_dir().join("flow-show");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn make(name: &str, args: &[&str]) -> Option<PathBuf> {
    let file = dir().join(name);
    let made = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(&file).status();
    made.is_ok_and(|s| s.success()).then_some(file)
}
fn wait(player: &Player, what: impl Fn(&State) -> bool) -> bool {
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(15) {
        if what(&player.state()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = player.state();
    println!("gave up: now {} of {}, playing {}, ended {}, failed {}", s.now, s.long, s.playing, s.ended, s.failed);
    false
}

/// Red for two seconds, then blue.
fn video(name: &str) -> Option<PathBuf> {
    make(
        name,
        &[
            "-f",
            "lavfi",
            "-i",
            "color=red:s=640x360:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=640x360:r=30:d=2",
            "-filter_complex",
            "[0][1]concat=n=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-g",
            "30",
        ],
    )
}
fn plays(file: &Path) {
    let (player, _woken) = Player::new(file.to_path_buf(), false, 0.);
    player.tell(Order::Fit(320, 320));
    assert!(wait(&player, |s| s.frame.is_some()), "a first picture before it plays");
    let first = player.state().frame.take().unwrap();
    assert_eq!((first.width, first.height), (320, 180));
    let middle = |p: &Pixels| <[u8; 4]>::try_from(&p.bytes[(90 * 320 + 160) * 4..][..4]).unwrap();
    assert!(middle(&first)[0] < 60 && middle(&first)[1] < 60 && middle(&first)[2] > 200, "{:?} is not red", middle(&first));
    assert!((player.state().long - 4.).abs() < 0.2);
    player.tell(Order::Seek(3.));
    assert!(wait(&player, |s| s.frame.as_ref().is_some_and(|f| middle(f)[0] > 200)), "blue after skipping");
    player.tell(Order::Fit(160, 160));
    assert!(wait(&player, |s| s.frame.as_ref().is_some_and(|f| f.width == 160)), "the same picture, smaller");
    player.tell(Order::Play(true));
    assert!(wait(&player, |s| s.playing && s.now > 3.1), "it plays");
    assert!(wait(&player, |s| s.ended && !s.playing), "it ends");
    player.tell(Order::Play(true));
    assert!(wait(&player, |s| s.playing && s.now < 2.), "and begins again");
    player.tell(Order::Play(false));
    assert!(wait(&player, |s| !s.playing));
    // The one thing that must never happen: that looking at a file keeps it from being deleted.
    std::fs::rename(file, file.with_extension("away")).expect("renamed while it is open");
    std::fs::remove_file(file.with_extension("away")).expect("deleted while it is open");
}

#[test]
fn video_with_and_without_the_card() {
    let Some(file) = video("a.mp4") else { return println!("no ffmpeg here") };
    plays(&file);
    NO_CARD.store(true, SeqCst);
    let file = video("b.mp4").unwrap();
    plays(&file);
    NO_CARD.store(false, SeqCst);
}
#[test]
fn sound() {
    let Some(file) = make("a.mp3", &["-f", "lavfi", "-i", "sine=440:d=3", "-metadata", "title=A tone", "-metadata", "artist=Nobody"])
    else {
        return println!("no ffmpeg here");
    };
    let facts = facts(&file);
    println!("{:?} {:?} {:?}", facts.seconds, facts.title, facts.artist);
    assert!((facts.seconds.unwrap() - 3.).abs() < 0.3);
    assert_eq!((facts.title.as_deref(), facts.artist.as_deref()), (Some("A tone"), Some("Nobody")));
    let (player, _woken) = Player::new(file.clone(), true, 0.);
    player.tell(Order::Play(true));
    // A machine without a sound card cannot play it, and has to say why.
    assert!(wait(&player, |s| s.failed || s.now > 0.5));
    let (failed, deaf, now) = {
        let s = player.state();
        (s.failed, s.deaf, s.now)
    };
    println!("sound: failed {failed} deaf {deaf} at {now}");
    assert!(!failed || deaf, "it knows why");
    if std::env::var_os("FLOW_HEARS").is_none() {
        return;
    }
    assert!(!player.state().failed, "there is a sound card");
    player.tell(Order::Play(false));
    assert!(wait(&player, |s| !s.playing));
    player.tell(Order::Seek(2.));
    assert!(wait(&player, |s| (s.now - 2.).abs() < 0.2), "skips");
    player.tell(Order::Play(true));
    assert!(wait(&player, |s| s.ended), "and ends");
}
#[test]
fn what_is_no_video_fails() {
    let file = dir().join("no.mp4");
    std::fs::write(&file, "this is no video").unwrap();
    let (player, _woken) = Player::new(file, false, 0.);
    assert!(wait(&player, |s| s.failed));
    assert!(Pdf::open(&dir().join("no.mp4")).is_none());
}
#[test]
fn small_pictures() {
    let Some(file) = video("thumb.mp4") else { return println!("no ffmpeg here") };
    let known = facts(&file);
    println!("video: {:?} {:?}", known.seconds, known.pixels);
    match thumb(&file, 256) {
        Some(p) => println!("video: {} x {}", p.width, p.height),
        None => println!("video: no small picture"),
    }
    let p = icon(Path::new(r"C:\Windows\explorer.exe"), 64).unwrap();
    assert_eq!((p.width, p.height), (64, 64));
    assert!(p.bytes.chunks(4).any(|p| p[3] == 0) && p.bytes.chunks(4).any(|p| p[3] == 255), "see-through around it");
    let text = dir().join("a.txt");
    std::fs::write(&text, "a").unwrap();
    assert!(thumb(&text, 64).is_none());
}

#[test]
fn covers() {
    let Some(cover) = make("cover.jpg", &["-f", "lavfi", "-i", "color=orange:s=400x400", "-frames:v", "1"]) else {
        return println!("no ffmpeg here");
    };
    let cover = cover.to_str().unwrap();
    let mut without = Vec::new();
    for (name, more) in [
        ("v3-front.mp3", &["-id3v2_version", "3", "-metadata:s:v", "comment=Cover (front)"][..]),
        ("v4-front.mp3", &["-metadata:s:v", "comment=Cover (front)"]),
        ("v3.mp3", &["-id3v2_version", "3"]),
        ("v4.mp3", &[]),
        ("a.m4a", &["-c:a", "aac"]),
        ("a.flac", &["-metadata:s:v", "comment=Cover (front)"]),
    ] {
        let start =
            ["-f", "lavfi", "-i", "sine=440:d=3", "-i", cover, "-map", "0", "-map", "1", "-c:v", "copy", "-disposition:v", "attached_pic"];
        let file = make(name, &[&start[..], more].concat()).unwrap();
        let shown = crate::media::small(&file).is_some();
        println!("cover in {name}: {shown}");
        if !shown {
            without.push(name);
        }
    }
    assert!(without.is_empty(), "{without:?}");
}

/// Two pages, the second one wide and dark.
fn pdf() -> Vec<u8> {
    let parts = [
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 400]/Resources<<>>>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 200]/Resources<<>>/Contents 5 0 R>>",
        "<</Length 26>>\nstream\n0 0 1 rg 0 0 400 200 re f \nendstream",
    ];
    let (mut all, mut at) = (String::from("%PDF-1.4\n"), Vec::new());
    for (n, part) in parts.iter().enumerate() {
        at.push(all.len());
        all += &format!("{} 0 obj\n{part}\nendobj\n", n + 1);
    }
    let table = all.len();
    all += "xref\n0 6\n0000000000 65535 f \n";
    at.iter().for_each(|a| all += &format!("{a:010} 00000 n \n"));
    all += &format!("trailer\n<</Size 6/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n");
    all.into_bytes()
}
#[test]
fn pdf_pages() {
    let file = dir().join("a.pdf");
    std::fs::write(&file, pdf()).unwrap();
    let pdf = Pdf::try_open(&file).expect("opens");
    assert_eq!(pdf.sizes.len(), 2);
    assert!((pdf.sizes[0].1 / pdf.sizes[0].0 - 2.).abs() < 0.02);
    let first = pdf.page(0, 100).unwrap();
    assert_eq!((first.width, first.height), (100, 200));
    assert_eq!(first.bytes[..4], [255, 255, 255, 255]);
    let second = pdf.page(1, 100).unwrap();
    assert_eq!((second.width, second.height), (100, 50));
    assert_eq!(second.bytes[second.bytes.len() / 2..][..4], [255, 0, 0, 255]);
    std::fs::remove_file(&file).expect("deleted while it is open");
}
