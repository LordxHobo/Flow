use super::{Job, Outcome, Picked, Shared};
use crate::aim;
use flow_core::names;
use flow_core::undo::Done;
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HRESULT, Interface, PCSTR, PCWSTR, PSTR, Ref, Result, implement, w};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// OLE for as long as this lives. Every thread that touches the shell needs its own.
struct Ole;
impl Ole {
    fn new() -> Self {
        let _ = unsafe { OleInitialize(None) };
        Ole
    }
}
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

/// The shell knows only its own slash.
fn shell_path(path: &Path) -> Vec<u16> {
    wide(path).into_iter().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).collect()
}
fn item(path: &Path) -> Result<IShellItem> {
    let name = shell_path(path);
    unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }
}
fn path_of(item: &IShellItem) -> Option<PathBuf> {
    let name = |form| unsafe {
        let text = item.GetDisplayName(form).ok()?;
        let path = PathBuf::from(OsString::from_wide(text.as_wide()));
        CoTaskMemFree(Some(text.0 as *const c_void));
        Some(path)
    };
    // Things in the Recycle Bin have the first only sometimes.
    name(SIGDN_FILESYSPATH).or_else(|| name(SIGDN_DESKTOPABSOLUTEPARSING))
}

// ---- jobs ----

const CANCELLED: HRESULT = HRESULT(0x80270000u32 as i32);

#[derive(Default)]
struct Log {
    /// From where, to where: for copies, moves and things put in the bin.
    pairs: Vec<(PathBuf, PathBuf)>,
}

