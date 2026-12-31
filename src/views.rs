//! One view per kind of content.
use crate::doc::{self, Body, Doc, Kind, Table};
use crate::text::{HexView, TextView};
use crate::{app::Settings, archive::Archive, gpu, media::Player, mesh, sys, task, theme};
use eframe::egui::{self, Color32, ColorImage, FontFamily, FontId, Key, Pos2, Rect, RichText, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, pos2, vec2};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::{Arc, mpsc};

pub enum Act { Open(std::path::PathBuf), Extract(usize), ExtractAll, Unlock(String), Toast(String), Fullscreen, /** So many files on in the folder. */ Go(i32) }
pub struct Env<'a> { pub find: &'a str, pub step: i32, pub set: &'a mut Settings, pub acts: Vec<Act>, pub thumbs: &'a mut Thumbs, /** How far the view has appeared, 0 to 1. */ pub new: f32, /** Where it comes from: 1 right, -1 left. */ pub side: f32 }

pub mod icon {
    /// Segoe icons, part of Windows.
    #[cfg(windows)]
    mod names {
        pub const MENU: &str = "\u{E700}"; pub const BACK: &str = "\u{E72B}"; pub const OPEN: &str = "\u{E8E5}"; pub const FOLDER: &str = "\u{E8B7}"; pub const SEARCH: &str = "\u{E721}"; pub const INFO: &str = "\u{E946}"; pub const MORE: &str = "\u{E712}"; pub const PLAY: &str = "\u{E768}"; pub const PAUSE: &str = "\u{E769}"; pub const VOLUME: &str = "\u{E767}"; pub const MUTE: &str = "\u{E74F}"; pub const FULL: &str = "\u{E740}"; pub const ROTATE: &str = "\u{E7AD}"; pub const PLUS: &str = "\u{E8A3}"; pub const MINUS: &str = "\u{E71F}"; pub const COPY: &str = "\u{E8C8}"; pub const SAVE: &str = "\u{E74E}"; pub const LEFT: &str = "\u{E76B}"; pub const RIGHT: &str = "\u{E76C}"; pub const UP: &str = "\u{E74A}"; pub const PREV: &str = "\u{E70E}"; pub const NEXT: &str = "\u{E70D}"; pub const LOOP: &str = "\u{E8EE}"; pub const CLOSE: &str = "\u{E711}"; pub const LOCK: &str = "\u{E72E}"; pub const IMAGE: &str = "\u{EB9F}"; pub const VIDEO: &str = "\u{E714}"; pub const AUDIO: &str = "\u{E8D6}"; pub const FONT: &str = "\u{E8D2}"; pub const ARCHIVE: &str = "\u{F012}"; pub const PROGRAM: &str = "\u{E756}"; pub const TABLE: &str = "\u{E80A}"; pub const TEXT: &str = "\u{E8A5}"; pub const MODEL: &str = "\u{F158}"; pub const FILE: &str = "\u{E7C3}";
    }
    /// Phosphor icons, built in.
    #[cfg(not(windows))]
    mod names { pub use egui_phosphor::regular::{LIST as MENU, ARROW_LEFT as BACK, FILE_ARROW_UP as OPEN, FOLDER, MAGNIFYING_GLASS as SEARCH, INFO, DOTS_THREE as MORE, PLAY, PAUSE, SPEAKER_HIGH as VOLUME, SPEAKER_X as MUTE, ARROWS_OUT as FULL, ARROW_CLOCKWISE as ROTATE, MAGNIFYING_GLASS_PLUS as PLUS, MAGNIFYING_GLASS_MINUS as MINUS, COPY, FLOPPY_DISK as SAVE, CARET_LEFT as LEFT, CARET_RIGHT as RIGHT, ARROW_UP as UP, CARET_UP as PREV, CARET_DOWN as NEXT, REPEAT as LOOP, X as CLOSE, LOCK, IMAGE, FILM_STRIP as VIDEO, MUSIC_NOTES as AUDIO, TEXT_AA as FONT, FILE_ZIP as ARCHIVE, APP_WINDOW as PROGRAM, TABLE, FILE_TEXT as TEXT, CUBE as MODEL, FILE}; }
    pub use names::*;
    use crate::doc::Kind;
    pub fn of(k: Kind) -> &'static str {
        use Kind::*;
        match k { Kind::Folder => FOLDER, Image | Svg | Psd => IMAGE, Video => VIDEO, Audio => AUDIO, Font => FONT, Archive => ARCHIVE, Program => PROGRAM, Csv | Sheet | Database => TABLE, Text | Markdown | Html | Document | Pdf => TEXT, Model => MODEL, Binary => FILE }
    }
}
pub fn glyph(s: &str, size: f32) -> RichText { RichText::new(s).font(FontId::new(size, FontFamily::Name("icons".into()))) }
pub fn tool(ui: &mut Ui, on: bool, i: &str, name: &str) -> egui::Response { ui.add(egui::Button::new(glyph(i, 15.0)).selected(on).frame_when_inactive(on).min_size(vec2(30.0, 28.0))).on_hover_text(theme::keys(name)).accessible_name(theme::keys(name)) }
fn color(img: &RgbaImage) -> ColorImage { ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img) }
fn fit(size: Vec2, room: Vec2) -> f32 { (room.x / size.x).min(room.y / size.y) }
fn hint(ui: &Ui, text: &str) { let r = ui.max_rect(); let mut j = egui::text::LayoutJob::simple(text.into(), FontId::proportional(15.0), theme::dim(ui), (r.width() - 32.0).max(60.0)); j.halign = egui::Align::Center; let g = ui.painter().layout_job(j); ui.painter().galley(r.center() - vec2(0.0, g.size().y / 2.0), g, theme::dim(ui)); }

// ---------------------------------------------------------------- thumbnails
pub struct Thumbs { map: HashMap<std::path::PathBuf, Option<TextureHandle>>, ask: task::Queue<std::path::PathBuf>, got: mpsc::Receiver<(std::path::PathBuf, Option<ColorImage>)> }
impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, got) = mpsc::channel();
        let ctx = ctx.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let ask = task::worker(move |p: std::path::PathBuf| {
            let img = sys::shell_image(&p, 192, sys::Want::Any).map(|i| color(&i));
            if tx.send((p, img)).is_ok() { ctx.request_repaint() }
        });
        #[cfg(target_arch = "wasm32")]
        let ask = task::worker(move |p: std::path::PathBuf| {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            async move { let img = sys::thumbnail(&p).await.map(|i| color(&i)); if tx.send((p, img)).is_ok() { ctx.request_repaint() } }
        });
        Self { map: HashMap::new(), ask, got }
    }
    pub fn clear(&mut self) { self.map.clear() }
    fn get(&mut self, ctx: &egui::Context, p: &std::path::Path) -> Option<&TextureHandle> {
        while let Ok((p, i)) = self.got.try_recv() { let t = i.map(|i| ctx.load_texture("thumb", i, TextureOptions::LINEAR)); self.map.insert(p, t); }
        if !self.map.contains_key(p) { self.map.insert(p.into(), None); let _ = self.ask.send(p.into()); }
        self.map.get(p).and_then(|t| t.as_ref())
    }
}
fn folder(ui: &mut Ui, items: &[doc::FileItem], env: &mut Env) {
    let show: Vec<_> = items.iter().filter(|i| env.find.is_empty() || i.name.to_lowercase().contains(&env.find.to_lowercase())).collect();
    if show.is_empty() { return hint(ui, if items.is_empty() { "This folder is empty" } else { "No names match" }) }
    let (w, h) = (136.0, 148.0);
    let cols = ((ui.available_width() - 24.0) / w).floor().max(1.0) as usize;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, show.len().div_ceil(cols), |ui, rows| {
        for r in rows { ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(10.0);
            for it in show.iter().skip(r * cols).take(cols) {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                let resp = resp.on_hover_text(&it.name).accessible_name(&it.name);
                let glow = ui.ctx().animate_bool_responsive(resp.id.with("glow"), resp.hovered());
                ui.painter().rect_filled(rect.shrink(3.0), 6.0, ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(glow));
                let pic = Rect::from_min_size(rect.min + vec2(16.0, 10.0), vec2(w - 32.0, 92.0));
                let thumb = env.thumbs.get(ui.ctx(), &it.path);
                let shown = ui.ctx().animate_bool_responsive(egui::Id::unique(("thumb", &it.path)), thumb.is_some());
                match thumb {
                    Some(t) => { let s = t.resolution_vec2(); let k = fit(s, pic.size()).min(1.0) * (1.0 + 0.05 * glow); ui.painter().image(t.id(), Rect::from_center_size(pic.center(), s * k), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(shown)); }
                    None => { ui.painter().text(pic.center(), egui::Align2::CENTER_CENTER, icon::of(it.kind), FontId::new(34.0, FontFamily::Name("icons".into())), theme::dim(ui)); }
                }
                let mut c = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left() + 8.0, pic.bottom() + 6.0), rect.max - vec2(8.0, 2.0))).layout(egui::Layout::top_down(egui::Align::Center)));
                c.add(egui::Label::new(RichText::new(&it.name).size(12.5)).truncate().selectable(false));
                if it.kind != Kind::Folder { c.add(egui::Label::new(RichText::new(doc::size(it.size)).size(11.0).color(theme::dim(&c))).selectable(false)); }
                if resp.clicked() { env.acts.push(Act::Open(it.path.clone())) }
            }
        }); }
    });
}

