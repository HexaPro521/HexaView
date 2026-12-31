//! The window: toolbar, file list, details panel, and loading of files.
use crate::doc::{self, FileItem, Kind, Mode};
use crate::views::{Act, Env, Show, Thumbs, View, glyph, icon, tool};
use crate::{sys, theme};
use eframe::egui::{self, FontFamily, FontId, Key, KeyboardShortcut, Modifiers, RichText, Sense, Ui, ViewportCommand, vec2};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Settings { pub dark: bool, pub wrap: bool, pub sidebar: bool, pub details: bool, pub autoplay: bool, pub volume: f64, pub slide_seconds: u32, pub recent: Vec<PathBuf>, /** Where reading stopped in PDF files, the last one first. */ pub pages: Vec<(PathBuf, usize)>, /** None: as the system is set. */ pub motion: Option<bool> }
impl Default for Settings { fn default() -> Self { Self { dark: true, wrap: true, sidebar: true, details: false, autoplay: true, volume: 0.7, slide_seconds: 5, recent: vec![], pages: vec![], motion: None } } }

struct Loading { path: PathBuf, mode: Mode, since: f64, back: bool, rx: mpsc::Receiver<Result<View, String>> }
enum Job { Extracted(Result<PathBuf, String>), Unpacked(Result<PathBuf, String>), Hash(PathBuf, Result<String, String>) }

pub struct App {
    pub set: Settings,
    saved: Settings,
    data_dir: Option<PathBuf>,
    pub view: Option<View>,
    pub mode: Mode,
    loading: Option<Loading>,
    pub error: Option<(PathBuf, String)>,
    dir: PathBuf,
    pub files: Vec<FileItem>,
    filter: String,
    reveal: bool,
    side_at: f32,
    back: Vec<PathBuf>,
    pub find: Option<String>,
    focus_find: bool,
    step: i32,
    pub toast: Option<(String, f64)>,
    thumbs: Thumbs,
    jobs: (mpsc::Sender<Job>, mpsc::Receiver<Job>),
    busy: Option<String>,
    hash: Option<(PathBuf, String)>,
    help: bool,
    full: bool,
    /// When the next picture of the slideshow is due. Negative until the current one has arrived.
    slides: Option<f64>,
    temp: PathBuf,
    title: String,
    /// How long the current view has been there, for its fade. And which way it came from: -1, 0 or 1.
    age: f32,
    side: f32,
    /// The last notice, still readable while its bar closes.
    note: String,
    /// On a narrow screen, the file list covers the view while this is set.
    drawer: bool,
    #[cfg(target_arch = "wasm32")]
    screen: egui::Rect,
}

#[cfg(not(target_arch = "wasm32"))]
pub fn options() -> eframe::NativeOptions {
    let icon = hexa_ui::window_icon(&hexa_ui::VIEW);
    eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("HexaView").with_app_id("hexaview").with_inner_size(vec2(1280.0, 820.0)).with_min_inner_size(vec2(640.0, 420.0)).with_icon(icon).with_drag_and_drop(true), wgpu_options: crate::gpu::options(), ..Default::default() }
}

/// Phones. The window of the desktop app is never this narrow.
fn narrow(ctx: &egui::Context) -> bool { ctx.content_rect().width() < 620.0 }
const fn key(m: Modifiers, k: Key) -> KeyboardShortcut { KeyboardShortcut::new(m, k) }
const OPEN: KeyboardShortcut = key(Modifiers::COMMAND, Key::O);
const FIND: KeyboardShortcut = key(Modifiers::COMMAND, Key::F);
// On a Mac, Cmd+H hides the app.
const HEX: KeyboardShortcut = key(if cfg!(target_os = "macos") { Modifiers::COMMAND.plus(Modifiers::SHIFT) } else { Modifiers::COMMAND }, Key::H);
const NEXT: KeyboardShortcut = key(Modifiers::COMMAND, Key::ArrowRight);
const PREV: KeyboardShortcut = key(Modifiers::COMMAND, Key::ArrowLeft);
const BACK: KeyboardShortcut = key(Modifiers::ALT, Key::ArrowLeft);
const HELP: &[(&str, &str)] = &[("Ctrl+O", "Open a file"), ("Ctrl+Shift+O", "Open a folder"), ("Ctrl+→ / Ctrl+←", "Next or previous file in the folder"), ("Alt+←", "Back"), ("Ctrl+F", "Find or filter"), ("Enter / Shift+Enter", "Next or previous match"), ("Ctrl+H", "Hex view on or off"), ("F4", "Details"), ("F5", "Reload"), ("F9", "File list"), ("F8", "Slideshow of the pictures in the folder"), ("F11", "Full screen"), ("+  -  0  1  R", "Pictures: zoom, fit, actual size, rotate"), ("Space, arrows", "Media: play, seek, volume")];

