//! Text and hex views. Both draw only the visible rows, so size hardly matters.
use crate::{doc, theme};
use eframe::egui::{self, Color32, FontId, Key, Rect, Sense, Ui, UiBuilder, pos2, text::{LayoutJob, TextFormat}, vec2};
use std::sync::{Arc, OnceLock, mpsc};

pub const MONO: f32 = 13.5;

/// Vertical scrolling by row number. Pixel offsets lose precision in very long files.
pub fn scroll(ui: &mut Ui, rect: Rect, top: &mut f64, total: f64, row_h: f32) {
    let page = (rect.height() / row_h) as f64;
    let max = (total - page + 1.0).max(0.0);
    if ui.rect_contains_pointer(rect) { *top -= (ui.input(|i| i.smooth_scroll_delta().y) / row_h) as f64 }
    if !ui.ctx().egui_wants_keyboard_input() {
        ui.input(|i| {
            let k = |k| i.key_pressed(k) && i.modifiers.is_none();
            if k(Key::PageDown) { *top += page - 1.0 }
            if k(Key::PageUp) { *top -= page - 1.0 }
            if k(Key::ArrowDown) { *top += 3.0 }
            if k(Key::ArrowUp) { *top -= 3.0 }
            if k(Key::Home) { *top = 0.0 }
            if k(Key::End) { *top = max }
        });
    }
    let bar = Rect::from_min_max(pos2(rect.right() - 12.0, rect.top()), rect.max);
    if max > 0.0 {
        let r = ui.interact(bar, ui.scope_id().with("scrollbar"), Sense::click_and_drag());
        let len = (bar.height() as f64 * page / (total + 1.0)).max(28.0) as f32;
        let free = bar.height() - len;
        if let Some(p) = r.interact_pointer_pos() { *top = ((p.y - bar.top() - len / 2.0) / free).clamp(0.0, 1.0) as f64 * max }
        *top = top.clamp(0.0, max);
        let y = bar.top() + (*top / max) as f32 * free;
        let v = ui.visuals();
        let c = if r.hovered() || r.dragged() { v.widgets.hovered.fg_stroke.color } else { theme::dim(ui) };
        ui.painter().rect_filled(Rect::from_min_size(pos2(bar.left() + 3.0, y), vec2(6.0, len)), 3.0, c.gamma_multiply(0.6));
    }
    *top = top.clamp(0.0, max);
}