// ---------------------------------------------------------------- pictures
struct Level { size: [u32; 2], tiles: Vec<([u32; 4], TextureHandle)> }
impl Level {
    /// Draws the picture into `pic`, turned around its middle.
    fn paint(&self, p: &egui::Painter, pic: Rect, turn: f32) {
        let k = vec2(pic.width() / self.size[0] as f32, pic.height() / self.size[1] as f32);
        for ([x, y, tw, th], t) in &self.tiles {
            // Draw only the part of a tile that does not overlap its neighbours.
            let (l, u) = ((*x > 0) as u32 as f32, (*y > 0) as u32 as f32);
            let (rt, b) = ((x + tw < self.size[0]) as u32 as f32, (y + th < self.size[1]) as u32 as f32);
            let at = |px: f32, py: f32| pic.min + vec2((*x as f32 + px) * k.x, (*y as f32 + py) * k.y);
            let (tw, th) = (*tw as f32, *th as f32);
            let (to, uv) = (Rect::from_min_max(at(l, u), at(tw - rt, th - b)), Rect::from_min_max(pos2(l / tw, u / th), pos2(1.0 - rt / tw, 1.0 - b / th)));
            if turn == 0.0 { p.image(t.id(), to, uv, Color32::WHITE); continue }
            let mut m = egui::Mesh::with_texture(t.id());
            m.add_rect_with_uv(to, uv, Color32::WHITE);
            m.rotate(egui::emath::Rot2::from_angle(turn), pic.center());
            p.add(m);
        }
    }
}
/// The picture before this one, on its way out.
pub struct Leaving(Level, Rect);
pub struct ImageView { frames: Vec<doc::Frame>, frame: usize, next: f64, pub paused: bool, small: Vec<RgbaImage>, level: Option<(usize, Level)>, zoom: Option<f32>, off: Vec2, /** How far a finger has pushed it to the side. */ pull: f32, spot: Option<(u32, u32, [u8; 4])>, shown: f32, moving: bool, turn: f32, pic: Rect, pub old: Option<Leaving> }
impl ImageView {
    fn new(frames: Vec<doc::Frame>) -> Self {
        let mut v = Self { frames, frame: 0, next: 0.0, paused: false, small: vec![], level: None, zoom: None, off: Vec2::ZERO, pull: 0.0, spot: None, shown: 1.0, moving: false, turn: 0.0, pic: Rect::ZERO, old: None };
        v.shrink();
        v
    }
    /// Half-size copies, so that large pictures look smooth when zoomed out.
    fn shrink(&mut self) {
        self.small.clear();
        self.level = None;
        if self.frames.len() > 1 { return }
        while let i = self.small.last().unwrap_or(&self.frames[0].img) && i.width().max(i.height()) > 1024 { let n = image::imageops::thumbnail(i, (i.width() / 2).max(1), (i.height() / 2).max(1)); self.small.push(n) }
    }
    pub fn leave(&mut self) -> Option<Leaving> { Some(Leaving(self.level.take()?.1, self.pic)) }
    /// A button or key: moves there smoothly.
    fn zoom_to(&mut self, z: Option<f32>) { self.zoom = z; self.moving = true }
    fn zoom_by(&mut self, k: f32) { let z = self.zoom.unwrap_or(self.shown) * k; self.zoom_to(Some(z)) }
    fn rotate(&mut self) { self.turn -= std::f32::consts::FRAC_PI_2; self.moving = true; for f in &mut self.frames { f.img = image::imageops::rotate90(&f.img) } self.shrink(); self.off = Vec2::ZERO }
    fn img(&self) -> &RgbaImage { &self.frames[self.frame].img }
    fn upload(&mut self, ctx: &egui::Context, l: usize) {
        if self.level.as_ref().is_some_and(|x| x.0 == l) { return }
        let i = if l == 0 { self.img() } else { &self.small[l - 1] };
        let max = ctx.input(|i| i.max_texture_side).min(4096) as u32;
        let (w, h) = i.dimensions();
        let mut tiles = vec![];
        for y in (0..h).step_by(max as usize - 2) { for x in (0..w).step_by(max as usize - 2) {
            // Tiles overlap by a pixel on each side to hide the seams.
            let (x0, y0) = (x.saturating_sub(1), y.saturating_sub(1));
            let (tw, th) = ((x + max - 2 + 1).min(w) - x0, (y + max - 2 + 1).min(h) - y0);
            let part = if (tw, th) == (w, h) { color(i) } else { color(&image::imageops::crop_imm(i, x0, y0, tw, th).to_image()) };
            tiles.push(([x0, y0, tw, th], ctx.load_texture("picture", part, TextureOptions { magnification: egui::TextureFilter::Nearest, ..TextureOptions::LINEAR })));
        } }
        self.level = Some((l, Level { size: [w, h], tiles }));
    }
    fn ui(&mut self, ui: &mut Ui, env: &mut Env, path: &std::path::Path) {
        egui::Panel::bottom("image-tools").exact_size(40.0).show(ui, |ui| ui.horizontal_centered(|ui| {
            if tool(ui, false, icon::MINUS, "Zoom out (-)").clicked() { self.zoom_by(0.8) }
            if tool(ui, false, icon::PLUS, "Zoom in (+)").clicked() { self.zoom_by(1.25) }
            if ui.selectable_label(self.zoom.is_none(), "Fit").on_hover_text("Fit to window (0)").clicked() { self.zoom_to(None) }
            if ui.selectable_label(self.zoom == Some(1.0), "100%").on_hover_text("Actual size (1)").clicked() { self.zoom_to(Some(1.0)) }
            if tool(ui, false, icon::ROTATE, "Rotate (R)").clicked() { self.rotate() }
            if self.frames.len() > 1 {
                ui.separator();
                if tool(ui, false, if self.paused { icon::PLAY } else { icon::PAUSE }, "Play or pause (Space)").clicked() { self.paused = !self.paused }
                let mut f = self.frame + 1;
                if ui.add(egui::Slider::new(&mut f, 1..=self.frames.len())).accessible_name("Frame").changed() { self.frame = f - 1; self.level = None; self.paused = true }
            }
            ui.separator();
            if tool(ui, false, icon::COPY, "Copy picture").clicked() { ui.ctx().copy_image(color(self.img())); env.acts.push(Act::Toast("Picture copied".into())) }
            if tool(ui, false, icon::SAVE, if cfg!(target_arch = "wasm32") { "Download as PNG" } else { "Save a copy as…" }).clicked() { self.save(env, path) }
            if tool(ui, false, icon::FULL, "Full screen (F11)").clicked() { env.acts.push(Act::Fullscreen) }
        }));
        let rect = ui.available_rect_before_wrap();
        let r = ui.allocate_rect(rect, Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = self.img().dimensions();
        let size = vec2(w as f32, h as f32) / ppp;
        let fitted = fit(size, rect.size() - Vec2::splat(24.0)).min(1.0);
        if !ui.ctx().egui_wants_keyboard_input() {
            ui.input(|i| for e in &i.events { if let egui::Event::Text(t) = e { match t.as_str() { "+" | "=" => self.zoom_by(1.25), "-" => self.zoom_by(0.8), "0" => self.zoom_to(None), "1" => self.zoom_to(Some(1.0)), "r" | "R" => self.rotate(), " " => self.paused = !self.paused, _ => {} } } });
        }
        let old = self.shown;
        if r.double_clicked() { self.zoom_to(if self.zoom.is_none() { Some(1.0) } else { None }) }
        let mut anchor = rect.center();
        if r.hovered() { let (s, z) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta())); let k = z * (s / 240.0).exp(); if k != 1.0 { self.zoom = Some(old * k); self.moving = false; anchor = r.hover_pos().unwrap_or(anchor) } }
        let goal = self.zoom.unwrap_or(fitted).clamp((4.0 / w.max(h) as f32).min(0.05), 64.0);
        if self.zoom.is_some() { self.zoom = Some(goal) }
        let step = theme::ease(ui.ctx());
        let mut z = goal;
        if self.moving {
            z = old * (goal / old).powf(step);
            self.turn *= 1.0 - step;
            if (z / goal - 1.0).abs() < 0.002 && self.turn.abs() < 0.004 { (z, self.turn, self.moving) = (goal, 0.0, false) } else { ui.ctx().request_repaint() }
        }
        // Keep the point under the cursor where it is.
        let from = anchor - rect.center() - self.off;
        self.off += from - from * (z / old);
        self.shown = z;
        self.off += r.drag_delta();
        // A whole picture can be pushed aside, to get to the next one.
        if self.zoom.is_none() && r.dragged() { self.pull += r.drag_delta().x }
        if r.drag_stopped() && self.zoom.is_none() && self.pull.abs() > 60.0 { env.acts.push(Act::Go(-self.pull.signum() as i32)) }
        if !r.dragged() && self.pull != 0.0 { self.pull *= 1.0 - step; if self.pull.abs() < 0.5 { self.pull = 0.0 } ui.ctx().request_repaint() }
        let (w, h) = self.img().dimensions();
        let size = vec2(w as f32, h as f32) / ppp * z;
        let slack = ((size - rect.size()) / 2.0 + Vec2::splat(40.0)).max(Vec2::ZERO);
        self.off = if self.zoom.is_none() { if self.moving { self.off * (1.0 - step) } else { Vec2::ZERO } } else { vec2(if size.x <= rect.width() { 0.0 } else { self.off.x.clamp(-slack.x, slack.x) }, if size.y <= rect.height() { 0.0 } else { self.off.y.clamp(-slack.y, slack.y) }) };
        // Pictures come in from the side that they are on in the folder.
        let slide = vec2(env.side * 48.0, 0.0);
        let pic = Rect::from_center_size(rect.center() + self.off + vec2(self.pull, 0.0), size).translate(slide * (1.0 - env.new));
        self.pic = pic;
        if self.frames.len() > 1 && !self.paused {
            let now = ui.input(|i| i.time);
            if self.next == 0.0 { self.next = now + self.frames[self.frame].ms as f64 / 1e3 }
            if now >= self.next { self.frame = (self.frame + 1) % self.frames.len(); self.level = None; self.next = (self.next + self.frames[self.frame].ms as f64 / 1e3).max(now) }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((self.next - now).max(0.0)));
        } else { self.next = 0.0 }
        let l = if z >= 1.0 { 0 } else { ((1.0 / z).log2().floor() as usize).min(self.small.len()) };
        // While zooming, the copy that is there will do.
        let l = match &self.level { Some((have, _)) if self.moving => *have, _ => l };
        self.upload(ui.ctx(), l);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, theme::stage(ui.visuals().dark_mode));
        if env.new >= 1.0 { self.old = None }
        if let Some(Leaving(l, at)) = &self.old {
            let mut p = p.clone();
            p.multiply_opacity(1.0 - env.new * env.new);
            l.paint(&p, at.translate(-slide * env.new), 0.0);
        }
        let mut p = p;
        p.multiply_opacity(env.new);
        if self.turn == 0.0 { checker(&p, pic.intersect(rect), ui.visuals().dark_mode) }
        self.level.as_ref().unwrap().1.paint(&p, pic, self.turn);
        self.spot = r.hover_pos().filter(|q| pic.contains(*q)).map(|q| { let (x, y) = ((((q.x - pic.left()) / pic.width() * w as f32) as u32).min(w - 1), (((q.y - pic.top()) / pic.height() * h as f32) as u32).min(h - 1)); (x, y, self.img().get_pixel(x, y).0) });
        if r.dragged() { ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing) }
    }
    #[cfg(target_arch = "wasm32")]
    fn save(&self, _: &mut Env, path: &std::path::Path) {
        let mut b = std::io::Cursor::new(vec![]);
        if self.img().write_to(&mut b, image::ImageFormat::Png).is_ok() { sys::download_bytes(&format!("{} copy.png", path.file_stem().unwrap_or_default().to_string_lossy()), b.get_ref()) }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn save(&self, env: &mut Env, path: &std::path::Path) {
        let name = format!("{} copy.png", path.file_stem().unwrap_or_default().to_string_lossy());
        let Some(to) = rfd::FileDialog::new().set_file_name(name).add_filter("PNG", &["png"]).add_filter("JPEG", &["jpg", "jpeg"]).add_filter("WebP", &["webp"]).add_filter("BMP", &["bmp"]).add_filter("TIFF", &["tif", "tiff"]).save_file() else { return };
        env.acts.push(Act::Toast(match save_image(self.img(), &to) { Ok(()) => format!("Saved {}", to.display()), Err(e) => format!("Could not save: {e}") }))
    }
    fn status(&self) -> String { format!("{}{:.0}%", self.spot.map_or(String::new(), |(x, y, c)| format!("{x}, {y}   #{:02X}{:02X}{:02X}{}   ", c[0], c[1], c[2], if c[3] < 255 { format!(" · {:.0}% opaque", c[3] as f32 / 2.55) } else { String::new() })), self.shown * 100.0) }
}
#[cfg(not(target_arch = "wasm32"))]
pub fn save_image(i: &RgbaImage, to: &std::path::Path) -> Result<(), String> {
    if matches!(doc::ext(to).as_str(), "jpg" | "jpeg") {
        // JPEG has no transparency: put the picture on white.
        let flat = image::RgbImage::from_fn(i.width(), i.height(), |x, y| { let p = i.get_pixel(x, y).0; let a = p[3] as u32; image::Rgb([0, 1, 2].map(|k| ((p[k] as u32 * a + 255 * (255 - a)) / 255) as u8)) });
        let f = std::fs::File::create(to).map_err(|e| e.to_string())?;
        return image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), 92).encode_image(&flat).map_err(|e| e.to_string());
    }
    i.save(to).map_err(|e| e.to_string())
}
fn checker(p: &egui::Painter, r: Rect, dark: bool) {
    let (a, b) = if dark { (Color32::from_gray(52), Color32::from_gray(64)) } else { (Color32::from_gray(255), Color32::from_gray(232)) };
    p.rect_filled(r, 0.0, a);
    let s = 12.0;
    for y in 0..(r.height() / s).ceil().max(0.0) as i32 { for x in 0..(r.width() / s).ceil().max(0.0) as i32 { if (x + y) % 2 == 1 { let m = r.min + vec2(x as f32 * s, y as f32 * s); p.rect_filled(Rect::from_min_size(m, Vec2::splat(s)).intersect(r), 0.0, b); } } }
}

