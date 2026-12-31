//! The browser version of everything in `win.rs`, the files of the page, and the start.
use crate::doc::{self, Kind, Mode};
use eframe::egui;
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use wasm_bindgen::prelude::*;
pub use crate::pdf;

#[wasm_bindgen(module = "/web/glue.js")]
extern "C" {
    #[wasm_bindgen(js_name = pause)]
    async fn js_pause();
    #[wasm_bindgen(js_name = pick)]
    fn js_pick(folder: bool, done: &Given);
    fn drops(hover: &Closure<dyn FnMut(bool)>, done: &Given);
    #[wasm_bindgen(catch, js_name = read)]
    async fn js_read(file: &JsValue, from: f64, to: f64) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = blob)]
    fn js_blob(bytes: &[u8], kind: &str) -> JsValue;
    #[wasm_bindgen(catch, js_name = decode)]
    async fn js_decode(file: &JsValue, most: u32) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = download)]
    fn js_download(name: &str, data: &JsValue);
    pub fn film(file: &JsValue, changed: &Closure<dyn FnMut()>) -> web_sys::HtmlVideoElement;
    pub fn play(v: &web_sys::HtmlVideoElement);
    pub fn stop(v: &web_sys::HtmlVideoElement);
    pub fn is_full() -> bool;
    /// True if the visitor's system asks for less movement.
    pub fn calm() -> bool;
    pub fn full(on: bool);
    pub fn title(s: &str);
    pub fn stored() -> String;
    pub fn store(s: &str);
    fn keys();
    fn ready();
    fn failed(why: &str);
}
/// Paths, files, sizes and dates in milliseconds.
type Given = Closure<dyn FnMut(Vec<String>, Vec<JsValue>, Vec<f64>, Vec<f64>)>;

/// Lets the page draw and answer.
pub async fn pause() { js_pause().await }

thread_local! {
    static OPENED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static HOVER: Cell<bool> = const { Cell::new(false) };
    static GIVEN: RefCell<Option<Given>> = const { RefCell::new(None) };
    /// A picture decoded by the browser, for the file about to be loaded.
    static DECODED: RefCell<Option<(PathBuf, RgbaImage)>> = const { RefCell::new(None) };
}
pub fn hovering() -> bool { HOVER.get() }
/// Files that arrived since the last call: the first file, or the folder it is in.
pub fn opened() -> Option<PathBuf> { OPENED.take() }
pub fn pick(folder: bool) { GIVEN.with_borrow(|g| if let Some(g) = g { js_pick(folder, g) }) }
fn listen(ctx: &egui::Context) {
    let c = ctx.clone();
    let given = Given::new(move |names: Vec<String>, files: Vec<JsValue>, sizes: Vec<f64>, dates: Vec<f64>| {
        let first = PathBuf::from(&names[0]);
        for (((n, f), s), d) in names.iter().zip(files).zip(sizes).zip(dates) { fs::give(Path::new(n), f, s as u64, d) }
        // "/", the folder, and more: a folder was given.
        let parts: Vec<_> = first.components().take(3).collect();
        OPENED.set(Some(if parts.len() == 3 { parts[..2].iter().collect() } else { first }));
        c.request_repaint();
    });
    let c = ctx.clone();
    let hover = Closure::new(move |on| if HOVER.replace(on) != on { c.request_repaint() });
    drops(&hover, &given);
    // The page listens for as long as it is open.
    hover.forget();
    GIVEN.set(Some(given));
}

/// The file as an object of the browser.
pub fn handle(path: &Path) -> Option<JsValue> {
    fs::held(path).or_else(|| {
        let b = fs::read(path).ok()?;
        // Players look at the content, but Safari insists on some type.
        let kind = match doc::ext(path).as_str() { "mp4" | "m4v" | "mov" => "video/mp4", "webm" => "video/webm", "mp3" => "audio/mpeg", "m4a" => "audio/mp4", "wav" => "audio/wav", "ogg" | "oga" | "opus" => "audio/ogg", "flac" => "audio/flac", "avif" => "image/avif", "heic" | "heif" => "image/heic", "jxl" => "image/jxl", _ => "" };
        Some(js_blob(&b, kind))
    })
}
pub fn download(path: &Path) { if let Some(h) = handle(path) { js_download(&path.file_name().unwrap_or_default().to_string_lossy(), &h) } }
pub fn download_bytes(name: &str, bytes: &[u8]) { js_download(name, &js_blob(bytes, "application/octet-stream")) }

