//! Getting the newest Flow: asking, fetching, trying, and putting it in the place of this one.
//!
//! Windows lets the file of a running program be moved but not be changed. So the old one moves
//! aside, the new one takes its place, and what runs goes on running until the next start.
use crate::app::Flow;
use flow_core::news::{newer, version};
use gpui::{Context, Task};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

const HOME: &str = "https://github.com/LordxHobo/Flow/releases";
/// For the one who wants to fetch it by hand.
pub const PAGE: &str = "https://github.com/LordxHobo/Flow/releases/latest";
const FIRST: Duration = Duration::from_secs(6);
const AGAIN: Duration = Duration::from_secs(4 * 3600);
const LARGEST: u64 = 300 << 20;

/// Said to a new version, to find out whether it starts here at all.
pub const TRY: &str = "--check";
/// Said to it when it takes over, so that it opens the same tabs.
pub const TOOK_OVER: &str = "--updated";

/// Only for trying this out: another version to take this one for.
const PRETEND: &str = "FLOW_PRETEND";
/// The same: another place to ask, which can only be on this computer.
const PLACE: &str = "FLOW_UPDATES";

pub fn this_version() -> String {
    std::env::var(PRETEND).ok().filter(|v| version(v).is_some()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").into())
}

/// Where Flow is. Asked before it moves aside, as the answer could be another one after that.
pub fn exe() -> Option<&'static Path> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().ok()).as_deref()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// No connection, or nothing there.
    Away,
    /// What came is not what was announced, or does not start.
    Broken,
    /// Flow may not change the folder that it is in.
    Denied,
}

#[derive(Default)]
pub enum Update {
    #[default]
    Idle,
    Newest,
    Asking,
    Fetching(String, Arc<AtomicU32>),
    Ready(String),
    Failed(Why),
}

#[derive(serde::Deserialize, Clone, Debug)]
struct Latest {
    version: String,
    sha256: String,
}

impl Flow {
    /// Looks every few hours, for as long as that is wanted.
    pub fn keep_updated(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            clean();
            cx.background_executor().timer(FIRST).await;
            loop {
                let due = this.update(cx, |f, cx| {
                    if f.settings.updates && (!cfg!(debug_assertions) || std::env::var_os(PLACE).is_some()) {
                        f.look_for_update(false, cx);
                    }
                });
                if due.is_err() {
                    return;
                }
                cx.background_executor().timer(AGAIN).await;
            }
        })
    }
    /// `asked`: by the user, who then wants to know how it went.
    pub fn look_for_update(&mut self, asked: bool, cx: &mut Context<Self>) {
        if matches!(self.update, Update::Asking | Update::Fetching(..) | Update::Ready(_)) {
            return;
        }
        self.update = Update::Asking;
        cx.notify();
        let dir = self.file.with_file_name("update");
        self.update_task = Some(cx.spawn(async move |this, cx| {
            let back = cx.background_executor().clone();
            let since = Instant::now();
            let found = back.spawn(async { latest() }).await;
            if asked && since.elapsed() < Duration::from_millis(600) {
                // Or nobody would see that it looked at all.
                back.timer(Duration::from_millis(600) - since.elapsed()).await;
            }
            let new = match found {
                Ok(new) if newer(&new.version, &this_version()) => new,
                other => {
                    let how = match other {
                        Ok(_) => Update::Newest,
                        Err(why) if asked => Update::Failed(why),
                        Err(_) => Update::Idle,
                    };
                    this.update(cx, |f, cx| f.set_update(how, cx)).ok();
                    return;
                }
            };
            let part = Arc::new(AtomicU32::new(0));
            let (name, shared) = (new.version.clone(), part.clone());
            this.update(cx, |f, cx| f.set_update(Update::Fetching(name, shared), cx)).ok();
            let work = {
                let new = new.clone();
                back.spawn(async move { get(&new, &dir, &part) })
            };
            let show = {
                let this = this.clone();
                let back = back.clone();
                cx.spawn(async move |cx| {
                    while this.update(cx, |_, cx| cx.notify()).is_ok() {
                        back.timer(Duration::from_millis(200)).await;
                    }
                })
            };
            let done = work.await;
            drop(show);
            this.update(cx, |f, cx| {
                f.update_hidden = false;
                f.set_update(
                    match done {
                        Ok(()) => Update::Ready(new.version),
                        // By itself it only says so when something can be done about it.
                        Err(why) if asked || why == Why::Denied => Update::Failed(why),
                        Err(_) => Update::Idle,
                    },
                    cx,
                );
            })
            .ok();
        }));
    }
    fn set_update(&mut self, to: Update, cx: &mut Context<Self>) {
        self.update = to;
        cx.notify();
    }
    /// Starts the new one in the place of this one.
    pub fn take_over(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.update, Update::Ready(_)) {
            return;
        }
        if !self.work.jobs.is_empty() {
            return self.say("Flow is still working. Restart when that is done.".into(), cx);
        }
        self.save_now();
        let started =
            std::env::current_exe().and_then(|exe| Command::new(exe).arg(TOOK_OVER).env_remove(PRETEND).env_remove(PLACE).spawn());
        match started {
            Ok(_) => cx.quit(),
            _ => self.say("Flow could not restart itself. Close it and open it again.".into(), cx),
        }
    }
}