// ---------------------------------------------------------------- tables
#[derive(Default)]
pub struct Grid { key: Option<(String, Option<(usize, bool)>)>, order: Vec<u32>, sort: Option<(usize, bool)>, pub sel: Option<(usize, usize)>, widths: Vec<f32>, right: Vec<bool> }
fn number(s: &str) -> Option<f64> { let s = s.trim(); if !s.contains(|c: char| c.is_ascii_digit()) { return None } s.parse().ok().or_else(|| s.replace(',', "").parse().ok()) }
impl Grid {
    /// Shows rows with sorting and filtering. Returns the row that was double-clicked.
    pub fn ui(&mut self, ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, head: &[String], rows: &[Vec<String>], find: &str, first: usize) -> Option<usize> {
        let cols = head.len().max(rows.iter().take(1000).map(|r| r.len()).max().unwrap_or(0));
        let shown = cols.min(200);
        if self.widths.len() != shown {
            self.widths = (0..shown).map(|c| (rows.iter().take(200).filter_map(|r| r.get(c)).chain(head.get(c)).map(|s| s.chars().take(60).count()).max().unwrap_or(4) as f32 * 7.4 + 26.0).clamp(64.0, 380.0)).collect();
            self.right = (0..shown).map(|c| { let mut v = rows.iter().take(100).filter_map(|r| r.get(c)).filter(|s| !s.is_empty()).peekable(); v.peek().is_some() && v.all(|s| number(s).is_some()) }).collect();
        }
        let key = (find.to_lowercase(), self.sort);
        if self.key.as_ref() != Some(&key) {
            self.order = (0..rows.len() as u32).filter(|r| key.0.is_empty() || rows[*r as usize].iter().any(|c| c.to_lowercase().contains(&key.0))).collect();
            if let Some((c, down)) = self.sort {
                let at = |r: &u32| rows[*r as usize].get(c).map_or("", |s| s.as_str());
                let mut keyed: Vec<(Option<f64>, u32)> = self.order.iter().map(|r| (number(at(r)), *r)).collect();
                keyed.sort_by(|a, b| {
                    // Blank cells stay at the end either way.
                    let (x, y) = (at(&a.1), at(&b.1));
                    let o = match (a.0, b.0) { (Some(p), Some(q)) => p.total_cmp(&q), (Some(_), None) => std::cmp::Ordering::Less, (None, Some(_)) => std::cmp::Ordering::Greater, _ => doc::natural(x, y) };
                    x.is_empty().cmp(&y.is_empty()).then(if down { o.reverse() } else { o })
                });
                self.order = keyed.into_iter().map(|k| k.1).collect();
            }
            self.key = Some(key);
        }
        let mut hit = None;
        if let Some((r, c)) = self.sel {
            let t = rows.get(r).and_then(|x| x.get(c)).cloned().unwrap_or_default();
            egui::Panel::bottom("cell").show(ui, |ui| ui.horizontal(|ui| {
                if tool(ui, false, icon::COPY, "Copy cell").clicked() { ui.copy_text(t.clone()) }
                if ui.button("Copy row").clicked() { ui.copy_text(rows.get(r).map_or(String::new(), |r| r.join("\t"))) }
                egui::ScrollArea::vertical().max_height(90.0).auto_shrink([false, true]).show(ui, |ui| ui.add(egui::Label::new(if t.len() > 5000 { t.chars().take(5000).collect() } else { t }).wrap().selectable(true)));
            }));
        }
        let dim = theme::dim(ui);
        ui.scope_builder(UiBuilder::new().id_salt(("grid", id)), |ui| egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            use egui_extras::{Column, TableBuilder};
            let mut t = TableBuilder::new(ui).striped(true).resizable(true).sense(Sense::click()).auto_shrink(false).cell_layout(egui::Layout::left_to_right(egui::Align::Center)).column(Column::exact(58.0));
            for w in &self.widths { t = t.column(Column::initial(*w).at_least(30.0).clip(true)) }
            t.header(26.0, |mut h| {
                h.col(|_| {});
                for c in 0..shown {
                    let (_, r) = h.col(|ui| {
                        let mark = match self.sort { Some((s, d)) if s == c => if d { " ▼" } else { " ▲" }, _ => "" };
                        ui.add(egui::Label::new(RichText::new(format!("{}{mark}", head.get(c).map_or("", |s| s.as_str()))).strong()).truncate().selectable(false));
                    });
                    if r.on_hover_text("Click to sort").clicked() { self.sort = match self.sort { Some((s, false)) if s == c => Some((c, true)), Some((s, true)) if s == c => None, _ => Some((c, false)) } }
                }
            }).body(|b| b.rows(23.0, self.order.len(), |mut row| {
                let r = self.order[row.index()] as usize;
                row.set_selected(self.sel.is_some_and(|s| s.0 == r));
                row.col(|ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.add(egui::Label::new(RichText::new((r + first).to_string()).size(11.0).color(dim)).selectable(false))); });
                for c in 0..shown {
                    let s = rows[r].get(c).map_or("", |s| s.as_str());
                    let (_, resp) = row.col(|ui| {
                        let line = s.lines().next().unwrap_or("");
                        let cut: String = line.chars().take(200).collect();
                        let l = egui::Label::new(cut).truncate().selectable(false);
                        if self.right[c] { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.add(l)); } else { ui.add(l); }
                    });
                    if resp.clicked() { self.sel = Some((r, c)) }
                    if resp.double_clicked() { hit = Some(r) }
                }
            }));
        }));
        hit
    }
    fn status(&self, total: usize) -> String { if self.order.len() == total { format!("{} rows", doc::group(total as u64)) } else { format!("{} of {} rows", doc::group(self.order.len() as u64), doc::group(total as u64)) } }
}
const PAGE: usize = 1000;
type DbAnswer = Result<(Table, u64), String>;
pub struct DbView { path: std::path::PathBuf, tables: Vec<(String, bool)>, at: usize, offset: usize, job: Option<mpsc::Receiver<DbAnswer>>, data: Option<DbAnswer>, grid: Grid }
impl DbView {
    fn load(&mut self, ctx: &egui::Context) {
        let Some((t, _)) = self.tables.get(self.at).cloned() else { return };
        let (tx, rx) = mpsc::channel();
        let (p, o, c) = (self.path.clone(), self.offset, ctx.clone());
        task::spawn(move || { let _ = tx.send(doc::db_page(&p, &t, o, PAGE)); c.request_repaint() });
        self.job = Some(rx);
    }
    fn ui(&mut self, ui: &mut Ui, find: &str) {
        if self.tables.is_empty() { return hint(ui, "This database has no tables") }
        if self.data.is_none() && self.job.is_none() { self.load(ui.ctx()) }
        if let Some(r) = self.job.as_ref().and_then(|j| j.try_recv().ok()) { self.job = None; self.data = Some(r); self.grid = Grid::default() }
        let mut pick = None;
        egui::Panel::left("tables").default_size(190.0).show(ui, |ui| egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            ui.add_space(4.0);
            for (i, (t, view)) in self.tables.iter().enumerate() { if ui.selectable_label(i == self.at, if *view { format!("{t} (view)") } else { t.clone() }).clicked() { pick = Some(i) } }
        })));
        if let Some(i) = pick { self.at = i; self.offset = 0; self.load(ui.ctx()) }
        match &self.data {
            None => { ui.centered_and_justified(|ui| ui.spinner()); }
            Some(Err(e)) => hint(ui, &format!("Could not read this table: {e}")),
            Some(Ok((t, total))) => {
                let total = *total as usize;
                let mut go = None;
                if total > PAGE { egui::Panel::bottom("pages").show(ui, |ui| ui.horizontal(|ui| {
                    if ui.add_enabled(self.offset > 0, egui::Button::new("Previous rows")).clicked() { go = Some(self.offset - PAGE) }
                    if ui.add_enabled(self.offset + PAGE < total, egui::Button::new("Next rows")).clicked() { go = Some(self.offset + PAGE) }
                    ui.label(format!("Rows {}–{} of {}. Sorting and find apply to these rows.", doc::group(self.offset as u64 + 1), doc::group((self.offset + PAGE).min(total) as u64), doc::group(total as u64)));
                })); }
                self.grid.ui(ui, ("db", &t.name), &t.head, &t.rows, find, self.offset + 1);
                if let Some(o) = go { self.offset = o; self.load(ui.ctx()) }
            }
        }
    }
}