async fn bytes(file: &JsValue, from: u64, to: u64) -> Result<Vec<u8>, String> { js_read(file, from as f64, to as f64).await.map(|b| js_sys::Uint8Array::from(b).to_vec()).map_err(|_| "The file could not be read. It may have changed; open it again.".into()) }
async fn decode(file: &JsValue, most: u32) -> Option<RgbaImage> {
    let a = js_sys::Array::from(&js_decode(file, most).await.ok()?);
    RgbaImage::from_raw(a.get(0).as_f64()? as u32, a.get(1).as_f64()? as u32, js_sys::Uint8Array::from(a.get(2)).to_vec())
}
/// Fetches what `doc::load` is going to read, and lets go of what earlier files needed.
pub async fn prepare(path: &Path, mode: Mode) -> Result<(), String> {
    pause().await;
    let Ok(m) = fs::metadata(path) else { return Ok(()) };
    if m.is_dir() { return Ok(()) }
    fs::release(path);
    if let Some(f) = fs::held(path) && !fs::whole(path) {
        let head = bytes(&f, 0, 8192).await?;
        let kind = doc::detect(path, &head);
        // Players read the file themselves. Sound is read for its title and cover.
        if mode == Mode::Auto && (kind == Kind::Video || kind == Kind::Audio && m.len() > 100 << 20) { fs::fill(path, head, false) }
        else if m.len() > 1 << 30 { return Err("This file is too large for a web page. The HexaView app for Windows, Linux and macOS can open it.".into()) }
        else { fs::fill(path, bytes(&f, 0, m.len()).await?, true) }
    }
    if mode != Mode::Auto { return Ok(()) }
    match doc::by_name(path) {
        Kind::Image if doc::needs_system(path) => if let Some(i) = async { decode(&handle(path)?, 16384).await }.await { DECODED.set(Some((path.into(), i))) },
        Kind::Markdown if m.len() < 8 << 20 => {
            let (md, _) = doc::decode(&fs::read(path).unwrap_or_default());
            for (_, p) in doc::picture_paths(&md, path) { if let Some(f) = fs::held(&p) && let Ok(m) = fs::metadata(&p) && m.len() < 64 << 20 { fs::fill(&p, bytes(&f, 0, m.len()).await?, true) } }
        }
        _ => {}
    }
    Ok(())
}
pub async fn thumbnail(path: &Path) -> Option<RgbaImage> {
    if doc::by_name(path) != Kind::Image || fs::metadata(path).ok()?.len() > 100 << 20 { return None }
    decode(&handle(path)?, 192).await
}

pub enum Want { Any, Icon, Thumbnail }
pub fn shell_image(path: &Path, _: i32, want: Want) -> Option<RgbaImage> { if matches!(want, Want::Thumbnail) { crate::media::cover(path) } else { None } }
pub fn wic_decode(path: &Path) -> Result<RgbaImage, String> {
    let done = DECODED.take().filter(|d| d.0 == path).map(|d| d.1);
    crate::raw::preview(path).or(done).ok_or_else(|| "this browser does not know this picture format".into())
}
/// Seconds to add to UTC at the moment `t`, daylight saving included.
pub fn utc_offset(t: i64) -> i64 { let m = js_sys::Date::new(&JsValue::from_f64(t as f64 * 1e3)).get_timezone_offset(); if m.is_finite() { (m * -60.0) as i64 } else { 0 } }

/// The files of the page, with the names of `std::fs`. Those from the visitor are read when opened.
pub mod fs {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[derive(Clone, Default)]
    struct Item { file: Option<JsValue>, data: Arc<Vec<u8>>, whole: bool, size: u64, date: f64, dir: bool }
    thread_local! { static ALL: RefCell<BTreeMap<PathBuf, Item>> = const { RefCell::new(BTreeMap::new()) } }
    /// What unpacked files may take up together.
    const ROOM: u64 = 1 << 30;