#[implement(IFileOperationProgressSink)]
struct Sink {
    shared: Arc<Shared>,
    log: Rc<RefCell<Log>>,
}
impl Sink {
    fn go_on(&self) -> Result<()> {
        if self.shared.stopped() { Err(CANCELLED.into()) } else { Ok(()) }
    }
    /// Skipped things succeed too, but nothing new comes of them.
    fn note(&self, result: HRESULT, was: Ref<IShellItem>, is: Ref<IShellItem>) -> Result<()> {
        if result.is_ok()
            && let (Some(was), Some(is)) = (was.as_ref().and_then(path_of), is.as_ref().and_then(path_of))
        {
            self.log.borrow_mut().pairs.push((was, is));
        }
        self.go_on()
    }
}
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, was: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, is: Ref<IShellItem>) -> Result<()> {
        self.note(r, was, is)
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go_on()
    }
    fn PostMoveItem(&self, _: u32, was: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, is: Ref<IShellItem>) -> Result<()> {
        self.note(r, was, is)
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go_on()
    }
    fn PostCopyItem(&self, _: u32, was: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, is: Ref<IShellItem>) -> Result<()> {
        self.note(r, was, is)
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> {
        self.go_on()
    }
    fn PostDeleteItem(&self, _: u32, was: Ref<IShellItem>, r: HRESULT, is: Ref<IShellItem>) -> Result<()> {
        self.note(r, was, is)
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, r: HRESULT, is: Ref<IShellItem>) -> Result<()> {
        if r.is_ok()
            && let Some(is) = is.as_ref().and_then(path_of)
        {
            self.log.borrow_mut().pairs.push((PathBuf::new(), is));
        }
        Ok(())
    }
    fn UpdateProgress(&self, all: u32, done: u32) -> Result<()> {
        self.shared.set(done as u64, all as u64);
        self.go_on()
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// Windows writes a path in more than one way.
fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

pub fn run(job: Job, owner: isize, shared: Arc<Shared>, quiet: bool) -> Outcome {
    let _ole = Ole::new();
    let log = Rc::new(RefCell::new(Log::default()));
    let result = perform(&job, owner, &shared, quiet, &log);
    let pairs = std::mem::take(&mut log.borrow_mut().pairs);
    let mut out = Outcome { error: result.err(), ..Default::default() };
    settle(&mut out, pairs);
    out
}

thread_local! {
    /// What the job of this thread was, and which of its goals were taken before it began.
    static PLAN: RefCell<Option<(Job, HashSet<String>)>> = const { RefCell::new(None) };
}

/// Whether something of a folder did not make it. Windows calls a folder copied as soon as there is
/// one, before anything is in it. Looks no further than the first thing that is missing.
fn lacks(was: &Path, is: &Path) -> bool {
    if !was.is_dir() {
        return is.symlink_metadata().is_err();
    }
    let Ok(things) = std::fs::read_dir(was) else { return false };
    things.flatten().any(|t| lacks(&t.path(), &is.join(t.file_name())))
}

fn settle(out: &mut Outcome, pairs: Vec<(PathBuf, PathBuf)>) {
    let Some((job, taken)) = PLAN.take() else { return };
    // Folders report what is in them as well. Only what was asked for counts.
    let asked = |from: &[PathBuf]| -> Vec<(PathBuf, PathBuf)> {
        let from: HashSet<String> = from.iter().map(|p| key(p)).collect();
        let mut seen = HashSet::new();
        pairs.iter().filter(|(was, is)| from.contains(&key(was)) && seen.insert(key(is))).cloned().collect()
    };
    let new =
        |v: &[(PathBuf, PathBuf)]| -> Vec<(PathBuf, PathBuf)> { v.iter().filter(|(_, is)| !taken.contains(&key(is))).cloned().collect() };
    // What was stopped in the middle is not reported at all, but a part of it is there.
    let stopped = out.error.is_some();
    let begun = |from: &[PathBuf], to: &Path, all: &[(PathBuf, PathBuf)]| -> Vec<(PathBuf, PathBuf)> {
        let known: HashSet<String> = all.iter().map(|(was, _)| key(was)).collect();
        from.iter()
            .filter(|f| stopped && !known.contains(&key(f)))
            .filter_map(|f| Some((f.clone(), to.join(f.file_name()?))))
            .filter(|(_, is)| !taken.contains(&key(is)) && is.symlink_metadata().is_ok())
            .collect()
    };
    match job {
        Job::Copy { from, to } => {
            let mut all = asked(&from);
            out.part = all.last().filter(|(was, is)| stopped && lacks(was, is)).iter().count();
            let begun = begun(&from, &to, &all);
            out.part += begun.len();
            all.extend(begun);
            out.done = Some(Done::Copied(new(&all).into_iter().map(|p| p.1).collect()));
            out.made = all.into_iter().map(|p| p.1).collect();
        }
        Job::Move { from, to } => {
            let mut all = asked(&from);
            // What has moved completely is no longer where it was.
            out.part = all.iter().filter(|(was, _)| stopped && was.symlink_metadata().is_ok()).count();
            let begun = begun(&from, &to, &all);
            out.part += begun.len();
            all.extend(begun);
            out.done = Some(Done::Moved(new(&all)));
            out.made = all.into_iter().map(|p| p.1).collect();
        }
        Job::Recycle(from) => out.done = Some(Done::Recycled(asked(&from))),
        Job::Erase(_) => {}
        Job::Rename(was, _) => {
            if let Some((_, is)) = pairs.into_iter().next() {
                out.made.push(is.clone());
                out.done = Some(Done::Renamed(was, is));
            }
        }
        Job::NewFolder(..) => {
            if let Some((_, is)) = pairs.into_iter().next() {
                out.made.push(is.clone());
                out.done = Some(Done::Created(is));
            }
        }
        Job::Place(v) => {
            for (was, to) in v {
                if !to.exists() || was.exists() {
                    continue;
                }
                // What the Recycle Bin wrote down about a thing that is no longer in it.
                if let Some(rest) = was.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix("$R")) {
                    let _ = std::fs::remove_file(was.with_file_name(format!("$I{rest}")));
                }
                out.made.push(to);
            }
        }
    }
}

fn perform(job: &Job, owner: isize, shared: &Arc<Shared>, quiet: bool, log: &Rc<RefCell<Log>>) -> std::result::Result<(), String> {
    let taken = match job {
        Job::Copy { from, to } | Job::Move { from, to } => {
            from.iter().filter_map(|f| Some(to.join(f.file_name()?))).filter(|t| t.symlink_metadata().is_ok()).map(|t| key(&t)).collect()
        }
        _ => HashSet::new(),
    };
    PLAN.set(Some((job.clone(), taken)));
    let say = |e: windows::core::Error| {
        let code = e.code();
        // Stopped by the person, in Flow or in a question from Windows.
        if code == CANCELLED || code == E_ABORT || code == HRESULT::from_win32(ERROR_CANCELLED.0) {
            return String::new();
        }
        let text = e.message().trim().to_string();
        if text.is_empty() { format!("Windows couldn't do this ({:#010x})", code.0) } else { text }
    };
    let work = || -> Result<()> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // The progress is in Flow; the questions are Windows' own.
            let mut flags = FOF_SILENT | FOF_NOCONFIRMMKDIR | FOFX_SHOWELEVATIONPROMPT | FOFX_NOMINIMIZEBOX;
            match job {
                Job::Copy { from, to } if from.iter().all(|f| f.parent() == Some(to)) => {
                    // A copy beside the original: "name - Copy", without a question.
                    flags |= FOF_RENAMEONCOLLISION | FOF_ALLOWUNDO;
                }
                Job::Recycle(_) => flags |= FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING,
                Job::Erase(_) => flags |= FOF_NOCONFIRMATION,
                _ => flags |= FOF_ALLOWUNDO,
            }
            if quiet {
                flags |= FOF_NOCONFIRMATION | FOF_NOERRORUI;
            }
            op.SetOperationFlags(flags)?;
            if owner != 0 {
                op.SetOwnerWindow(HWND(owner as *mut c_void))?;
            }
            let sink: IFileOperationProgressSink = Sink { shared: shared.clone(), log: log.clone() }.into();
            let cookie = op.Advise(&sink)?;
            match job {
                Job::Copy { from, to } => {
                    let to = item(to)?;
                    for f in from {
                        op.CopyItem(&item(f)?, &to, PCWSTR::null(), None)?;
                    }
                }
                Job::Move { from, to } => {
                    let to = item(to)?;
                    for f in from {
                        op.MoveItem(&item(f)?, &to, PCWSTR::null(), None)?;
                    }
                }
                Job::Recycle(v) | Job::Erase(v) => {
                    for f in v {
                        op.DeleteItem(&item(f)?, None)?;
                    }
                }
                Job::Rename(path, name) => {
                    let name = wide(name);
                    op.RenameItem(&item(path)?, PCWSTR(name.as_ptr()), None)?;
                }
                Job::NewFolder(parent, name) => {
                    let name = wide(name);
                    op.NewItem(&item(parent)?, FILE_ATTRIBUTE_DIRECTORY.0, PCWSTR(name.as_ptr()), PCWSTR::null(), None)?;
                }
                Job::Place(v) => {
                    for (was, to) in v {
                        let (Some(parent), Some(name)) = (to.parent(), to.file_name()) else { continue };
                        let name = wide(name);
                        op.MoveItem(&item(was)?, &item(parent)?, PCWSTR(name.as_ptr()), None)?;
                    }
                }
            }
            let done = op.PerformOperations();
            let _ = op.Unadvise(cookie);
            done
        }
    };
    work().map_err(say)
}