fn place() -> String {
    // Nothing from elsewhere can be slipped in this way.
    let here = |p: &String| p.starts_with("http://127.0.0.1:");
    std::env::var(PLACE).ok().filter(here).unwrap_or_else(|| HOME.into())
}

fn latest() -> Result<Latest, Why> {
    let mut text = Vec::new();
    fetch(&format!("{}/latest/download/latest.json", place()), &mut text, 1 << 16, |_| {})?;
    let new: Latest = serde_json::from_slice(&text).map_err(|_| Why::Broken)?;
    // It becomes a part of an address, so it has to be what it says.
    version(&new.version).ok_or(Why::Broken)?;
    Ok(new)
}

fn hash(file: &Path) -> Option<String> {
    let mut sum = Sha256::new();
    let mut file = std::fs::File::open(file).ok()?;
    let mut some = vec![0; 1 << 16];
    loop {
        match file.read(&mut some).ok()? {
            0 => return Some(sum.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => sum.update(&some[..n]),
        }
    }
}

fn get(new: &Latest, dir: &Path, part: &AtomicU32) -> Result<(), Why> {
    let exe = exe().ok_or(Why::Denied)?;
    let same = |file: &Path| hash(file).is_some_and(|h| h.eq_ignore_ascii_case(&new.sha256));
    // Another window of Flow was first.
    if same(exe) {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|_| Why::Denied)?;
    let fresh = dir.join(format!("Flow-{}-{}.exe", new.version, std::process::id()));
    let done = (|| {
        let mut to = std::fs::File::create(&fresh).map_err(|_| Why::Denied)?;
        fetch(&format!("{}/download/v{}/Flow.exe", place(), new.version), &mut to, LARGEST, |p| part.store(p, Relaxed))?;
        to.sync_all().map_err(|_| Why::Broken)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = to.set_permissions(std::fs::Permissions::from_mode(0o755));
        }
        drop(to);
        if !same(&fresh) || !starts(&fresh) {
            return Err(Why::Broken);
        }
        swap(&fresh, exe, dir)
    })();
    let _ = std::fs::remove_file(&fresh);
    done
}

/// A version that does not start would leave nothing to get a better one with.
fn starts(exe: &Path) -> bool {
    let Ok(mut it) = Command::new(exe).arg(TRY).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    let since = Instant::now();
    // The first start of a new file can take long, while it is looked over for viruses.
    while since.elapsed() < Duration::from_secs(60) {
        match it.try_wait() {
            Ok(Some(how)) => return how.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let _ = it.kill();
    let _ = it.wait();
    false
}

fn beside(exe: &Path, end: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(end);
    exe.with_file_name(name)
}

fn swap(fresh: &Path, exe: &Path, attic: &Path) -> Result<(), Why> {
    // First next to the old one, as only a move within a folder is over in one step.
    let next = beside(exe, ".new");
    if std::fs::copy(fresh, &next).is_err() {
        let _ = std::fs::remove_file(&next);
        return Err(Why::Denied);
    }
    let when = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
    let (far, near) = (attic.join(format!("old-{when}.exe")), beside(exe, ".old"));
    let old = if std::fs::rename(exe, &far).is_ok() {
        far
    } else if std::fs::rename(exe, &near).is_ok() {
        // The settings are on another drive.
        near
    } else {
        let _ = std::fs::remove_file(&next);
        return Err(Why::Denied);
    };
    if std::fs::rename(&next, exe).is_err() {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&next);
        return Err(Why::Denied);
    }
    Ok(())
}

/// What earlier updates left. What still runs cannot be removed, and goes another time.
fn clean() {
    std::thread::spawn(|| {
        // The one that started this one may need a moment to end.
        std::thread::sleep(Duration::from_secs(4));
        if let Ok(all) = std::fs::read_dir(crate::platform::settings_file().with_file_name("update")) {
            for file in all.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if name.starts_with("old-") && name.ends_with(".exe") {
                    let _ = std::fs::remove_file(file.path());
                }
            }
        }
        if let Some(exe) = exe() {
            let _ = std::fs::remove_file(beside(exe, ".old"));
        }
    });
}

