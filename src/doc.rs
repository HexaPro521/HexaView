//! Works out what a file is and loads it. Runs on a background thread; no interface code.
use crate::{archive, fs::{self, File}, mesh, office, sys};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind { Folder, Image, Svg, Psd, Markdown, Html, Text, Csv, Sheet, Document, Pdf, Audio, Video, Archive, Font, Program, Model, Database, Binary }
impl Kind {
    pub fn label(self) -> &'static str {
        use Kind::*;
        match self { Folder => "Folder", Image => "Picture", Svg => "Vector picture", Psd => "Photoshop picture", Markdown => "Markdown", Html => "Web page", Text => "Text", Csv => "Table", Sheet => "Spreadsheet", Document => "Document", Pdf => "PDF", Audio => "Audio", Video => "Video", Archive => "Archive", Font => "Font", Program => "Program", Model => "3D model", Database => "Database", Binary => "Binary" }
    }
}
const IMAGE: &[&str] = &["png", "apng", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "ico", "cur", "tif", "tiff", "tga", "qoi", "hdr", "exr", "dds", "pnm", "pbm", "pgm", "ppm", "ff"];
/// Pictures left to the codecs of the system.
const WIC: &[&str] = &["heic", "heif", "hif", "avif", "jxl", "jxr", "wdp", "hdp", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "dng", "raf", "rw2", "orf", "pef", "srw", "3fr", "erf", "mrw", "x3f"];
const AUDIO: &[&str] = &["mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "aac", "wma", "aif", "aiff", "ac3", "amr", "mka"];
const VIDEO: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "m2ts", "mts", "3gp", "3g2", "ogv", "asf", "vob"];
const ARCHIVE: &[&str] = &["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "cab", "iso", "jar", "apk", "cbz", "cbr", "cb7", "whl", "nupkg", "vsix", "xpi", "lzh", "msix", "appx"];
const TEXT: &[&str] = &["txt", "log", "json", "jsonl", "xml", "yaml", "yml", "toml", "ini", "cfg", "conf", "rs", "py", "js", "ts", "jsx", "tsx", "c", "h", "cpp", "hpp", "cs", "java", "kt", "go", "rb", "php", "swift", "lua", "sh", "bat", "cmd", "ps1", "sql", "css", "scss", "tex", "srt", "vtt", "diff", "patch", "reg", "env", "gitignore", "lock", "csproj", "sln", "gradle", "dockerfile", "cmake", "eml", "rtf"];
/// Pictures that this program cannot decode by itself.
pub fn needs_system(p: &Path) -> bool { WIC.contains(&ext(p).as_str()) }
/// Types offered to the system for the "Open with" list.
pub fn extensions() -> Vec<&'static str> {
    [IMAGE, WIC, AUDIO, VIDEO, ARCHIVE, TEXT, &["svg", "psd", "md", "markdown", "html", "htm", "csv", "tsv", "xlsx", "xlsm", "xlsb", "xls", "ods", "docx", "docm", "pptx", "pptm", "odt", "odp", "epub", "pdf", "ttf", "otf", "ttc", "stl", "obj", "db", "sqlite", "sqlite3", "dll", "bin"]].concat()
}
pub fn ext(p: &Path) -> String { p.extension().unwrap_or_default().to_string_lossy().to_lowercase() }

/// Type by name only; used for lists.
pub fn by_name(p: &Path) -> Kind {
    let e = ext(p);
    let e = e.as_str();
    if IMAGE.contains(&e) || WIC.contains(&e) { return Kind::Image }
    if AUDIO.contains(&e) { return Kind::Audio }
    if VIDEO.contains(&e) { return Kind::Video }
    if ARCHIVE.contains(&e) { return Kind::Archive }
    match e {
        "svg" | "svgz" => Kind::Svg,
        "psd" | "psb" => Kind::Psd,
        "md" | "markdown" | "mdown" | "mkd" => Kind::Markdown,
        "html" | "htm" | "xhtml" => Kind::Html,
        "csv" | "tsv" | "tab" => Kind::Csv,
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => Kind::Sheet,
        "docx" | "docm" | "dotx" | "pptx" | "pptm" | "ppsx" | "odt" | "odp" | "epub" => Kind::Document,
        "pdf" => Kind::Pdf,
        "ttf" | "otf" | "ttc" | "otc" => Kind::Font,
        "exe" | "dll" | "sys" | "scr" | "ocx" | "cpl" | "efi" | "pyd" | "node" | "so" | "dylib" | "o" => Kind::Program,
        "stl" | "obj" => Kind::Model,
        "db" | "sqlite" | "sqlite3" | "db3" => Kind::Database,
        _ if TEXT.contains(&e) => Kind::Text,
        _ => Kind::Binary,
    }
}
/// Type by content first, name second.
pub fn detect(p: &Path, head: &[u8]) -> Kind {
    let named = by_name(p);
    let h = |m: &[u8]| head.starts_with(m);
    let at = |i: usize, m: &[u8]| head.get(i..i + m.len()) == Some(m);
    if h(b"%PDF-") { return Kind::Pdf }
    if h(b"SQLite format 3\0") { return Kind::Database }
    if h(b"8BPS") { return Kind::Psd }
    if h(b"\x89PNG") || h(b"\xff\xd8\xff") || h(b"GIF8") || at(0, b"RIFF") && at(8, b"WEBP") { return Kind::Image }
    if h(b"MZ") && head.len() > 64 && !looks_text(head) { return Kind::Program }
    // Mach-O; the last one is shared with Java classes, which have a larger number next.
    if h(b"\x7fELF") || h(b"\xcf\xfa\xed\xfe") || h(b"\xce\xfa\xed\xfe") || h(b"\xca\xfe\xba\xbe\0\0\0") && head.get(7).is_some_and(|n| *n < 20) { return Kind::Program }
    if h(b"PK\x03\x04") { return if matches!(named, Kind::Sheet | Kind::Document) { named } else { Kind::Archive } }
    if h(b"7z\xbc\xaf\x27\x1c") || h(b"Rar!") || h(b"\x1f\x8b") && named != Kind::Svg { return Kind::Archive }
    if h(b"\0\x01\0\0\0") || h(b"OTTO") || h(b"ttcf") { return Kind::Font }
    if at(4, b"ftyp") { return if matches!(named, Kind::Audio | Kind::Image) { named } else if at(8, b"hei") || at(8, b"avif") || at(8, b"mif1") { Kind::Image } else if at(8, b"M4A") { Kind::Audio } else { Kind::Video } }
    if h(b"ID3") || h(b"fLaC") || at(0, b"RIFF") && at(8, b"WAVE") { return Kind::Audio }
    if h(b"OggS") { return if named == Kind::Video { named } else { Kind::Audio } }
    if h(b"\x1a\x45\xdf\xa3") { return if named == Kind::Audio { named } else { Kind::Video } }
    match named {
        Kind::Binary | Kind::Program | Kind::Database if looks_text(head) => Kind::Text,
        // ".ts" is also a video container.
        Kind::Text if ext(p) == "ts" && h(b"\x47") && at(188, b"\x47") => Kind::Video,
        Kind::Text if !looks_text(head) => Kind::Binary,
        k => k,
    }
}
pub fn looks_text(b: &[u8]) -> bool {
    if b.starts_with(&[0xff, 0xfe]) || b.starts_with(&[0xfe, 0xff]) || utf16_guess(b).is_some() { return true }
    let odd = b.iter().filter(|c| **c < 32 && !matches!(**c, 9 | 10 | 12 | 13 | 27)).count();
    !b.contains(&0) && odd * 50 <= b.len()
}
/// UTF-16 without a byte order mark: nearly every other byte is zero.
fn utf16_guess(b: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let b = &b[..b.len().min(4096) & !1];
    if b.len() < 16 { return None }
    let z = |k: usize| b.iter().skip(k).step_by(2).filter(|c| **c == 0).count() * 2;
    let (even, odd) = (z(0), z(1));
    if odd * 10 > b.len() * 7 && even * 20 < b.len() { Some(encoding_rs::UTF_16LE) } else if even * 10 > b.len() * 7 && odd * 20 < b.len() { Some(encoding_rs::UTF_16BE) } else { None }
}
pub fn decode(b: &[u8]) -> (String, &'static str) {
    if let Some((e, n)) = encoding_rs::Encoding::for_bom(b) { return (e.decode_without_bom_handling(&b[n..]).0.into_owned(), if e == encoding_rs::UTF_8 { "UTF-8 with BOM" } else { e.name() }) }
    if let Some(e) = utf16_guess(b) { return (e.decode_without_bom_handling(b).0.into_owned(), e.name()) }
    match std::str::from_utf8(b) {
        Ok(s) => (s.into(), "UTF-8"),
        Err(_) => (encoding_rs::WINDOWS_1252.decode_without_bom_handling(b).0.into_owned(), "Windows-1252"),
    }
}