// ---- the clipboard ----

struct Clipboard;
impl Clipboard {
    fn open(owner: isize) -> Option<Self> {
        // Another program may have it for a moment.
        for _ in 0..10 {
            if unsafe { OpenClipboard(Some(HWND(owner as *mut c_void))) }.is_ok() {
                return Some(Clipboard);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}
fn global(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let to = GlobalLock(memory) as *mut u8;
        if to.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
        let _ = GlobalUnlock(memory);
        Some(memory)
    }
}

/// So that they can be pasted in Explorer and any other program too.
pub fn copy_files(paths: &[PathBuf], cut: bool, owner: isize) -> bool {
    let Some(_open) = Clipboard::open(owner) else { return false };
    // DROPFILES: where the names begin, a point, a flag, and that the names are wide.
    let mut bytes = Vec::new();
    for part in [20u32, 0, 0, 0, 1] {
        bytes.extend(part.to_le_bytes());
    }
    for path in paths {
        bytes.extend(wide(path).iter().flat_map(|c| c.to_le_bytes()));
    }
    bytes.extend([0, 0]);
    let effect = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
    unsafe {
        let (Some(files), Some(how)) = (global(&bytes), global(&effect.to_le_bytes())) else { return false };
        EmptyClipboard().is_ok()
            && SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(files.0))).is_ok()
            && SetClipboardData(effect_format(), Some(HANDLE(how.0))).is_ok()
    }
}