// ---------------------------------------------------------------- PDF
type Rendered = (usize, u32, Result<ColorImage, String>);
pub struct PdfView { sizes: Vec<[f32; 2]>, ask: task::Queue<(usize, u32)>, got: mpsc::Receiver<Rendered>, waiting: HashMap<usize, u32>, tex: HashMap<usize, (u32, TextureHandle)>, failed: HashMap<usize, String>, zoom: f32, /** The zoom and page it is moving to. */ aim: f32, glide: Option<usize>, width: f32, room: f32, pub page: usize, goto: Option<usize>, field: String, at: f32 }
impl PdfView {
    /// Begins at a page, if there is such a page.
    pub fn start(&mut self, page: usize) -> bool {
        let ok = page > 0 && page < self.sizes.len();
        if ok { self.goto = Some(page) }
        ok
    }
    fn new(pdf: sys::pdf::Pdf, ctx: &egui::Context) -> Self {
        let (tx, got) = mpsc::channel();
        let (sizes, ctx) = (pdf.sizes.clone(), ctx.clone());
        let draw = move |(p, w)| if tx.send((p, w, pdf.render(p, w).map(|i| color(&i)))).is_ok() { ctx.request_repaint() };
        #[cfg(target_arch = "wasm32")]
        let draw = move |j| { draw(j); std::future::ready(()) };
        let ask = task::worker(draw);
        Self { sizes, ask, got, waiting: HashMap::new(), tex: HashMap::new(), failed: HashMap::new(), zoom: 1.0, aim: 1.0, glide: None, width: 0.0, room: 0.0, page: 0, goto: None, field: String::new(), at: 0.0 }
    }
    fn ui(&mut self, ui: &mut Ui, env: &mut Env) {
        while let Ok((p, w, r)) = self.got.try_recv() {
            if self.waiting.get(&p) == Some(&w) { self.waiting.remove(&p); }
            match r { Ok(i) => { self.tex.insert(p, (w, ui.ctx().load_texture("page", i, TextureOptions::LINEAR))); } Err(e) => { self.failed.insert(p, e); } }
        }
        let n = self.sizes.len();
        // Where the next page is counted from.
        let page = self.glide.unwrap_or(self.page);
        egui::Panel::bottom("pdf-tools").exact_size(40.0).show(ui, |ui| ui.horizontal_centered(|ui| {
            if tool(ui, false, icon::PREV, "Previous page").clicked() { self.goto = Some(page.saturating_sub(1)) }
            if tool(ui, false, icon::NEXT, "Next page").clicked() { self.goto = Some((page + 1).min(n - 1)) }
            let r = ui.add(egui::TextEdit::singleline(&mut self.field).desired_width(44.0).align(egui::Align2::CENTER_CENTER)).accessible_name("Page");
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { if let Ok(p) = self.field.trim().parse::<usize>() { self.goto = Some(p.clamp(1, n) - 1) } }
            if !r.has_focus() { self.field = (self.page + 1).to_string() }
            ui.label(format!("of {n}"));
            ui.separator();
            if tool(ui, false, icon::MINUS, "Zoom out (Ctrl -)").clicked() { self.aim /= 1.2 }
            if tool(ui, false, icon::PLUS, "Zoom in (Ctrl +)").clicked() { self.aim *= 1.2 }
            if ui.selectable_label(self.aim == 1.0, "Fit").clicked() { self.aim = 1.0 }
            if tool(ui, false, icon::FULL, "Full screen (F11)").clicked() { env.acts.push(Act::Fullscreen) }
        }));
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, theme::stage(ui.visuals().dark_mode));
        ui.multiply_opacity(env.new);
        let step = theme::ease(ui.ctx());
        let pinch = if ui.rect_contains_pointer(rect) { ui.input(|i| i.zoom_delta()) } else { 1.0 };
        if pinch != 1.0 { self.aim = self.zoom * pinch }
        self.aim = self.aim.clamp(0.2, 6.0);
        let mut zoom = self.zoom * (self.aim / self.zoom).powf(if pinch != 1.0 { 1.0 } else { step });
        if (zoom / self.aim - 1.0).abs() < 0.002 { zoom = self.aim }
        if !ui.ctx().egui_wants_keyboard_input() { ui.input(|i| { if i.key_pressed(Key::PageDown) { self.goto = Some((page + 1).min(n - 1)) } if i.key_pressed(Key::PageUp) { self.goto = Some(page.saturating_sub(1)) } if i.key_pressed(Key::Home) { self.goto = Some(0) } if i.key_pressed(Key::End) { self.goto = Some(n - 1) } }) }
        // At zoom 1 a page fills the width, up to a comfortable limit.
        let widest = self.sizes.iter().map(|s| s[0]).fold(1.0, f32::max);
        let unit = (rect.width() - 40.0).clamp(100.0, 980.0) / widest;
        let gap = 14.0;
        let layout = |z: f32| -> Vec<f32> { let mut y = gap; let mut v: Vec<f32> = self.sizes.iter().map(|s| { let t = y; y += s[1] * unit * z + gap; t }).collect(); v.push(y); v };
        let tops = layout(zoom);
        // The furthest it scrolls.
        let end = tops[n] - self.room;
        let mut area = egui::ScrollArea::both().id_salt("pdf-scroll").auto_shrink(false);
        if zoom != self.zoom {
            let old = layout(self.zoom);
            // Keep the middle of the view where it is.
            let mid = self.at + self.room / 2.0;
            let p = old[..n].partition_point(|t| *t <= mid).saturating_sub(1);
            let part = (mid - old[p]) / (old[p + 1] - old[p]);
            area = area.vertical_scroll_offset((tops[p] + part * (tops[p + 1] - tops[p]) - self.room / 2.0).min(end).max(0.0));
            self.zoom = zoom;
            // egui still knows the size of the last frame. It would take this for a pull past the end and throw the pages back.
            ui.spacing_mut().scroll.kinetic.rubber_band = false;
        }
        if self.width == 0.0 {
            // egui still knows where the file before this one was scrolled to.
            let y = (tops[self.goto.take().unwrap_or(0)] - gap).min(tops[n] - rect.height()).max(0.0);
            area = area.scroll_offset(vec2(0.0, y));
            // As above: it also still knows how long that file was.
            ui.spacing_mut().scroll.kinetic.rubber_band = false;
        }
        if self.goto.is_some() { self.glide = self.goto.take() } else if ui.input(|i| i.pointer.any_down() || i.smooth_scroll_delta() != Vec2::ZERO) { self.glide = None }
        if let Some(p) = self.glide {
            let goal = (tops[p] - gap).min(end).max(0.0);
            // A far page is not scrolled to past everything in between.
            let from = self.at.clamp(goal - rect.height(), goal + rect.height());
            let mut y = from + (goal - from) * step;
            if (goal - y).abs() < 1.0 { y = goal; self.glide = None }
            area = area.vertical_scroll_offset(y);
        }
        // Pages are drawn again at the new size once it stays.
        let still = zoom == self.aim && rect.width() == self.width;
        self.width = rect.width();
        if !still || self.glide.is_some() { ui.ctx().request_repaint() }
        let ppp = ui.ctx().pixels_per_point();
        area.show_viewport(ui, |ui, view| {
            (self.at, self.room) = (view.top(), view.height());
            let full = vec2((widest * unit * zoom + 24.0).max(view.width()), *tops.last().unwrap());
            let (all, _) = ui.allocate_exact_size(full, Sense::hover());
            let mid = view.top() + view.height() * 0.35;
            self.page = tops[..n].partition_point(|t| *t <= mid).saturating_sub(1);
            let first = tops[..n].partition_point(|t| *t <= view.top()).saturating_sub(1);
            let last = tops[..n].partition_point(|t| *t < view.bottom()).max(first + 1);
            for p in (first..(last + 1).min(n)).rev() {
                let s = vec2(self.sizes[p][0], self.sizes[p][1]) * unit * zoom;
                let r = Rect::from_min_size(pos2(all.center().x - s.x / 2.0, all.top() + tops[p]), s);
                ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                let mut want = (s.x * ppp).round().clamp(16.0, 6000.0);
                if s.y * ppp * want / (s.x * ppp) > 8000.0 { want = 8000.0 * s.x / s.y }
                let want = want as u32;
                let have = self.tex.get(&p);
                if let Some((_, t)) = have { ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); }
                if let Some(e) = self.failed.get(&p) { ui.painter().text(r.center_top() + vec2(0.0, 40.0), egui::Align2::CENTER_TOP, format!("This page could not be drawn: {e}"), FontId::proportional(14.0), Color32::DARK_RED); }
                else if have.is_none_or(|h| h.0 != want && still) && !self.waiting.contains_key(&p) { self.waiting.insert(p, want); let _ = self.ask.send((p, want)); }
            }
            self.tex.retain(|p, _| *p + 4 >= first && *p <= last + 4);
        });
    }
}