pub struct Frame { pub img: RgbaImage, pub ms: u32 }
pub struct Table { pub name: String, pub head: Vec<String>, pub rows: Vec<Vec<String>> }
pub struct Section { pub title: String, pub head: Vec<String>, pub rows: Vec<Vec<String>> }
pub struct FileItem { pub path: PathBuf, pub name: String, pub kind: Kind, pub size: u64, pub modified: i64 }
pub enum Bytes { Memory(Vec<u8>), #[cfg(not(target_arch = "wasm32"))] Mapped(memmap2::Mmap) }
impl std::ops::Deref for Bytes { type Target = [u8]; fn deref(&self) -> &[u8] { match self { Bytes::Memory(b) => b, #[cfg(not(target_arch = "wasm32"))] Bytes::Mapped(m) => m } } }

pub enum Body {
    Folder(Vec<FileItem>),
    Image(Vec<Frame>),
    Text { text: Arc<String>, syntax: String },
    /// Formatted text, plus the plain source if the file has one.
    Rich { md: String, assets: Vec<(String, Vec<u8>)>, source: Option<(Arc<String>, String)> },
    Tables(Vec<Table>),
    Pdf(sys::pdf::Pdf),
    PdfLocked,
    Media { video: bool, cover: Option<RgbaImage> },
    Archive(archive::Archive),
    Font { data: Vec<u8>, sample: Vec<char> },
    Program { icon: Option<RgbaImage>, sections: Vec<Section> },
    Model(Arc<mesh::Mesh>),
    Database(Vec<(String, bool)>),
    Hex(Bytes),
}
pub struct Doc { pub path: PathBuf, pub kind: Kind, pub body: Body, pub info: Vec<(String, String)>, pub notice: Option<String> }

/// How the user wants to see a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode { #[default] Auto, Text, Hex }

/// A 32-bit program gets 2 to 4 GB of memory, and ends when it asks for more.
pub const SMALL: bool = cfg!(all(target_pointer_width = "32", not(target_arch = "wasm32")));
/// The largest file read whole, and the most pixels of a picture.
pub const MAX_FILE: u64 = if SMALL { 256 << 20 } else { 1 << 30 };
const MAX_PIXELS: u64 = if SMALL { 64_000_000 } else { u64::MAX };
/// Fails if a picture of this size does not fit into memory.
pub fn fits(w: u32, h: u32) -> Result<(), String> { if w as u64 * h as u64 > MAX_PIXELS { Err(format!("the picture has {} megapixels, and the 32-bit version of HexaView shows up to {}", w as u64 * h as u64 / 1_000_000, MAX_PIXELS / 1_000_000)) } else { Ok(()) } }
const MAX_TEXT: u64 = 64 << 20;
pub const MAX_ROWS: usize = 500_000;

fn read(p: &Path) -> Result<Vec<u8>, String> {
    let n = fs::metadata(p).map_err(io)?.len();
    if n > MAX_FILE { return Err("the file is too large for this view".into()) }
    fs::read(p).map_err(io)
}
fn io(e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "The file no longer exists.".into(),
        std::io::ErrorKind::PermissionDenied => "You do not have permission to read this file.".into(),
        _ if e.raw_os_error() == Some(32) => "Another program is using this file.".into(),
        _ => e.to_string(),
    }
}

pub fn load(path: &Path, mode: Mode, password: &str) -> Result<Doc, String> {
    let meta = fs::metadata(path).map_err(io)?;
    let mut info = vec![];
    if let Ok(t) = meta.modified() { info.push(("Modified".into(), date(unix(t)))) }
    if let Ok(t) = meta.created() { info.push(("Created".into(), date(unix(t)))) }
    if meta.is_dir() {
        let v = list(path).map_err(io)?;
        info.insert(0, ("Items".into(), v.len().to_string()));
        return Ok(Doc { path: path.into(), kind: Kind::Folder, body: Body::Folder(v), info, notice: None });
    }
    info.insert(0, ("Size".into(), size_long(meta.len())));
    let mut head = vec![];
    File::open(path).map_err(io)?.take(8192).read_to_end(&mut head).map_err(io)?;
    let kind = detect(path, &head);
    let mut notice = None;
    let body = match mode {
        Mode::Hex => { cut(&mut notice, meta.len()); hex(path)? }
        Mode::Text => plain(path, &mut info, &mut notice)?,
        Mode::Auto => {
            // Decoders are third-party code fed with arbitrary files, so contain a crash.
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(path, kind, password, &mut info, &mut notice))).unwrap_or(Err("the decoder failed".into()));
            r.or_else(|e| {
                notice = Some(format!("Could not show this as {}: {}", kind.label(), e.trim_end_matches('.')));
                if looks_text(&head) { plain(path, &mut info, &mut None) } else { cut(&mut notice, meta.len()); hex(path) }
            })?
        }
    };
    Ok(Doc { path: path.into(), kind, body, info, notice })
}
/// How much of a file the hex view shows.
const MAX_HEX: u64 = if SMALL { 512 << 20 } else { u64::MAX >> 1 };
fn cut(notice: &mut Option<String>, len: u64) { if len > MAX_HEX && notice.is_none() { *notice = Some(format!("Large file: the 32-bit version of HexaView shows the first {}.", size(MAX_HEX))) } }
#[cfg(target_arch = "wasm32")]
fn hex(p: &Path) -> Result<Body, String> { Ok(Body::Hex(Bytes::Memory(read(p)?))) }
#[cfg(not(target_arch = "wasm32"))]
fn hex(p: &Path) -> Result<Body, String> {
    let f = File::open(p).map_err(io)?;
    let n = f.metadata().map_err(io)?.len();
    // Safety: the file is opened for reading only. If another program shortens it while it is
    // mapped, Windows refuses the change, so the mapping stays valid. Linux and macOS do not
    // refuse, and reading the lost part would end the program. So all but huge files are copied.
    if n == 0 || cfg!(unix) && n <= MAX_FILE / 2 { return Ok(Body::Hex(Bytes::Memory(fs::read(p).map_err(io)?))) }
    Ok(Body::Hex(Bytes::Mapped(unsafe { memmap2::MmapOptions::new().len(n.min(MAX_HEX) as usize).map(&f) }.map_err(io)?)))
}
fn source(p: &Path, info: &mut Vec<(String, String)>, notice: &mut Option<String>) -> Result<String, String> {
    let n = fs::metadata(p).map_err(io)?.len();
    let mut b = vec![];
    File::open(p).map_err(io)?.take(MAX_TEXT).read_to_end(&mut b).map_err(io)?;
    if n > MAX_TEXT {
        // Do not stop in the middle of a character.
        while b.last().is_some_and(|c| *c & 0xc0 == 0x80) { b.pop(); }
        if b.last().is_some_and(|c| *c >= 0xc0) { b.pop(); }
        *notice = Some(format!("Large file: showing the first {}. Use the hex view for the rest.", size(MAX_TEXT)));
    }
    let (s, enc) = decode(&b);
    info.push(("Encoding".into(), enc.into()));
    info.push(("Line ends".into(), if s.contains("\r\n") { "CRLF (Windows)" } else { "LF (Unix)" }.into()));
    info.push(("Lines".into(), group(s.lines().count() as u64)));
    info.push(("Words".into(), group(s.split_whitespace().count() as u64)));
    Ok(s)
}
fn plain(p: &Path, info: &mut Vec<(String, String)>, notice: &mut Option<String>) -> Result<Body, String> {
    let s = source(p, info, notice)?;
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    Ok(Body::Text { text: Arc::new(s), syntax: if ext(p).is_empty() { name } else { ext(p) } })
}

fn body(p: &Path, kind: Kind, password: &str, info: &mut Vec<(String, String)>, notice: &mut Option<String>) -> Result<Body, String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    Ok(match kind {
        Kind::Folder | Kind::Binary => { cut(notice, fs::metadata(p).map_err(io)?.len()); hex(p)? }
        Kind::Image => { let f = picture(p, info, notice)?; Body::Image(f) }
        Kind::Psd => { let img = psd(&read(p)?)?; dims(info, img.width(), img.height()); Body::Image(vec![Frame { img, ms: 0 }]) }
        Kind::Svg => {
            let img = svg(&read(p)?, info)?;
            Body::Image(vec![Frame { img, ms: 0 }])
        }
        Kind::Text => plain(p, info, notice)?,
        Kind::Markdown => { let s = source(p, info, notice)?; Body::Rich { assets: local_pictures(&s, p), md: s.clone(), source: Some((Arc::new(s), "md".into())) } }
        Kind::Html => { let s = source(p, info, notice)?; Body::Rich { md: office::html(&s, &mut |_| None), assets: vec![], source: Some((Arc::new(s), "html".into())) } }
        Kind::Csv => {
            let s = source(p, info, notice)?;
            let (mut rows, delim, cut) = csv(&s, if ext(p) == "csv" { None } else { Some('\t') });
            if cut { *notice = Some(format!("Showing the first {} rows.", group(MAX_ROWS as u64))) }
            info.push(("Separator".into(), match delim { '\t' => "Tab".into(), c => c.to_string() }));
            let head = if rows.is_empty() { vec![] } else { rows.remove(0) };
            info.push(("Rows".into(), group(rows.len() as u64)));
            Body::Tables(vec![Table { name: String::new(), head, rows }])
        }
        Kind::Sheet => {
            use calamine::Reader;
            // Sheets are packed well: a small file can need a lot of memory.
            if SMALL && office::largest_part(p) > 128 << 20 { return Err("the workbook is too large for the 32-bit version of HexaView".into()) }
            let mut w = calamine::open_workbook_auto(p).map_err(|x| e(&x))?;
            let mut v = vec![];
            for name in w.sheet_names() {
                let Ok(r) = w.worksheet_range(&name) else { continue };
                let (top, left) = r.start().unwrap_or((0, 0));
                let rows: Vec<Vec<String>> = std::iter::repeat_n(vec![], top as usize).chain(r.rows().map(|row| std::iter::repeat_n(String::new(), left as usize).chain(row.iter().map(cell)).collect())).take(MAX_ROWS).collect();
                let cols = if r.is_empty() { 0 } else { left as usize + r.width() };
                v.push(Table { name, head: (0..cols).map(column).collect(), rows });
            }
            if v.is_empty() { return Err("the workbook has no readable sheets".into()) }
            info.push(("Sheets".into(), v.len().to_string()));
            Body::Tables(v)
        }
        Kind::Document => {
            let r = match ext(p).as_str() { "docx" | "docm" | "dotx" => office::docx(p)?, "pptx" | "pptm" | "ppsx" => office::pptx(p)?, "epub" => office::epub(p)?, _ => office::odf(p)? };
            info.push(("Words".into(), group(r.md.split_whitespace().filter(|w| w.contains(char::is_alphanumeric)).count() as u64)));
            info.push(("Pictures".into(), r.assets.len().to_string()));
            Body::Rich { md: r.md, assets: r.assets, source: None }
        }
        Kind::Pdf => match sys::pdf::open(p, password) {
            Ok(d) => { info.push(("Pages".into(), d.sizes.len().to_string())); if let Some(s) = d.sizes.first() { info.push(("Page size".into(), format!("{:.0} × {:.0} mm", s[0] / 96.0 * 25.4, s[1] / 96.0 * 25.4))) } Body::Pdf(d) }
            Err(sys::pdf::OpenError::Password) => { if !password.is_empty() { *notice = Some("That password is not correct.".into()) } Body::PdfLocked }
            Err(sys::pdf::OpenError::Other(s)) => return Err(s),
        },
        Kind::Audio | Kind::Video => {
            info.extend(crate::media::tags(p));
            Body::Media { video: kind == Kind::Video, cover: if kind == Kind::Audio { sys::shell_image(p, 512, sys::Want::Thumbnail) } else { None } }
        }
        Kind::Archive => {
            let a = archive::open(p)?;
            info.push(("Files".into(), group(a.entries.iter().filter(|e| !e.dir).count() as u64)));
            info.push(("Unpacked size".into(), size(a.entries.iter().map(|e| e.size).sum())));
            Body::Archive(a)
        }
        Kind::Font => {
            let data = read(p)?;
            let f = ttf_parser::Face::parse(&data, 0).map_err(|x| e(&x))?;
            for (id, label) in [(16, "Family"), (1, "Family"), (17, "Style"), (2, "Style"), (5, "Version"), (9, "Designer"), (8, "Maker"), (0, "Copyright"), (13, "License")] {
                if info.iter().any(|i| i.0 == label) { continue }
                if let Some(s) = f.names().into_iter().find(|n| n.name_id == id && n.is_unicode()).and_then(|n| n.to_string()) { info.push((label.into(), s)) }
            }
            info.push(("Glyphs".into(), group(f.number_of_glyphs() as u64)));
            if f.is_variable() { info.push(("Variable".into(), "Yes".into())) }
            let mut sample = vec![];
            for t in f.tables().cmap.into_iter().flat_map(|c| c.subtables).filter(|t| t.is_unicode()) { t.codepoints(|c| if let Some(c) = char::from_u32(c) && !c.is_control() && !c.is_whitespace() { sample.push(c) }) }
            sample.sort();
            sample.dedup();
            Body::Font { sample, data }
        }
        Kind::Program => program(p, info)?,
        Kind::Model => {
            let b = read(p)?;
            let m = if ext(p) == "obj" { mesh::obj(&b)? } else { mesh::stl(&b)? };
            let s = m.size();
            info.push(("Triangles".into(), group(m.tris.len() as u64)));
            info.push(("Dimensions".into(), format!("{} × {} × {}", num(s[0] as f64), num(s[1] as f64), num(s[2] as f64))));
            info.push(("Surface area".into(), num(m.area())));
            info.push(("Volume (if closed)".into(), num(m.volume())));
            Body::Model(Arc::new(m))
        }
        Kind::Database => {
            let c = db(p)?;
            let mut q = c.prepare("SELECT name, type = 'view' FROM sqlite_master WHERE type IN ('table','view') ORDER BY 2, 1").map_err(|x| e(&x))?;
            let v = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|x| e(&x))?.collect::<Result<Vec<(String, bool)>, _>>().map_err(|x| e(&x))?;
            info.push(("Tables".into(), v.iter().filter(|t| !t.1).count().to_string()));
            Body::Database(v)
        }
    })
}

