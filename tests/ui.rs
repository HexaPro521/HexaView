//! Runs the real application off-screen against generated files of every kind.
//! Pictures of each view are left in target/tmp/shots.
use eframe::egui::{Key, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use hexaview::{app::App, doc::{self, Mode}, theme::keys, views::{Show, View}};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

type H = Harness<'static, App>;
fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("files").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn put(d: &Path, name: &str, b: impl AsRef<[u8]>) -> PathBuf { let p = d.join(name); std::fs::write(&p, b).unwrap(); p }
fn zip(d: &Path, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let p = d.join(name);
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    for (n, b) in files { z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(b).unwrap() }
    z.finish().unwrap();
    p
}
fn png(w: u32, h: u32) -> Vec<u8> {
    let i = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x * 255 / w) as u8, (y * 255 / h) as u8, 140, if x > w / 2 && y > h / 2 { 120 } else { 255 }]));
    let mut b = std::io::Cursor::new(vec![]);
    i.write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}
fn app(p: Option<PathBuf>) -> H {
    let mut h = Harness::builder().with_size(vec2(1200.0, 780.0)).with_max_steps(400).build_eframe(move |cc| { let mut a = App::new(&cc.egui_ctx, None, None); a.set.volume = 0.0; if let Some(p) = p { a.open(&cc.egui_ctx, &p) } a });
    wait(&mut h, |a| !a.is_loading());
    h.run_steps(4);
    h
}
fn wait(h: &mut H, f: impl Fn(&App) -> bool) {
    let t = Instant::now();
    loop { h.step(); if f(h.state()) { return } assert!(t.elapsed() < Duration::from_secs(20), "timed out"); std::thread::sleep(Duration::from_millis(10)) }
}
fn settle(h: &mut H) { for _ in 0..25 { h.step(); std::thread::sleep(Duration::from_millis(16)) } }
fn open(h: &mut H, p: &Path) { let c = h.ctx.clone(); h.state_mut().open(&c, p); wait(h, |a| !a.is_loading()); h.run_steps(4) }
fn shot(h: &mut H, name: &str) {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shots");
    std::fs::create_dir_all(&d).unwrap();
    h.render().unwrap().save(d.join(format!("{name}.png"))).unwrap();
}
/// How many pixels are close to a colour. Proves that something was really drawn.
fn pixels(h: &mut H, c: [i32; 3], off: i32) -> usize { h.render().unwrap().pixels().filter(|p| (0..3).all(|i| (p.0[i] as i32 - c[i]).abs() <= off)).count() }
const PINK: [i32; 3] = [235, 20, 140];
fn view(h: &H) -> &View { let a = h.state(); assert!(a.error.is_none(), "{:?}", a.error); a.view.as_ref().unwrap() }
fn ok(h: &H) -> &Show { let v = view(h); assert_eq!(v.notice, None); &v.show }
fn detail(h: &H, k: &str) -> String { view(h).info.iter().find(|i| i.0 == k).unwrap_or_else(|| panic!("no {k}")).1.clone() }
fn md(p: &Path) -> String { match doc::load(p, Mode::Auto, "").unwrap() { doc::Doc { body: doc::Body::Rich { md, .. }, notice: None, .. } => md, d => panic!("{:?}", d.notice) } }
fn pdf(pages: usize) -> Vec<u8> {
    let mut o = b"%PDF-1.4\n".to_vec();
    let mut at = vec![];
    let mut add = |o: &mut Vec<u8>, s: String| { at.push(o.len()); let n = at.len(); o.extend(format!("{n} 0 obj\n{s}\nendobj\n").bytes()) };
    add(&mut o, "<</Type/Catalog/Pages 2 0 R>>".into());
    add(&mut o, format!("<</Type/Pages/Count {pages}/Kids[{}]>>", (0..pages).map(|i| format!("{} 0 R ", 4 + i * 2)).collect::<String>()));
    add(&mut o, "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into());
    for i in 0..pages {
        add(&mut o, format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents {} 0 R/Resources<</Font<</F 3 0 R>>>>>>", 5 + i * 2));
        let s = format!("BT /F 48 Tf 80 700 Td (Page {}) Tj ET 0.1 0.6 0.55 rg 80 400 200 120 re f", i + 1);
        add(&mut o, format!("<</Length {}>>stream\n{s}\nendstream", s.len()));
    }
    let x = o.len();
    o.extend(format!("xref\n0 {}\n0000000000 65535 f \n{}trailer<</Size {}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF", at.len() + 1, at.iter().map(|a| format!("{a:010} 00000 n \n")).collect::<String>(), at.len() + 1).bytes());
    o
}

#[test]
fn welcome_help_and_menu() {
    let mut h = app(None);
    h.get_by_label("Open file…");
    shot(&mut h, "welcome");
    h.key_press(Key::F1);
    h.run_steps(3);
    h.get_by_label("Shortcuts");
    shot(&mut h, "help");
    h.get_by_label("Close").click();
    h.run_steps(3);
    h.get_by_label("More").click();
    h.run_steps(3);
    h.get_by_label("Dark theme").click();
    h.run_steps(3);
    assert!(!h.state().set.dark);
    shot(&mut h, "light");
}
#[test]
fn pictures() {
    let d = dir("pictures");
    let p = put(&d, "a.png", png(900, 600));
    let mut h = app(Some(p.clone()));
    assert!(matches!(ok(&h), Show::Image(_)));
    assert!(detail(&h, "Dimensions").starts_with("900 × 600"));
    shot(&mut h, "picture");
    h.get_by_label("Rotate (R)").click();
    h.get_by_label("Zoom in (+)").click();
    h.run_steps(3);
    // Larger than one texture may be, so it is drawn in tiles.
    open(&mut h, &put(&d, "big.png", png(9000, 700)));
    h.get_by_label("100%").click();
    h.run_steps(3);
    shot(&mut h, "tiles");
    open(&mut h, &put(&d, "v.svg", r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" rx="20" fill="#2a9"/><text x="30" y="60" font-size="30" font-family="Arial" fill="white">Hello</text></svg>"##));
    assert!(matches!(ok(&h), Show::Image(_)));
    shot(&mut h, "svg");
    let mut g = vec![];
    { let mut e = image::codecs::gif::GifEncoder::new(&mut g); for c in [0u8, 120, 240] { e.encode_frame(image::Frame::from_parts(image::RgbaImage::from_pixel(60, 40, image::Rgba([c, 90, 90, 255])), 0, 0, image::Delay::from_numer_denom_ms(50, 1))).unwrap() } }
    open(&mut h, &put(&d, "anim.gif", g));
    assert!(detail(&h, "Animation").starts_with("3 frames"));
    settle(&mut h);
    // PSD: header, three empty sections, raw planes.
    let mut b = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x02\0\0\0\x03\0\x08\0\x03".to_vec();
    b.extend([0; 14]);
    b.extend([[10u8; 6], [20; 6], [30; 6]].concat());
    match doc::load(&put(&d, "p.psd", b), Mode::Auto, "").unwrap().body { doc::Body::Image(f) => { assert_eq!(f[0].img.dimensions(), (3, 2)); assert_eq!(f[0].img.get_pixel(2, 1).0, [10, 20, 30, 255]) } _ => panic!() }
    // A damaged picture is reported and still shown as bytes.
    open(&mut h, &put(&d, "broken.png", &png(50, 50)[..60]));
    assert!(view(&h).notice.is_some());
    open(&mut h, &put(&d, "noise.png", [0u8, 1, 2, 3].repeat(50)));
    assert!(view(&h).notice.is_some() && matches!(view(&h).show, Show::Hex(_)));
    shot(&mut h, "broken");
    let i = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 0, 0, 0]));
    hexaview::views::save_image(&i, &d.join("flat.jpg")).unwrap();
    assert!(image::open(d.join("flat.jpg")).unwrap().to_rgb8().get_pixel(4, 4).0.iter().all(|c| *c > 250));
}
#[test]
fn text_find_and_hex() {
    let d = dir("text");
    let code: String = (0..4000).map(|i| format!("fn item_{i}(x: u32) -> u32 {{ x + {i} }} // Needle{}\n", i % 1000)).collect();
    let p = put(&d, "code.rs", code);
    let mut h = app(Some(p));
    settle(&mut h);
    shot(&mut h, "code");
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run_steps(3);
    h.get_by_label("Find text").type_text("needle77\u{0}".trim_end_matches('\0'));
    h.run_steps(4);
    // needle77 and needle770-779, four times each
    assert_eq!(view(&h).found(), Some((1, 44)));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(view(&h).found(), Some((2, 44)));
    shot(&mut h, "find");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().find.is_none());
    h.key_press_modifiers(if cfg!(target_os = "macos") { Modifiers::COMMAND | Modifiers::SHIFT } else { Modifiers::COMMAND }, Key::H);
    h.step();
    wait(&mut h, |a| !a.is_loading());
    assert!(matches!(ok(&h), Show::Hex(_)));
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run_steps(3);
    h.get_by_label("Find text").type_text("item_3999");
    h.run_steps(2);
    h.key_press(Key::Enter);
    settle(&mut h);
    match ok(&h) { Show::Hex(x) => assert!(x.sel.1 - x.sel.0 == 8 && x.sel.0 > 100_000, "{:?} {}", x.sel, x.message), _ => panic!() }
    shot(&mut h, "hex");
    // Edge cases: nothing at all, one enormous line, a legacy encoding.
    open(&mut h, &put(&d, "empty.bin", b""));
    open(&mut h, &put(&d, "empty.txt", b""));
    open(&mut h, &put(&d, "line.json", format!("[{}1]", "123456789,".repeat(300_000))));
    assert!(matches!(ok(&h), Show::Text(_)));
    open(&mut h, &put(&d, "latin.txt", b"caf\xe9"));
    assert_eq!(detail(&h, "Encoding"), "Windows-1252");
}
#[test]
fn documents() {
    let d = dir("documents");
    put(&d, "pic.png", png(300, 120));
    let p = put(&d, "read me.md", "# Title\n\nSome **bold** text, `code` and a [link](other.md).\n\n![p](pic.png)\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n- [x] done\n");
    let mut h = app(Some(p));
    settle(&mut h);
    shot(&mut h, "markdown");
    assert!(pixels(&mut h, PINK, 20) > 200, "picture in Markdown");
    h.get_by_label("Source").click();
    h.run_steps(4);
    shot(&mut h, "markdown-source");
    let w = r#"xmlns:w="w" xmlns:r="r" xmlns:a="a""#;
    let docx = zip(&d, "letter.docx", &[
        ("word/document.xml", format!(r#"<w:document {w}><w:body><w:p><w:pPr><w:pStyle w:val="Titre1"/></w:pPr><w:r><w:t>Report</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Plain </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bo</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>ld *</w:t></w:r><w:hyperlink r:id="r2"><w:r><w:t>site</w:t></w:r></w:hyperlink></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="4"/></w:numPr></w:pPr><w:r><w:t>first</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:drawing><a:blip r:embed="r1"/></w:drawing></w:r></w:p></w:body></w:document>"#).as_bytes()),
        ("word/styles.xml", format!(r#"<w:styles {w}><w:style w:styleId="Titre1"><w:name w:val="heading 1"/></w:style></w:styles>"#).as_bytes()),
        ("word/numbering.xml", format!(r#"<w:numbering {w}><w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="4"><w:abstractNumId w:val="7"/></w:num></w:numbering>"#).as_bytes()),
        ("word/_rels/document.xml.rels", br#"<Relationships><Relationship Id="r1" Target="media/i.png"/><Relationship Id="r2" Target="https://example.com"/></Relationships>"#),
        ("word/media/i.png", &png(200, 100)),
    ]);
    let m = md(&docx);
    for s in ["# Report", "Plain **bold \\***[site](<https://example.com>)", "1. first", "| A | B |", "![picture](<word/media/i.png>)"] { assert!(m.contains(s), "{s} in {m}") }
    open(&mut h, &docx);
    settle(&mut h);
    shot(&mut h, "docx");
    assert!(pixels(&mut h, PINK, 20) > 100, "picture in Word");
    let pptx = zip(&d, "deck.pptx", &[
        ("ppt/presentation.xml", br#"<p xmlns:r="r"><sldIdLst><sldId id="256" r:id="rId9"/></sldIdLst></p>"#),
        ("ppt/_rels/presentation.xml.rels", br#"<Relationships><Relationship Id="rId9" Target="slides/slide1.xml"/></Relationships>"#),
        ("ppt/slides/slide1.xml", br#"<s><sp><ph type="title"/><p><r><t>Plan</t></r></p></sp><sp><p><r><t>One</t></r></p><p><pPr lvl="1"/><r><t>Two</t></r></p></sp></s>"#),
    ]);
    let m = md(&pptx);
    assert!(m.contains("## 1 · Plan") && m.contains("- One\n    - Two"), "{m}");
    let odt = zip(&d, "note.odt", &[("mimetype", b"x"), ("content.xml", br#"<o><body><text><h outline-level="2">Head</h><p>a<s c="2"/>b</p><list><list-item><p>x</p></list-item></list></text></body></o>"#)]);
    assert!(md(&odt).contains("## Head") && md(&odt).contains("a  b") && md(&odt).contains("- x"));
    let epub = zip(&d, "book.epub", &[
        ("META-INF/container.xml", br#"<c><rootfile full-path="OPS/b.opf"/></c>"#),
        ("OPS/b.opf", br#"<p><item id="c1" href="t/c%201.xhtml"/><itemref idref="c1"/></p>"#),
        ("OPS/t/c 1.xhtml", b"<html><head><title>x</title></head><body><h2>Chapter</h2><p>It was <i>dark</i>.</p><img src='../i.png'/></body></html>"), ("OPS/i.png", &png(9, 9)),
    ]);
    let m = md(&epub);
    assert!(m.contains("## Chapter") && m.contains("It was *dark*.") && m.contains("(<OPS/i.png>)"), "{m}");
    open(&mut h, &epub);
    open(&mut h, &put(&d, "page.html", "<h1>Page</h1><p>Text</p><script>bad()</script>"));
    assert!(matches!(ok(&h), Show::Rich(_)));
    // Not a real Word file: falls back to something readable instead of failing.
    open(&mut h, &put(&d, "fake.docx", "just text"));
    assert!(view(&h).notice.is_some() && matches!(view(&h).show, Show::Text(_)));
}
#[test]
fn tables_and_databases() {
    let d = dir("tables");
    let mut s = String::from("name,amount,note\n");
    for i in 0..5000 { s += &format!("item {i},{},\"a, b\"\n", (i * 7919) % 5000) }
    let mut h = app(Some(put(&d, "data.csv", s)));
    assert_eq!(detail(&h, "Rows"), "5,000");
    h.get_by_label("amount").click();
    h.run_steps(3);
    shot(&mut h, "csv");
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run_steps(3);
    h.get_by_label("Find text").type_text("item 499");
    h.run_steps(4);
    assert_eq!(view(&h).status(), "11 of 5,000 rows");
    let x = zip(&d, "book.xlsx", &[
        ("[Content_Types].xml", br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#),
        ("_rels/.rels", br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        ("xl/workbook.xml", br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Costs" sheetId="1" r:id="r1"/></sheets></workbook>"#),
        ("xl/_rels/workbook.xml.rels", br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#),
        ("xl/styles.xml", br#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#),
        ("xl/worksheets/sheet1.xml", br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="2"><c r="B2" t="inlineStr"><is><t>Rent</t></is></c><c r="C2"><v>0.30000000000000004</v></c><c r="D2" s="1"><v>45292</v></c></row></sheetData></worksheet>"#),
    ]);
    match doc::load(&x, Mode::Auto, "").unwrap() { doc::Doc { body: doc::Body::Tables(t), .. } => { assert_eq!(t[0].name, "Costs"); assert_eq!(t[0].rows, vec![vec![], vec!["".to_string(), "Rent".into(), "0.3".into(), "2024-01-01".into()]]); assert_eq!(t[0].head, ["A", "B", "C", "D"]) } d => panic!("{:?}", d.notice) }
    open(&mut h, &x);
    shot(&mut h, "xlsx");
    let p = d.join("my data #1.db");
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch("CREATE TABLE \"odd \"\"name\"(id INTEGER, t TEXT, b BLOB); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2500) INSERT INTO \"odd \"\"name\" SELECT i, 'row '||i, x'0102' FROM n;").unwrap();
    drop(c);
    open(&mut h, &p);
    assert!(matches!(ok(&h), Show::Database(_)));
    settle(&mut h);
    shot(&mut h, "database");
    let (t, n) = doc::db_page(&p, "odd \"name", 2499, 10).unwrap();
    assert_eq!((n, t.rows), (2500, vec![vec!["2500".to_string(), "row 2500".into(), "[2 B]".into()]]));
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3, "viewing left files behind");
}
#[test]
fn archives() {
    let d = dir("archives");
    let z = zip(&d, "a.zip", &[("docs/note [1].txt", b"hello from the archive"), ("../evil.txt", b"x"), ("pic.png", &png(40, 40))]);
    let mut h = app(Some(z.clone()));
    shot(&mut h, "archive");
    h.get_by_label("docs/note [1].txt").click();
    h.run_steps(3);
    h.get_by_label("View item").click();
    h.step();
    let t = Instant::now();
    while view(&h).path == z { h.step(); std::thread::sleep(Duration::from_millis(10)); assert!(t.elapsed() < Duration::from_secs(10)) }
    match ok(&h) { Show::Text(t) => assert_eq!(*t.text, "hello from the archive"), _ => panic!() }
    let temp = view(&h).path.clone();
    h.get_by_label(&keys("Back (Alt+Left)")).click();
    h.step();
    wait(&mut h, |a| !a.is_loading());
    assert_eq!(view(&h).path, z);
    drop(h);
    assert!(!temp.exists(), "temporary copy was left behind");
    let out = hexaview::archive::open(&z).unwrap().extract_all(&d).unwrap();
    assert!(out.ends_with("a") && out.join("docs/note [1].txt").exists() && !d.join("evil.txt").exists());
    assert!(hexaview::archive::open(&z).unwrap().extract_all(&d).unwrap().ends_with("a (2)"));
    // Formats handled by the system's bsdtar, and TAR itself.
    let tar = if cfg!(windows) { format!("{}\\System32\\tar.exe", std::env::var("SystemRoot").unwrap()) } else if cfg!(target_os = "macos") { "/usr/bin/tar".into() } else { "bsdtar".into() };
    for name in ["b.7z", "b.tar.gz", "b.tar", "b.tar.xz"] {
        assert!(Command::new(&tar).args(["-a", "-cf", name, "-C", "a", "docs", "pic.png"]).current_dir(&d).status().unwrap().success());
        let a = hexaview::archive::open(&d.join(name)).unwrap();
        let i = a.entries.iter().position(|e| e.name.ends_with("note [1].txt")).unwrap_or_else(|| panic!("{name}: {:?}", a.entries));
        assert_eq!(a.entries[i].size, 22);
        assert_eq!(std::fs::read(a.extract_one(i, &d.join("one")).unwrap()).unwrap(), b"hello from the archive", "{name}");
        assert!(a.extract_all(&d).unwrap().join("docs/note [1].txt").exists(), "{name}");
    }
}
#[test]
fn pdf_pages() {
    let d = dir("pdf");
    let p = put(&d, "a.pdf", pdf(30));
    // Opened on a thread that ends, as the application does.
    let q = p.clone();
    let Ok(doc) = std::thread::spawn(move || hexaview::sys::pdf::open(&q, "")).join().unwrap() else { panic!("cannot open") };
    let page = doc.render(0, 595).unwrap();
    assert_eq!(page.dimensions(), (595, 842));
    let c = page.get_pixel(150, 400).0;
    assert!(c[0].abs_diff(26) < 3 && c[1].abs_diff(153) < 3 && c[2].abs_diff(140) < 3, "{c:?}");
    let mut h = app(Some(p));
    assert!(matches!(ok(&h), Show::Pdf(_)));
    assert_eq!(detail(&h, "Pages"), "30");
    let t = Instant::now();
    while pixels(&mut h, [26, 153, 140], 3) < 5000 { h.step(); std::thread::sleep(Duration::from_millis(30)); if t.elapsed() > Duration::from_secs(10) { shot(&mut h, "pdf"); panic!("page never appeared") } }
    shot(&mut h, "pdf");
    h.key_press(Key::End);
    h.run_steps(3);
    assert!(view(&h).status().starts_with("Page 30 of 30"), "{}", view(&h).status());
    h.get_by_label(&keys("Zoom out (Ctrl -)")).click();
    h.run_steps(3);
    assert!(view(&h).status().contains("83%") && view(&h).status().starts_with("Page 30"), "{}", view(&h).status());
    settle(&mut h);
    open(&mut h, &put(&d, "bad.pdf", "%PDF-1.4 nothing here"));
    assert!(view(&h).notice.is_some());
}
#[test]
fn sound_and_video() {
    let d = dir("media");
    let mut w = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data".to_vec();
    w.extend(32000u32.to_le_bytes());
    w.extend([0; 32000]);
    let n = w.len() as u32 - 8;
    w[4..8].copy_from_slice(&n.to_le_bytes());
    let mut h = app(Some(put(&d, "a.wav", w)));
    settle(&mut h);
    match ok(&h) { Show::Media(m) => { let p = m.player().expect("no player"); assert_eq!(p.error(), None); assert!((p.duration() - 2.0).abs() < 0.1, "{}", p.duration()); assert!(p.position() > 0.0) } _ => panic!() }
    shot(&mut h, "audio");
    let v = d.join("v.mp4");
    let made = Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=30:duration=3", "-pix_fmt", "yuv420p"]).arg(&v).status();
    if !made.is_ok_and(|s| s.success()) { eprintln!("ffmpeg not available: video not tested"); return }
    open(&mut h, &v);
    wait(&mut h, |a| matches!(&a.view.as_ref().unwrap().show, Show::Media(m) if m.player().unwrap().video_size().0 > 0));
    settle(&mut h);
    match ok(&h) { Show::Media(m) => { let p = m.player().unwrap(); assert_eq!(p.error(), None); assert_eq!(p.video_size(), (640, 360)); assert!(p.position() > 0.0) } _ => panic!() }
    shot(&mut h, "video");
    // The test picture is colourful; a black frame would mean that nothing arrived.
    let i = h.render().unwrap();
    let c = i.get_pixel(i.width() / 2, i.height() / 3).0;
    assert!(c[..3].iter().any(|v| *v > 60), "{c:?}");
}
/// The player for Linux and macOS: sound and picture together, seek, speed, end, repeat.
#[test]
#[cfg(unix)]
fn playback() {
    let v = dir("playback").join("v.mkv");
    // The picture turns from red to blue after two seconds.
    let made = Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=red:size=320x180:rate=25:duration=2,format=yuv420p[a];color=blue:size=320x180:rate=25:duration=2,format=yuv420p[b];[a][b]concat", "-f", "lavfi", "-i", "sine=duration=4", "-shortest"]).arg(&v).status();
    if !made.is_ok_and(|s| s.success()) { assert!(std::env::var_os("CI").is_none(), "ffmpeg is needed here"); eprintln!("ffmpeg not available: not tested"); return }
    let p = hexaview::media::Player::open(&v, Default::default(), 0.0).unwrap();
    assert!((p.duration() - 4.0).abs() < 0.15 && p.video_size() == (320, 180) && !p.playing());
    let until = |what: &str, f: &mut dyn FnMut() -> bool| { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "{what}: at {}, {:?}", p.position(), p.error()); std::thread::sleep(Duration::from_millis(5)) } };
    let color = |i: usize| { let mut c = None; until("frame", &mut || { c = p.take_frame(); c.is_some() }); c.unwrap()[(160, 90)].to_array()[i] };
    assert!(color(0) > 200);
    assert_eq!(p.position(), 0.0);
    p.seek(3.0);
    assert!(color(2) > 200, "still the old picture after a seek");
    p.seek(1.0);
    p.toggle();
    let t = Instant::now();
    until("play", &mut || { p.take_frame(); p.position() > 2.0 });
    assert!(t.elapsed().as_secs_f64() > 0.8, "too fast: {:?}", t.elapsed());
    p.set_rate(2.0);
    let (t, from) = (Instant::now(), p.position());
    until("end", &mut || { p.take_frame(); !p.playing() });
    assert!((p.position() - p.duration()).abs() < 0.01 && t.elapsed().as_secs_f64() < (4.0 - from) * 0.85, "{:?}", t.elapsed());
    p.set_loop(true);
    p.seek(3.8);
    p.toggle();
    until("repeat", &mut || { p.take_frame(); p.position() < 1.0 && p.position() > 0.1 });
    assert!(p.playing() && p.error().is_none());
}
#[test]
fn fonts_programs_models() {
    let d = dir("other");
    let win = std::env::var("SystemRoot").unwrap_or_default();
    let (font, family) = if cfg!(windows) { (format!("{win}\\Fonts\\georgia.ttf"), "Georgia") } else if cfg!(target_os = "macos") { ("/System/Library/Fonts/Supplemental/Georgia.ttf".into(), "Georgia") } else { ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into(), "DejaVu Sans") };
    let f = d.join("sample.ttf");
    std::fs::copy(font, &f).unwrap();
    let mut h = app(Some(f));
    assert_eq!(detail(&h, "Family"), family);
    shot(&mut h, "font");
    open(&mut h, Path::new(&if cfg!(windows) { format!("{win}\\System32\\notepad.exe") } else { "/bin/ls".into() }));
    assert!(matches!(ok(&h), Show::Program(..)));
    assert!(detail(&h, "Processor").contains("64") && detail(&h, "Type") == "Program");
    shot(&mut h, "program");
    let cube = "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nv 0 0 2\nv 2 0 2\nv 2 2 2\nv 0 2 2\nf 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n";
    open(&mut h, &put(&d, "cube.obj", cube));
    assert_eq!((detail(&h, "Triangles"), detail(&h, "Volume (if closed)"), detail(&h, "Surface area")), ("12".into(), "8".into(), "24".into()));
    shot(&mut h, "model");
    h.get_by_label("Top").click();
    h.run_steps(3);
}
#[test]
fn folders_and_navigation() {
    let d = dir("folder");
    std::fs::create_dir(d.join("sub")).unwrap();
    for i in [10, 2, 1] { put(&d, &format!("file {i}.txt"), format!("{i}")); }
    put(&d, "photo.png", png(320, 200));
    let mut h = app(Some(d.clone()));
    assert_eq!(h.state().files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["sub", "file 1.txt", "file 2.txt", "file 10.txt", "photo.png"]);
    settle(&mut h);
    shot(&mut h, "folder");
    let c = h.ctx.clone();
    for want in ["file 1.txt", "file 2.txt", "file 10.txt", "photo.png", "file 1.txt"] {
        h.state_mut().go(&c, 1);
        wait(&mut h, |a| !a.is_loading());
        assert!(view(&h).path.ends_with(want));
    }
    h.key_press(Key::F4);
    h.run_steps(3);
    h.get_by_label("Compute SHA-256").click();
    settle(&mut h);
    h.get_by_label("6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b");
    shot(&mut h, "details");
    std::fs::remove_file(d.join("file 2.txt")).unwrap();
    h.state_mut().open(&c, &d.join("file 2.txt"));
    wait(&mut h, |a| !a.is_loading());
    assert!(h.state().error.is_some());
}
#[test]
fn locked_pdf() {
    let d = dir("locked");
    let p = put(&d, "check.pdf", include_bytes!("fixtures/locked.pdf"));
    let open = |w: &str| match hexaview::sys::pdf::open(&p, w) { Ok(d) => format!("{} page", d.sizes.len()), Err(hexaview::sys::pdf::OpenError::Password) => "locked".into(), Err(hexaview::sys::pdf::OpenError::Other(e)) => e };
    assert_eq!([open(""), open("wrong"), open("hexa")], ["locked", "locked", "1 page"]);
    let mut h = app(Some(put(&d, "locked.pdf", include_bytes!("fixtures/locked.pdf"))));
    assert!(matches!(ok(&h), Show::Locked(_)));
    shot(&mut h, "locked");
    for (word, opens) in [("wrong", false), ("hexa", true)] {
        h.get_by_label("Password").type_text(word);
        h.run_steps(3);
        h.get_by_label("Unlock").click();
        h.run_steps(3);
        wait(&mut h, |a| !a.is_loading());
        h.run_steps(3);
        assert_eq!((matches!(view(&h).show, Show::Pdf(_)), view(&h).notice.is_none()), (opens, opens), "{word}");
    }
    let t = Instant::now();
    while pixels(&mut h, [26, 153, 140], 3) < 5000 { h.step(); std::thread::sleep(Duration::from_millis(30)); assert!(t.elapsed() < Duration::from_secs(10), "page never appeared") }
}
#[test]
fn rar_archive() {
    // RAR 4 with one stored file.
    let crc = |b: &[u8]| { let mut c = flate2::Crc::new(); c.update(b); c.sum() };
    let (data, name) = (b"stored in a rar", b"docs\\r.txt");
    let block = |body: &[u8]| [&(crc(body) as u16).to_le_bytes()[..], body].concat();
    let mut f = vec![0x74, 0x00, 0x80];
    f.extend((32 + name.len() as u16).to_le_bytes());
    for v in [data.len() as u32, data.len() as u32] { f.extend(v.to_le_bytes()) }
    f.push(2);
    f.extend(crc(data).to_le_bytes());
    f.extend(0x5a21_6000u32.to_le_bytes());
    f.extend([20, 0x30]);
    f.extend((name.len() as u16).to_le_bytes());
    f.extend(0x20u32.to_le_bytes());
    f.extend(name);
    let all = [b"Rar!\x1a\x07\0".to_vec(), block(&[0x73, 0, 0, 13, 0, 0, 0, 0, 0, 0, 0]), block(&f), data.to_vec(), block(&[0x7b, 0, 0x40, 7, 0])].concat();
    let d = dir("rar");
    let a = hexaview::archive::open(&put(&d, "a.rar", all)).unwrap();
    assert_eq!((a.entries.len(), a.entries[0].size), (1, 15), "{:?}", a.entries);
    assert_eq!(std::fs::read(a.extract_one(0, &d.join("out")).unwrap()).unwrap(), data);
}
/// The Linux and macOS formats, on every system. Built by hand: headers and nothing else.
#[test]
fn foreign_programs() {
    let d = dir("foreign");
    let mut elf = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x02\0\x3e\0\x01\0\0\0".to_vec();
    elf.extend(0x401000u64.to_le_bytes());
    elf.extend([0; 20]);
    elf.extend([64, 0, 56, 0, 0, 0, 64, 0, 0, 0, 0, 0]);
    let h = app(Some(put(&d, "prog", elf)));
    assert!(matches!(ok(&h), Show::Program(..)));
    assert_eq!((detail(&h, "Processor"), detail(&h, "Type"), detail(&h, "Entry point")), ("x64 (64-bit)".into(), "Program".into(), "0x401000".into()));
    let mach: Vec<u8> = [0xfeedfacfu32, 0x0100000c, 0, 6, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    let h = app(Some(put(&d, "lib", mach)));
    assert_eq!((detail(&h, "Processor"), detail(&h, "Type")), ("ARM64".into(), "Library".into()));
}
/// These need codecs that are optional in Windows, so they only run on request.
#[test]
#[ignore]
fn system_codecs() {
    let d = dir("codecs");
    for (name, args) in [("a.avif", &["-c:v", "libaom-av1", "-still-picture", "1", "-pix_fmt", "yuv420p"][..]), ("a.jxl", &["-c:v", "libjxl"][..])] {
        let p = d.join(name);
        assert!(Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=c=0x1A998C:size=128x96", "-frames:v", "1"]).args(args).arg(&p).status().unwrap().success());
        match doc::load(&p, Mode::Auto, "").unwrap() {
            doc::Doc { body: doc::Body::Image(f), .. } => { let c = f[0].img.get_pixel(60, 40).0; eprintln!("{name}: {:?} {c:?}", f[0].img.dimensions()); assert!(c[0] < 45 && c[1].abs_diff(153) < 12) }
            x => eprintln!("{name}: NOT SHOWN {:?}", x.notice),
        }
    }
}
/// Uses a folder of its own instead of the one of the current user.
#[test]
#[cfg(target_os = "linux")]
fn open_with_entry() {
    let d = dir("menu");
    // Safety: no other test reads or writes this variable.
    unsafe { std::env::set_var("XDG_DATA_HOME", &d) }
    hexaview::sys::register(Path::new("/opt/some folder/hexaview"), &[]).unwrap();
    let f = d.join("applications/hexaview.desktop");
    let s = std::fs::read_to_string(&f).unwrap();
    assert!(s.contains("Exec=\"/opt/some folder/hexaview\" %f") && s.contains("application/pdf;"));
    if let Ok(o) = Command::new("desktop-file-validate").arg(&f).output() { assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout)) }
    assert!(d.join("icons/hicolor/128x128/apps/hexaview.png").exists());
    hexaview::sys::unregister().unwrap();
    assert!(!f.exists());
}
/// Adds and removes the "Open with" entry of the current user.
#[test]
#[ignore]
#[cfg(windows)]
fn open_with_entry() {
    let key = r"HKCU\Software\Classes\Applications\hexaview.exe";
    let query = || { let o = Command::new("reg").args(["query", key, "/s"]).output().unwrap(); (o.status.success(), String::from_utf8_lossy(&o.stdout).to_string()) };
    assert!(!query().0, "already registered: not touching it");
    hexaview::sys::register(Path::new(r"C:\Some Folder\hexaview.exe"), &doc::extensions()).unwrap();
    let (there, text) = query();
    hexaview::sys::unregister().unwrap();
    assert!(there && text.contains("\"C:\\Some Folder\\hexaview.exe\" \"%1\"") && text.contains(".pdf") && text.contains(".png"), "{text}");
    assert!(!query().0);
}