/// Files copied here or anywhere else, and whether they were cut.
pub fn copied_files(owner: isize) -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        IsClipboardFormatAvailable(CF_HDROP.0 as u32).ok()?;
        let _open = Clipboard::open(owner)?;
        let drop = HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0);
        let files = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                PathBuf::from(OsString::from_wide(&name[..n]))
            })
            .collect();
        let cut = GetClipboardData(effect_format()).ok().is_some_and(|h| {
            let memory = HGLOBAL(h.0);
            let at = GlobalLock(memory) as *const u32;
            let cut = !at.is_null() && at.read_unaligned() & DROPEFFECT_MOVE.0 != 0;
            let _ = GlobalUnlock(memory);
            cut
        });
        Some((files, cut))
    }
}
pub fn clear_clipboard(owner: isize) {
    if let Some(_open) = Clipboard::open(owner) {
        let _ = unsafe { EmptyClipboard() };
    }
}
/// Another number after every change.
pub fn clipboard_stamp() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

// ---- things of the shell ----

/// The shell's own names for files that are all in one folder.
struct Ids {
    full: Vec<*mut ITEMIDLIST>,
}
impl Ids {
    fn new(paths: &[PathBuf]) -> Result<Self> {
        let mut ids = Ids { full: Vec::new() };
        for path in paths {
            let name = shell_path(path);
            let mut id = std::ptr::null_mut();
            unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut id, 0, None)? };
            ids.full.push(id);
        }
        Ok(ids)
    }
    fn ask<T: Interface>(&self, owner: HWND) -> Result<T> {
        unsafe {
            let mut last = Vec::new();
            let mut folder: Option<IShellFolder> = None;
            for id in &self.full {
                let mut end = std::ptr::null_mut();
                folder = Some(SHBindToParent(*id, Some(&mut end))?);
                last.push(end as *const ITEMIDLIST);
            }
            folder.ok_or(windows::core::Error::from(E_INVALIDARG))?.GetUIObjectOf(owner, &last, None)
        }
    }
}
impl Drop for Ids {
    fn drop(&mut self) {
        for id in &self.full {
            unsafe { CoTaskMemFree(Some(*id as *const c_void)) };
        }
    }
}

/// Lets windows that were opened on this thread live until they are closed.
fn linger() {
    unsafe extern "system" fn count(window: HWND, n: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(window) }.as_bool() {
            unsafe { *(n.0 as *mut u32) += 1 };
        }
        true.into()
    }
    let started = Instant::now();
    let mut quiet = Instant::now();
    while quiet.elapsed() < Duration::from_secs(5) || started.elapsed() < Duration::from_secs(10) {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let mut open = 0u32;
            let _ = EnumThreadWindows(GetCurrentThreadId(), Some(count), LPARAM(&mut open as *mut u32 as isize));
            if open > 0 {
                quiet = Instant::now();
            }
            MsgWaitForMultipleObjects(None, false, 200, QS_ALLINPUT);
        }
    }
}

/// Blocks until the window is closed.
pub fn properties(paths: Vec<PathBuf>) {
    let _ole = Ole::new();
    unsafe {
        if let [path] = paths.as_slice() {
            let name = wide(path);
            let _ = SHObjectProperties(None, SHOP_FILEPATH, PCWSTR(name.as_ptr()), PCWSTR::null());
        } else if let Ok(data) = Ids::new(&paths).and_then(|ids| ids.ask::<IDataObject>(HWND::default())) {
            let _ = SHMultiFileProperties(&data, 0);
        }
    }
    linger();
}