// ---------------------------------------------------------------- pictures
fn dims(info: &mut Vec<(String, String)>, w: u32, h: u32) { info.push(("Dimensions".into(), format!("{w} × {h} ({:.1} MP)", w as f64 * h as f64 / 1e6))) }
fn picture(p: &Path, info: &mut Vec<(String, String)>, notice: &mut Option<String>) -> Result<Vec<Frame>, String> {
    let e = ext(p);
    if needs_system(p) { let img = sys::wic_decode(p)?; dims(info, img.width(), img.height()); exif(p, info); return Ok(vec![Frame { img, ms: 0 }]) }
    let b = read(p)?;
    let r = ImageReader::new(Cursor::new(&b)).with_guessed_format().map_err(io)?;
    let format = r.format().or(ImageFormat::from_extension(&e));
    let mut frames = match format { Some(f) => animation(&b, f), None => None }.unwrap_or_default();
    if frames.len() < 2 {
        let img = (|| {
            let f = format.ok_or("unknown picture format")?;
            let mut r = ImageReader::with_format(Cursor::new(&b), f);
            let mut l = image::Limits::default();
            l.max_alloc = Some(4 << 30);
            r.limits(l);
            let mut d = r.into_decoder().map_err(|e| e.to_string())?;
            let (w, h) = d.dimensions();
            fits(w, h)?;
            let o = d.orientation().map_err(|e| e.to_string())?;
            let mut i = DynamicImage::from_decoder(d).map_err(|e| e.to_string())?;
            i.apply_orientation(o);
            Ok::<_, String>(if matches!(f, ImageFormat::OpenExr | ImageFormat::Hdr) { tone(i) } else { i.into_rgba8() })
        })();
        frames = vec![Frame { img: match img { Ok(i) => i, Err(why) => { let i = sys::wic_decode(p).map_err(|_| why)?; if format.is_some_and(|f| f.reading_enabled()) { *notice = Some("This picture looks damaged. Showing what could be read.".into()) } i } }, ms: 0 }];
    }
    dims(info, frames[0].img.width(), frames[0].img.height());
    if frames.len() > 1 { info.push(("Animation".into(), format!("{} frames, {:.1} s", frames.len(), frames.iter().map(|f| f.ms).sum::<u32>() as f64 / 1e3))) }
    if let Some(f) = format { info.push(("Format".into(), format!("{f:?}"))) }
    exif(p, info);
    Ok(frames)
}
fn animation(b: &[u8], f: ImageFormat) -> Option<Vec<Frame>> {
    let c = Cursor::new(b);
    let it = match f {
        ImageFormat::Gif => image::codecs::gif::GifDecoder::new(c).ok()?.into_frames(),
        ImageFormat::WebP => { let d = image::codecs::webp::WebPDecoder::new(c).ok()?; if !d.has_animation() { return None } d.into_frames() }
        ImageFormat::Png => { let d = image::codecs::png::PngDecoder::new(c).ok()?; if !d.is_apng().ok()? { return None } d.apng().ok()?.into_frames() }
        _ => return None,
    };
    let (mut v, mut mem) = (vec![], 0usize);
    for f in it {
        let Ok(f) = f else { break };
        let (n, d) = f.delay().numer_denom_ms();
        let ms = n / d.max(1);
        let img = f.into_buffer();
        mem += img.len();
        // Browsers also slow down frames that claim to last no time.
        v.push(Frame { img, ms: if ms < 20 { 100 } else { ms } });
        if mem as u64 > MAX_FILE { break }
    }
    Some(v)
}
/// Linear light to screen values.
fn tone(i: DynamicImage) -> RgbaImage {
    let f = i.into_rgba32f();
    let g = |v: f32| { let v = v.clamp(0.0, 1.0); ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 + 0.5) as u8 };
    RgbaImage::from_fn(f.width(), f.height(), |x, y| { let p = f.get_pixel(x, y).0; image::Rgba([g(p[0]), g(p[1]), g(p[2]), (p[3].clamp(0.0, 1.0) * 255.0) as u8]) })
}
fn exif(p: &Path, info: &mut Vec<(String, String)>) {
    use exif::{In, Tag};
    let Ok(f) = File::open(p) else { return };
    let Ok(x) = exif::Reader::new().read_from_container(&mut BufReader::new(f)) else { return };
    for (t, l) in [(Tag::Make, "Camera maker"), (Tag::Model, "Camera"), (Tag::LensModel, "Lens"), (Tag::DateTimeOriginal, "Taken"), (Tag::ExposureTime, "Exposure"), (Tag::FNumber, "Aperture"), (Tag::PhotographicSensitivity, "ISO"), (Tag::FocalLength, "Focal length"), (Tag::Flash, "Flash"), (Tag::Software, "Software"), (Tag::GPSLatitude, "Latitude"), (Tag::GPSLongitude, "Longitude")] {
        if let Some(f) = x.get_field(t, In::PRIMARY) { let s = f.display_value().with_unit(&x).to_string(); let s = s.trim_matches('"').trim(); if !s.is_empty() { info.push((l.into(), s.into())) } }
    }
}
fn svg(b: &[u8], info: &mut Vec<(String, String)>) -> Result<RgbaImage, String> {
    use resvg::{tiny_skia, usvg};
    #[cfg(not(target_arch = "wasm32"))]
    let fonts = usvg::FontdbResolver::system();
    // A page cannot read the fonts of the computer, so all text gets the one of the interface.
    #[cfg(target_arch = "wasm32")]
    let fonts = usvg::FontdbResolver::new(|| {
        let mut db = usvg::fontdb::Database::new();
        for f in eframe::egui::FontDefinitions::default().font_data.values() { db.load_font_data(f.font.as_ref().as_ref().to_vec()) }
        for set in [usvg::fontdb::Database::set_serif_family, usvg::fontdb::Database::set_sans_serif_family, usvg::fontdb::Database::set_cursive_family, usvg::fontdb::Database::set_fantasy_family] { set(&mut db, "Ubuntu") }
        db.set_monospace_family("Hack");
        db
    });
    let mut res = usvg::Resolvers { font: &fonts, ..Default::default() };
    // Drawings may not pull in other files.
    res.image_href.resolve_string = Box::new(|_, _, _| None);
    let t = usvg::Tree::from_data(b, &usvg::Options::default(), &res).map_err(|e| e.to_string())?;
    let (w, h) = (t.size().width(), t.size().height());
    info.push(("Dimensions".into(), format!("{} × {}", num(w as f64), num(h as f64))));
    // Large enough to stay sharp when zoomed in.
    let k = (2400.0 / w.max(h)).max(1.0).min(if SMALL { 4096.0 } else { 8192.0 } / w.max(h));
    let mut px = tiny_skia::Pixmap::new(((w * k).ceil() as u32).max(1), ((h * k).ceil() as u32).max(1)).ok_or("the drawing is empty")?;
    resvg::render(&t, tiny_skia::Transform::from_scale(k, k), &mut px.as_mut());
    let (w, h) = (px.width(), px.height());
    RgbaImage::from_raw(w, h, px.pixels().iter().flat_map(|c| { let c = c.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect()).ok_or("the drawing is empty".into())
}
/// The flattened picture stored in a PSD file.
fn psd(b: &[u8]) -> Result<RgbaImage, String> {
    let cut = "the file is cut short";
    let u16at = |i: usize| b.get(i..i + 2).map(|v| u16::from_be_bytes(v.try_into().unwrap()) as usize).ok_or(cut);
    let u32at = |i: usize| b.get(i..i + 4).map(|v| u32::from_be_bytes(v.try_into().unwrap()) as usize).ok_or(cut);
    if !b.starts_with(b"8BPS") { return Err("not a Photoshop file".into()) }
    let big = u16at(4)? == 2;
    let (ch, h, w, depth, mode) = (u16at(12)?, u32at(14)?, u32at(18)?, u16at(22)?, u16at(24)?);
    if !matches!(depth, 8 | 16) || !matches!(mode, 1 | 3 | 4) { return Err("this colour mode is not supported".into()) }
    if w == 0 || h == 0 || w > 60000 || h > 60000 || w * h > 1 << 29 { return Err("unusable dimensions".into()) }
    fits(w as u32, h as u32)?;
    let mut i = 26;
    i += 4 + u32at(i)?;
    i += 4 + u32at(i)?;
    i += if big { 8 + usize::try_from((u32at(i)? as u64) << 32 | u32at(i + 4)? as u64).map_err(|_| cut)? } else { 4 + u32at(i)? };
    let (packed, bps) = (u16at(i)?, depth / 8);
    i += 2;
    let use_ch = ch.min(if mode == 4 { 4 } else if mode == 1 { 2 } else { 4 });
    let row = w * bps;
    let mut planes = vec![vec![0u8; row * h]; use_ch];
    match packed {
        0 => for p in &mut planes { p.copy_from_slice(b.get(i..i + row * h).ok_or(cut)?); i += row * h },
        1 => {
            let n = if big { 4 } else { 2 };
            let mut at = i + ch * h * n;
            for c in 0..use_ch { for y in 0..h {
                let k = i + (c * h + y) * n;
                let len = if big { u32at(k)? } else { u16at(k)? };
                let src = b.get(at..at + len).ok_or(cut)?;
                at += len;
                let dst = &mut planes[c][y * row..(y + 1) * row];
                let (mut s, mut d) = (0, 0);
                while s < src.len() && d < row {
                    let t = src[s] as i8;
                    s += 1;
                    if t >= 0 { let m = (t as usize + 1).min(row - d).min(src.len() - s); dst[d..d + m].copy_from_slice(&src[s..s + m]); s += m; d += m }
                    else if t != -128 && s < src.len() { let m = (1 - t as isize) as usize; let m = m.min(row - d); dst[d..d + m].fill(src[s]); s += 1; d += m }
                }
            } }
        }
        _ => return Err("this compression is not supported".into()),
    }
    let get = |c: usize, k: usize| planes.get(c).map_or(255, |p| p[k * bps]);
    Ok(RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let k = y as usize * w + x as usize;
        image::Rgba(match mode {
            1 => { let g = get(0, k); [g, g, g, get(1, k)] }
            4 => { let f = |c| (get(c, k) as u32 * get(3, k) as u32 / 255) as u8; [f(0), f(1), f(2), 255] }
            _ => [get(0, k), get(1, k), get(2, k), get(3, k)],
        })
    }))
}
/// Pictures that a Markdown file shows from its own folder: as written, and where they are.
pub fn picture_paths(md: &str, p: &Path) -> Vec<(String, PathBuf)> {
    let Some(dir) = p.parent() else { return vec![] };
    let mut v: Vec<(String, PathBuf)> = vec![];
    for e in pulldown_cmark::Parser::new(md) {
        let pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { dest_url, .. }) = e else { continue };
        let rel = office::percent(&dest_url);
        if rel.contains(':') || rel.starts_with(['/', '\\']) || v.iter().any(|a| a.0 == *dest_url) { continue }
        v.push((dest_url.to_string(), dir.join(rel.strip_prefix("./").unwrap_or(&rel))));
    }
    v
}
/// Never touches the network.
fn local_pictures(md: &str, p: &Path) -> Vec<(String, Vec<u8>)> {
    picture_paths(md, p).into_iter().filter(|(_, f)| fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() < 64 << 20)).filter_map(|(n, f)| Some((n, fs::read(f).ok()?))).collect()
}