// ---------------------------------------------------------------- sound and video
pub struct MediaView { player: Result<Player, String>, video: bool, cover: Option<RgbaImage>, tex: Option<TextureHandle>, title: String, artist: String, rate: f64, looped: bool, moved: f64, started: bool, volume: f64, #[cfg(not(target_arch = "wasm32"))] pub wave: Option<crate::wave::Wave> }
fn clock(s: f64) -> String { let s = s.max(0.0) as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
impl MediaView {
    pub fn player(&self) -> Option<&Player> { self.player.as_ref().ok() }
    fn ui(&mut self, ui: &mut Ui, env: &mut Env, full: bool) {
        let p = match &self.player { Ok(p) => p, Err(e) => return hint(ui, e) };
        if let Some(e) = p.error() { return hint(ui, &e) }
        if !self.started && p.opened() { self.started = true; if env.set.autoplay { p.toggle() } }
        if self.volume != env.set.volume { self.volume = env.set.volume; p.set_volume(self.volume) }
        if p.playing() && self.video && cfg!(target_arch = "wasm32") { ui.ctx().request_repaint() } else if p.playing() { ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)) }
        let (now, moving) = ui.input(|i| (i.time, i.pointer.velocity() != Vec2::ZERO || i.pointer.any_down()));
        if moving { self.moved = now }
        if !ui.ctx().egui_wants_keyboard_input() {
            ui.input(|i| {
                if !i.modifiers.is_none() { return }
                if i.key_pressed(Key::Space) { p.toggle() }
                if i.key_pressed(Key::ArrowLeft) { p.seek(p.position() - 5.0) }
                if i.key_pressed(Key::ArrowRight) { p.seek(p.position() + 5.0) }
                if i.key_pressed(Key::ArrowUp) { env.set.volume = (env.set.volume + 0.05).min(1.0) }
                if i.key_pressed(Key::ArrowDown) { env.set.volume = (env.set.volume - 0.05).max(0.0) }
            });
        }
        // In full screen the controls hide after a moment.
        let idle = full && p.playing() && now - self.moved > 2.5;
        if idle { ui.ctx().set_cursor_icon(egui::CursorIcon::None) }
        {
            egui::Panel::bottom("player").exact_size(74.0).resizable(false).show_collapsible(ui, &mut !idle, |ui| {
                ui.add_space(6.0);
                let (pos, len) = (p.position(), p.duration());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(clock(pos)).monospace());
                    let mut t = pos;
                    ui.spacing_mut().slider_width = (ui.available_width() - 74.0).max(60.0);
                    if ui.add(egui::Slider::new(&mut t, 0.0..=len.max(0.01)).show_value(false).trailing_fill(true)).accessible_name("Position").changed() { p.seek(t) }
                    ui.label(RichText::new(clock(len)).monospace());
                });
                ui.horizontal(|ui| {
                    if tool(ui, false, if p.playing() { icon::PAUSE } else { icon::PLAY }, "Play or pause (Space)").clicked() { p.toggle() }
                    if tool(ui, self.looped, icon::LOOP, "Repeat").clicked() { self.looped = !self.looped; p.set_loop(self.looped) }
                    if tool(ui, false, if env.set.volume == 0.0 { icon::MUTE } else { icon::VOLUME }, "Mute").clicked() { env.set.volume = if env.set.volume == 0.0 { 0.7 } else { 0.0 } }
                    ui.spacing_mut().slider_width = if ui.available_width() < 330.0 { 60.0 } else { 100.0 };
                    ui.add(egui::Slider::new(&mut env.set.volume, 0.0..=1.0).show_value(false).trailing_fill(true)).accessible_name("Volume");
                    egui::ComboBox::from_id_salt("rate").width(64.0).selected_text(format!("{}×", self.rate)).show_ui(ui, |ui| for r in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0] { if ui.selectable_value(&mut self.rate, r, format!("{r}×")).clicked() { p.set_rate(r) } }).response.accessible_name("Speed");
                    if ui.available_width() > 170.0 { ui.checkbox(&mut env.set.autoplay, "Play automatically"); }
                    if self.video && tool(ui, false, icon::FULL, "Full screen (F11)").clicked() { env.acts.push(Act::Fullscreen) }
                });
            });
        }
        let rect = ui.available_rect_before_wrap();
        let r = ui.allocate_rect(rect, Sense::click());
        ui.painter().rect_filled(rect, 0.0, if self.video { Color32::BLACK } else { theme::stage(ui.visuals().dark_mode) });
        ui.multiply_opacity(env.new);
        if let Some(f) = p.take_frame().or_else(|| self.cover.take().map(|c| color(&c))) { match &mut self.tex { Some(t) => t.set(f, TextureOptions::LINEAR), None => self.tex = Some(ui.ctx().load_texture("video", f, TextureOptions::LINEAR)) } }
        if self.video {
            #[cfg(target_arch = "wasm32")]
            if let Some(id) = p.picture() { let (w, h) = p.video_size(); let s = vec2(w as f32, h as f32); ui.painter().image(id, Rect::from_center_size(rect.center(), s * fit(s, rect.size())), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); }
            if let Some(t) = &self.tex { let (w, h) = p.video_size(); let s = if w > 0 { vec2(w as f32, h as f32) } else { t.resolution_vec2() }; ui.painter().image(t.id(), Rect::from_center_size(rect.center(), s * fit(s, rect.size())), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); }
            if r.double_clicked() { env.acts.push(Act::Fullscreen) } else if r.clicked() { p.toggle() }
        } else {
            // The wave gets room below the names, unless the window is very low.
            #[cfg(not(target_arch = "wasm32"))]
            let wave = self.wave.as_ref().map(|w| w.parts()).filter(|w| !w.high.is_empty() && rect.height() > 260.0);
            #[cfg(not(target_arch = "wasm32"))]
            let low = if wave.is_some() { 84.0 } else { 0.0 };
            #[cfg(target_arch = "wasm32")]
            let low = 0.0;
            let side = (rect.height() - 110.0 - low).clamp(60.0, 300.0);
            let art = Rect::from_center_size(rect.center() - vec2(0.0, 36.0 + low / 2.0), Vec2::splat(side));
            if let Some(t) = &self.tex { let s = t.resolution_vec2(); ui.painter().image(t.id(), Rect::from_center_size(art.center(), s * fit(s, art.size())), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); }
            else { ui.painter().text(art.center(), egui::Align2::CENTER_CENTER, icon::of(Kind::Audio), FontId::new(side * 0.5, FontFamily::Name("icons".into())), theme::dim(ui)); }
            let at = pos2(rect.center().x, art.bottom() + 16.0);
            ui.painter().text(at, egui::Align2::CENTER_TOP, &self.title, FontId::proportional(20.0), ui.visuals().strong_text_color());
            ui.painter().text(at + vec2(0.0, 28.0), egui::Align2::CENTER_TOP, &self.artist, FontId::proportional(14.0), theme::dim(ui));
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(w) = wave && p.duration() > 0.0 {
                let area = Rect::from_center_size(pos2(rect.center().x, at.y + 92.0), vec2((rect.width() - 32.0).min(640.0), 64.0));
                let resp = ui.interact(area, ui.scope_id().with("wave"), Sense::click_and_drag());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Sound wave"));
                if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged()) { p.seek(((q.x - area.left()) / area.width()).clamp(0.0, 1.0) as f64 * p.duration()) }
                let (n, len) = ((area.width() / 4.0) as usize, p.duration());
                let (played, rest) = (ui.visuals().hyperlink_color, theme::dim(ui).gamma_multiply(0.6));
                for i in 0..n {
                    let (a, b) = (i as f64 / n as f64 * len, (i + 1) as f64 / n as f64 * len);
                    let Some(v) = w.between(a, b) else { break };
                    let bar = Rect::from_center_size(pos2(area.left() + (i as f32 + 0.5) * 4.0, area.center().y), vec2(2.5, (v.min(1.0) * area.height()).max(2.0)));
                    ui.painter().rect_filled(bar, 1.0, if a < p.position() { played } else { rest });
                }
                if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand) }
            }
        }
    }
}

