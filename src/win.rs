//! Everything that talks to Windows directly.
use image::RgbaImage;
use std::path::Path;
use windows::Win32::{
    Foundation::{GENERIC_READ, SIZE},
    Graphics::{Gdi::*, Imaging::*},
    System::{Com::*, Registry::*},
    UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
};
use windows::core::{HSTRING, PCWSTR, w};

/// Prepares the current thread for COM. Safe to call repeatedly.
pub fn com() {
    // Documents are opened on one thread and used on others. Without this, Windows would discard
    // them when the opening thread ends.
    static KEEP: std::sync::Once = std::sync::Once::new();
    KEEP.call_once(|| unsafe { let _ = CoIncrementMTAUsage(); });
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
}

/// The picture Explorer would show. `Any` is a thumbnail if there is one, otherwise the icon.
pub enum Want { Any, Icon, Thumbnail }
pub fn shell_image(path: &Path, size: i32, want: Want) -> Option<RgbaImage> {
    com();
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bmp = item.GetImage(SIZE { cx: size, cy: size }, match want { Want::Any => SIIGBF_RESIZETOFIT, Want::Icon => SIIGBF_ICONONLY, Want::Thumbnail => SIIGBF_THUMBNAILONLY }).ok()?;
        let img = bitmap(bmp);
        let _ = DeleteObject(bmp.into());
        img
    }
}
unsafe fn bitmap(bmp: HBITMAP) -> Option<RgbaImage> {
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _)) == 0 { return None }
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        if w <= 0 || h <= 0 { return None }
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut px = vec![0u8; w as usize * h as usize * 4];
        let dc = GetDC(None);
        let n = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if n == 0 { return None }
        let opaque = px.chunks_exact(4).all(|p| p[3] == 0);
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            let a = p[3] as u32;
            if opaque { p[3] = 255 } else if a > 0 && a < 255 { for c in &mut p[..3] { *c = (*c as u32 * 255 / a).min(255) as u8 } }
        }
        RgbaImage::from_raw(w as u32, h as u32, px)
    }
}

/// Decodes a picture with the codecs installed in Windows (HEIC, AVIF, camera RAW, JPEG XR...).
pub fn wic_decode(path: &Path) -> Result<RgbaImage, String> {
    com();
    let run = || -> windows::core::Result<RgbaImage> {
        unsafe {
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            let s = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &d.GetFrame(0)?)?;
            let (mut w, mut h) = (0, 0);
            s.GetSize(&mut w, &mut h)?;
            crate::doc::fits(w, h).map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_OUTOFMEMORY, e))?;
            let mut px = vec![0u8; w as usize * h as usize * 4];
            s.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
            RgbaImage::from_raw(w, h, px).ok_or_else(windows::core::Error::empty)
        }
    };
    run().map_err(|e| format!("Windows has no codec that can read this picture ({})", e.message()))
}

/// True if animations are switched off in the Windows settings.
pub fn calm() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut on = windows::core::BOOL(1);
    let r = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    r.is_ok() && !on.as_bool()
}

/// Files that would run rather than open.
pub fn is_runnable(path: &Path) -> bool {
    const RUN: &[&str] = &["exe", "com", "scr", "pif", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msp", "msix", "appx", "appinstaller", "lnk", "url", "reg", "cpl", "msc", "jar", "inf", "scf", "application", "gadget", "chm", "hlp", "settingcontent-ms", "library-ms", "search-ms", "py", "pyw", "rb", "pl", "sh", "xll", "iso", "img", "vhd", "vhdx"];
    path.extension().is_none_or(|e| RUN.contains(&e.to_string_lossy().trim_end_matches(['.', ' ']).to_ascii_lowercase().as_str()))
}
fn shell(verb: PCWSTR, file: &HSTRING, args: &HSTRING) -> bool {
    unsafe { ShellExecuteW(None, verb, file, args, None, SW_SHOWNORMAL).0 as isize > 32 }
}
pub fn open_default(path: &Path) -> bool { !is_runnable(path) && shell(w!("open"), &HSTRING::from(path), &HSTRING::new()) }
pub fn reveal(path: &Path) -> bool { shell(w!("open"), &HSTRING::from("explorer.exe"), &HSTRING::from(format!("/select,\"{}\"", path.display()))) }

pub fn data_dir() -> Option<std::path::PathBuf> { std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("HexaView")) }

const APP_KEY: &str = "Software\\Classes\\Applications\\hexaview.exe";

/// Adds HexaView to the "Open with" list of the current user. Defaults are left alone.
pub fn register(exe: &Path, extensions: &[&str]) -> Result<(), String> {
    let set = |key: String, name: &str, value: &str| -> Result<(), String> {
        let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(wide.as_ptr() as _), wide.len() as u32 * 2) }.ok().map_err(|e| e.message())
    };
    set(APP_KEY.into(), "FriendlyAppName", "HexaView")?;
    set(format!("{APP_KEY}\\shell\\open\\command"), "", &format!("\"{}\" \"%1\"", exe.display()))?;
    for e in extensions { set(format!("{APP_KEY}\\SupportedTypes"), &format!(".{e}"), "")? }
    Ok(())
}
pub fn unregister() -> Result<(), String> {
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(APP_KEY)) }.ok().map_err(|e| e.message())
}