    fn get(p: &Path) -> Result<Item> {
        if p == Path::new("/") { return Ok(Item { dir: true, ..Default::default() }) }
        ALL.with_borrow(|a| a.get(p).cloned()).ok_or(ErrorKind::NotFound.into())
    }
    fn put(p: &Path, i: Item) { ALL.with_borrow_mut(|a| { a.insert(p.into(), i); }) }
    pub fn give(p: &Path, file: JsValue, size: u64, date: f64) {
        if let Some(d) = p.parent() { let _ = create_dir_all(d); }
        put(p, Item { file: Some(file), size, date, ..Default::default() })
    }
    pub fn held(p: &Path) -> Option<JsValue> { get(p).ok()?.file }
    pub fn whole(p: &Path) -> bool { get(p).is_ok_and(|i| i.whole) }
    pub fn fill(p: &Path, data: Vec<u8>, whole: bool) { ALL.with_borrow_mut(|a| if let Some(i) = a.get_mut(p) { i.data = data.into(); i.whole = whole }) }
    /// Forgets the content of all files that can be read again, except `keep`.
    pub fn release(keep: &Path) { ALL.with_borrow_mut(|a| for (p, i) in a { if p != keep && i.file.is_some() { i.data = Default::default(); i.whole = false } }) }

    pub fn exists(p: &Path) -> bool { get(p).is_ok() }
    pub fn read(p: impl AsRef<Path>) -> Result<Vec<u8>> { Ok(File::open(p)?.data.to_vec()) }
    pub fn create_dir(p: &Path) -> Result<()> { if exists(p) { return Err(ErrorKind::AlreadyExists.into()) } create_dir_all(p) }
    pub fn create_dir_all(p: &Path) -> Result<()> {
        for d in p.ancestors() { match get(d) { Ok(i) if i.dir => break, Ok(_) => return Err(ErrorKind::NotADirectory.into()), Err(_) => put(d, Item { dir: true, ..Default::default() }) } }
        Ok(())
    }
    pub struct Metadata(Item);
    impl Metadata {
        #[allow(clippy::len_without_is_empty)]
        pub fn len(&self) -> u64 { self.0.size }
        pub fn is_dir(&self) -> bool { self.0.dir }
        pub fn is_file(&self) -> bool { !self.0.dir }
        pub fn modified(&self) -> Result<SystemTime> { if self.0.date > 0.0 { Ok(UNIX_EPOCH + Duration::from_millis(self.0.date as u64)) } else { Err(ErrorKind::Unsupported.into()) } }
        pub fn created(&self) -> Result<SystemTime> { Err(ErrorKind::Unsupported.into()) }
    }
    pub fn metadata(p: impl AsRef<Path>) -> Result<Metadata> { get(p.as_ref()).map(Metadata) }
    pub struct DirEntry(PathBuf, Item);
    impl DirEntry {
        pub fn path(&self) -> PathBuf { self.0.clone() }
        pub fn file_name(&self) -> std::ffi::OsString { self.0.file_name().unwrap_or_default().into() }
        pub fn metadata(&self) -> Result<Metadata> { Ok(Metadata(self.1.clone())) }
    }
    pub fn read_dir(p: &Path) -> Result<impl Iterator<Item = Result<DirEntry>>> {
        if !get(p)?.dir { return Err(ErrorKind::NotADirectory.into()) }
        let v: Vec<_> = ALL.with_borrow(|a| a.iter().filter(|(k, _)| k.parent() == Some(p)).map(|(k, i)| Ok(DirEntry(k.clone(), i.clone()))).collect());
        Ok(v.into_iter())
    }