// ---------------------------------------------------------------- the rest
pub struct RichView { md: String, cache: egui_commonmark::CommonMarkCache, pub source: Option<TextView>, /** The words of documents without a readable source, for finding. */ pub words: Option<TextView>, pub show_source: bool, id: u64, pictures: Vec<String> }
/// Markdown without its signs.
pub fn plain(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    for line in md.lines() {
        let line = line.trim_start_matches('#').trim_start_matches("> ");
        // The line below the head of a table.
        if line.starts_with('|') && line.chars().all(|c| "|-: ".contains(c)) { continue }
        let mut c = line.char_indices().peekable();
        while let Some((i, ch)) = c.next() {
            match ch {
                '\\' if c.peek().is_some_and(|n| n.1.is_ascii_punctuation()) => out.push(c.next().unwrap().1),
                '*' | '`' => {}
                '!' if c.peek().is_some_and(|n| n.1 == '[') => {}
                '[' => {}
                // The address of a link.
                ']' if line[i..].starts_with("](") => {
                    let end = if line[i..].starts_with("](<") { line[i..].find(">)").map(|e| i + e + 2) } else { line[i..].find(')').map(|e| i + e + 1) };
                    if let Some(end) = end { while c.peek().is_some_and(|n| n.0 < end) { c.next(); } }
                }
                ']' => {}
                _ => out.push(ch),
            }
        }
        out.push('\n');
    }
    out
}
impl RichView {
    fn ui(&mut self, ui: &mut Ui, env: &mut Env) {
        let searching = !env.find.is_empty();
        if let Some(s) = self.source.as_mut().or(self.words.as_mut().filter(|_| searching)) && (self.show_source || searching) { return s.ui(ui, env.set.wrap, env.find, env.step) }
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
        if self.md.trim().is_empty() { return hint(ui, "There is no text in this document") }
        let width = (rect.width() - 48.0).min(860.0);
        let column = Rect::from_min_max(pos2(rect.center().x - width / 2.0, rect.top()), pos2(rect.right(), rect.bottom()));
        let mut c = ui.new_child(UiBuilder::new().max_rect(column).id_salt(("rich", self.id)));
        c.style_mut().text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.5));
        c.style_mut().text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.5));
        c.style_mut().text_styles.insert(egui::TextStyle::Heading, FontId::proportional(28.0));
        c.style_mut().url_in_tooltip = true;
        let v = egui_commonmark::CommonMarkViewer::new().default_width(Some(width as usize)).max_image_width(Some(width as usize)).default_implicit_uri_scheme(format!("bytes://doc{}/", self.id));
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut c, |ui| { ui.set_max_width(width); ui.add_space(20.0); v.show(ui, &mut self.cache, &self.md); ui.add_space(40.0) });
        ui.allocate_rect(rect, Sense::hover());
    }
}
pub struct FontView { family: FontFamily, name: String, data: Option<Vec<u8>>, sample: Vec<char>, text: String, size: f32 }
impl FontView {
    fn ui(&mut self, ui: &mut Ui) {
        if let Some(d) = self.data.take() {
            use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
            ui.ctx().add_font(FontInsert::new(&self.name, egui::FontData::from_owned(d), vec![InsertFontFamily { family: self.family.clone(), priority: FontPriority::Highest }]));
            ui.ctx().request_repaint();
        }
        // A new font can be used from the next frame on.
        if !ui.fonts(|f| f.definitions().families.contains_key(&self.family)) { return }
        ui.add_space(8.0);
        ui.horizontal(|ui| { ui.add_space(10.0); ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(420.0)).accessible_name("Sample text"); ui.add(egui::Slider::new(&mut self.size, 10.0..=140.0).suffix(" pt").fixed_decimals(0)).accessible_name("Size"); });
        ui.separator();
        let font = |s| FontId::new(s, self.family.clone());
        let cell = 52.0;
        let cols = ((ui.available_width() - 30.0) / cell).floor().max(1.0) as usize;
        egui::ScrollArea::vertical().auto_shrink(false).content_margin(egui::Margin::symmetric(14, 0)).show_viewport(ui, |ui, view| {
            ui.set_width(ui.available_width());
            let top = ui.max_rect().top();
            ui.add(egui::Label::new(RichText::new(&self.text).font(font(self.size))).wrap());
            for s in [12.0, 16.0, 22.0, 32.0, 48.0] { ui.add(egui::Label::new(RichText::new("The quick brown fox jumps over the lazy dog 0123456789").font(font(s))).extend()); }
            ui.add_space(10.0);
            ui.strong(format!("{} characters", doc::group(self.sample.len() as u64)));
            let rows = self.sample.len().div_ceil(cols);
            let start = ui.cursor().top() - top;
            let (area, _) = ui.allocate_exact_size(vec2(cols as f32 * cell, rows as f32 * cell), Sense::hover());
            let from = ((view.top() - start) / cell).max(0.0) as usize;
            let line = ui.visuals().widgets.noninteractive.bg_stroke;
            for r in from..rows.min(from + (view.height() / cell) as usize + 2) { for c in 0..cols {
                let Some(ch) = self.sample.get(r * cols + c) else { break };
                let q = Rect::from_min_size(area.min + vec2(c as f32, r as f32) * cell, Vec2::splat(cell));
                ui.painter().rect_stroke(q, 0.0, line, egui::StrokeKind::Middle);
                ui.painter().text(q.center(), egui::Align2::CENTER_CENTER, ch, font(26.0), ui.visuals().text_color());
                if ui.rect_contains_pointer(q) {
                    let resp = ui.interact(q, ui.scope_id().with(("char", r, c)), Sense::click());
                    if resp.on_hover_text(format!("{ch}  U+{:04X}  (click to copy)", *ch as u32)).clicked() { ui.copy_text(ch.to_string()) }
                }
            } }
        });
    }
}
pub struct ModelView { pub gpu: Option<Option<gpu::Model>>, mesh: Arc<mesh::Mesh>, cam: mesh::Camera, /** Where a button turns it to. */ aim: Option<mesh::Camera>, drawn: Option<(mesh::Camera, [usize; 2])>, tex: Option<(mesh::Camera, [usize; 2], TextureHandle)> }
impl ModelView {
    fn ui(&mut self, ui: &mut Ui, new: f32) {
        egui::Panel::bottom("model-tools").exact_size(40.0).show(ui, |ui| ui.horizontal_centered(|ui| {
            use std::f32::consts::{FRAC_PI_2, PI};
            for (n, yaw, pitch) in [("Perspective", 0.6, 0.45), ("Front", 0.0, 0.0), ("Right", FRAC_PI_2, 0.0), ("Back", PI, 0.0), ("Top", 0.0, FRAC_PI_2)] { if ui.button(if n == "Perspective" { "Angled" } else { n }).clicked() { self.aim = Some(mesh::Camera { yaw, pitch, ..Default::default() }) } }
            ui.label(RichText::new("Drag to turn · right-drag to move · wheel to zoom").color(theme::dim(ui)));
        }));
        let rect = ui.available_rect_before_wrap();
        let r = ui.allocate_rect(rect, Sense::click_and_drag());
        ui.painter().rect_filled(rect, 0.0, theme::stage(ui.visuals().dark_mode));
        let d = r.drag_delta();
        let scale = rect.width().min(rect.height()) * 0.47 * self.cam.zoom;
        if r.dragged_by(egui::PointerButton::Primary) { self.cam.yaw -= d.x * 0.01; self.cam.pitch = (self.cam.pitch + d.y * 0.01).clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2) } else if r.dragged() { self.cam.pan[0] += d.x / scale; self.cam.pan[1] -= d.y / scale }
        let mut busy = r.dragged();
        ui.multiply_opacity(new);
        if r.hovered() { let k = ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta().y / 240.0).exp()); if k != 1.0 { self.cam.zoom = (self.cam.zoom * k).clamp(0.1, 100.0); busy = true } }
        if busy { self.aim = None }
        if let Some(to) = self.aim {
            let (k, c) = (theme::ease(ui.ctx()), &mut self.cam);
            // The short way around.
            let turn = (to.yaw - c.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            c.yaw += turn * k;
            c.pitch += (to.pitch - c.pitch) * k;
            c.zoom *= (to.zoom / c.zoom).powf(k);
            for i in 0..2 { c.pan[i] += (to.pan[i] - c.pan[i]) * k }
            if turn.abs() * (1.0 - k) < 0.002 && (to.pitch - c.pitch).abs() < 0.002 && (to.zoom / c.zoom - 1.0).abs() < 0.002 && (0..2).all(|i| (to.pan[i] - c.pan[i]).abs() < 0.002) { *c = to; self.aim = None } else { busy = true }
        }
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        if let Some(g) = self.gpu.get_or_insert_with(|| gpu::Model::new(ui.ctx(), &self.mesh)) {
            let k = ui.ctx().pixels_per_point();
            let size = [(rect.width() * k).round().max(1.0) as usize, (rect.height() * k).round().max(1.0) as usize];
            let id = match g.id { Some(id) if self.drawn == Some((self.cam, size)) => id, _ => g.draw(&self.mesh, size, self.cam) };
            self.drawn = Some((self.cam, size));
            if busy { ui.ctx().request_repaint() }
            ui.painter().image(id, rect, whole, Color32::WHITE);
            return;
        }
        // Half resolution while moving keeps large models responsive.
        let k = ui.ctx().pixels_per_point() * if busy && self.mesh.tris.len() > 50_000 { 0.5 } else { 1.0 };
        let size = [(rect.width() * k).max(1.0) as usize, (rect.height() * k).max(1.0) as usize];
        if self.tex.as_ref().is_none_or(|t| t.0 != self.cam || t.1 != size) {
            let img = mesh::render(&self.mesh, size[0], size[1], self.cam);
            match &mut self.tex { Some(t) => { t.2.set(img, TextureOptions::LINEAR); (t.0, t.1) = (self.cam, size) } None => self.tex = Some((self.cam, size, ui.ctx().load_texture("model", img, TextureOptions::LINEAR))) }
        }
        if busy { ui.ctx().request_repaint() }
        ui.painter().image(self.tex.as_ref().unwrap().2.id(), rect, whole, Color32::WHITE);
    }
}