pub mod pdf {
    use super::*;
    use std::sync::mpsc;
    use windows::{Data::Pdf::*, Storage::Streams::*, Win32::System::WinRT::CreateRandomAccessStreamOnFile, core::GUID};
    /// Uncompressed pages are much quicker to pass on than PNG, the default.
    const BMP: GUID = GUID::from_u128(0x69be8bb4_d66d_47c8_865a_ed1589433782);

    type Reply = mpsc::Sender<Result<RgbaImage, String>>;
    /// A document lives on a thread of its own. Windows silently draws blank pages once the
    /// thread that opened the document has ended.
    pub struct Pdf { ask: mpsc::Sender<(usize, u32, Reply)>, pub sizes: Vec<[f32; 2]> }
    type Opened = (PdfDocument, Vec<[f32; 2]>);
    pub enum OpenError { Password, Other(String) }

    pub fn open(path: &Path, password: &str) -> Result<Pdf, OpenError> {
        let (ask, jobs) = mpsc::channel::<(usize, u32, Reply)>();
        let (tx, rx) = mpsc::channel();
        let (path, password) = (path.to_path_buf(), password.to_string());
        std::thread::spawn(move || match start(&path, &password) {
            Ok((doc, sizes)) => {
                if tx.send(Ok(sizes)).is_err() { return }
                // Ends when the Pdf is dropped.
                // Windows multiplies the size by the scaling of the display. The first page tells by how much.
                let mut scale = 1.0;
                for (page, width, reply) in jobs {
                    let ask = |scale: f64| draw(&doc, page, ((width as f64 / scale).round() as u32).max(1));
                    let mut r = ask(scale);
                    if let Ok(i) = &r {
                        let real = i.width() as f64 / (width as f64 / scale).round().max(1.0);
                        if (real / scale - 1.0).abs() > 0.02 && width > 50 { scale = real; r = ask(scale) }
                    }
                    let _ = reply.send(r);
                }
            }
            Err(e) => { let _ = tx.send(Err(e)); }
        });
        let sizes = rx.recv().unwrap_or_else(|_| Err(OpenError::Other("the PDF reader stopped".into())))?;
        Ok(Pdf { ask, sizes })
    }
    fn start(path: &Path, password: &str) -> Result<Opened, OpenError> {
        com();
        let run = || -> windows::core::Result<Opened> {
            let s: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(&HSTRING::from(path), 0)? };
            let doc = if password.is_empty() { PdfDocument::LoadFromStreamAsync(&s)? } else { PdfDocument::LoadFromStreamWithPasswordAsync(&s, &HSTRING::from(password))? }.join()?;
            let sizes = (0..doc.PageCount()?).map(|i| doc.GetPage(i)?.Size().map(|s| [s.Width.max(1.0), s.Height.max(1.0)])).collect::<Result<_, _>>()?;
            Ok((doc, sizes))
        };
        // ERROR_WRONG_PASSWORD
        run().map_err(|e| if e.code().0 as u32 == 0x8007052B { OpenError::Password } else { OpenError::Other(format!("Windows could not read this PDF ({})", e.message())) })
    }
    impl Pdf {
        pub fn render(&self, page: usize, width: u32) -> Result<RgbaImage, String> {
            let (tx, rx) = mpsc::channel();
            let gone = |_| "the PDF reader stopped".to_string();
            self.ask.send((page, width, tx)).map_err(|_| gone(()))?;
            rx.recv().map_err(|_| gone(()))?
        }
    }
    fn draw(doc: &PdfDocument, page: usize, width: u32) -> Result<RgbaImage, String> {
        let run = || -> windows::core::Result<Vec<u8>> {
            let out = InMemoryRandomAccessStream::new()?;
            let opt = PdfPageRenderOptions::new()?;
            opt.SetDestinationWidth(width)?;
            opt.SetBitmapEncoderId(BMP)?;
            doc.GetPage(page as u32)?.RenderWithOptionsToStreamAsync(&out, &opt)?.join()?;
            let n = out.Size()? as u32;
            let r = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
            r.LoadAsync(n)?.join()?;
            let mut b = vec![0u8; n as usize];
            r.ReadBytes(&mut b)?;
            Ok(b)
        };
        let bytes = run().map_err(|e| e.message())?;
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Bmp).map(|i| i.to_rgba8()).map_err(|e| e.to_string())
    }
}

/// Seconds to add to UTC at the moment `t`, daylight saving included.
pub fn utc_offset(t: i64) -> i64 {
    use windows::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime}};
    let ticks = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as i64 / 10_000_000;
    let Some(n) = t.checked_add(11_644_473_600).and_then(|t| t.checked_mul(10_000_000)).filter(|n| *n >= 0) else { return 0 };
    let from = FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
    let (mut u, mut l, mut to) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        if FileTimeToSystemTime(&from, &mut u).is_err() || SystemTimeToTzSpecificLocalTime(None, &u, &mut l).is_err() || SystemTimeToFileTime(&l, &mut to).is_err() { return 0 }
    }
    // Both conversions drop fractions of a second.
    ticks(to) - ticks(from)
}
