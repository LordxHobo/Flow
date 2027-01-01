use super::{Facts, Order, Out, waiting, within};
use std::cell::Cell;
use std::ffi::c_void;
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{DataReader, IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::SetEvent;
use windows::Win32::System::WinRT::{BSOS_DEFAULT, CreateRandomAccessStreamOverStream};
use windows::Win32::UI::Shell::*;
use windows::core::{BSTR, GUID, HRESULT, HSTRING, IUnknown, Interface, PCSTR, PCWSTR, Ref, Result, implement, s, w};

use super::Pixels;

/// COM for as long as this lives.
struct Com(bool);
impl Com {
    fn new() -> Self {
        Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

// ---- small pictures ----

fn item(path: &Path) -> Option<IShellItem2> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).chain([0]).collect();
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }.ok()
}

/// What Explorer would show, if anything in Windows can make a picture of this file.
pub fn thumb(path: &Path, max: u32) -> Option<Pixels> {
    drawn(path, max, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK)
}
pub fn icon(path: &Path, size: u32) -> Option<Pixels> {
    drawn(path, size, SIIGBF_ICONONLY)
}
fn drawn(path: &Path, max: u32, how: SIIGBF) -> Option<Pixels> {
    let _com = Com::new();
    let maker: IShellItemImageFactory = item(path)?.cast().ok()?;
    unsafe {
        let bitmap = maker.GetImage(SIZE { cx: max as i32, cy: max as i32 }, how).ok()?;
        let pixels = bits(bitmap);
        let _ = DeleteObject(bitmap.into());
        pixels
    }
}
unsafe fn bits(bitmap: HBITMAP) -> Option<Pixels> {
    let mut about = BITMAP::default();
    let size = size_of::<BITMAP>() as i32;
    if unsafe { GetObjectW(bitmap.into(), size, Some(&mut about as *mut _ as *mut c_void)) } == 0 {
        return None;
    }
    let (w, h) = (about.bmWidth, about.bmHeight.abs());
    if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bytes = vec![0u8; (w * h * 4) as usize];
    let lines = unsafe {
        let screen = GetDC(None);
        let lines = GetDIBits(screen, bitmap, 0, h as u32, Some(bytes.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        lines
    };
    if lines == 0 {
        return None;
    }
    let pixels = bytes.as_chunks_mut::<4>().0;
    if pixels.iter().all(|p| p[3] == 0) {
        // No word about what is solid, so everything is.
        pixels.iter_mut().for_each(|p| p[3] = 255);
    } else {
        // Windows has the colours already dimmed where it is not solid.
        for p in pixels.iter_mut().filter(|p| p[3] != 0 && p[3] != 255) {
            let solid = p[3] as u32;
            p[..3].iter_mut().for_each(|c| *c = (*c as u32 * 255 / solid).min(255) as u8);
        }
    }
    Some(Pixels { width: w as u32, height: h as u32, bytes })
}

pub fn facts(path: &Path) -> Facts {
    let _com = Com::new();
    let Some(item) = item(path) else { return Facts::default() };
    unsafe {
        let words = |key: &PROPERTYKEY| {
            let raw = item.GetString(key).ok()?;
            let text = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0 as *const c_void));
            text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
        };
        let n = |key: &PROPERTYKEY| item.GetUInt32(key).ok().filter(|n| *n > 0);
        Facts {
            seconds: item.GetUInt64(&PKEY_Media_Duration).ok().filter(|t| *t > 0).map(|t| t as f64 / 1e7),
            pixels: n(&PKEY_Video_FrameWidth).zip(n(&PKEY_Video_FrameHeight)),
            title: words(&PKEY_Title),
            artist: words(&PKEY_Music_Artist),
        }
    }
}

// ---- a file that stays free ----

/// Reads a file without standing in the way: it can still be renamed or deleted, which the streams
/// of Windows do not allow.
#[implement(IStream)]
struct Open {
    file: Arc<File>,
    size: u64,
    at: Mutex<u64>,
}
impl Open {
    fn stream(path: &Path) -> Option<IStream> {
        let file = File::open(path).ok()?;
        let size = file.metadata().ok()?.len();
        Some(Open { file: Arc::new(file), size, at: Mutex::new(0) }.into())
    }
}
#[allow(non_snake_case)]
impl ISequentialStream_Impl for Open_Impl {
    fn Read(&self, to: *mut c_void, count: u32, read: *mut u32) -> HRESULT {
        use std::os::windows::fs::FileExt;
        let to = unsafe { std::slice::from_raw_parts_mut(to as *mut u8, count as usize) };
        let mut at = self.at.lock().unwrap();
        let mut done = 0;
        while done < to.len() {
            match self.file.seek_read(&mut to[done..], *at) {
                Ok(0) => break,
                Ok(n) => {
                    done += n;
                    *at += n as u64;
                }
                Err(_) if done > 0 => break,
                Err(_) => return STG_E_READFAULT,
            }
        }
        if !read.is_null() {
            unsafe { *read = done as u32 };
        }
        if done == to.len() { S_OK } else { S_FALSE }
    }
    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}
