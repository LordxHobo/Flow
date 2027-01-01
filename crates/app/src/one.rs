//! A folder that is opened from Explorer comes as a new tab in the window that is already there.
//! And what an installed Flow has to keep right after it updated itself.
use std::path::{Path, PathBuf};

/// The folder that Flow was asked to open. Windows sends a drive as `"D:\"`, and the `\"` at its end
/// then reaches a program as a quote.
pub fn asked(word: &std::ffi::OsStr) -> PathBuf {
    match word.to_str().and_then(|w| w.strip_suffix('"')) {
        Some(drive) if drive.ends_with(':') => PathBuf::from(format!("{drive}\\")),
        Some(other) => other.into(),
        None => word.into(),
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::io::{Read, Write};
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::time::Duration;
    use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::*;
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    use windows::core::{HSTRING, PCWSTR, w};

    fn name() -> String {
        // Everybody who is signed in has windows of their own.
        let who: String = std::env::var("USERNAME").unwrap_or_default().chars().filter(|c| *c != '\\').collect();
        format!(r"\\.\pipe\flow-explorer-{who}")
    }

    /// Whether another Flow took it.
    pub fn hand_over(folder: &Path) -> bool {
        let Some(text) = folder.to_str() else { return false };
        for _ in 0..20 {
            match std::fs::OpenOptions::new().write(true).open(name()) {
                Ok(mut pipe) => {
                    let mut id = 0;
                    unsafe {
                        // Only who is in front may give that place to another.
                        if GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut id).is_ok() {
                            let _ = AllowSetForegroundWindow(id);
                        }
                    }
                    return pipe.write_all(text.as_bytes()).is_ok();
                }
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => return false,
            }
        }
        false
    }

    /// Hears of folders for as long as Flow runs.
    pub fn listen(tell: async_channel::Sender<PathBuf>) {
        std::thread::spawn(move || {
            let name = HSTRING::from(name());
            loop {
                let pipe = unsafe {
                    let how = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
                    CreateNamedPipeW(&name, PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, how, 1, 0, 4096, 0, None)
                };
                if pipe.is_invalid() {
                    // Another window of Flow does this already. Once it closes, this one takes over.
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
                let mut file = unsafe { std::fs::File::from_raw_handle(pipe.0) };
                let there = match unsafe { ConnectNamedPipe(pipe, None) } {
                    Ok(()) => true,
                    Err(e) => e.code() == ERROR_PIPE_CONNECTED.to_hresult(),
                };
                let mut text = String::new();
                if there && (&mut file).take(1 << 16).read_to_string(&mut text).is_ok() && !text.is_empty() {
                    let path = PathBuf::from(text);
                    if path.is_absolute() && tell.try_send(path).is_err() {
                        return;
                    }
                }
            }
        });
    }

    /// Where the installer leaves its word about this program.
    const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{7C1B0E5A-3F5D-4F0B-9E0B-F10E8C1A2D27}_is1");

    fn read(value: PCWSTR) -> Option<String> {
        let mut text = [0u16; 1024];
        let mut size = size_of_val(&text) as u32;
        unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, value, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) }
            .ok()
            .ok()?;
        Some(String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
    }

    /// When this is the installed one: the list of apps in Windows shows the version that it is now, and
    /// who wants to uninstall it can tell that it is open.
    pub fn settle(exe: &Path) {
        let Some(place) = read(w!("InstallLocation")) else { return };
        let same = |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b);
        if !exe.parent().is_some_and(|dir| same(dir, Path::new(&place))) {
            return;
        }
        // Held until the end, which closes it.
        let _ = unsafe { CreateMutexW(None, false, w!("FlowExplorerInstalled")) };
        let version = env!("CARGO_PKG_VERSION");
        if read(w!("DisplayVersion")).as_deref() != Some(version) {
            let wide: Vec<u8> = version.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            unsafe {
                let mut key = HKEY::default();
                if RegOpenKeyExW(HKEY_CURRENT_USER, KEY, None, KEY_SET_VALUE, &mut key).is_ok() {
                    let _ = RegSetValueExW(key, w!("DisplayVersion"), None, REG_SZ, Some(&wide));
                    let _ = RegCloseKey(key);
                }
            }
        }
    }
}
#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn hand_over(_: &Path) -> bool {
        false
    }
    pub fn listen(_: async_channel::Sender<PathBuf>) {}
    pub fn settle(_: &Path) {}
}
pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_windows_makes_of_a_drive() {
        assert_eq!(asked("D:\"".as_ref()), PathBuf::from("D:\\"));
        assert_eq!(asked("C:\\a b".as_ref()), PathBuf::from("C:\\a b"));
    }
}
