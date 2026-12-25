//! PDF pages, drawn by hayro. Windows has its own reader, see `win.rs`.
use hayro::{PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::{self, DecryptionError, LoadPdfError}, vello_cpu::color::palette::css::WHITE};
use image::RgbaImage;
use std::path::Path;

pub enum OpenError { Password, Other(String) }

/// The document and the size of each page.
fn parse(bytes: Vec<u8>, password: &str) -> Result<(hayro_syntax::Pdf, Vec<[f32; 2]>), OpenError> {
    let doc = hayro_syntax::Pdf::new_with_password(bytes, password).map_err(|e| match e {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => OpenError::Password,
        LoadPdfError::Decryption(e) => OpenError::Other(e.to_string()),
        LoadPdfError::Invalid => OpenError::Other("the PDF is damaged".into()),
    })?;
    // Points to the 96 per inch used on screen.
    let sizes: Vec<[f32; 2]> = doc.pages().iter().map(|p| { let (w, h) = p.render_dimensions(); [(w * 96.0 / 72.0).max(1.0), (h * 96.0 / 72.0).max(1.0)] }).collect();
    if sizes.is_empty() { return Err(OpenError::Other("the PDF has no pages".into())) }
    Ok((doc, sizes))
}
/// `cache` speeds up later pages of the same document.
fn draw<'a>(doc: &'a hayro_syntax::Pdf, cache: &mut RenderCache<'a>, page: usize, width: u32) -> Result<RgbaImage, String> {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let p = &doc.pages()[page];
        let (pw, ph) = p.render_dimensions();
        let (pw, ph) = (pw.max(0.75), ph.max(0.75));
        let w = (width.max(1) as f32).min(16000.0).min(16000.0 * pw / ph);
        let h = (w * ph / pw).round().max(1.0);
        // The renderer cuts off fractions, so stay a little above the wanted size.
        let size = PixmapSettings { x_scale: (w + 0.02) / pw, y_scale: (h + 0.02) / ph, bg_color: WHITE };
        let m = hayro::render(p, cache, &InterpreterSettings::default(), &RenderSettings::default(), &size);
        RgbaImage::from_raw(m.width() as u32, m.height() as u32, m.data_as_u8_slice().to_vec())
    }));
    if r.is_err() { *cache = RenderCache::new() }
    r.ok().flatten().ok_or_else(|| "this page could not be drawn".into())
}
fn read(path: &Path) -> Result<Vec<u8>, OpenError> {
    if crate::fs::metadata(path).is_ok_and(|m| m.len() > crate::doc::MAX_FILE) { return Err(OpenError::Other("the file is too large".into())) }
    crate::fs::read(path).map_err(|e| OpenError::Other(e.to_string()))
}

#[cfg(target_arch = "wasm32")]
mod system {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    /// The cache points into the document, so it comes first: fields are dropped in this order.
    pub struct Pdf { cache: RefCell<RenderCache<'static>>, doc: Rc<hayro_syntax::Pdf>, pub sizes: Vec<[f32; 2]> }
    pub fn open(path: &Path, password: &str) -> Result<Pdf, OpenError> {
        let (doc, sizes) = parse(read(path)?, password)?;
        Ok(Pdf { cache: RenderCache::new().into(), doc: Rc::new(doc), sizes })
    }
    impl Pdf {
        pub fn render(&self, page: usize, width: u32) -> Result<RgbaImage, String> {
            // Safety: the document stays at its place in the Rc, is never changed, and outlives the
            // only other user of this reference, the cache, which never leaves this struct.
            let doc: &'static hayro_syntax::Pdf = unsafe { &*Rc::as_ptr(&self.doc) };
            draw(doc, &mut self.cache.borrow_mut(), page, width)
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
mod system {
    use super::*;
    use std::sync::mpsc;
    type Reply = mpsc::Sender<Result<RgbaImage, String>>;
    /// The document and its caches stay on one thread, which ends when this is dropped.
    pub struct Pdf { ask: mpsc::Sender<(usize, u32, Reply)>, pub sizes: Vec<[f32; 2]> }
    const STOPPED: &str = "the PDF reader stopped";

    pub fn open(path: &Path, password: &str) -> Result<Pdf, OpenError> {
        let bytes = read(path)?;
        let (ask, jobs) = mpsc::channel::<(usize, u32, Reply)>();
        let (tx, rx) = mpsc::channel();
        let password = password.to_string();
        // Deeply nested documents need more stack than a thread normally gets.
        std::thread::Builder::new().stack_size(32 << 20).spawn(move || {
            let doc = match parse(bytes, &password) {
                Ok((doc, sizes)) => { if tx.send(Ok(sizes)).is_err() { return } doc }
                Err(e) => { let _ = tx.send(Err(e)); return }
            };
            let mut cache = RenderCache::new();
            for (page, width, reply) in jobs { let _ = reply.send(draw(&doc, &mut cache, page, width)); }
        }).map_err(|e| OpenError::Other(e.to_string()))?;
        let sizes = rx.recv().unwrap_or_else(|_| Err(OpenError::Other(STOPPED.into())))?;
        Ok(Pdf { ask, sizes })
    }
    impl Pdf {
        pub fn render(&self, page: usize, width: u32) -> Result<RgbaImage, String> {
            let (tx, rx) = mpsc::channel();
            self.ask.send((page, width, tx)).map_err(|_| STOPPED)?;
            rx.recv().map_err(|_| STOPPED)?
        }
    }
}
pub use system::*;