#[allow(non_snake_case)]
impl IStream_Impl for Open_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let mut at = self.at.lock().unwrap();
        let base = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *at as i64,
            STREAM_SEEK_END => self.size as i64,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        *at = base.checked_add(by).filter(|a| *a >= 0).ok_or(STG_E_INVALIDFUNCTION)? as u64;
        if !now.is_null() {
            unsafe { *now = *at };
        }
        Ok(())
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
    fn Stat(&self, to: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if to.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *to = STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.size, grfMode: STGM_READ, ..Default::default() } };
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> {
        Ok(Open { file: self.file.clone(), size: self.size, at: Mutex::new(*self.at.lock().unwrap()) }.into())
    }
}

// ---- PDF ----

pub struct Pdf {
    doc: PdfDocument,
    /// How wide and high every page is.
    pub sizes: Vec<(f32, f32)>,
}
/// Asking every page of a whole encyclopedia takes too long. The rest is taken to be like the first.
const ASKED: u32 = 200;

impl Pdf {
    pub fn open(path: &Path) -> Option<Pdf> {
        Self::try_open(path).ok()
    }
    pub fn try_open(path: &Path) -> Result<Pdf> {
        let _com = Com::new();
        let stream: IRandomAccessStream =
            unsafe { CreateRandomAccessStreamOverStream(&Open::stream(path).ok_or(STG_E_FILENOTFOUND)?, BSOS_DEFAULT) }?;
        let doc = PdfDocument::LoadFromStreamAsync(&stream)?.join()?;
        let count = doc.PageCount()?;
        let size = |ix| doc.GetPage(ix).and_then(|p| p.Size()).map(|s| (s.Width.max(1.), s.Height.max(1.)));
        let first = size(0)?;
        let sizes = (0..count).map(|ix| if ix < ASKED { size(ix).unwrap_or(first) } else { first }).collect();
        Ok(Pdf { doc, sizes })
    }
    pub fn page(&self, ix: usize, width: u32) -> Option<Pixels> {
        const BMP: GUID = GUID::from_u128(0x69be8bb4_d66d_47c8_865a_ed1589433782);
        let _com = Com::new();
        let draw = || -> Result<Vec<u8>> {
            let page = self.doc.GetPage(ix as u32)?;
            let how = PdfPageRenderOptions::new()?;
            how.SetDestinationWidth(width)?;
            how.SetBitmapEncoderId(BMP)?;
            let to = InMemoryRandomAccessStream::new()?;
            page.RenderWithOptionsToStreamAsync(&to, &how)?.join()?;
            let size = to.Size()? as u32;
            let reader = DataReader::CreateDataReader(&to.GetInputStreamAt(0)?)?;
            reader.LoadAsync(size)?.join()?;
            let mut bytes = vec![0; size as usize];
            reader.ReadBytes(&mut bytes)?;
            Ok(bytes)
        };
        let mut p = image::load_from_memory(&draw().ok()?).ok()?.into_rgba8();
        p.pixels_mut().for_each(|p| {
            p.0.swap(0, 2);
            p.0[3] = 255;
        });
        Some(Pixels { width: p.width(), height: p.height(), bytes: p.into_raw() })
    }
}

// ---- video and sound ----

/// Editions of Windows without a media player lack this library, and there Flow must still start.
/// So it is looked for only when something is to be played.
struct Mf {
    attributes: unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT,
    stream: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    stop: unsafe extern "system" fn() -> HRESULT,
}
#[allow(clippy::missing_transmute_annotations)]
impl Mf {
    fn start() -> Option<Mf> {
        unsafe {
            let library = LoadLibraryW(w!("mfplat.dll")).ok()?;
            let find = |name: PCSTR| GetProcAddress(library, name);
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(find(s!("MFStartup"))?);
            let mf = Mf {
                attributes: std::mem::transmute(find(s!("MFCreateAttributes"))?),
                manager: std::mem::transmute(find(s!("MFCreateDXGIDeviceManager"))?),
                stream: std::mem::transmute(find(s!("MFCreateMFByteStreamOnStream"))?),
                stop: std::mem::transmute(find(s!("MFShutdown"))?),
            };
            start(MF_VERSION, MFSTARTUP_FULL).ok().ok()?;
            Some(mf)
        }
    }
}
impl Drop for Mf {
    fn drop(&mut self) {
        let _ = unsafe { (self.stop)() };
    }
}