pub fn open_with(path: PathBuf) {
    let _ole = Ole::new();
    let name = wide(&path);
    unsafe { ShellExecuteW(None, w!("openas"), PCWSTR(name.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    linger();
}

thread_local! {
    /// The menu that is open on this thread. Menus of other programs draw their own entries and
    /// fill submenus only when they open, and are told through the window the menu belongs to.
    static MENU: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}
unsafe extern "system" fn menu_window(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(message, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        let menu = MENU.with_borrow(|m| m.clone());
        if let Some(menu) = menu {
            let mut result = LRESULT(0);
            unsafe {
                if let Ok(menu) = menu.cast::<IContextMenu3>() {
                    if menu.HandleMenuMsg2(message, w, l, Some(&mut result)).is_ok() {
                        return result;
                    }
                } else if let Ok(menu) = menu.cast::<IContextMenu2>()
                    && menu.HandleMenuMsg(message, w, l).is_ok()
                {
                    return LRESULT(if message == WM_INITMENUPOPUP { 0 } else { 1 });
                }
            }
        }
    }
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// The menu Explorer would show, at the pointer. On a thread of its own, so that a slow entry of
/// another program holds up nothing. `folder` asks for the menu of the empty space in it.
pub fn windows_menu(paths: Vec<PathBuf>, folder: Option<PathBuf>) -> Picked {
    let _ole = Ole::new();
    let show = || -> Result<Picked> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            let class = w!("FlowMenu");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(menu_window),
                hInstance: module.into(),
                lpszClassName: class,
                ..Default::default()
            });
            let window = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None)?;
            let menu: IContextMenu = match &folder {
                Some(folder) => {
                    let item: IShellItem = item(folder)?;
                    let folder: IShellFolder = item.BindToHandler(None, &BHID_SFObject)?;
                    folder.CreateViewObject(window)?
                }
                None => Ids::new(&paths)?.ask(window)?,
            };
            let popup = CreatePopupMenu()?;
            const FIRST: u32 = 1;
            menu.QueryContextMenu(popup, 0, FIRST, 0x7fff, CMF_NORMAL | CMF_CANRENAME | CMF_EXPLORE).ok()?;
            MENU.set(Some(menu.clone()));
            let mut at = POINT::default();
            GetCursorPos(&mut at)?;
            // Without this the menu would not close when something else is clicked.
            let _ = SetForegroundWindow(window);
            let id = TrackPopupMenuEx(popup, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, window, None).0 as u32;
            let mut picked = Picked::Other;
            if id >= FIRST {
                let mut verb = [0u16; 64];
                let known = menu.GetCommandString((id - FIRST) as usize, GCS_VERBW, None, PSTR(verb.as_mut_ptr().cast()), 63).is_ok();
                let end = verb.iter().position(|&c| c == 0).unwrap_or(0);
                if known && String::from_utf16_lossy(&verb[..end]).eq_ignore_ascii_case("rename") {
                    picked = Picked::Rename;
                } else {
                    let dir = folder.as_deref().or_else(|| paths.first()?.parent()).map(wide).unwrap_or(vec![0]);
                    let command = CMINVOKECOMMANDINFOEX {
                        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                        // CMIC_MASK_UNICODE, which the crate does not have.
                        fMask: 0x4000 | CMIC_MASK_PTINVOKE,
                        hwnd: window,
                        lpVerb: PCSTR((id - FIRST) as usize as *const u8),
                        lpVerbW: PCWSTR((id - FIRST) as usize as *const u16),
                        lpDirectoryW: PCWSTR(dir.as_ptr()),
                        nShow: SW_SHOWNORMAL.0,
                        ptInvoke: at,
                        ..Default::default()
                    };
                    let _ = menu.InvokeCommand(&command as *const _ as *const CMINVOKECOMMANDINFO);
                    linger();
                }
            }
            MENU.set(None);
            let _ = DestroyMenu(popup);
            let _ = DestroyWindow(window);
            Ok(picked)
        }
    };
    show().unwrap_or(Picked::Other)
}