// ---------------------------------------------------------------- tables
fn cell(c: &calamine::Data) -> String {
    use calamine::Data as D;
    match c {
        D::Empty => String::new(),
        D::Float(f) => num(*f),
        D::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        // Excel counts days from 1899-12-30.
        D::DateTime(d) if !d.is_duration() => { let v = d.as_f64(); let s = utc(((v - 25569.0) * 86400.0).round() as i64); if v < 1.0 { s[11..].into() } else if v.fract() == 0.0 { s[..10].into() } else { s } }
        D::DateTime(d) => { let s = (d.as_f64() * 86400.0).round() as i64; format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
        x => x.to_string(),
    }
}
pub fn column(mut i: usize) -> String {
    let mut s = String::new();
    loop { s.insert(0, (b'A' + (i % 26) as u8) as char); if i < 26 { return s } i = i / 26 - 1 }
}
/// Returns the rows, the separator, and whether rows were left out.
pub fn csv(s: &str, delim: Option<char>) -> (Vec<Vec<String>>, char, bool) {
    let first = s.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let d = delim.unwrap_or_else(|| {
        let mut quoted = false;
        let mut n = [0; 4];
        for c in first.chars() { if c == '"' { quoted = !quoted } else if !quoted && let Some(i) = [',', ';', '\t', '|'].iter().position(|x| *x == c) { n[i] += 1 } }
        let best = (0..4).rev().max_by_key(|i| n[*i]).unwrap();
        [',', ';', '\t', '|'][best]
    });
    let (mut rows, mut row, mut f, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if quoted { if c != '"' { f.push(c) } else if it.peek() == Some(&'"') { f.push('"'); it.next(); } else { quoted = false } continue }
        if c == '"' && f.is_empty() { quoted = true }
        else if c == d { row.push(std::mem::take(&mut f)) }
        else if c == '\n' || c == '\r' {
            if c == '\r' && it.peek() == Some(&'\n') { it.next(); }
            if row.is_empty() && f.is_empty() { continue }
            row.push(std::mem::take(&mut f));
            rows.push(std::mem::take(&mut row));
            if rows.len() > MAX_ROWS { return (rows, d, true) }
        } else { f.push(c) }
    }
    if !row.is_empty() || !f.is_empty() { row.push(f); rows.push(row) }
    (rows, d, false)
}
#[cfg(target_arch = "wasm32")]
fn db(p: &Path) -> Result<rusqlite::Connection, String> {
    let mut b = read(p)?;
    // The write-ahead log is a file of its own, which a page does not have. This opens the rest.
    for v in b.iter_mut().skip(18).take(2) { *v = 1 }
    let mut c = rusqlite::Connection::open_in_memory().map_err(|e| e.to_string())?;
    c.deserialize_read_exact("main", &b[..], b.len(), true).map_err(|e| e.to_string())?;
    Ok(c)
}
#[cfg(not(target_arch = "wasm32"))]
fn db(p: &Path) -> Result<rusqlite::Connection, String> {
    use rusqlite::{Connection, OpenFlags};
    let mut wal = p.as_os_str().to_owned();
    wal.push("-wal");
    // "immutable" keeps SQLite from creating helper files next to a database at rest.
    let still = !Path::new(&wal).exists();
    let mut uri = String::from("file:///");
    for b in p.to_string_lossy().replace('\\', "/").trim_start_matches('/').bytes() { if b.is_ascii_alphanumeric() || b"/:._-".contains(&b) { uri.push(b as char) } else { uri += &format!("%{b:02X}") } }
    if p.to_string_lossy().starts_with("\\\\") { uri.insert_str(8, "//") }
    uri += if still { "?mode=ro&immutable=1" } else { "?mode=ro" };
    Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI).map_err(|e| e.to_string())
}
/// One page of a table, and the number of rows in it.
pub fn db_page(p: &Path, table: &str, offset: usize, limit: usize) -> Result<(Table, u64), String> {
    use rusqlite::types::ValueRef as V;
    let c = db(p)?;
    let t = format!("\"{}\"", table.replace('"', "\"\""));
    let total: i64 = c.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let mut q = c.prepare(&format!("SELECT * FROM {t} LIMIT {limit} OFFSET {offset}")).map_err(|e| e.to_string())?;
    let head: Vec<String> = q.column_names().map(|s| s.to_string()).collect();
    let n = head.len();
    let rows = q.query_map([], |r| (0..n).map(|i| Ok(match r.get_ref(i)? { V::Null => "NULL".into(), V::Integer(i) => i.to_string(), V::Real(f) => f.to_string(), V::Text(t) => String::from_utf8_lossy(t).into_owned(), V::Blob(b) => format!("[{}]", size(b.len() as u64)) })).collect()).map_err(|e| e.to_string())?.collect::<Result<Vec<Vec<String>>, _>>().map_err(|e| e.to_string())?;
    Ok((Table { name: table.into(), head, rows }, total as u64))
}