pub enum Show {
    Folder(Vec<doc::FileItem>), Image(ImageView), Text(TextView), Rich(Box<RichView>), Tables(Vec<Table>, usize, Vec<Grid>), Pdf(PdfView), Locked(String), Media(MediaView), Hex(HexView),
    Archive(Archive, Vec<Vec<String>>, Grid), Font(FontView), Program(Option<RgbaImage>, Option<TextureHandle>, Vec<doc::Section>, usize, Vec<Grid>), Model(ModelView), Database(DbView),
}
pub struct View { pub path: std::path::PathBuf, pub kind: Kind, pub info: Vec<(String, String)>, pub notice: Option<String>, pub show: Show }
fn info(d: &Doc, k: &str) -> Option<String> { d.info.iter().find(|i| i.0 == k).map(|i| i.1.clone()) }

impl View {
    /// Prepares a document for display. Runs on the loading thread.
    pub fn new(d: Doc, ctx: &egui::Context, dark: bool, volume: f64) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (title, artist) = (info(&d, "Title").unwrap_or_else(|| d.path.file_stem().unwrap_or_default().to_string_lossy().into()), [info(&d, "Artist"), info(&d, "Album")].into_iter().flatten().collect::<Vec<_>>().join(" · "));
        let show = match d.body {
            Body::Folder(v) => Show::Folder(v),
            Body::Image(f) => Show::Image(ImageView::new(f)),
            Body::Text { text, syntax } => Show::Text(TextView::new(text, &syntax, dark, ctx)),
            Body::Rich { md, assets, source } => {
                let pictures = assets.into_iter().map(|(n, b)| { let u = format!("bytes://doc{id}/{n}"); ctx.include_bytes(u.clone(), b); u }).collect();
                let words = source.is_none().then(|| TextView::new(std::sync::Arc::new(plain(&md)), "", dark, ctx));
                Show::Rich(Box::new(RichView { md, words, cache: Default::default(), source: source.map(|(t, s)| TextView::new(t, &s, dark, ctx)), show_source: false, id, pictures }))
            }
            Body::Tables(t) => { let g = t.iter().map(|_| Grid::default()).collect(); Show::Tables(t, 0, g) }
            Body::Pdf(p) => Show::Pdf(PdfView::new(p, ctx)),
            Body::PdfLocked => Show::Locked(String::new()),
            Body::Media { video, cover } => Show::Media(MediaView { player: Player::open(&d.path, ctx.clone(), volume), #[cfg(not(target_arch = "wasm32"))] wave: (!video).then(|| { let c = ctx.clone(); crate::wave::Wave::new(&d.path, move || c.request_repaint()) }), video, cover, tex: None, title, artist, rate: 1.0, looped: false, moved: 0.0, started: false, volume }),
            Body::Archive(a) => { let rows = a.entries.iter().map(|e| vec![e.name.clone(), if e.dir { String::new() } else { doc::group(e.size) }, e.date.clone(), if e.dir { "Folder".into() } else if e.locked { "Locked".into() } else { doc::by_name(std::path::Path::new(&e.name)).label().into() }]).collect(); Show::Archive(a, rows, Grid::default()) }
            Body::Font { data, sample } => { let name = format!("preview{id}"); Show::Font(FontView { family: FontFamily::Name(name.as_str().into()), name, data: Some(data), sample, text: "Sphinx of black quartz, judge my vow".into(), size: 56.0 }) }
            Body::Program { icon, sections } => { let g = sections.iter().map(|_| Grid::default()).collect(); Show::Program(icon, None, sections, 0, g) }
            Body::Model(m) => Show::Model(ModelView { gpu: None, mesh: m, cam: Default::default(), aim: None, drawn: None, tex: None }),
            Body::Database(t) => Show::Database(DbView { path: d.path.clone(), tables: t, at: 0, offset: 0, job: None, data: None, grid: Grid::default() }),
            Body::Hex(b) => Show::Hex(HexView::new(b)),
        };
        Self { path: d.path, kind: d.kind, info: d.info, notice: d.notice, show }
    }
    /// Frees what the interface keeps outside this object.
    pub fn close(self, ctx: &egui::Context) {
        if let Show::Rich(r) = &self.show { for u in &r.pictures { ctx.forget_image(u) } }
        if let Show::Font(f) = &self.show {
            let mut d = ctx.fonts(|x| x.definitions().clone());
            d.families.remove(&f.family);
            d.font_data.remove(&f.name);
            ctx.set_fonts(d);
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, env: &mut Env, full: bool) {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy().to_string();
        // These four fade in above their backdrop, by themselves.
        if !matches!(self.show, Show::Image(_) | Show::Pdf(_) | Show::Media(_) | Show::Model(_)) { ui.multiply_opacity(env.new) }
        match &mut self.show {
            Show::Folder(v) => folder(ui, v, env),
            Show::Image(v) => v.ui(ui, env, &self.path),
            Show::Text(v) => v.ui(ui, env.set.wrap, env.find, env.step),
            Show::Rich(v) => v.ui(ui, env),
            Show::Hex(v) => v.ui(ui, env.find, env.step),
            Show::Pdf(v) => v.ui(ui, env),
            Show::Media(v) => v.ui(ui, env, full),
            Show::Model(v) => v.ui(ui, env.new),
            Show::Font(v) => v.ui(ui),
            Show::Database(v) => v.ui(ui, env.find),
            Show::Tables(t, at, g) => {
                if t.len() > 1 { egui::Panel::bottom("sheets").show(ui, |ui| egui::ScrollArea::horizontal().show(ui, |ui| ui.horizontal(|ui| for (i, s) in t.iter().enumerate() { if ui.selectable_label(i == *at, &s.name).clicked() { *at = i } }))); }
                let i = *at;
                if t[i].rows.is_empty() && t[i].head.is_empty() { return hint(ui, "This sheet is empty") }
                // The first line of a CSV file is its header, so data starts on line 2.
                g[i].ui(ui, ("sheet", i), &t[i].head, &t[i].rows, env.find, if self.kind == Kind::Csv { 2 } else { 1 });
            }
            Show::Locked(pw) => {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.3);
                    ui.label(glyph(icon::LOCK, 34.0));
                    ui.heading("This PDF is locked");
                    ui.add_space(6.0);
                    let r = ui.add(egui::TextEdit::singleline(pw).password(true).hint_text("Password").desired_width(240.0)).accessible_name("Password");
                    // Before asking for the focus again, which would hide that it was lost.
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if ui.memory(|m| m.focused().is_none()) { r.request_focus() }
                    if (ui.button("Unlock").clicked() || enter) && !pw.is_empty() { env.acts.push(Act::Unlock(std::mem::take(pw))) }
                });
            }
            Show::Archive(a, rows, g) => {
                egui::Panel::top("archive-tools").show(ui, |ui| ui.horizontal(|ui| {
                    let sel = g.sel.map(|s| s.0).filter(|i| !a.entries[*i].dir);
                    if ui.add_enabled(sel.is_some(), egui::Button::new("View item")).clicked() && let Some(i) = sel { env.acts.push(Act::Extract(i)) }
                    if ui.button(if cfg!(target_arch = "wasm32") { "Unpack all" } else { "Extract all…" }).clicked() { env.acts.push(Act::ExtractAll) }
                    ui.label(RichText::new("Double-click an item to view it").color(theme::dim(ui)));
                }));
                if rows.is_empty() { return hint(ui, "This archive is empty") }
                if let Some(i) = g.ui(ui, "archive", &["Name", "Size (bytes)", "Modified", "Type"].map(String::from), rows, env.find, 1) && !a.entries[i].dir { env.acts.push(Act::Extract(i)) }
            }
            Show::Program(ic, tex, sections, at, g) => {
                if let Some(i) = ic.take() { *tex = Some(ui.ctx().load_texture("icon", color(&i), TextureOptions::LINEAR)) }
                let get = |k: &str| self.info.iter().find(|i| i.0 == k).map_or("", |i| i.1.as_str());
                egui::Panel::top("program").show(ui, |ui| {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if let Some(t) = tex { ui.add(egui::Image::new((t.id(), Vec2::splat(64.0)))); }
                        ui.vertical(|ui| {
                            ui.heading(if get("Description").is_empty() { name.as_str() } else { get("Description") });
                            ui.label([get("Company"), get("Version"), get("Processor"), get("Runs as")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "));
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| for (i, s) in sections.iter().enumerate() { if ui.selectable_label(i == *at, format!("{} ({})", s.title, s.rows.len())).clicked() { *at = i } });
                    ui.add_space(4.0);
                });
                let s = &sections[*at];
                if s.rows.is_empty() { return hint(ui, &format!("No {}", s.title.to_lowercase())) }
                g[*at].ui(ui, ("program", *at), &s.head, &s.rows, env.find, 1);
            }
        }
    }
    pub fn status(&self) -> String {
        match &self.show {
            Show::Folder(v) => format!("{} items", v.len()),
            Show::Image(v) => v.status(),
            Show::Text(v) => v.status(),
            Show::Rich(v) => if v.show_source { v.source.as_ref().map_or(String::new(), |s| s.status()) } else { String::new() },
            Show::Tables(t, i, g) => g[*i].status(t[*i].rows.len()),
            Show::Pdf(v) => format!("Page {} of {} · {:.0}%", v.page + 1, v.sizes.len(), v.zoom * 100.0),
            Show::Hex(v) => v.status(),
            Show::Media(v) => v.player().map(|p| p.video_size()).filter(|s| s.0 > 0).map_or(String::new(), |s| format!("{} × {}", s.0, s.1)),
            Show::Archive(_, r, g) => g.status(r.len()),
            Show::Model(v) => format!("{} triangles", doc::group(v.mesh.tris.len() as u64)),
            Show::Program(_, _, s, i, g) => g[*i].status(s[*i].rows.len()),
            Show::Database(_) | Show::Locked(_) | Show::Font(_) => String::new(),
        }
    }
    /// How many matches there are and which one is current, if this view counts them.
    pub fn found(&self) -> Option<(usize, usize)> {
        let t = match &self.show { Show::Text(t) => t, Show::Rich(r) => r.source.as_ref().or(r.words.as_ref())?, _ => return None };
        Some((if t.matches() == 0 { 0 } else { t.current + 1 }, t.matches()))
    }
    pub fn can_find(&self) -> bool { match &self.show { Show::Rich(_) | Show::Text(_) | Show::Hex(_) | Show::Tables(..) | Show::Archive(..) | Show::Program(..) | Show::Database(_) | Show::Folder(_) => true, _ => false } }
}