impl App {
    pub fn new(ctx: &egui::Context, data_dir: Option<PathBuf>, file: Option<PathBuf>) -> Self {
        theme::fonts(ctx);
        egui_extras::install_image_loaders(ctx);
        #[cfg(target_arch = "wasm32")]
        let stored = Some(sys::stored().into_bytes());
        #[cfg(not(target_arch = "wasm32"))]
        let stored = data_dir.as_ref().and_then(|d| std::fs::read(d.join("settings.json")).ok());
        let set: Settings = stored.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        theme::apply(ctx, set.dark);
        theme::set_motion(ctx, set.motion.unwrap_or_else(|| !sys::calm()));
        #[cfg(target_arch = "wasm32")]
        let temp = PathBuf::from("/.unpacked");
        #[cfg(not(target_arch = "wasm32"))]
        let temp = {
            // Each window has its own, as it is deleted with the window. The tests open several at once.
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            std::env::temp_dir().join(format!("HexaView-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
        };
        let mut a = Self { saved: set.clone(), set, data_dir, view: None, mode: Mode::Auto, loading: None, error: None, dir: PathBuf::new(), files: vec![], filter: String::new(), reveal: false, side_at: 0.0, back: vec![], find: None, focus_find: false, step: 0, toast: None, thumbs: Thumbs::new(ctx), jobs: mpsc::channel(), busy: None, hash: None, help: false, full: false, slides: None, temp, title: String::new(), age: -1.0, side: 0.0, note: String::new(), drawer: false, #[cfg(target_arch = "wasm32")] screen: egui::Rect::NOTHING };
        if let Some(f) = file { a.open(ctx, &f) }
        a
    }
    pub fn open(&mut self, ctx: &egui::Context, p: &Path) { self.load(ctx, p, Mode::Auto, "", false) }
    pub fn load(&mut self, ctx: &egui::Context, p: &Path, mode: Mode, password: &str, back: bool) {
        self.drawer = false;
        self.side = 0.0;
        let (tx, rx) = mpsc::channel();
        let (path, pw, c, dark, vol) = (p.to_path_buf(), password.to_string(), ctx.clone(), self.set.dark, self.set.volume);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let r = match sys::prepare(&path, mode).await { Ok(()) => doc::load(&path, mode, &pw).map(|d| View::new(d, &c, dark, vol)), Err(e) => Err(e) };
            let _ = tx.send(r);
            c.request_repaint();
        });
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| doc::load(&path, mode, &pw).map(|d| View::new(d, &c, dark, vol)))).unwrap_or(Err("This file could not be read.".into()));
            let _ = tx.send(r);
            c.request_repaint();
        });
        self.loading = Some(Loading { path: p.into(), mode, since: ctx.input(|i| i.time), back, rx });
    }
    pub fn is_loading(&self) -> bool { self.loading.is_some() }
    fn arrive(&mut self, ctx: &egui::Context) {
        let Some(r) = self.loading.as_ref().and_then(|l| l.rx.try_recv().ok()) else { return };
        let l = self.loading.take().unwrap();
        let same = self.view.as_ref().is_some_and(|v| v.path == l.path);
        self.age = -1.0;
        let mut old = None;
        self.keep_page();
        if let Some(mut v) = self.view.take() {
            if let Show::Image(i) = &mut v.show { old = i.leave() }
            if !same && !l.back { self.back.push(v.path.clone()); if self.back.len() > 100 { self.back.remove(0); } }
            v.close(ctx);
        }
        if !same { self.find = None }
        self.mode = l.mode;
        self.error = None;
        let inside = l.path.starts_with(&self.temp);
        match r {
            Ok(mut v) => {
                if let Show::Image(i) = &mut v.show { i.old = old }
                if let Show::Pdf(d) = &mut v.show && let Some((_, n)) = self.set.pages.iter().find(|p| p.0 == l.path) && d.start(*n) {
                    self.toast = Some((format!("Opened at page {}, where you stopped. Home goes to the first page.", n + 1), ctx.input(|i| i.time) + 5.0));
                }
                let dir = if v.kind == Kind::Folder { Some(l.path.as_path()) } else { l.path.parent() };
                if let Some(d) = dir && !inside {
                    if d != self.dir { self.filter.clear() }
                    self.dir = d.into();
                    self.files = doc::list(d).unwrap_or_default();
                    self.reveal = true;
                }
                if !inside { self.set.recent.retain(|p| *p != l.path); self.set.recent.insert(0, l.path.clone()); self.set.recent.truncate(20) }
                self.view = Some(v);
            }
            Err(e) => { self.set.recent.retain(|p| *p != l.path); self.error = Some((l.path, e)) }
        }
    }
    fn say(&mut self, ctx: &egui::Context, s: impl Into<String>) { self.toast = Some((s.into(), ctx.input(|i| i.time) + 5.0)) }
    fn current(&self) -> Option<&Path> { self.loading.as_ref().map(|l| l.path.as_path()).or(self.view.as_ref().map(|v| v.path.as_path())).or(self.error.as_ref().map(|e| e.0.as_path())) }
    /// Opens the next or previous file of the folder, skipping folders.
    pub fn go(&mut self, ctx: &egui::Context, by: i32) {
        let files: Vec<&FileItem> = self.files.iter().filter(|f| f.kind != Kind::Folder).collect();
        if files.is_empty() { return }
        let at = files.iter().position(|f| Some(f.path.as_path()) == self.current());
        let n = at.map_or(0, |i| (i as i32 + by).rem_euclid(files.len() as i32) as usize);
        let p = files[n].path.clone();
        self.load(ctx, &p, Mode::Auto, "", true);
        self.side = by.signum() as f32;
    }
    fn go_back(&mut self, ctx: &egui::Context) { if let Some(p) = self.back.pop() { self.load(ctx, &p, Mode::Auto, "", true) } }
    #[cfg(target_arch = "wasm32")]
    fn pick(&mut self, _: &egui::Context, folder: bool) { sys::pick(folder) }
    #[cfg(not(target_arch = "wasm32"))]
    fn pick(&mut self, ctx: &egui::Context, folder: bool) {
        let d = rfd::FileDialog::new().set_directory(&self.dir);
        if let Some(p) = if folder { d.pick_folder() } else { d.pick_file() } { self.open(ctx, &p) }
    }
    fn set_mode(&mut self, ctx: &egui::Context, m: Mode) { if let Some(p) = self.view.as_ref().map(|v| v.path.clone()) { self.load(ctx, &p, m, "", true) } }
    fn job(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Job + Send + 'static) {
        let (tx, c) = (self.jobs.0.clone(), ctx.clone());
        crate::task::spawn(move || { let _ = tx.send(f()); c.request_repaint() });
    }
    fn full_screen(&mut self, ctx: &egui::Context) { self.full = !self.full; 
        #[cfg(target_arch = "wasm32")]
        sys::full(self.full);
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.full))
    }

    /// The pictures of the folder, in its order.
    fn pictures(&self) -> Vec<PathBuf> { self.files.iter().filter(|f| f.kind == Kind::Image).map(|f| f.path.clone()).collect() }
    pub fn slideshow(&mut self, ctx: &egui::Context) {
        if self.slides.take().is_some() { if self.full { self.full_screen(ctx) } return }
        let all = self.pictures();
        let Some(first) = all.first() else { return self.say(ctx, "There are no pictures in this folder") };
        if !self.current().is_some_and(|p| all.iter().any(|a| a == p)) { self.load(ctx, first, Mode::Auto, "", false) }
        self.slides = Some(-1.0);
        if !self.full { self.full_screen(ctx) }
        let s = self.set.slide_seconds;
        self.say(ctx, format!("A new picture every {s} seconds. Esc stops."));
    }
    fn slide(&mut self, ctx: &egui::Context) {
        let Some(due) = self.slides else { return };
        if !self.full { self.slides = None; return }
        if self.loading.is_some() { self.slides = Some(-1.0); return }
        let now = ctx.input(|i| i.time);
        if due < 0.0 { self.slides = Some(now + self.set.slide_seconds as f64) }
        else if now >= due {
            let all = self.pictures();
            let at = self.current().and_then(|c| all.iter().position(|p| p == c));
            let next = all.get(at.map_or(0, |i| (i + 1) % all.len().max(1))).cloned();
            self.slides = Some(-1.0);
            // A single picture simply stays.
            if let Some(p) = next && Some(p.as_path()) != self.current() { self.load(ctx, &p, Mode::Auto, "", true); self.side = 1.0 }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((self.slides.unwrap_or(now) - now).max(0.02)));
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let hit = |s: &KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(s));
        let plain = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if hit(&key(Modifiers::COMMAND | Modifiers::SHIFT, Key::O)) { self.pick(ctx, true) }
        if hit(&OPEN) { self.pick(ctx, false) }
        if hit(&FIND) && self.view.as_ref().is_some_and(|v| v.can_find()) { self.find.get_or_insert_default(); self.focus_find = true }
        if hit(&HEX) && self.view.as_ref().is_some_and(|v| v.kind != Kind::Folder) { let m = if self.mode == Mode::Hex { Mode::Auto } else { Mode::Hex }; self.set_mode(ctx, m) }
        if plain(Key::F1) { self.help = !self.help }
        if plain(Key::F4) { self.set.details = !self.set.details }
        // In a browser, F5 loads the page again.
        if cfg!(not(target_arch = "wasm32")) && plain(Key::F5) { let m = self.mode; self.thumbs.clear(); self.set_mode(ctx, m) }
        if plain(Key::F9) { self.set.sidebar = !self.set.sidebar }
        if plain(Key::F8) { self.slideshow(ctx) }
        if plain(Key::F11) { self.full_screen(ctx) }
        if ctx.input(|i| i.key_pressed(Key::Escape)) { if self.help { self.help = false } else if self.find.is_some() { self.find = None } else if self.full { self.full_screen(ctx) } }
        if !ctx.egui_wants_keyboard_input() {
            if hit(&BACK) { self.go_back(ctx) }
            if hit(&NEXT) { self.go(ctx, 1) }
            if hit(&PREV) { self.go(ctx, -1) }
            if matches!(self.view.as_ref().map(|v| &v.show), Some(Show::Image(_))) { if plain(Key::ArrowRight) { self.go(ctx, 1) } if plain(Key::ArrowLeft) { self.go(ctx, -1) } }
        }
    }
    fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_centered(|ui| {
            let small = narrow(&ctx);
            let list = if small { &mut self.drawer } else { &mut self.set.sidebar };
            if tool(ui, *list, icon::MENU, "File list (F9)").clicked() { *list = !*list }
            if ui.add_enabled_ui(!self.back.is_empty(), |ui| tool(ui, false, icon::BACK, "Back (Alt+Left)")).inner.clicked() { self.go_back(&ctx) }
            if tool(ui, false, icon::OPEN, "Open file (Ctrl+O)").clicked() { self.pick(&ctx, false) }
            if !small && tool(ui, false, icon::FOLDER, "Open folder (Ctrl+Shift+O)").clicked() { self.pick(&ctx, true) }
            ui.separator();
            let some = self.files.iter().any(|f| f.kind != Kind::Folder);
            if ui.add_enabled_ui(some, |ui| tool(ui, false, icon::LEFT, "Previous file (Ctrl+Left)")).inner.clicked() { self.go(&ctx, -1) }
            if ui.add_enabled_ui(some, |ui| tool(ui, false, icon::RIGHT, "Next file (Ctrl+Right)")).inner.clicked() { self.go(&ctx, 1) }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.more(ui);
                if !small && tool(ui, self.set.details, icon::INFO, "Details (F4)").clicked() { self.set.details = !self.set.details }
                let can = self.view.as_ref().is_some_and(|v| v.can_find());
                if ui.add_enabled_ui(can, |ui| tool(ui, self.find.is_some(), icon::SEARCH, "Find (Ctrl+F)")).inner.clicked() { if self.find.take().is_none() { self.find = Some(String::new()); self.focus_find = true } }
                if !small && let Some(v) = &mut self.view && v.kind != Kind::Folder {
                    ui.separator();
                    let mut want = None;
                    if ui.selectable_label(self.mode == Mode::Hex, "Hex").on_hover_text(theme::keys("Raw bytes (Ctrl+H)")).clicked() { want = Some(Mode::Hex) }
                    if let (Show::Rich(r), Mode::Auto) = (&mut v.show, self.mode) && r.source.is_some() {
                        if ui.selectable_label(r.show_source, "Source").clicked() { r.show_source = true }
                        if ui.selectable_label(!r.show_source, "View").clicked() { r.show_source = false }
                    } else {
                        if ui.selectable_label(self.mode == Mode::Text, "Text").on_hover_text("Read the file as plain text").clicked() { want = Some(Mode::Text) }
                        if ui.selectable_label(self.mode == Mode::Auto, "View").clicked() { want = Some(Mode::Auto) }
                    }
                    if let Some(m) = want && m != self.mode { self.set_mode(&ctx, m) }
                    ui.separator();
                }
                if small { return }
                let name = self.current().map(|p| p.file_name().map_or(p.display().to_string(), |n| n.to_string_lossy().into())).unwrap_or_default();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(RichText::new(name).strong()).truncate()));
            });
        });
    }
    fn more(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let r = tool(ui, false, icon::MORE, "More");
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(210.0);
            // What the toolbar of a narrow screen has no room for.
            if narrow(&ctx) {
                if ui.button("Open folder…").clicked() { self.pick(&ctx, true) }
                if self.view.as_ref().is_some_and(|v| v.kind != Kind::Folder) {
                    ui.separator();
                    for (m, name) in [(Mode::Auto, "View"), (Mode::Text, "View as text"), (Mode::Hex, "View as hex")] { if ui.radio(self.mode == m, name).clicked() && self.mode != m { self.set_mode(&ctx, m) } }
                }
                ui.separator();
            }
            if let Some(p) = self.view.as_ref().map(|v| v.path.clone()) {
                #[cfg(target_arch = "wasm32")]
                if self.view.as_ref().is_some_and(|v| v.kind != Kind::Folder) && ui.button("Download").clicked() { sys::download(&p) }
                #[cfg(not(target_arch = "wasm32"))]
                {
                if ui.button(if cfg!(windows) { "Show in Explorer" } else if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" }).clicked() { sys::reveal(&p); }
                let safe = !sys::is_runnable(&p);
                if ui.add_enabled(safe, egui::Button::new("Open in default app")).on_disabled_hover_text("This file would run, so HexaView does not open it").clicked() && !sys::open_default(&p) { self.say(&ctx, "No app is set up for this file") }
                if ui.button("Copy path").clicked() { ui.copy_text(p.display().to_string()) }
                }
                if let Some(Show::Text(t)) = self.view.as_ref().map(|v| &v.show) && ui.button("Copy all text").clicked() { ui.copy_text(t.text.to_string()) }
                ui.separator();
            }
            if ui.add_enabled(self.files.iter().any(|f| f.kind == Kind::Image), egui::Button::new("Slideshow (F8)")).clicked() { self.slideshow(&ctx); ui.close() }
            ui.menu_button("Slideshow speed", |ui| for s in [3, 5, 10, 30] { if ui.radio(self.set.slide_seconds == s, format!("{s} seconds")).clicked() { self.set.slide_seconds = s } });
            ui.separator();
            ui.checkbox(&mut self.set.wrap, "Wrap long lines");
            let mut on = theme::motion(&ctx) > 0.0;
            if ui.checkbox(&mut on, "Animations").changed() { self.set.motion = Some(on); theme::set_motion(&ctx, on) }
            if ui.checkbox(&mut self.set.dark, "Dark theme").changed() { theme::apply(&ctx, self.set.dark); let m = self.mode; if matches!(self.view.as_ref().map(|v| &v.show), Some(Show::Text(_) | Show::Rich(_))) { self.set_mode(&ctx, m) } }
            ui.separator();
            // On a Mac, the app bundle itself lists the file types.
            #[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
            {
            if ui.button(if cfg!(windows) { "Add to \"Open with\" in Explorer" } else { "Add to app menu and \"Open with\"" }).on_hover_text("Lists HexaView for the file types it knows. Your default apps stay as they are.").clicked() {
                let r = std::env::current_exe().map_err(|e| e.to_string()).and_then(|e| sys::register(&e, &doc::extensions()));
                self.say(&ctx, match r { Ok(()) => "HexaView is now listed under \"Open with\"".to_string(), Err(e) => format!("Could not register: {e}") })
            }
            if ui.button("Remove from \"Open with\"").clicked() { let r = sys::unregister(); self.say(&ctx, match r { Ok(()) => "Removed from \"Open with\"".to_string(), Err(e) => format!("Nothing to remove: {e}") }) }
            ui.separator();
            }
            if ui.button("Shortcuts (F1)").clicked() { self.help = true }
        });
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut open = None;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let up = self.dir.parent().map(Path::to_path_buf);
            if ui.add_enabled_ui(up.is_some(), |ui| tool(ui, false, icon::UP, "Parent folder")).inner.clicked() { open = up }
            let name = self.dir.file_name().map_or(if cfg!(target_arch = "wasm32") { "Opened files".into() } else { self.dir.display().to_string() }, |n| n.to_string_lossy().into());
            if ui.add(egui::Label::new(RichText::new(name).strong()).truncate().selectable(false).sense(Sense::click())).on_hover_text(self.dir.display().to_string()).clicked() && !self.dir.as_os_str().is_empty() { open = Some(self.dir.clone()) }
        });
        ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("Filter").desired_width(f32::INFINITY)).accessible_name("Filter files");
        ui.add_space(2.0);
        let f = self.filter.to_lowercase();
        let show: Vec<&FileItem> = self.files.iter().filter(|i| f.is_empty() || i.name.to_lowercase().contains(&f)).collect();
        let cur = self.current().map(Path::to_path_buf);
        let h = 26.0;
        let area = egui::ScrollArea::vertical().auto_shrink(false);
        let at = show.iter().position(|i| Some(&i.path) == cur.as_ref());
        let mut to = None;
        if std::mem::take(&mut self.reveal) && let Some(i) = at {
            // Bring the open file into view, but leave the list alone if it already is.
            let (y, room) = (i as f32 * h, ui.available_height());
            let off = self.side_at;
            if y < off || y > off + room - h * 2.0 { to = Some(y) }
        }
        // The mark glides from the last open file to this one.
        let mark = at.map(|i| ctx.animate_value_with_time(egui::Id::unique(("mark", &self.dir, &self.filter)), i as f32 * h, theme::motion(&ctx)));
        ui.spacing_mut().item_spacing.y = 0.0;
        let out = area.id_salt("files").show_rows(ui, h, show.len(), |ui, rows| {
            let top = ui.max_rect().top() - rows.start as f32 * h;
            let line = |y: f32| egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), top + y), vec2(ui.available_width(), h));
            if let Some(y) = mark { ui.painter().rect_filled(line(y), 4.0, ui.visuals().selection.bg_fill); }
            if let Some(y) = to { ui.scroll_to_rect(line(y), Some(egui::Align::Center)) }
            for i in &show[rows] {
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
            let r = r.on_hover_text(format!("{}\n{}{}", i.name, i.kind.label(), if i.kind == Kind::Folder { String::new() } else { format!(" · {}\n{}", doc::size(i.size), doc::date(i.modified)) }));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &i.name));
            let on = Some(&i.path) == cur.as_ref();
            let v = ui.visuals();
            let fg = if on { v.selection.stroke.color } else { v.text_color() };
            let glow = ctx.animate_bool_responsive(r.id.with("glow"), r.hovered() && !on);
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 4.0, v.widgets.hovered.weak_bg_fill.gamma_multiply(glow));
            p.text(rect.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, icon::of(i.kind), FontId::new(14.0, FontFamily::Name("icons".into())), if on { fg } else if i.kind == Kind::Folder { theme::accent(v.dark_mode) } else { theme::dim(ui) });
            let mut job = egui::text::LayoutJob::simple_singleline(i.name.clone(), FontId::proportional(13.0), fg);
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 38.0);
            let g = p.layout_job(job);
            p.galley(rect.left_center() + vec2(30.0, -g.size().y / 2.0), g, fg);
            if r.clicked() { open = Some(i.path.clone()) }
            }
        });
        self.side_at = out.state.unclamped_offset().y;
        if let Some(p) = open { self.open(&ctx, &p) }
    }
    fn details(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        let Some(v) = &self.view else { return };
        let (path, folder) = (v.path.clone(), v.kind == Kind::Folder);
        let mut compute = false;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let row = |ui: &mut Ui, k: &str, v: &str| { ui.label(RichText::new(k).size(11.5).color(theme::dim(ui))); ui.add(egui::Label::new(v).wrap().selectable(true)); ui.add_space(6.0) };
            row(ui, "Type", v.kind.label());
            for (k, s) in &v.info { row(ui, k, s) }
            row(ui, "Location", &path.display().to_string());
            if folder { return }
            match &self.hash {
                Some((p, h)) if *p == path => { row(ui, "SHA-256", h); if ui.button("Copy SHA-256").clicked() { ui.copy_text(h.clone()) } }
                _ => compute = ui.button("Compute SHA-256").clicked(),
            }
        });
        if compute {
            self.hash = Some((path.clone(), "Working…".into()));
            self.job(&ui.ctx().clone(), move || { let r = sha256(&path); Job::Hash(path, r) });
        }
    }
    fn find_bar(&mut self, ui: &mut Ui) {
        let Some(q) = &mut self.find else { return };
        let filters = !matches!(self.view.as_ref().map(|v| &v.show), Some(Show::Text(_) | Show::Rich(_) | Show::Hex(_)));
        let hex = matches!(self.view.as_ref().map(|v| &v.show), Some(Show::Hex(_)));
        let mut close = false;
        ui.horizontal_centered(|ui| {
            ui.label(if filters { "Filter" } else { "Find" });
            let r = ui.add(egui::TextEdit::singleline(q).desired_width(280.0).hint_text(if hex { "Text, or bytes like DE AD BE EF" } else { "" })).accessible_name("Find text");
            if std::mem::take(&mut self.focus_find) { r.request_focus() }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { self.step = if ui.input(|i| i.modifiers.shift) { -1 } else { 1 }; r.request_focus() }
            if !filters {
                if tool(ui, false, icon::PREV, "Previous match").clicked() { self.step = -1 }
                if tool(ui, false, icon::NEXT, "Next match").clicked() { self.step = 1 }
                if !q.is_empty() && let Some((i, n)) = self.view.as_ref().and_then(|v| v.found()) { ui.label(if n == 0 { "No matches".into() } else { format!("{} of {}", doc::group(i as u64), doc::group(n as u64)) }); }
            }
            if tool(ui, false, icon::CLOSE, "Close").clicked() { close = true }
        });
        if close { self.find = None }
    }
    fn welcome(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.16).max(20.0));
            if let Some((p, e)) = &self.error {
                ui.heading("This file could not be opened");
                ui.label(p.display().to_string());
                ui.label(e);
            } else {
                ui.label(RichText::new("Drop any file here").size(28.0).strong());
                ui.label(RichText::new("Pictures, video, music, PDF, documents, spreadsheets, code, archives,\nfonts, 3D models, databases and programs. Anything else opens as hex.").color(theme::dim(ui)));
                if cfg!(target_arch = "wasm32") { ui.label(RichText::new("Your files stay on this device. Nothing is uploaded.").color(theme::dim(ui))); }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 226.0) / 2.0);
                if hexa_ui::primary_sized(ui, &hexa_ui::VIEW, "Open file…", vec2(106.0, 32.0)).clicked() { self.pick(&ctx, false) }
                if ui.add(egui::Button::new("Open folder…").min_size(vec2(106.0, 32.0))).clicked() { self.pick(&ctx, true) }
            });
            if self.set.recent.is_empty() { return }
            ui.add_space(26.0);
            ui.label(RichText::new("Recent").color(theme::dim(ui)));
            let mut open = None;
            for p in self.set.recent.iter().take(8) {
                let name = p.file_name().map_or(p.display().to_string(), |n| n.to_string_lossy().into());
                if ui.add(egui::Button::new(name).frame_when_inactive(false).truncate()).on_hover_text(p.display().to_string()).clicked() { open = Some(p.clone()) }
            }
            if ui.add(egui::Button::new(RichText::new("Clear list").size(11.5).color(theme::dim(ui))).frame_when_inactive(false)).clicked() { self.set.recent.clear(); self.set.pages.clear() }
            if let Some(p) = open { self.open(&ctx, &p) }
        }));
    }
    fn act(&mut self, ctx: &egui::Context, a: Act) {
        match a {
            Act::Open(p) => self.open(ctx, &p),
            Act::Toast(s) => self.say(ctx, s),
            Act::Go(by) => self.go(ctx, by),
            Act::Fullscreen => self.full_screen(ctx),
            Act::Unlock(pw) => if let Some(p) = self.view.as_ref().map(|v| v.path.clone()) { self.load(ctx, &p, Mode::Auto, &pw, true) },
            Act::Extract(i) => if let Some(Show::Archive(a, ..)) = self.view.as_ref().map(|v| &v.show) {
                if self.busy.is_some() { return }
                static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let (a, to) = (a.clone(), self.temp.join(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string()));
                self.busy = Some("Unpacking…".into());
                self.job(ctx, move || Job::Extracted(a.extract_one(i, &to)));
            },
            Act::ExtractAll => if let Some(Show::Archive(a, ..)) = self.view.as_ref().map(|v| &v.show) {
                if self.busy.is_some() { return }
                let a = a.clone();
                #[cfg(target_arch = "wasm32")]
                let to = PathBuf::from("/");
                #[cfg(not(target_arch = "wasm32"))]
                let Some(to) = rfd::FileDialog::new().set_title("Extract into").set_directory(&self.dir).pick_folder() else { return };
                self.busy = Some("Unpacking…".into());
                self.job(ctx, move || Job::Unpacked(a.extract_all(&to)));
            },
        }
    }
    fn finish(&mut self, ctx: &egui::Context) {
        while let Ok(j) = self.jobs.1.try_recv() {
            match j {
                Job::Hash(p, r) => if self.hash.as_ref().is_some_and(|h| h.0 == p) { self.hash = Some((p, r.unwrap_or_else(|e| e))) },
                Job::Extracted(r) => { self.busy = None; match r { Ok(p) => self.open(ctx, &p), Err(e) => self.say(ctx, e) } }
                Job::Unpacked(r) => { self.busy = None; match r { Ok(p) => { self.say(ctx, format!("Unpacked to {}", p.display())); self.open(ctx, &p) } Err(e) => self.say(ctx, format!("Could not unpack everything: {e}")) } }
            }
        }
    }
    /// Links come from files that may be hostile: web links go to the browser, files on this
    /// computer open here, and anything else is ignored.
    fn links(&mut self, ctx: &egui::Context) {
        let mut local = vec![];
        ctx.output_mut(|o| o.commands.retain_mut(|c| {
            let egui::OutputCommand::OpenUrl(u) = c else { return true };
            let l = u.url.to_lowercase();
            if ["http://", "https://", "mailto:"].iter().any(|s| l.starts_with(s)) { if cfg!(target_arch = "wasm32") { u.new_tab = true } return true }
            local.push(u.url.clone());
            false
        }));
        for u in local {
            let u = crate::office::percent(u.split(['#', '?']).next().unwrap());
            if u.is_empty() || u.contains(':') || u.starts_with(['/', '\\']) { continue }
            let Some(p) = self.view.as_ref().and_then(|v| v.path.parent()).map(|d| d.join(&u)) else { continue };
            if crate::fs::exists(&p) { self.open(ctx, &p) } else { self.say(ctx, format!("{u} was not found")) }
        }
    }
    /// Remembers the page of the PDF on the screen, but not of files out of archives, which are gone afterwards.
    fn keep_page(&mut self) {
        let Some(v) = &self.view else { return };
        let Show::Pdf(d) = &v.show else { return };
        if cfg!(target_arch = "wasm32") || v.path.starts_with(&self.temp) { return }
        self.set.pages.retain(|p| p.0 != v.path);
        if d.page > 0 { self.set.pages.insert(0, (v.path.clone(), d.page)); self.set.pages.truncate(100) }
    }
    fn save(&mut self) {
        if self.set == self.saved { return }
        // A page cannot open the files of an earlier visit.
        #[cfg(target_arch = "wasm32")]
        sys::store(&serde_json::to_string(&Settings { recent: vec![], ..self.set.clone() }).unwrap());
        if let Some(d) = &self.data_dir { let _ = std::fs::create_dir_all(d); let _ = std::fs::write(d.join("settings.json"), serde_json::to_vec_pretty(&self.set).unwrap()); }
        self.saved = self.set.clone();
    }
}
fn sha256(p: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = crate::fs::File::open(p).map_err(|e| e.to_string())?;
    let (mut h, mut b) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop { let n = f.read(&mut b).map_err(|e| e.to_string())?; if n == 0 { break } h.update(&b[..n]) }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.arrive(&ctx);
        self.finish(&ctx);
        self.keys(&ctx);
        self.slide(&ctx);
        #[cfg(target_os = "macos")]
        if let Some(p) = crate::mac::opened(&ctx) { self.open(&ctx, &p) }
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) { self.open(&ctx, &p) }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(p) = sys::opened() { self.open(&ctx, &p) }
            // The browser ends full screen by itself.
            if self.full && !sys::is_full() && ctx.input(|i| i.key_pressed(Key::Escape) || i.viewport_rect() != self.screen) { self.full = false }
            self.screen = ctx.viewport_rect();
        }
        let bar = |c: &egui::Context| egui::Frame::new().fill(c.global_style().visuals.panel_fill).inner_margin(egui::Margin::symmetric(8, 0));
        if !self.full {
            hexa_ui::strip(ui, &hexa_ui::VIEW);
            egui::Panel::top("toolbar").exact_size(44.0).frame(bar(&ctx)).show(ui, |ui| self.toolbar(ui));
            egui::Panel::bottom("status").exact_size(26.0).frame(bar(&ctx)).show(ui, |ui| ui.horizontal_centered(|ui| {
                let dim = theme::dim(ui);
                ui.style_mut().override_font_id = Some(FontId::proportional(12.0));
                if let Some(b) = &self.busy { ui.spinner(); ui.label(b); }
                if let Some(v) = &self.view {
                    ui.label(RichText::new(v.kind.label()).color(dim));
                    if let Some((_, s)) = v.info.iter().find(|i| i.0 == "Size") { ui.label(RichText::new(s).color(dim)); }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(v.status()).color(dim)));
                }
            }));
            if !narrow(&ctx) {
                let mut on = self.set.sidebar && !self.dir.as_os_str().is_empty();
                let was = on;
                egui::Panel::left("sidebar").default_size(230.0).size_range(150.0..=480.0).drag_to_open(false).show_collapsible(ui, &mut on, |ui| self.sidebar(ui));
                if was && !on { self.set.sidebar = false }
                let mut on = self.set.details && self.view.is_some();
                let was = on;
                egui::Panel::right("details").default_size(250.0).size_range(180.0..=480.0).drag_to_open(false).show_collapsible(ui, &mut on, |ui| self.details(ui));
                if was && !on { self.set.details = false }
            }
        }
        egui::Panel::top("find").exact_size(40.0).resizable(false).frame(bar(&ctx)).show_collapsible(ui, &mut self.find.is_some(), |ui| self.find_bar(ui));
        let mut hide = false;
        let notice = self.view.as_ref().and_then(|v| v.notice.as_ref());
        if let Some(n) = notice && *n != self.note { self.note = n.clone() }
        egui::Panel::top("notice").resizable(false).show_collapsible(ui, &mut notice.is_some(), |ui| ui.horizontal(|ui| { ui.label(glyph(icon::INFO, 14.0)); ui.label(&self.note); if ui.button("Dismiss").clicked() { hide = true } }));
        if hide && let Some(v) = &mut self.view { v.notice = None }
        let mut acts = vec![];
        let listed = ctx.animate_bool_responsive(egui::Id::unique("drawer"), self.drawer);
        let new = if self.view.is_some() || self.loading.is_none() { theme::appear(&ctx, &mut self.age) } else { 0.0 };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ctx.global_style().visuals.panel_fill)).show(ui, |ui| match &mut self.view {
            _ if self.drawer && narrow(&ctx) && !self.dir.as_os_str().is_empty() => egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| { ui.multiply_opacity(listed); self.sidebar(ui) }).inner,
            Some(v) => {
                let find = self.find.clone().unwrap_or_default();
                let mut env = Env { find: &find, step: std::mem::take(&mut self.step), set: &mut self.set, acts: vec![], thumbs: &mut self.thumbs, new, side: self.side };
                v.ui(ui, &mut env, self.full);
                acts = env.acts;
            }
            None if self.loading.is_none() => { ui.multiply_opacity(new); self.welcome(ui) }
            None => {}
        });
        for a in acts { self.act(&ctx, a) }
        self.links(&ctx);
        let now = ctx.input(|i| i.time);
        if let Some(l) = &self.loading {
            if now - l.since > if cfg!(target_arch = "wasm32") && crate::fs::metadata(&l.path).is_ok_and(|m| m.len() > 1 << 20) { 0.0 } else { 0.25 } { egui::Area::new(egui::Id::unique("loading")).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(&ctx, |ui| egui::Frame::popup(ui.style()).inner_margin(16.0).show(ui, |ui| ui.horizontal(|ui| { ui.spinner(); ui.label("Opening…") }))); }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some((s, until)) = &self.toast {
            // egui fades it in; it leaves the same way.
            let time = theme::motion(&ctx) as f64;
            let left = if time > 0.0 { ((until - now) / time).clamp(0.0, 1.0) as f32 } else { 1.0 };
            egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -84.0 + 14.0 * (1.0 - left))).interactable(false).show(&ctx, |ui| { ui.multiply_opacity(left); egui::Frame::popup(ui.style()).inner_margin(10.0).show(ui, |ui| ui.label(s)) });
            if now > *until { self.toast = None } else if left < 1.0 { ctx.request_repaint() } else { ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now - time).max(0.0) + 0.01)) }
        }
        #[cfg(target_arch = "wasm32")]
        let over = sys::hovering();
        #[cfg(not(target_arch = "wasm32"))]
        let over = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let over = ctx.animate_bool_responsive(egui::Id::unique("over"), over);
        if over > 0.0 {
            let mut p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            p.multiply_opacity(over);
            p.rect_filled(ctx.content_rect(), 0.0, theme::accent(self.set.dark).gamma_multiply(0.25));
            p.text(ctx.content_rect().center(), egui::Align2::CENTER_CENTER, "Drop to open", FontId::proportional(28.0), ctx.global_style().visuals.strong_text_color());
        }
        if self.help {
            let r = egui::Modal::new(egui::Id::unique("help")).show(&ctx, |ui| {
                ui.heading("Shortcuts");
                ui.add_space(6.0);
                egui::Grid::new("keys").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| for (k, d) in HELP.iter().filter(|h| cfg!(not(target_arch = "wasm32")) || h.0 != "F5") { ui.label(RichText::new(theme::keys(k)).strong()); ui.label(*d); ui.end_row() });
                ui.add_space(6.0);
                ui.label(RichText::new(format!("HexaView {} · {}", env!("CARGO_PKG_VERSION"), crate::gpu::describe(ui.ctx()))).small().color(theme::dim(ui)));
                ui.add_space(8.0);
                ui.button("Close").clicked()
            });
            if r.inner || r.should_close() { self.help = false }
        }
        let title = self.current().and_then(|p| p.file_name()).map_or("HexaView".into(), |n| format!("{} - HexaView", n.to_string_lossy()));
        if title != self.title { #[cfg(target_arch = "wasm32")] sys::title(&title); ctx.send_viewport_cmd(ViewportCommand::Title(title.clone())); self.title = title }
        if !ctx.input(|i| i.pointer.any_down()) { self.save() }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.keep_page();
        self.save();
        self.view = None;
        // Copies of archive items that were viewed.
        #[cfg(not(target_arch = "wasm32"))]
        if self.temp.is_dir() { let _ = std::fs::remove_dir_all(&self.temp); }
    }
}
