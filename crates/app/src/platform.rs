//! What has to be asked of Windows. The other half lets the window run on Linux during development.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub path: PathBuf,
    pub label: String,
    pub free: u64,
    pub total: u64,
}

/// Where settings are kept.
pub fn settings_file() -> PathBuf {
    let base = std::env::var_os("FLOW_DATA").map(PathBuf::from).or_else(dirs::config_dir).unwrap_or_else(|| ".".into());
    base.join("Flow").join("settings.json")
}

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }))
}

/// The folders a new sidebar starts with.
pub fn usual_pins() -> Vec<PathBuf> {
    let mut pins = vec![home()];
    let more = [dirs::desktop_dir(), dirs::download_dir(), dirs::document_dir(), dirs::picture_dir(), dirs::audio_dir(), dirs::video_dir()];
    for p in more.into_iter().flatten() {
        if !pins.contains(&p) && p.is_dir() {
            pins.push(p);
        }
    }
    pins
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
    use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }

    /// The letters alone. Cheap enough to ask every few seconds.
    pub fn drive_roots() -> Vec<PathBuf> {
        let bits = unsafe { GetLogicalDrives() };
        (0..26u8).filter(|i| bits & (1 << i) != 0).map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char))).collect()
    }

    /// `None` for a drive with nothing in it, such as an empty card reader. May take seconds for a
    /// network drive that is away, so never on the window's thread.
    pub fn drive(root: &Path) -> Option<Drive> {
        const REMOVABLE: u32 = 2;
        const REMOTE: u32 = 4;
        const OPTICAL: u32 = 5;
        // Otherwise Windows may ask for a disk to be put in.
        let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, None) };
        let name = wide(root.as_os_str());
        let name = PCWSTR(name.as_ptr());
        let kind = unsafe { GetDriveTypeW(name) };
        let letter = root.to_string_lossy().trim_end_matches('\\').to_string();
        let mut label = [0u16; 261];
        let ready = unsafe { GetVolumeInformationW(name, Some(&mut label), None, None, None, None) }.is_ok();
        if !ready && matches!(kind, REMOVABLE | OPTICAL) {
            return None;
        }
        let end = label.iter().position(|&c| c == 0).unwrap_or(0);
        let mut label = String::from_utf16_lossy(&label[..end]);
        if label.is_empty() {
            label = match kind {
                REMOVABLE => "USB drive",
                REMOTE => "Network drive",
                OPTICAL => "Disc",
                _ => "Local disk",
            }
            .into();
        }
        let (mut free, mut total) = (0u64, 0u64);
        let _ = unsafe { GetDiskFreeSpaceExW(name, Some(&mut free), Some(&mut total), None) };
        Some(Drive { path: root.into(), label: format!("{label} ({letter})"), free, total })
    }

    /// Opens a file the way a double click in Explorer does. Blocks, so not on the window's thread.
    pub fn open(path: &Path) -> Result<(), String> {
        const NO_PROGRAM: isize = 31;
        const CANCELLED: u32 = 1223;
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        let file = wide(path.as_os_str());
        // Programs expect to be started in their own folder.
        let dir = wide(path.parent().unwrap_or(path).as_os_str());
        let done =
            unsafe { ShellExecuteW(None, PCWSTR::null(), PCWSTR(file.as_ptr()), PCWSTR::null(), PCWSTR(dir.as_ptr()), SW_SHOWNORMAL) };
        let code = done.0 as isize;
        if code > 32 {
            return Ok(());
        }
        if code == NO_PROGRAM {
            // Nothing opens this kind yet: let Windows ask which program should.
            let done =
                unsafe { ShellExecuteW(None, w!("openas"), PCWSTR(file.as_ptr()), PCWSTR::null(), PCWSTR(dir.as_ptr()), SW_SHOWNORMAL) };
            if done.0 as isize > 32 {
                return Ok(());
            }
        }
        // Saying no to the administrator prompt is not a failure worth a message.
        if unsafe { windows::Win32::Foundation::GetLastError() }.0 == CANCELLED {
            return Ok(());
        }
        Err(format!("Windows couldn't open {}", path.file_name().unwrap_or_default().to_string_lossy()))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn drive_roots() -> Vec<PathBuf> {
        vec!["/".into()]
    }
    pub fn drive(root: &Path) -> Option<Drive> {
        Some(Drive { path: root.into(), label: "Linux (/)".into(), free: 212 << 30, total: 480 << 30 })
    }
    pub fn open(path: &Path) -> Result<(), String> {
        Err(format!("Opening files works on Windows only ({})", path.display()))
    }
}
pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_is_a_drive() {
        let roots = drive_roots();
        assert!(!roots.is_empty());
        let drives: Vec<_> = roots.iter().filter_map(|r| drive(r)).collect();
        assert!(drives.iter().any(|d| d.total > 0 && d.free <= d.total), "{drives:?}");
        println!("{drives:?}");
    }
    #[test]
    fn home_is_pinned() {
        assert_eq!(usual_pins()[0], home());
    }
}
