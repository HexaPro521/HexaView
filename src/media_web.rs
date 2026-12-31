//! Sound and video in the browser, with the same names as `media.rs`. The browser decodes; each
//! picture goes straight to the graphics card.
use crate::web;
use eframe::egui::{self, ColorImage};
use image::RgbaImage;
use std::{cell::{Cell, RefCell}, path::Path};
use symphonia::core::meta::StandardTag;
use wasm_bindgen::prelude::*;

/// Title, artist and so on, and the cover picture. Only for sound: videos are not read whole.
fn meta(path: &Path) -> Option<(Vec<(String, String)>, Option<RgbaImage>)> {
    use symphonia::core::{formats::probe::Hint, io::MediaSourceStream};
    if !crate::fs::whole(path) { return None }
    let mut hint = Hint::new();
    hint.with_extension(&crate::doc::ext(path));
    let s = MediaSourceStream::new(Box::new(std::io::Cursor::new(crate::fs::read(path).ok()?)), Default::default());
    let mut f = symphonia::default::get_probe().probe(&hint, s, Default::default(), Default::default()).ok()?;
    let mut all = f.metadata();
    let m = all.skip_to_latest()?;
    let (mut tags, add) = (vec![], |k: &str, v: &str| (!v.trim().is_empty()).then(|| (k.to_string(), v.trim().to_string())));
    for t in &m.media.tags {
        tags.extend(match &t.std {
            Some(StandardTag::TrackTitle(s)) => add("Title", s),
            Some(StandardTag::Artist(s)) => add("Artist", s),
            Some(StandardTag::Album(s)) => add("Album", s),
            Some(StandardTag::RecordingDate(s) | StandardTag::ReleaseDate(s)) => add("Year", s),
            Some(StandardTag::ReleaseYear(y)) => add("Year", &y.to_string()),
            _ => None,
        });
    }
    tags.sort_by_key(|t| ["Title", "Artist", "Album", "Year"].iter().position(|k| *k == t.0));
    tags.dedup_by(|a, b| a.0 == b.0);
    Some((tags, m.media.visuals.iter().find_map(|v| image::load_from_memory(&v.data).ok()).map(|i| i.into_rgba8())))
}
pub fn tags(path: &Path) -> Vec<(String, String)> { meta(path).map(|m| m.0).unwrap_or_default() }
pub fn cover(path: &Path) -> Option<RgbaImage> { meta(path)?.1 }

pub struct Player { el: web_sys::HtmlVideoElement, film: RefCell<Option<crate::gpu::Film>>, at: Cell<f64>, /** Only without WebGPU. */ canvas: Option<web_sys::CanvasRenderingContext2d>, _changed: Closure<dyn FnMut()> }
impl Player {
    pub fn open(path: &Path, ctx: egui::Context, volume: f64) -> Result<Self, String> {
        let film = RefCell::new(crate::gpu::Film::new(&ctx));
        let changed = Closure::new(move || ctx.request_repaint());
        let el = web::film(&web::handle(path).ok_or("The file is gone.")?, &changed);
        el.set_volume(volume);
        let canvas = if film.borrow().is_some() { None } else { web::canvas() };
        Ok(Self { el, film, at: Cell::new(-1.0), canvas, _changed: changed })
    }
    /// The current picture, copied through a canvas. That is slower, so large ones get smaller.
    pub fn take_frame(&self) -> Option<ColorImage> {
        let c = self.canvas.as_ref()?;
        let (w, h) = self.video_size();
        if self.el.ready_state() < 2 || w == 0 || h == 0 || self.at.replace(self.el.current_time()) == self.el.current_time() { return None }
        let k = (960.0 / w.max(h) as f64).min(1.0);
        let (w, h) = ((w as f64 * k).round().max(1.0), (h as f64 * k).round().max(1.0));
        let to = c.canvas()?;
        if (to.width(), to.height()) != (w as u32, h as u32) { to.set_width(w as u32); to.set_height(h as u32) }
        c.draw_image_with_html_video_element_and_dw_and_dh(&self.el, 0.0, 0.0, w, h).ok()?;
        let d = c.get_image_data(0.0, 0.0, w, h).ok()?.data();
        Some(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &d))
    }
    /// The current picture of a video.
    pub fn picture(&self) -> Option<egui::TextureId> {
        let mut film = self.film.borrow_mut();
        let film = film.as_mut()?;
        // HAVE_CURRENT_DATA
        if self.el.ready_state() >= 2 && self.el.video_width() > 0 && self.at.replace(self.el.current_time()) != self.el.current_time() { film.copy(&self.el) }
        film.id
    }
    pub fn error(&self) -> Option<String> { self.el.error().map(|_| "This browser cannot play this file. The HexaView app for Windows, Linux and macOS plays more formats.".into()) }
    pub fn opened(&self) -> bool { self.el.ready_state() >= 1 }
    pub fn playing(&self) -> bool { !self.el.paused() && !self.el.ended() }
    pub fn toggle(&self) { if self.playing() { let _ = self.el.pause(); } else { web::play(&self.el) } }
    pub fn position(&self) -> f64 { self.el.current_time() }
    pub fn duration(&self) -> f64 { let d = self.el.duration(); if d.is_finite() { d } else { 0.0 } }
    pub fn seek(&self, to: f64) { self.el.set_current_time(to.clamp(0.0, self.duration())) }
    pub fn set_volume(&self, v: f64) { self.el.set_volume(v.clamp(0.0, 1.0)) }
    pub fn set_rate(&self, r: f64) { self.el.set_playback_rate(r) }
    pub fn set_loop(&self, on: bool) { self.el.set_loop(on) }
    pub fn video_size(&self) -> (u32, u32) { (self.el.video_width(), self.el.video_height()) }
}
impl Drop for Player { fn drop(&mut self) { web::stop(&self.el) } }