    pub struct File { path: PathBuf, data: Arc<Vec<u8>>, at: u64, /** Being written, with this much room. */ new: Option<(Vec<u8>, u64)> }
    impl File {
        pub fn open(p: impl AsRef<Path>) -> Result<Self> {
            let i = get(p.as_ref())?;
            if i.dir { return Err(ErrorKind::IsADirectory.into()) }
            if i.data.is_empty() && i.size > 0 { return Err(Error::other("the file is not loaded")) }
            Ok(Self { path: p.as_ref().into(), data: i.data, at: 0, new: None })
        }
        pub fn create(p: impl AsRef<Path>) -> Result<Self> {
            let used: u64 = ALL.with_borrow(|a| a.values().filter(|i| i.file.is_none()).map(|i| i.size).sum());
            Ok(Self { path: p.as_ref().into(), data: Default::default(), at: 0, new: Some((vec![], ROOM.saturating_sub(used))) })
        }
    }
    impl Read for File { fn read(&mut self, b: &mut [u8]) -> Result<usize> { let n = (&self.data[(self.at as usize).min(self.data.len())..]).read(b)?; self.at += n as u64; Ok(n) } }
    impl Seek for File {
        fn seek(&mut self, to: SeekFrom) -> Result<u64> {
            let (from, by) = match to { SeekFrom::Start(n) => (n, 0), SeekFrom::End(n) => (self.data.len() as u64, n), SeekFrom::Current(n) => (self.at, n) };
            self.at = from.checked_add_signed(by).ok_or(ErrorKind::InvalidInput)?;
            Ok(self.at)
        }
    }
    impl Write for File {
        fn write(&mut self, b: &[u8]) -> Result<usize> {
            let (v, room) = self.new.as_mut().ok_or(ErrorKind::PermissionDenied)?;
            if (v.len() + b.len()) as u64 > *room { return Err(Error::other("there is not enough memory for more unpacked files")) }
            v.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> Result<()> { Ok(()) }
    }
    impl Drop for File { fn drop(&mut self) { if let Some((v, _)) = self.new.take() { put(&self.path, Item { size: v.len() as u64, data: v.into(), whole: true, date: js_sys::Date::now(), ..Default::default() }) } } }
}

/// A canvas that is not on the page, for reading pictures back.
pub fn canvas() -> Option<web_sys::CanvasRenderingContext2d> {
    let c: web_sys::HtmlCanvasElement = web_sys::window()?.document()?.create_element("canvas").ok()?.dyn_into().ok()?;
    let how = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&how, &"willReadFrequently".into(), &true.into());
    c.get_context_with_context_options("2d", &how).ok()??.dyn_into().ok()
}
/// Whether the browser draws with WebGPU. If not, eframe draws with `glow`: wgpu's own WebGL
/// drawing stays empty in Safari on the iPhone simulator.
async fn webgpu() -> bool {
    let get = |o: &JsValue, k: &str| js_sys::Reflect::get(o, &k.into()).ok().filter(|v| v.is_truthy());
    let Some(gpu) = get(&js_sys::global(), "navigator").and_then(|n| get(&n, "gpu")) else { return false };
    let Some(ask) = get(&gpu, "requestAdapter").and_then(|f| f.dyn_into::<js_sys::Function>().ok()) else { return false };
    let Some(asked) = ask.call0(&gpu).ok().and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) else { return false };
    wasm_bindgen_futures::JsFuture::from(asked).await.is_ok_and(|a| a.is_truthy())
}
const CRASH: &str = "This file was too much for HexaView in the browser. Start again, or use the app for Windows, Linux or macOS.";
pub fn start() {
    wasm_bindgen_futures::spawn_local(async {
        let runner = eframe::WebRunner::new();
        // Nothing runs after a panic here, so say what happened.
        let log = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| { log(i); failed(CRASH) }));
        let canvas = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("app")).and_then(|e| e.dyn_into().ok()).expect("the page has a canvas");
        keys();
        let options = eframe::WebOptions { renderer: if webgpu().await { eframe::Renderer::Wgpu } else { eframe::Renderer::Glow }, wgpu_options: crate::gpu::options(), ..Default::default() };
        match runner.start(canvas, options, Box::new(|cc| {
            crate::gpu::init(cc);
            listen(&cc.egui_ctx);
            Ok(Box::new(crate::app::App::new(&cc.egui_ctx, None, None)))
        })).await {
            Ok(()) => ready(),
            Err(e) => { web_sys::console::error_1(&e); failed("HexaView could not start: this browser offers neither WebGPU nor WebGL 2.") }
        }
        // The page keeps it for as long as it is open.
        std::mem::forget(runner);
    });
}