// ---------------------------------------------------------------- programs
fn program(p: &Path, info: &mut Vec<(String, String)>) -> Result<Body, String> {
    use goblin::pe::{PE, options::ParseOptions};
    let Body::Hex(b) = hex(p)? else { unreachable!() };
    if !b.starts_with(b"MZ") { return unix_program(&b, info) }
    let pe = PE::parse(&b).or_else(|_| PE::parse_with_opts(&b, &{ let mut o = ParseOptions::default(); o.parse_attribute_certificates = false; o })).map_err(|e| e.to_string())?;
    let mut add = |k: &str, v: String| if !v.trim().is_empty() { info.push((k.into(), v.trim().into())) };
    if let Some(v) = pe.resource_data.as_ref().and_then(|r| r.version_info.as_ref()) {
        let s = &v.string_info;
        for (k, x) in [("Description", s.file_description()), ("Product", s.product_name()), ("Version", s.file_version()), ("Company", s.company_name()), ("Copyright", s.legal_copyright()), ("Original name", s.original_filename())] { add(k, x.unwrap_or_default()) }
    }
    let c = &pe.header.coff_header;
    add("Processor", match c.machine { 0x8664 => "x64 (64-bit)".into(), 0x14c => "x86 (32-bit)".into(), 0xaa64 => "ARM64".into(), 0x1c4 => "ARM (32-bit)".into(), m => format!("0x{m:04x}") });
    add("Type", if pe.is_lib { "Library (DLL)" } else { "Program" }.into());
    if let Some(o) = &pe.header.optional_header {
        let w = &o.windows_fields;
        add("Runs as", match w.subsystem { 1 => "Driver", 2 => "Window", 3 => "Console", 10..=13 => "UEFI", _ => "Other" }.into());
        add("Needs Windows", format!("{}.{}", w.major_subsystem_version, w.minor_subsystem_version));
        let f = w.dll_characteristics;
        add("Protections", [(0x40, "ASLR"), (0x100, "DEP"), (0x4000, "CFG")].iter().filter(|x| f & x.0 != 0).map(|x| x.1).collect::<Vec<_>>().join(", "));
    }
    add(".NET", if pe.clr_data.is_some() { "Yes".into() } else { String::new() });
    add("Signature", if pe.certificates.is_empty() { "None in the file" } else { "Present (not verified)" }.into());
    add("Entry point", format!("0x{:x}", pe.entry));
    let sections = vec![
        Section { title: "Imports".into(), head: vec!["Library".into(), "Function".into()], rows: pe.imports.iter().map(|i| vec![i.dll.into(), i.name.to_string()]).collect() },
        Section { title: "Exports".into(), head: vec!["Function".into(), "Address".into()], rows: pe.exports.iter().map(|e| vec![e.name.unwrap_or("(by number)").into(), format!("0x{:x}", e.rva)]).collect() },
        Section { title: "Sections".into(), head: ["Name", "Address", "Size in memory", "Size in file", "Access", "Entropy"].map(String::from).into(), rows: pe.sections.iter().map(|s| {
            let f = s.characteristics;
            let from = s.pointer_to_raw_data as usize;
            let data = b.get(from..from.saturating_add(s.size_of_raw_data as usize)).unwrap_or(&[]);
            vec![s.name().unwrap_or("?").into(), format!("0x{:x}", s.virtual_address), size(s.virtual_size as u64), size(s.size_of_raw_data as u64), [(1u32 << 30, "read"), (1 << 31, "write"), (1 << 29, "run")].iter().filter(|x| f & x.0 != 0).map(|x| x.1).collect::<Vec<_>>().join(", "), format!("{:.2} / 8", entropy(data))]
        }).collect() },
    ];
    Ok(Body::Program { icon: sys::shell_image(p, 96, sys::Want::Icon), sections })
}
/// Programs of Linux and macOS.
fn unix_program(b: &[u8], info: &mut Vec<(String, String)>) -> Result<Body, String> {
    use goblin::{Object, elf::header as h, mach::{Mach, SingleArch, constants::cputype as c, header as m}};
    let mut add = |k: &str, v: String| info.push((k.into(), v));
    let (mut libs, mut imports, mut exports, mut parts) = (vec![], vec![], vec![], vec![]);
    let hex = |n: u64| format!("0x{n:x}");
    match Object::parse(b).map_err(|e| e.to_string())? {
        Object::Elf(e) => {
            add("Format", "ELF".into());
            add("Processor", match e.header.e_machine { h::EM_X86_64 => "x64 (64-bit)".into(), h::EM_386 => "x86 (32-bit)".into(), h::EM_AARCH64 => "ARM64".into(), h::EM_ARM => "ARM (32-bit)".into(), h::EM_RISCV => "RISC-V".into(), n => format!("0x{n:04x}") });
            add("Type", match e.header.e_type { h::ET_DYN if e.interpreter.is_none() => "Library", h::ET_DYN | h::ET_EXEC => "Program", h::ET_REL => "Object file", h::ET_CORE => "Core dump", _ => "Other" }.into());
            if let Some(i) = e.interpreter { add("Loader", i.into()) }
            if let Some(n) = e.soname { add("Library name", n.into()) }
            add("Entry point", hex(e.entry));
            libs.extend(e.libraries.iter().map(|l| vec![l.to_string()]));
            for s in e.dynsyms.iter() {
                let Some(n) = e.dynstrtab.get_at(s.st_name).filter(|n| !n.is_empty()) else { continue };
                if s.is_import() { imports.push(vec![n.into()]) } else if s.st_shndx != 0 && s.st_bind() != 0 { exports.push(vec![n.into(), hex(s.st_value)]) }
            }
            parts.extend(e.section_headers.iter().skip(1).map(|s| vec![e.shdr_strtab.get_at(s.sh_name).unwrap_or("?").into(), hex(s.sh_addr), size(s.sh_size)]));
        }
        Object::Mach(x) => {
            let cpu = |t: u32| match t { c::CPU_TYPE_ARM64 => "ARM64".to_string(), c::CPU_TYPE_X86_64 => "x64 (64-bit)".into(), c::CPU_TYPE_X86 => "x86 (32-bit)".into(), n => format!("0x{n:x}") };
            add("Format", "Mach-O".into());
            let o = match x {
                Mach::Binary(o) => { add("Processor", cpu(o.header.cputype())); o }
                Mach::Fat(f) => {
                    add("Processor", f.arches().map_err(|e| e.to_string())?.iter().map(|a| cpu(a.cputype())).collect::<Vec<_>>().join(", "));
                    match f.get(0).map_err(|e| e.to_string())? { SingleArch::MachO(o) => o, _ => return Err("an archive of object files".into()) }
                }
            };
            add("Type", match o.header.filetype { m::MH_EXECUTE => "Program", m::MH_DYLIB => "Library", m::MH_BUNDLE => "Plug-in", m::MH_OBJECT => "Object file", _ => "Other" }.into());
            add("Entry point", hex(o.entry));
            libs.extend(o.libs.iter().filter(|l| **l != "self").map(|l| vec![l.to_string()]));
            imports.extend(o.imports().unwrap_or_default().iter().map(|i| vec![i.name.to_string()]));
            exports.extend(o.exports().unwrap_or_default().iter().map(|e| vec![e.name.clone(), hex(e.offset)]));
            for s in o.segments.sections().flatten().flatten() { parts.push(vec![format!("{},{}", s.0.segname().unwrap_or("?"), s.0.name().unwrap_or("?")), hex(s.0.addr), size(s.0.size)]) }
        }
        _ => return Err("not a program".into()),
    }
    let table = |title: &str, head: &[&str], rows| Section { title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows };
    Ok(Body::Program { icon: None, sections: vec![table("Libraries", &["Library"], libs), table("Imports", &["Function"], imports), table("Exports", &["Function", "Address"], exports), table("Sections", &["Name", "Address", "Size"], parts)] })
}
fn entropy(b: &[u8]) -> f64 {
    let mut n = [0u32; 256];
    for x in b { n[*x as usize] += 1 }
    n.iter().filter(|c| **c > 0).map(|c| { let p = *c as f64 / b.len() as f64; -p * p.log2() }).sum()
}