/// Hands a drag that left the window over to Windows. Returns when it was dropped or given up.
/// Must run on the window's thread, with nothing of the window borrowed: the window keeps getting
/// messages meanwhile.
pub fn drag_out(paths: &[PathBuf]) {
    // Files of one folder, because that is what one can select.
    let Ok(data) = Ids::new(paths).and_then(|ids| ids.ask::<IDataObject>(HWND::default())) else { return };
    unsafe {
        let _ = SHDoDragDrop(None, &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
    }
}

// ---- being dropped on ----

const KEY_SHIFT: u32 = 4;
const KEY_CTRL: u32 = 8;

/// Stands before the drop target of the toolkit, which calls everything a copy, and says what will
/// really be done.
#[implement(IDropTarget)]
struct Honest {
    inner: IDropTarget,
    window: HWND,
}
impl Honest {
    fn hear(&self, keys: u32, effect: *const DROPEFFECT) {
        let allowed = if effect.is_null() { DROPEFFECT_COPY } else { unsafe { *effect } };
        aim::set_outside(keys & KEY_CTRL != 0, keys & KEY_SHIFT != 0, allowed.0 & DROPEFFECT_MOVE.0 != 0);
    }
    fn say(&self, allowed: DROPEFFECT, effect: *mut DROPEFFECT) {
        if effect.is_null() {
            return;
        }
        let want = match aim::outside() {
            (names::Drop::Copy, _) => DROPEFFECT_COPY,
            (names::Drop::Move, _) => DROPEFFECT_MOVE,
            (_, true) if allowed.0 & DROPEFFECT_LINK.0 != 0 => DROPEFFECT_LINK,
            (_, true) => DROPEFFECT_COPY,
            _ => DROPEFFECT_NONE,
        };
        unsafe { *effect = want };
    }
}
#[allow(non_snake_case)]
impl IDropTarget_Impl for Honest_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        aim::nowhere();
        self.hear(keys.0, effect);
        // After a key was pressed, the toolkit takes nothing to be under the pointer until the mouse
        // moves, and does not count this as moving. So tell it, or the files could not be dropped.
        unsafe {
            let mut p = POINT { x: at.x, y: at.y };
            if ScreenToClient(self.window, &mut p).as_bool() {
                let place = (p.y as u16 as u32) << 16 | p.x as u16 as u32;
                SendMessageW(self.window, WM_MOUSEMOVE, Some(WPARAM(0)), Some(LPARAM(place as i32 as isize)));
            }
        }
        unsafe { self.inner.DragEnter(data.as_ref(), keys, *at, effect) }
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.hear(keys.0, effect);
        let allowed = if effect.is_null() { DROPEFFECT_NONE } else { unsafe { *effect } };
        unsafe { self.inner.DragOver(keys, *at, effect)? };
        self.say(allowed, effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        unsafe { self.inner.DragLeave() }
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.hear(keys.0, effect);
        // Answers "copy" in the end, also when Flow moves: the other side must not delete anything.
        unsafe { self.inner.Drop(data.as_ref(), keys, *at, effect) }
    }
}

/// Call once, on the window's thread.
pub fn take_drops(window: isize) {
    let window = HWND(window as *mut c_void);
    unsafe {
        // OLE keeps the target of a window here. Without it, all that is lost is the right word.
        let raw = GetPropW(window, w!("OleDropTargetInterface")).0;
        let Some(inner) = IDropTarget::from_raw_borrowed(&raw).cloned() else { return };
        let ours: IDropTarget = Honest { inner: inner.clone(), window }.into();
        if RevokeDragDrop(window).is_ok() && RegisterDragDrop(window, &ours).is_err() {
            let _ = RegisterDragDrop(window, &inner);
        }
    }
}