#[cfg(windows)]
fn fetch(url: &str, to: &mut impl Write, most: u64, told: impl Fn(u32)) -> Result<(), Why> {
    use std::ffi::c_void;
    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{HSTRING, PCWSTR, w};
    struct Handle(*mut c_void);
    impl Handle {
        fn new(raw: *mut c_void) -> Result<Self, Why> {
            if raw.is_null() { Err(Why::Away) } else { Ok(Handle(raw)) }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    let (safe, rest) = match url.split_once("://").ok_or(Why::Away)? {
        ("https", rest) => (true, rest),
        (_, rest) => (false, rest),
    };
    let (host, path) = rest.split_once('/').ok_or(Why::Away)?;
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().map_err(|_| Why::Away)?),
        None => (host, if safe { 443 } else { 80 }),
    };
    let away = |_| Why::Away;
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("Flow"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000).map_err(away)?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(format!("/{path}")),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) },
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(away)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(away)?;
        let number = |what: u32| {
            let (mut n, mut size) = (0u32, 4u32);
            let to = Some(&mut n as *mut u32 as *mut c_void);
            WinHttpQueryHeaders(request.0, what | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), to, &mut size, std::ptr::null_mut())
                .ok()
                .map(|_| n)
        };
        if number(WINHTTP_QUERY_STATUS_CODE) != Some(200) {
            return Err(Why::Away);
        }
        let all = number(WINHTTP_QUERY_CONTENT_LENGTH).map(u64::from);
        let mut some = vec![0u8; 1 << 16];
        let mut got = 0u64;
        loop {
            let mut n = 0;
            WinHttpReadData(request.0, some.as_mut_ptr() as *mut c_void, some.len() as u32, &mut n).map_err(away)?;
            if n == 0 {
                break;
            }
            got += n as u64;
            if got > most {
                return Err(Why::Broken);
            }
            to.write_all(&some[..n as usize]).map_err(|_| Why::Denied)?;
            told(all.map_or(0, |all| (got * 100 / all.max(1)).min(100) as u32));
        }
        if all.is_some_and(|all| all != got) { Err(Why::Away) } else { Ok(()) }
    }
}
/// Only for working on Flow itself.
#[cfg(not(windows))]
fn fetch(url: &str, to: &mut impl Write, most: u64, told: impl Fn(u32)) -> Result<(), Why> {
    let out = Command::new("curl").args(["-sfL", "--max-time", "60", url]).output().map_err(|_| Why::Away)?;
    if !out.status.success() {
        return Err(Why::Away);
    }
    if out.stdout.len() as u64 > most {
        return Err(Why::Broken);
    }
    told(100);
    to.write_all(&out.stdout).map_err(|_| Why::Denied)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flow-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("attic")).unwrap();
        dir
    }

    #[test]
    fn takes_its_place() {
        let dir = dir("swap");
        let (exe, fresh, attic) = (dir.join("Flow.exe"), dir.join("fresh"), dir.join("attic"));
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&fresh, "new").unwrap();
        swap(&fresh, &exe, &attic).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert!(!dir.join("Flow.exe.new").exists());
        let kept: Vec<_> = std::fs::read_dir(&attic).unwrap().flatten().collect();
        assert_eq!(std::fs::read(kept[0].path()).unwrap(), b"old");
        // With nothing new to put there, the old one has to stay.
        assert_eq!(swap(&dir.join("nothing"), &exe, &attic), Err(Why::Denied));
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn knows_a_file_by_its_sum() {
        let dir = dir("sum");
        std::fs::write(dir.join("a"), "abc").unwrap();
        assert_eq!(hash(&dir.join("a")).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(!starts(&dir.join("a")), "what is no program does not start");
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// From GitHub itself, through the same steps and redirects that an update takes.
    #[test]
    fn fetches_from_github() {
        if !cfg!(windows) {
            return;
        }
        let mut got = Vec::new();
        fetch(&format!("{HOME}/download/v0.3.0/Flow.exe"), &mut got, LARGEST, |_| {}).unwrap();
        assert_eq!((&got[..2], got.len()), (&b"MZ"[..], 14038528));
        assert_eq!(fetch(&format!("{HOME}/download/v0.3.0/nothing"), &mut Vec::new(), LARGEST, |_| {}), Err(Why::Away));
        assert_eq!(fetch(&format!("{HOME}/download/v0.3.0/Flow.exe"), &mut Vec::new(), 1000, |_| {}), Err(Why::Broken));
    }
}