#[implement(IMFMediaEngineNotify)]
struct Ear(Sender<Order>);
#[allow(non_snake_case)]
impl IMFMediaEngineNotify_Impl for Ear_Impl {
    fn EventNotify(&self, event: u32, first: usize, _: u32) -> Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_NOTIFYSTABLESTATE.0 as u32 {
            // It waits for this.
            return unsafe { SetEvent(HANDLE(first as *mut c_void)) };
        }
        let _ = self.0.send(Order::Event(event));
        Ok(())
    }
}

/// The graphics card, to decode and scale with. Without one Windows does it all by itself.
struct Card {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
}
impl Card {
    fn new(mf: &Mf) -> Option<Card> {
        #[cfg(test)]
        if super::tests::NO_CARD.load(std::sync::atomic::Ordering::SeqCst) {
            return None;
        }
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP].into_iter().find_map(|kind| unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))
                .ok()?;
            let (device, context): (ID3D11Device, ID3D11DeviceContext) = (device?, context?);
            let _ = device.cast::<ID3D11Multithread>().ok()?.SetMultithreadProtected(true);
            let (mut token, mut raw) = (0, std::ptr::null_mut());
            (mf.manager)(&mut token, &mut raw).ok().ok()?;
            let manager = IMFDXGIDeviceManager::from_raw(raw);
            manager.ResetDevice(&device, token).ok()?;
            Some(Card { device, context, manager })
        })
    }
}

/// What a picture of the video is drawn on, and read back from.
enum Sheet {
    Card { draw: ID3D11Texture2D, read: ID3D11Texture2D },
    Wic(IWICBitmap),
}
impl Sheet {
    fn new(card: Option<&Card>, w: u32, h: u32) -> Option<Sheet> {
        unsafe {
            let Some(card) = card else {
                let maker: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
                return Some(Sheet::Wic(maker.CreateBitmap(w, h, &GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnDemand).ok()?));
            };
            let about = |usage, bind: D3D11_BIND_FLAG, cpu: u32| D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: usage,
                BindFlags: bind.0 as u32,
                CPUAccessFlags: cpu,
                MiscFlags: 0,
            };
            let (mut draw, mut read) = (None, None);
            card.device.CreateTexture2D(&about(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0), None, Some(&mut draw)).ok()?;
            let cpu = D3D11_CPU_ACCESS_READ.0 as u32;
            card.device.CreateTexture2D(&about(D3D11_USAGE_STAGING, D3D11_BIND_FLAG(0), cpu), None, Some(&mut read)).ok()?;
            Some(Sheet::Card { draw: draw?, read: read? })
        }
    }
    fn surface(&self) -> Result<IUnknown> {
        match self {
            Sheet::Card { draw, .. } => draw.cast(),
            Sheet::Wic(bitmap) => bitmap.cast(),
        }
    }
    fn bytes(&self, card: Option<&Card>, w: u32, h: u32) -> Option<Vec<u8>> {
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        unsafe {
            match (self, card) {
                (Sheet::Card { draw, read }, Some(card)) => {
                    card.context.CopyResource(read, draw);
                    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                    card.context.Map(read, 0, D3D11_MAP_READ, 0, Some(&mut map)).ok()?;
                    for (y, line) in bytes.chunks_exact_mut(w as usize * 4).enumerate() {
                        let from = (map.pData as *const u8).add(y * map.RowPitch as usize);
                        line.copy_from_slice(std::slice::from_raw_parts(from, line.len()));
                    }
                    card.context.Unmap(read, 0);
                }
                (Sheet::Wic(bitmap), _) => bitmap.CopyPixels(std::ptr::null(), w * 4, &mut bytes).ok()?,
                _ => return None,
            }
        }
        // Video is never see-through, whatever the sheet says.
        bytes.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        Some(bytes)
    }
}

/// Whether there is a new picture. What the binding makes of the answer does not tell "not yet" from "yes".
fn ticked(engine: &IMFMediaEngine) -> bool {
    let mut at = 0i64;
    unsafe { (Interface::vtable(engine).OnVideoStreamTick)(Interface::as_raw(engine), &mut at) == S_OK }
}

/// Shut down whichever way the thread ends.
struct Engine(IMFMediaEngine);
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Shutdown() };
    }
}

/// So long after the last thing that happened a new picture may still come while nothing plays.
const SETTLE: Duration = Duration::from_millis(1500);