// ---------------------------------------------------------------- folders and formatting
pub fn list(dir: &Path) -> std::io::Result<Vec<FileItem>> {
    let mut v: Vec<FileItem> = fs::read_dir(dir)?.flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        // Hidden or system files
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&m) & 6 != 0 { return None }
        #[cfg(not(windows))]
        if e.file_name().to_string_lossy().starts_with('.') { return None }
        let path = e.path();
        #[cfg(target_arch = "wasm32")]
        let dir = m.is_dir();
        #[cfg(not(target_arch = "wasm32"))]
        let dir = m.is_dir() || m.file_type().is_symlink() && path.is_dir();
        Some(FileItem { name: e.file_name().to_string_lossy().into(), kind: if dir { Kind::Folder } else { by_name(&path) }, size: m.len(), modified: m.modified().map_or(0, unix), path })
    }).collect();
    v.sort_by(|a, b| (a.kind != Kind::Folder).cmp(&(b.kind != Kind::Folder)).then_with(|| natural(&a.name, &b.name)));
    Ok(v)
}
/// Compares names the way Explorer does: "2" comes before "10".
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.chars().flat_map(char::to_lowercase).peekable(), b.chars().flat_map(char::to_lowercase).peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let take = |i: &mut dyn Iterator<Item = char>| i.collect::<String>().trim_start_matches('0').to_string();
                let m = take(&mut std::iter::from_fn(|| x.next_if(|c| c.is_ascii_digit())));
                let n = take(&mut std::iter::from_fn(|| y.next_if(|c| c.is_ascii_digit())));
                let o = m.len().cmp(&n.len()).then(m.cmp(&n));
                if o.is_ne() { return o }
            }
            (Some(p), Some(q)) => { if p != q { return p.cmp(&q) } x.next(); y.next(); }
            (None, None) => return a.cmp(b),
            (p, q) => return p.is_some().cmp(&q.is_some()),
        }
    }
}
pub fn unix(t: std::time::SystemTime) -> i64 { match t.duration_since(std::time::UNIX_EPOCH) { Ok(d) => d.as_secs() as i64, Err(e) => -(e.duration().as_secs() as i64) } }
/// Calendar date and time in UTC.
fn utc(t: i64) -> String {
    let (days, s) = (t.div_euclid(86400), t.rem_euclid(86400));
    // Days to civil date, after Howard Hinnant.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02} {:02}:{:02}", yoe + era * 400 + (m <= 2) as i64, s / 3600, s / 60 % 60)
}
/// Date and time in the time zone of this computer.
pub fn date(t: i64) -> String { utc(t + sys::utc_offset(t)) }
pub fn size(n: u64) -> String {
    if n < 1024 { return format!("{n} B") }
    let (mut v, mut u) = (n as f64 / 1024.0, 0);
    while v >= 999.5 && u < 4 { v /= 1024.0; u += 1 }
    format!("{v:.*} {}", if v < 10.0 { 2 } else if v < 100.0 { 1 } else { 0 }, ["KB", "MB", "GB", "TB", "PB"][u])
}
fn size_long(n: u64) -> String { if n < 1024 { size(n) } else { format!("{} ({} bytes)", size(n), group(n)) } }
pub fn group(n: u64) -> String {
    let s = n.to_string();
    s.char_indices().flat_map(|(i, c)| (i > 0 && (s.len() - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect()
}
pub fn num(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 { return format!("{v}") }
    if v.abs() >= 1e15 || v.abs() < 1e-6 { return format!("{v:e}") }
    let s = format!("{v:.*}", (11 - v.abs().log10().floor() as i32).clamp(0, 15) as usize);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_rules() {
        let (r, d, _) = csv("a;b\r\n\"x;\"\"1\"\"\ny\";2\n\n3;", None);
        assert_eq!(d, ';');
        assert_eq!(r, vec![vec!["a", "b"], vec!["x;\"1\"\ny", "2"], vec!["3", ""]]);
        assert_eq!(csv("plain\nlist", None).0.len(), 2);
    }
    #[test]
    fn formatting() {
        assert_eq!((group(1234567), group(12), column(0), column(27), column(702)), ("1,234,567".into(), "12".into(), "A".into(), "AB".into(), "AAA".into()));
        assert_eq!((num(0.1 + 0.2), num(3.0), num(-1.25), num(123456.789)), ("0.3".into(), "3".into(), "-1.25".into(), "123456.789".into()));
        assert_eq!((size(1023), size(1536), size(1 << 30)), ("1023 B".into(), "1.50 KB".into(), "1.00 GB".into()));
        assert_eq!((utc(0), utc(951782400), utc(-1)), ("1970-01-01 00:00".into(), "2000-02-29 00:00".into(), "1969-12-31 23:59".into()));
    }
    #[test]
    fn order() { let mut v = vec!["a10", "a2", "B1", "a02", "a"]; v.sort_by(|a, b| natural(a, b)); assert_eq!(v, ["a", "a02", "a2", "a10", "B1"]) }
    #[test]
    fn detection() {
        let d = |n: &str, h: &[u8]| detect(Path::new(n), h);
        assert_eq!(d("x.txt", b"%PDF-1.7"), Kind::Pdf);
        assert_eq!(d("x.docx", b"PK\x03\x04..."), Kind::Document);
        assert_eq!(d("x.bin", b"PK\x03\x04..."), Kind::Archive);
        assert_eq!(d("Makefile", b"all:\n\techo"), Kind::Text);
        assert_eq!(d("x.txt", b"\0\x01\x02\x03\x04"), Kind::Binary);
        assert_eq!(d("x.ts", b"let a = 1"), Kind::Text);
        assert_eq!(d("x.dat", b"\0\0\0\x18ftypmp42"), Kind::Video);
    }
    #[test]
    fn memory_limits() {
        assert!(fits(8000, 8000).is_ok());
        assert_eq!(fits(8000, 8001).is_err(), SMALL);
        // Must not overflow.
        assert_eq!(fits(u32::MAX, u32::MAX).is_err(), SMALL);
        let mut n = None;
        cut(&mut n, 3 << 30);
        assert_eq!(n.is_some(), SMALL);
    }
    #[test]
    fn encodings() {
        assert_eq!(decode(b"\xef\xbb\xbfh\xc3\xa9").0, "hé");
        assert_eq!(decode(b"caf\xe9 au lait"), ("café au lait".into(), "Windows-1252"));
        let u: Vec<u8> = "hello world, utf-16".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        assert_eq!(decode(&u).0, "hello world, utf-16");
    }
}