type Colors = Vec<Vec<(u32, Color32)>>;
pub struct TextView {
    pub text: Arc<String>,
    lines: Vec<(u32, u32)>,
    /// Screen rows: line number and byte range.
    rows: Vec<(u32, u32, u32)>,
    cols: usize,
    pub top: f64,
    left: f32,
    widest: usize,
    colors: Arc<OnceLock<Colors>>,
    found: (String, Vec<(u32, u32)>),
    pub current: usize,
}
impl TextView {
    pub fn new(text: Arc<String>, syntax: &str, dark: bool, ctx: &egui::Context) -> Self {
        let mut lines = vec![];
        let mut at = 0;
        for l in text.split_inclusive('\n') { lines.push((at as u32, (at + l.trim_end_matches(['\n', '\r']).len()) as u32)); at += l.len() }
        if lines.is_empty() { lines.push((0, 0)) }
        let colors = Arc::new(OnceLock::new());
        if text.len() < if cfg!(target_arch = "wasm32") { 256 << 10 } else { 3 << 20 } {
            let (t, c, s, x) = (text.clone(), colors.clone(), syntax.to_string(), ctx.clone());
            crate::task::spawn(move || { let _ = c.set(highlight(&t, &s, dark)); x.request_repaint() });
        }
        Self { text, lines, rows: vec![], cols: 0, top: 0.0, left: 0.0, widest: 0, colors, found: Default::default(), current: 0 }
    }
    fn wrap(&mut self, cols: usize) {
        let first = self.rows.get(self.top as usize).map(|r| r.1);
        (self.cols, self.widest) = (cols, 0);
        self.rows.clear();
        for (n, &(a, b)) in self.lines.iter().enumerate() {
            let s = &self.text[a as usize..b as usize];
            if s.len() <= cols && !s.contains('\t') { self.widest = self.widest.max(s.len()); self.rows.push((n as u32, a, b)); continue }
            let (mut from, mut w, mut space) = (0, 0, 0);
            for (i, c) in s.char_indices() {
                let cw = if c == '\t' { 4 } else if c >= '\u{1100}' { 2 } else { 1 };
                if w + cw > cols {
                    // Break after a space if there is one in the second half of the row.
                    let cut = if space > from + (i - from) / 2 { space } else { i };
                    self.rows.push((n as u32, a + from as u32, a + cut as u32));
                    w = s[cut..i].chars().count();
                    from = cut;
                }
                w += cw;
                if c == ' ' || c == '\t' { space = i + c.len_utf8() }
                self.widest = self.widest.max(w);
            }
            self.rows.push((n as u32, a + from as u32, b));
        }
        if let Some(f) = first { self.top = self.rows.partition_point(|r| r.1 < f) as f64 }
    }
    fn show_at(&mut self, byte: u32, page: f64) {
        let r = self.rows.partition_point(|r| r.1 <= byte).saturating_sub(1) as f64;
        if r < self.top + 1.0 || r > self.top + page - 3.0 { self.top = (r - page / 3.0).max(0.0) }
    }
    /// `step` moves to the next (1) or previous (-1) match.
    pub fn ui(&mut self, ui: &mut Ui, wrap: bool, find: &str, step: i32) {
        let font = FontId::monospace(MONO);
        let (cw, rh) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font) + 2.0));
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        ui.painter().rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
        let gutter = cw * (self.lines.len().ilog10() + 1).max(3) as f32 + 26.0;
        let room = rect.width() - gutter - 16.0;
        // Even without wrapping, rows have a limit: a file may be a single huge line.
        let cols = if wrap { ((room / cw) as usize).max(20) } else { 4000 };
        if cols != self.cols { self.wrap(cols) }
        let page = (rect.height() / rh) as f64;
        if self.found.0 != find {
            let m = regex::RegexBuilder::new(&regex::escape(find)).case_insensitive(true).build();
            self.found = (find.into(), if let (false, Ok(m)) = (find.is_empty(), m) { m.find_iter(&self.text).take(100_000).map(|m| (m.start() as u32, m.end() as u32)).collect() } else { vec![] });
            let at = self.rows.get(self.top as usize).map_or(0, |r| r.1);
            self.current = self.found.1.partition_point(|m| m.0 < at);
            if self.current >= self.found.1.len() { self.current = 0 }
            if let Some(m) = self.found.1.get(self.current) { self.show_at(m.0, page) }
        } else if step != 0 && !self.found.1.is_empty() {
            self.current = (self.current as i64 + step as i64).rem_euclid(self.found.1.len() as i64) as usize;
            self.show_at(self.found.1[self.current].0, page);
        }
        scroll(ui, rect, &mut self.top, self.rows.len() as f64, rh);
        if wrap { self.left = 0.0 } else {
            if ui.rect_contains_pointer(rect) { self.left -= ui.input(|i| i.smooth_scroll_delta().x) }
            if !ui.ctx().egui_wants_keyboard_input() { ui.input(|i| { if i.key_pressed(Key::ArrowRight) && i.modifiers.is_none() { self.left += cw * 8.0 } if i.key_pressed(Key::ArrowLeft) && i.modifiers.is_none() { self.left -= cw * 8.0 } }) }
            self.left = self.left.clamp(0.0, (self.widest as f32 * cw - room + 20.0).max(0.0));
        }
        let (dim, fg, dark) = (theme::dim(ui), ui.visuals().text_color(), ui.visuals().dark_mode);
        let (hit, cur) = if dark { (Color32::from_rgb(92, 78, 26), Color32::from_rgb(176, 112, 20)) } else { (Color32::from_rgb(255, 236, 150), Color32::from_rgb(255, 184, 76)) };
        let body = Rect::from_min_max(pos2(rect.left() + gutter, rect.top()), pos2(rect.right() - 13.0, rect.bottom()));
        ui.painter().rect_filled(Rect::from_min_max(rect.min, pos2(body.left() - 8.0, rect.bottom())), 0.0, ui.visuals().faint_bg_color);
        let first = self.top as usize;
        let mut inner = ui.new_child(UiBuilder::new().max_rect(body).id_salt("lines"));
        inner.set_clip_rect(body.intersect(ui.clip_rect()));
        for (i, &(n, a, b)) in self.rows.iter().enumerate().skip(first).take(page as usize + 2) {
            let y = rect.top() + ((i as f64 - self.top) as f32) * rh + 2.0;
            let start = self.lines[n as usize].0;
            if a == start { ui.painter().with_clip_rect(rect).text(pos2(body.left() - 16.0, y), egui::Align2::RIGHT_TOP, n + 1, font.clone(), dim); }
            if a == b { continue }
            // Cut the row wherever the colour or the search highlight changes.
            let mut cuts = vec![a, b];
            let line = self.colors.get().and_then(|c| c.get(n as usize));
            if let Some(l) = line { cuts.extend(l.iter().map(|x| start + x.0).filter(|x| *x > a && *x < b)) }
            let m0 = self.found.1.partition_point(|m| m.1 <= a);
            let hits: Vec<_> = self.found.1[m0..].iter().enumerate().take_while(|(_, m)| m.0 < b).map(|(k, m)| (m0 + k == self.current, *m)).collect();
            for (_, m) in &hits { cuts.extend([m.0, m.1].into_iter().filter(|x| *x > a && *x < b)) }
            cuts.sort_unstable();
            cuts.dedup();
            let mut job = LayoutJob::default();
            job.wrap.max_width = f32::INFINITY;
            for w in cuts.windows(2) {
                let color = line.and_then(|l| l.get(l.partition_point(|x| start + x.0 <= w[0]))).map_or(fg, |x| x.1);
                let background = hits.iter().find(|h| h.1.0 <= w[0] && w[0] < h.1.1).map_or(Color32::TRANSPARENT, |h| if h.0 { cur } else { hit });
                job.append(&self.text[w[0] as usize..w[1] as usize], 0.0, TextFormat { font_id: font.clone(), color, background, ..Default::default() });
            }
            let r = Rect::from_min_size(pos2(body.left() - self.left, y), vec2(self.widest.max(self.cols.min(500)) as f32 * cw + 200.0, rh));
            let mut row = inner.new_child(UiBuilder::new().max_rect(r).id_salt(("row", i)));
            row.add(egui::Label::new(job).selectable(true).extend());
        }
    }
    pub fn matches(&self) -> usize { self.found.1.len() }
    pub fn status(&self) -> String { format!("Line {} of {}", doc::group(self.rows.get(self.top as usize).map_or(0, |r| r.0) as u64 + 1), doc::group(self.lines.len() as u64)) }
}