pub fn play(path: &Path, sound_only: bool, own: Sender<Order>, heard: &Receiver<Order>, out: &Out) -> Option<()> {
    let _com = Com::new();
    let mf = Mf::start()?;
    let card = (!sound_only).then(|| Card::new(&mf)).flatten();
    let engine = unsafe {
        let mut raw = std::ptr::null_mut();
        (mf.attributes)(&mut raw, 3).ok().ok()?;
        let wishes = IMFAttributes::from_raw(raw);
        let ear: IMFMediaEngineNotify = Ear(own).into();
        wishes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &ear).ok()?;
        wishes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32).ok()?;
        if let Some(card) = &card {
            wishes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &card.manager).ok()?;
        }
        let maker: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let flags = if sound_only { MF_MEDIA_ENGINE_AUDIOONLY.0 as u32 } else { 0 };
        Engine(maker.CreateInstance(flags, &wishes).ok()?)
    };
    let engine = &engine.0;
    unsafe {
        let file = Open::stream(path)?;
        let mut raw = std::ptr::null_mut();
        (mf.stream)(file.as_raw(), &mut raw).ok().ok()?;
        let bytes = IMFByteStream::from_raw(raw);
        // Some kinds are told apart by the end of the name alone.
        let name = BSTR::from_wide(&HSTRING::from(path.as_os_str()));
        engine.cast::<IMFMediaEngineEx>().ok()?.SetSourceFromByteStream(&bytes, &name).ok()?;
    }
    let mut fit = (640, 640);
    let mut sheet: Option<((u32, u32), Sheet)> = None;
    let mut busy = Instant::now();
    let mut told = Instant::now();
    // Its picture is asked for again at another size, without a new one having come.
    let again = Cell::new(false);
    // Before the first one there is only black.
    let mut seen = false;
    loop {
        let playing = unsafe { !engine.IsPaused().as_bool() && !engine.IsEnded().as_bool() };
        let first = if playing || busy.elapsed() < SETTLE {
            // More precise than waiting for an order, which Windows rounds to 16 ms.
            std::thread::sleep(Duration::from_millis(4));
            None
        } else {
            heard.recv().ok()
        };
        let mut changed = false;
        for order in waiting(first, heard) {
            busy = Instant::now();
            changed = true;
            unsafe {
                match order {
                    Order::Play(true) => {
                        if engine.IsEnded().as_bool() {
                            let _ = engine.SetCurrentTime(0.);
                        }
                        let _ = engine.Play();
                    }
                    Order::Play(false) => drop(engine.Pause()),
                    Order::Seek(to) => drop(engine.SetCurrentTime(to)),
                    Order::Volume(v) => drop(engine.SetVolume(v.clamp(0., 1.))),
                    Order::Fit(w, h) => {
                        let new = (w.max(16), h.max(16));
                        again.set(again.get() || fit != new);
                        fit = new;
                    }
                    Order::Quit => return Some(()),
                    Order::Event(e) if e == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 => {
                        let why = engine.GetError().and_then(|e| e.GetExtendedErrorCode());
                        let why = why.err().map(|e| e.code());
                        #[cfg(test)]
                        println!("the player says {why:?}");
                        let deaf = [MF_E_NO_AUDIO_PLAYBACK_DEVICE, MF_E_AUDIO_PLAYBACK_DEVICE_INVALIDATED, MF_E_CANNOT_CREATE_SINK];
                        out.say(|s| s.deaf = why.is_some_and(|w| deaf.contains(&w)));
                        return None;
                    }
                    Order::Event(_) => {}
                }
            }
        }
        let mut frame = None;
        unsafe {
            let new = !sound_only && ticked(engine);
            seen |= new;
            if new || (seen && again.get()) {
                let (mut w, mut h) = (0, 0);
                if engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)).is_ok() && w > 0 && h > 0 {
                    // Pixels are not square in every video.
                    let (mut x, mut y) = (0, 0);
                    if engine.GetVideoAspectRatio(Some(&mut x), Some(&mut y)).is_ok() && x > 0 && y > 0 {
                        w = (h as u64 * x as u64 / y as u64).clamp(1, 16384) as u32;
                    }
                    let size = within((w, h), fit);
                    if sheet.as_ref().is_none_or(|s| s.0 != size) {
                        sheet = Sheet::new(card.as_ref(), size.0, size.1).map(|s| (size, s));
                    }
                    if let Some((_, sheet)) = &sheet {
                        let all = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
                        let black = MFARGB { rgbAlpha: 255, ..Default::default() };
                        if engine.TransferVideoFrame(&sheet.surface().ok()?, None, &all, Some(&black)).is_ok() {
                            again.set(false);
                            frame = sheet.bytes(card.as_ref(), size.0, size.1).map(|bytes| Pixels { width: size.0, height: size.1, bytes });
                        }
                    }
                }
            }
        }
        if frame.is_some() || changed || (playing && told.elapsed() > Duration::from_millis(100)) {
            told = Instant::now();
            let (now, long, ended) = unsafe { (engine.GetCurrentTime(), engine.GetDuration(), engine.IsEnded().as_bool()) };
            let playing = unsafe { !engine.IsPaused().as_bool() } && !ended;
            out.say(|s| {
                (s.now, s.playing, s.ended) = (now, playing, ended);
                s.long = if long.is_finite() { long } else { 0. };
                if frame.is_some() {
                    s.frame = frame;
                }
            });
        }
    }
}