/// Colour runs per line: the byte where each run ends, and its colour.
fn highlight(text: &str, syntax: &str, dark: bool) -> Colors {
    use std::sync::LazyLock;
    use syntect::{easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet, util::LinesWithEndings};
    static SET: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
    static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);
    let token = match syntax { "jsonl" | "ipynb" => "json", "csproj" | "xhtml" | "vcxproj" => "xml", "htm" => "html", s => s };
    let Some(s) = SET.find_syntax_by_token(token).or_else(|| SET.find_syntax_by_first_line(text.lines().next().unwrap_or(""))) else { return vec![] };
    if s.name == "Plain Text" { return vec![] }
    let mut h = HighlightLines::new(s, &THEMES.themes[if dark { "base16-ocean.dark" } else { "InspiredGitHub" }]);
    LinesWithEndings::from(text).map(|l| {
        if l.len() > 4000 { return vec![] }
        let mut at = 0;
        h.highlight_line(l, &SET).unwrap_or_default().into_iter().map(|(st, t)| { at += t.len() as u32; let c = st.foreground; (at, Color32::from_rgb(c.r, c.g, c.b)) }).collect()
    }).collect()
}

pub struct HexView {
    data: Arc<doc::Bytes>,
    top: f64,
    /// Where the selection started and where it is now.
    pub sel: (usize, usize),
    goto: String,
    big_endian: bool,
    search: Option<mpsc::Receiver<Option<(usize, usize)>>>,
    pub message: String,
}
impl HexView {
    pub fn new(b: doc::Bytes) -> Self { Self { data: Arc::new(b), top: 0.0, sel: (0, 0), goto: String::new(), big_endian: false, search: None, message: String::new() } }
    /// "DE AD be ef" or "0xDEAD" means bytes; anything else is text.
    pub fn pattern(q: &str) -> Vec<u8> {
        let t = q.trim();
        let digits: String = t.strip_prefix("0x").unwrap_or(t).split_whitespace().collect();
        let paired = t.starts_with("0x") || t.contains(' ') && t.split_whitespace().all(|w| w.len() == 2);
        if paired && !digits.is_empty() && digits.len() % 2 == 0 && digits.bytes().all(|b| b.is_ascii_hexdigit()) { return (0..digits.len()).step_by(2).map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap()).collect() }
        q.as_bytes().to_vec()
    }
    fn start_search(&mut self, find: &str, back: bool, ctx: &egui::Context) {
        let pat = Self::pattern(find);
        if pat.is_empty() || self.search.is_some() { return }
        let text = pat == find.as_bytes();
        let re: String = pat.iter().map(|b| format!("\\x{b:02x}")).collect();
        let Ok(re) = regex::bytes::RegexBuilder::new(&format!("(?s-u){re}")).case_insensitive(text).unicode(false).build() else { return };
        let (tx, rx) = mpsc::channel();
        let (d, at, ctx) = (self.data.clone(), self.sel.0.min(self.sel.1), ctx.clone());
        crate::task::spawn(move || {
            let m = |r: Option<regex::bytes::Match>| r.map(|m| (m.start(), m.end() - 1));
            let r = if back { m(re.find_iter(&d[..at.min(d.len())]).last()).or_else(|| m(re.find_iter(&d).last())) } else { m(re.find_at(&d, (at + 1).min(d.len()))).or_else(|| m(re.find(&d))) };
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.search = Some(rx);
        self.message = "Searching…".into();
    }
    pub fn ui(&mut self, ui: &mut Ui, find: &str, step: i32) {
        if step != 0 { self.start_search(find, step < 0, ui.ctx()) }
        let font = FontId::monospace(MONO);
        let (cw, rh) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font) + 4.0));
        let n = self.data.len();
        let mut jump = None;
        if let Some(r) = self.search.as_ref().and_then(|s| s.try_recv().ok()) {
            self.search = None;
            self.message = if r.is_some() { String::new() } else { "Not found".into() };
            if let Some(r) = r { self.sel = r; jump = Some(r.0) }
        }
        egui::Panel::bottom("inspector").show(ui, |ui| self.inspector(ui, &mut jump));
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
        if n == 0 { p.text(rect.center(), egui::Align2::CENTER_CENTER, "This file is empty", FontId::proportional(15.0), theme::dim(ui)); return }
        if let Some(j) = jump { let row = (j / 16) as f64; let page = (rect.height() / rh) as f64; if row < self.top || row > self.top + page - 2.0 { self.top = row - page / 3.0 } }
        let rows = n.div_ceil(16);
        scroll(ui, rect, &mut self.top, rows as f64, rh);
        let digits = if n > 0xffff_ffff { 12 } else { 8 };
        let x0 = rect.left() + 14.0;
        let hx = x0 + cw * (digits + 3) as f32;
        let ax = hx + cw * 51.0;
        let byte_x = |i: usize| hx + cw * (i * 3 + (i > 7) as usize) as f32;
        let (dim, fg, accent, dark) = (theme::dim(ui), ui.visuals().text_color(), theme::accent(ui.visuals().dark_mode), ui.visuals().dark_mode);
        let faint = if dark { Color32::from_gray(86) } else { Color32::from_gray(176) };
        let (lo, hi) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1));
        let paint = ui.visuals().selection.bg_fill;
        for row in self.top as usize..(self.top as usize + (rect.height() / rh) as usize + 2).min(rows) {
            let y = rect.top() + (row as f64 - self.top) as f32 * rh + 4.0;
            let b = &self.data[row * 16..(row * 16 + 16).min(n)];
            for i in 0..b.len() {
                if (lo..=hi).contains(&(row * 16 + i)) {
                    p.rect_filled(Rect::from_min_size(pos2(byte_x(i) - cw * 0.5, y - 2.0), vec2(cw * if i == 7 && hi > row * 16 + 7 { 4.0 } else { 3.0 }, rh)), 0.0, paint);
                    p.rect_filled(Rect::from_min_size(pos2(ax + cw * i as f32, y - 2.0), vec2(cw, rh)), 0.0, paint);
                }
            }
            let mut job = LayoutJob::default();
            let mut put = |s: &str, color| job.append(s, 0.0, TextFormat { font_id: font.clone(), color, ..Default::default() });
            put(&format!("{:0digits$X}   ", row * 16), dim);
            let shade = |c: u8| match c { 0 => faint, 32..=126 => fg, _ => accent };
            for i in 0..16 { match b.get(i) { Some(c) => put(&format!("{c:02X} "), shade(*c)), None => put("   ", dim) } if i == 7 { put(" ", dim) } }
            put("  ", dim);
            for c in b { put(std::str::from_utf8(&[if (32..127).contains(c) { *c } else { b'.' }]).unwrap(), if (32..127).contains(c) { fg } else { faint }) }
            p.galley(pos2(x0, y), p.layout_job(job), fg);
        }
        let area = Rect::from_min_max(rect.min, pos2(rect.right() - 13.0, rect.bottom()));
        let r = ui.interact(area, ui.scope_id().with("bytes"), Sense::click_and_drag());
        if let Some(q) = r.interact_pointer_pos() && (r.dragged() || r.is_pointer_button_down_on()) {
            if r.dragged() { self.top += if q.y > rect.bottom() - 8.0 { 1.0 } else if q.y < rect.top() + 8.0 { -1.0 } else { 0.0 } }
            let row = (self.top + ((q.y - rect.top() - 2.0) / rh) as f64).max(0.0) as usize;
            let col = if q.x >= ax - cw { (((q.x - ax) / cw).max(0.0) as usize).min(15) } else { let c = ((q.x - hx) / cw + 0.5).max(0.0); ((if c > 24.0 { c - 1.0 } else { c }) / 3.0).min(15.0) as usize };
            let at = (row * 16 + col).min(n - 1);
            if r.drag_started() || ui.input(|i| i.pointer.primary_pressed()) { if !ui.input(|i| i.modifiers.shift) { self.sel.0 = at } }
            self.sel.1 = at;
        }
        if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) { ui.copy_text(self.selected_hex()) }
    }
    fn range(&self) -> std::ops::Range<usize> { let (a, b) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1)); a..(b + 1).min(self.data.len()).min(a + (1 << 20)) }
    fn selected_hex(&self) -> String { self.data[self.range()].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ") }
    fn inspector(&mut self, ui: &mut Ui, jump: &mut Option<usize>) {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Go to");
            let r = ui.add(egui::TextEdit::singleline(&mut self.goto).hint_text("0x1F4 or 500").desired_width(100.0)).accessible_name("Go to offset");
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                let t = self.goto.trim().to_lowercase();
                let v = t.strip_prefix("0x").map_or_else(|| t.parse().ok(), |h| usize::from_str_radix(h, 16).ok());
                match v { Some(v) if v < self.data.len() => { self.sel = (v, v); *jump = Some(v); self.message.clear() } _ => self.message = "No such offset".into() }
            }
            ui.separator();
            let a = self.range().start;
            let b = |n: usize| -> Option<u64> { let s = self.data.get(a..a + n)?; Some(if self.big_endian { s.iter().fold(0, |v, x| v << 8 | *x as u64) } else { s.iter().rev().fold(0, |v, x| v << 8 | *x as u64) }) };
            let (dim, fg) = (theme::dim(ui), ui.visuals().text_color());
            let mut show = |k: &str, v: Option<String>| if let Some(v) = v {
                let mut job = LayoutJob::default();
                job.append(k, 0.0, TextFormat { font_id: FontId::proportional(12.5), color: dim, ..Default::default() });
                job.append(&v, 6.0, TextFormat { font_id: FontId::monospace(12.5), color: fg, ..Default::default() });
                ui.add(egui::Label::new(job).extend());
            };
            show("Offset", Some(format!("0x{a:X} ({a})")));
            show("8-bit", b(1).map(|v| format!("{v} / {}", v as u8 as i8)));
            show("16-bit", b(2).map(|v| format!("{v} / {}", v as u16 as i16)));
            show("32-bit", b(4).map(|v| format!("{v} / {}", v as u32 as i32)));
            show("64-bit", b(8).map(|v| format!("{v} / {}", v as i64)));
            show("Float", b(4).map(|v| format!("{:e}", f32::from_bits(v as u32))));
            show("Double", b(8).map(|v| format!("{:e}", f64::from_bits(v))));
            ui.checkbox(&mut self.big_endian, "Big-endian");
            if ui.button("Copy hex").clicked() { let t = self.selected_hex(); ui.copy_text(t) }
            if ui.button("Copy text").clicked() { let t = doc::decode(&self.data[self.range()]).0; ui.copy_text(t) }
        });
        ui.add_space(4.0);
    }
    pub fn status(&self) -> String { let r = self.range(); if self.message.is_empty() { format!("{} selected", doc::size(r.len() as u64)) } else { self.message.clone() } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_patterns() {
        assert_eq!(HexView::pattern("DE ad"), [0xde, 0xad]);
        assert_eq!(HexView::pattern("0xCAFE"), [0xca, 0xfe]);
        assert_eq!(HexView::pattern("cafe"), b"cafe");
        assert_eq!(HexView::pattern("to be"), b"to be");
    }
    #[test]
    fn wrapping_keeps_every_byte() {
        let t = "short\n\nthe quick brown fox jumps\tover the lazy dog\r\n日本語日本語日本語日本語日本語\nend";
        let mut v = TextView::new(Arc::new(t.into()), "txt", true, &egui::Context::default());
        for cols in [20, 7, 4000] {
            v.wrap(cols);
            for (n, &(a, b)) in v.lines.iter().enumerate() {
                let r: Vec<_> = v.rows.iter().filter(|r| r.0 == n as u32).collect();
                assert!(r[0].1 == a && r.last().unwrap().2 == b && r.windows(2).all(|w| w[0].2 == w[1].1));
            }
        }
        assert_eq!(v.lines.len(), 5);
    }
    #[test]
    fn highlighting_covers_lines() { let c = highlight("fn main() {}\n// x\n", "rs", true); assert_eq!((c.len(), c[0].last().unwrap().0), (2, 13)); assert!(c[0].len() > 2); assert!(!highlight("a = 1", "toml", false).is_empty()) }
}
