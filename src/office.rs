//! Turns documents (Word, PowerPoint, OpenDocument, EPUB, HTML) into Markdown for reading.
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::HashMap;
use crate::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

/// Markdown plus the pictures it refers to by name.
#[derive(Default, Debug)]
pub struct Rich { pub md: String, pub assets: Vec<(String, Vec<u8>)> }
type Zip = zip::ZipArchive<BufReader<File>>;
type Res<T> = Result<T, String>;

fn zip(path: &Path) -> Res<Zip> { zip::ZipArchive::new(BufReader::new(File::open(path).map_err(|e| e.to_string())?)).map_err(|e| e.to_string()) }
/// The unpacked size of the largest item, 0 if this is no ZIP file.
pub fn largest_part(p: &Path) -> u64 { zip(p).map_or(0, |mut z| (0..z.len()).filter_map(|i| Some(z.by_index_raw(i).ok()?.size())).max().unwrap_or(0)) }
fn bytes(z: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let mut b = vec![];
    z.by_name(name).ok()?.take(crate::doc::MAX_FILE / 4).read_to_end(&mut b).ok()?;
    Some(b)
}
fn text(z: &mut Zip, name: &str) -> Res<String> { bytes(z, name).map(|b| crate::doc::decode(&b).0).ok_or(format!("the document has no {name}")) }
fn xml(s: &str) -> Res<Document<'_>> { Document::parse_with_options(s, ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string()) }
fn is(n: &Node, name: &str) -> bool { n.tag_name().name() == name }
fn attr<'a>(n: &Node<'a, '_>, name: &str) -> Option<&'a str> { n.attributes().find(|a| a.name() == name).map(|a| a.value()) }
fn child<'a, 'i>(n: &Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> { n.children().find(|c| is(c, name)) }
/// Resolves "../media/a.png" against a folder inside the package.
fn join(dir: &str, rel: &str) -> String {
    let mut v: Vec<&str> = if rel.starts_with('/') { vec![] } else { dir.split('/').filter(|s| !s.is_empty()).collect() };
    for p in rel.split('/') { match p { "" | "." => {} ".." => { v.pop(); } p => v.push(p) } }
    v.join("/")
}
fn dir(name: &str) -> &str { name.rsplit_once('/').map_or("", |x| x.0) }
fn rels(z: &mut Zip, part: &str) -> HashMap<String, String> {
    let file = part.rsplit('/').next().unwrap();
    let Ok(s) = text(z, &format!("{}/_rels/{file}.rels", dir(part))) else { return HashMap::new() };
    let Ok(d) = xml(&s) else { return HashMap::new() };
    d.descendants().filter(|n| is(n, "Relationship")).filter_map(|n| Some((attr(&n, "Id")?.into(), attr(&n, "Target")?.into()))).collect()
}

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() { if "\\`*_[]<>#|~$&!".contains(c) { o.push('\\') } o.push(c) }
    o
}
/// Keeps a paragraph from being read as a list, heading or rule.
fn guard(s: &str) -> String {
    let t = s.trim_start();
    if t.starts_with(['-', '+', '=', ':']) { return format!("\\{t}") }
    let d = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if d > 0 && t[d..].starts_with(['.', ')']) { return format!("{}\\{}", &t[..d], &t[d..]) }
    t.into()
}
fn link(label: &str, url: &str) -> String {
    let u: String = url.chars().filter(|c| !"<>\n\r".contains(*c)).collect();
    if label.trim().is_empty() { String::new() } else { format!("[{}](<{u}>)", label.trim()) }
}
fn picture(name: &str) -> String { format!("![picture](<{}>)", asset(name)) }
/// Asset names become part of a URI, so keep them plain.
fn asset(name: &str) -> String { name.chars().map(|c| if c.is_alphanumeric() || "./-_".contains(c) { c } else { '_' }).collect() }
fn shown(name: &str) -> bool { [".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp"].iter().any(|e| name.to_lowercase().ends_with(e)) }

#[derive(Default, Clone, Copy, PartialEq)]
struct Fmt { b: bool, i: bool, s: bool }
/// A line of formatted text; neighbours with the same format are merged.
#[derive(Default)]
struct Line(Vec<(String, Option<Fmt>)>);
impl Line {
    fn text(&mut self, s: &str, f: Fmt) {
        match self.0.last_mut() { Some((t, Some(g))) if *g == f => t.push_str(s), _ => self.0.push((s.into(), Some(f))) }
    }
    fn raw(&mut self, s: String) { self.0.push((s, None)) }
    fn md(&self) -> String {
        self.0.iter().map(|(s, f)| {
            let Some(f) = f else { return s.clone() };
            let core = s.trim();
            if core.is_empty() { return s.clone() }
            let (a, z) = (s.len() - s.trim_start().len(), s.trim_end().len());
            let m = format!("{}{}{}", if f.b { "**" } else { "" }, if f.i { "*" } else { "" }, if f.s { "~~" } else { "" });
            let back = format!("{}{}{}", if f.s { "~~" } else { "" }, if f.i { "*" } else { "" }, if f.b { "**" } else { "" });
            format!("{}{m}{}{back}{}", &s[..a], escape(core), &s[z..])
        }).collect::<String>().replace('\n', "  \n")
    }
}
fn table(rows: &[Vec<String>]) -> String {
    let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if w == 0 { return String::new() }
    let line = |r: &[String]| format!("|{}\n", (0..w).map(|i| format!(" {} |", r.get(i).map_or(String::new(), |c| c.split_whitespace().collect::<Vec<_>>().join(" ")))).collect::<String>());
    let mut o = line(&rows[0]);
    o += &format!("|{}\n", " --- |".repeat(w));
    for r in &rows[1..] { o += &line(r) }
    o + "\n"
}

// ---------------------------------------------------------------- Word
struct Word { styles: HashMap<String, String>, ordered: HashMap<(String, String), bool>, rels: HashMap<String, String> }
pub fn docx(path: &Path) -> Res<Rich> {
    let mut z = zip(path)?;
    let body = text(&mut z, "word/document.xml")?;
    let mut w = Word { styles: HashMap::new(), ordered: HashMap::new(), rels: rels(&mut z, "word/document.xml") };
    if let Ok(s) = text(&mut z, "word/styles.xml") && let Ok(d) = xml(&s) {
        for n in d.descendants().filter(|n| is(n, "style")) {
            if let (Some(id), Some(name)) = (attr(&n, "styleId"), child(&n, "name").and_then(|c| attr(&c, "val"))) { w.styles.insert(id.into(), name.to_lowercase()); }
        }
    }
    if let Ok(s) = text(&mut z, "word/numbering.xml") && let Ok(d) = xml(&s) {
        for n in d.descendants().filter(|n| is(n, "num")) {
            let abs = child(&n, "abstractNumId").and_then(|c| attr(&c, "val"));
            let Some(a) = d.descendants().find(|a| is(a, "abstractNum") && attr(a, "abstractNumId") == abs) else { continue };
            for l in a.children().filter(|l| is(l, "lvl")) {
                let bullet = child(&l, "numFmt").and_then(|f| attr(&f, "val")) == Some("bullet");
                w.ordered.insert((attr(&n, "numId").unwrap_or("").into(), attr(&l, "ilvl").unwrap_or("0").into()), !bullet);
            }
        }
    }
    let d = xml(&body)?;
    let mut md = String::new();
    if let Some(b) = d.descendants().find(|n| is(n, "body")) { w.blocks(b, &mut md) }
    let mut r = Rich { md, assets: vec![] };
    for t in w.rels.values().filter(|t| shown(t)) { let n = join("word", t); if let Some(b) = bytes(&mut z, &n) { r.assets.push((asset(&n), b)) } }
    Ok(r)
}
impl Word {
    fn blocks(&self, n: Node, o: &mut String) {
        for c in n.children() {
            match c.tag_name().name() {
                "p" => self.para(c, o),
                "tbl" => {
                    let rows: Vec<Vec<String>> = c.children().filter(|r| is(r, "tr")).map(|r| r.children().filter(|x| is(x, "tc")).map(|x| {
                        x.descendants().filter(|p| is(p, "p")).map(|p| { let mut l = Line::default(); self.runs(p, &mut l); l.md() }).collect::<Vec<_>>().join(" ")
                    }).collect()).collect();
                    if !rows.is_empty() { *o += "\n"; *o += &table(&rows) }
                }
                "sdt" | "sdtContent" | "customXml" => self.blocks(c, o),
                _ => {}
            }
        }
    }
    fn para(&self, p: Node, o: &mut String) {
        let mut l = Line::default();
        self.runs(p, &mut l);
        let t = l.md();
        if t.trim().is_empty() { return }
        let pr = child(&p, "pPr");
        let style = pr.and_then(|x| child(&x, "pStyle")).and_then(|x| attr(&x, "val")).unwrap_or("");
        let style = self.styles.get(style).cloned().unwrap_or(style.to_lowercase());
        let level = if style == "title" { Some(1) } else { style.strip_prefix("heading").and_then(|s| s.trim().parse::<usize>().ok()) };
        if let Some(n) = level { *o += &format!("\n{} {}\n\n", "#".repeat(n.clamp(1, 6)), t.replace("**", "").replace("  \n", " ").trim()); return }
        if let Some(num) = pr.and_then(|x| child(&x, "numPr")) {
            let get = |k| child(&num, k).and_then(|x| attr(&x, "val")).unwrap_or("0").to_string();
            let (lvl, id) = (get("ilvl"), get("numId"));
            let ord = self.ordered.get(&(id, lvl.clone())).copied().unwrap_or(false);
            *o += &format!("{}{} {}\n", "    ".repeat(lvl.parse::<usize>().unwrap_or(0).min(8)), if ord { "1." } else { "-" }, t.replace("  \n", " ").trim());
            return;
        }
        if style.starts_with("list bullet") { *o += &format!("- {}\n", t.trim()); return }
        *o += &format!("\n{}\n", guard(&t));
    }
    fn runs(&self, n: Node, l: &mut Line) {
        for c in n.children() {
            match c.tag_name().name() {
                "r" => {
                    let on = |k: &str| child(&c, "rPr").and_then(|p| child(&p, k)).is_some_and(|x| !matches!(attr(&x, "val"), Some("0" | "false" | "none")));
                    let f = Fmt { b: on("b"), i: on("i"), s: on("strike") };
                    for t in c.children() {
                        match t.tag_name().name() {
                            "t" => l.text(t.text().unwrap_or(""), f),
                            "tab" => l.text("    ", f),
                            "br" | "cr" => l.text("\n", f),
                            "drawing" | "pict" | "AlternateContent" => for b in t.descendants() {
                                let id = if is(&b, "blip") { attr(&b, "embed") } else if is(&b, "imagedata") { attr(&b, "id") } else { None };
                                if let Some(t) = id.and_then(|i| self.rels.get(i)) { l.raw(if shown(t) { picture(&join("word", t)) } else { "*(picture)*".into() }) }
                            },
                            _ => {}
                        }
                    }
                }
                "hyperlink" => {
                    let mut inner = Line::default();
                    self.runs(c, &mut inner);
                    match attr(&c, "id").and_then(|i| self.rels.get(i)) { Some(u) => l.raw(link(&inner.md(), u)), None => l.0.extend(inner.0) }
                }
                "ins" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" => self.runs(c, l),
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------- PowerPoint
pub fn pptx(path: &Path) -> Res<Rich> {
    let mut z = zip(path)?;
    let (pres, pr) = (text(&mut z, "ppt/presentation.xml")?, rels(&mut z, "ppt/presentation.xml"));
    let d = xml(&pres)?;
    // Both the slide's own "id" and the relationship "r:id" have the local name "id".
    let slides: Vec<String> = d.descendants().filter(|n| is(n, "sldId")).filter_map(|n| n.attributes().find(|a| a.name() == "id" && a.namespace().is_some()).and_then(|a| pr.get(a.value())).map(|t| join("ppt", t))).collect();
    let mut r = Rich::default();
    for (i, part) in slides.iter().enumerate() {
        let (s, rl) = (text(&mut z, part)?, rels(&mut z, part));
        let d = xml(&s)?;
        let (mut title, mut body) = (String::new(), String::new());
        for n in d.descendants() {
            if is(&n, "sp") {
                let kind = n.descendants().find(|x| is(x, "ph")).and_then(|x| attr(&x, "type")).unwrap_or("");
                if matches!(kind, "sldNum" | "dt" | "ftr") { continue }
                let ps: Vec<(usize, String)> = n.descendants().filter(|x| is(x, "p")).map(|p| (child(&p, "pPr").and_then(|x| attr(&x, "lvl")).and_then(|x| x.parse().ok()).unwrap_or(0), slide_line(p))).filter(|x| !x.1.trim().is_empty()).collect();
                if matches!(kind, "title" | "ctrTitle") && title.is_empty() { title = ps.iter().map(|p| p.1.replace("**", "")).collect::<Vec<_>>().join(" "); continue }
                let many = ps.len() > 1;
                for (l, t) in ps { body += &if many { format!("{}- {}\n", "    ".repeat(l), t.trim()) } else { format!("\n{}\n", guard(&t)) } }
                body.push('\n');
            } else if is(&n, "tbl") {
                let rows: Vec<Vec<String>> = n.children().filter(|x| is(x, "tr")).map(|x| x.children().filter(|c| is(c, "tc")).map(|c| c.descendants().filter(|p| is(p, "p")).map(slide_line).collect::<Vec<_>>().join(" ")).collect()).collect();
                if !rows.is_empty() { body += "\n"; body += &table(&rows) }
            } else if is(&n, "pic") && let Some(t) = n.descendants().find(|x| is(x, "blip")).and_then(|b| attr(&b, "embed")).and_then(|e| rl.get(e)) {
                let name = join(dir(part), t);
                if !shown(&name) { body += "\n*(picture)*\n"; continue }
                body += &format!("\n{}\n", picture(&name));
                if !r.assets.iter().any(|a| a.0 == asset(&name)) && let Some(b) = bytes(&mut z, &name) { r.assets.push((asset(&name), b)) }
            }
        }
        r.md += &format!("## {} · {}\n{body}\n---\n\n", i + 1, if title.is_empty() { "Slide" } else { title.trim() });
    }
    Ok(r)
}
fn slide_line(p: Node) -> String {
    let mut l = Line::default();
    for c in p.children() {
        match c.tag_name().name() {
            "r" | "fld" => {
                let on = |k| child(&c, "rPr").and_then(|x| attr(&x, k)).is_some_and(|v| v == "1" || v == "true");
                l.text(child(&c, "t").and_then(|t| t.text()).unwrap_or(""), Fmt { b: on("b"), i: on("i"), s: false })
            }
            "br" => l.text(" ", Fmt::default()),
            _ => {}
        }
    }
    l.md()
}

// ---------------------------------------------------------------- OpenDocument
pub fn odf(path: &Path) -> Res<Rich> {
    let mut z = zip(path)?;
    let s = text(&mut z, "content.xml")?;
    let d = xml(&s)?;
    let mut r = Rich::default();
    let mut slide = 0;
    if let Some(b) = d.descendants().find(|n| is(n, "body")) { odf_blocks(b, 0, &mut r.md, &mut slide) }
    for n in d.descendants().filter(|n| is(n, "image")) {
        if let Some(h) = attr(&n, "href").filter(|h| shown(h)) && !r.assets.iter().any(|a| a.0 == asset(h)) && let Some(b) = bytes(&mut z, h) { r.assets.push((asset(h), b)) }
    }
    Ok(r)
}
fn odf_blocks(n: Node, depth: usize, o: &mut String, slide: &mut usize) {
    for c in n.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "h" => *o += &format!("\n{} {}\n\n", "#".repeat(attr(&c, "outline-level").and_then(|l| l.parse().ok()).unwrap_or(1usize).clamp(1, 6)), odf_text(c).trim()),
            "p" => { let t = odf_text(c); if !t.trim().is_empty() { *o += &if depth > 0 { format!("{}- {}\n", "    ".repeat(depth - 1), t.trim()) } else { format!("\n{}\n", guard(&t)) } } }
            "list" => { odf_blocks(c, depth + 1, o, slide); if depth == 0 { *o += "\n" } }
            "table" => {
                let rows: Vec<Vec<String>> = c.descendants().filter(|r| is(r, "table-row")).map(|r| r.children().filter(|x| is(x, "table-cell")).map(|x| x.descendants().filter(|p| is(p, "p")).map(odf_text).collect::<Vec<_>>().join(" ")).collect()).collect();
                if !rows.is_empty() { *o += "\n"; *o += &table(&rows) }
            }
            "page" => { *slide += 1; *o += &format!("\n## Slide {slide}\n"); odf_blocks(c, 0, o, slide); *o += "\n---\n" }
            "image" => if let Some(h) = attr(&c, "href") { *o += &if shown(h) { format!("\n{}\n", picture(h)) } else { "\n*(picture)*\n".into() } },
            "notes" | "tracked-changes" | "forms" | "table-of-content" | "sequence-decls" => {}
            _ => odf_blocks(c, depth, o, slide),
        }
    }
}
fn odf_text(n: Node) -> String {
    n.children().map(|c| if c.is_text() { escape(c.text().unwrap_or("")) } else {
        match c.tag_name().name() {
            "s" => " ".repeat(attr(&c, "c").and_then(|x| x.parse().ok()).unwrap_or(1usize).min(200)),
            "tab" => "    ".into(),
            "line-break" => "  \n".into(),
            "a" => link(&odf_text(c), attr(&c, "href").unwrap_or("")),
            "image" => attr(&c, "href").filter(|h| shown(h)).map_or(String::new(), picture),
            "note" | "annotation" => String::new(),
            _ => odf_text(c),
        }
    }).collect()
}

// ---------------------------------------------------------------- EPUB
pub fn epub(path: &Path) -> Res<Rich> {
    let mut z = zip(path)?;
    let c = text(&mut z, "META-INF/container.xml")?;
    let opf = xml(&c)?.descendants().find(|n| is(n, "rootfile")).and_then(|n| attr(&n, "full-path").map(String::from)).ok_or("the book has no contents file")?;
    let s = text(&mut z, &opf)?;
    let d = xml(&s)?;
    let items: HashMap<&str, &str> = d.descendants().filter(|n| is(n, "item")).filter_map(|n| Some((attr(&n, "id")?, attr(&n, "href")?))).collect();
    let mut r = Rich::default();
    let mut pics = vec![];
    for h in d.descendants().filter(|n| is(n, "itemref")).filter_map(|n| items.get(attr(&n, "idref")?)) {
        let part = join(dir(&opf), &percent(h));
        let Some(b) = bytes(&mut z, &part) else { continue };
        r.md += &html(&crate::doc::decode(&b).0, &mut |src| { let n = join(dir(&part), &percent(src)); let a = asset(&n); pics.push(n); Some(a) });
        r.md += "\n\n---\n\n";
    }
    pics.sort();
    pics.dedup();
    for n in pics.into_iter().filter(|n| shown(n)) { if let Some(b) = bytes(&mut z, &n) { r.assets.push((asset(&n), b)) } }
    Ok(r)
}
pub fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut o, mut i) = (vec![], 0);
    while i < b.len() {
        if b[i] == b'%' && let Some(v) = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) { o.push(v); i += 3 } else { o.push(b[i]); i += 1 }
    }
    String::from_utf8_lossy(&o).into_owned()
}

// ---------------------------------------------------------------- HTML
fn entities(s: &str) -> String {
    if !s.contains('&') { return s.into() }
    let mut o = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o += &rest[..i];
        rest = &rest[i..];
        let end = rest.char_indices().take(12).find(|c| c.1 == ';').map(|c| c.0);
        let c = end.and_then(|e| {
            let n = &rest[1..e];
            if let Some(h) = n.strip_prefix("#x").or(n.strip_prefix("#X")) { return u32::from_str_radix(h, 16).ok().and_then(char::from_u32) }
            if let Some(d) = n.strip_prefix('#') { return d.parse().ok().and_then(char::from_u32) }
            Some(match n { "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => '\u{a0}', "mdash" => '—', "ndash" => '–', "hellip" => '…', "lsquo" => '‘', "rsquo" => '’', "ldquo" => '“', "rdquo" => '”', "copy" => '©', "reg" => '®', "trade" => '™', "bull" => '•', "middot" => '·', "laquo" => '«', "raquo" => '»', "deg" => '°', "times" => '×', "euro" => '€', "pound" => '£', "larr" => '←', "rarr" => '→', "eacute" => 'é', "egrave" => 'è', "agrave" => 'à', "ccedil" => 'ç', "ouml" => 'ö', "uuml" => 'ü', "auml" => 'ä', "szlig" => 'ß', "shy" => '\u{ad}', _ => return None })
        });
        match (c, end) { (Some(c), Some(e)) => { o.push(c); rest = &rest[e + 1..] } _ => { o.push('&'); rest = &rest[1..] } }
    }
    o + rest
}
fn tag_attr(tag: &str, name: &str) -> Option<String> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"(?s)([a-zA-Z:_-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).unwrap());
    RE.captures_iter(tag).find(|c| c[1].eq_ignore_ascii_case(name)).map(|c| entities((2..=4).find_map(|i| c.get(i)).map_or("", |m| m.as_str())))
}
/// Reading view of a web page: structure and text only, no scripts, styles or network.
/// `pic` maps a picture address to an asset name.
pub fn html(src: &str, pic: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let mut o = String::new();
    let mut lists: Vec<bool> = vec![];
    let (mut pre, mut quote, mut heading) = (false, 0usize, false);
    let mut links: Vec<(usize, String)> = vec![];
    // Table being collected: rows, and where the current cell's text began.
    let mut tbl: Option<(Vec<Vec<String>>, usize)> = None;
    let mut i = 0;
    let brk = |o: &mut String, quote: usize| { while o.ends_with(' ') { o.pop(); } if !o.is_empty() && !o.ends_with("\n\n") { *o += if o.ends_with('\n') { "\n" } else { "\n\n" } } if quote > 0 { *o += &"> ".repeat(quote) } };
    while i < src.len() {
        let rest = &src[i..];
        if !rest.starts_with('<') || !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c)) {
            let end = rest.char_indices().skip(1).find(|c| c.1 == '<').map_or(rest.len(), |c| c.0);
            let t = entities(&rest[..end]);
            i += end;
            if pre { o += &t; continue }
            let lead = t.starts_with(char::is_whitespace);
            let words = t.split([' ', '\n', '\t', '\r']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            if lead && !o.is_empty() && !o.ends_with([' ', '\n']) { o.push(' ') }
            if words.is_empty() { continue }
            let e = escape(&words);
            o += &if o.is_empty() || o.ends_with('\n') { guard(&e) } else { e };
            if t.ends_with([' ', '\n', '\t', '\r']) { o.push(' ') }
            continue;
        }
        if rest.starts_with("<!--") { i += rest.find("-->").map_or(rest.len(), |e| e + 3); continue }
        let end = rest.find('>').map_or(rest.len(), |e| e + 1);
        let tag = &rest[..end];
        i += end;
        let close = tag.starts_with("</");
        let name: String = tag.trim_start_matches(['<', '/']).chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        match name.as_str() {
            "script" | "style" | "template" | "noscript" | "title" | "svg" | "iframe" | "textarea" | "select" if !close && !tag.ends_with("/>") => {
                let stop = format!("</{name}");
                let from = &src.as_bytes()[i..];
                i += from.windows(stop.len()).position(|w| w.eq_ignore_ascii_case(stop.as_bytes())).unwrap_or(from.len());
            }
            _ if tbl.is_some() && matches!(name.as_str(), "p" | "div" | "br" | "ul" | "ol" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => o.push(' '),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => { brk(&mut o, 0); heading = !close; if !close { o += &"#".repeat(name[1..].parse().unwrap()); o.push(' ') } }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "figure" | "figcaption" | "dl" | "dt" | "dd" | "form" | "nav" | "aside" | "address" => if lists.is_empty() && !heading { brk(&mut o, quote) } else if !o.ends_with([' ', '\n']) { o.push(' ') },
            "br" => o += if pre { "\n" } else if heading { " " } else { "  \n" },
            "hr" => { brk(&mut o, 0); o += "---\n\n" }
            "ul" | "ol" => { if close { lists.pop(); if lists.is_empty() { brk(&mut o, quote) } } else { if lists.is_empty() { brk(&mut o, 0) } lists.push(name == "ol") } }
            "li" => if !close {
                while o.ends_with(' ') { o.pop(); }
                if !o.is_empty() && !o.ends_with('\n') { o.push('\n') }
                o += &"    ".repeat(lists.len().saturating_sub(1).min(8));
                o += if lists.last() == Some(&true) { "1. " } else { "- " };
            },
            "blockquote" => { quote = if close { quote.saturating_sub(1) } else { quote + 1 }; brk(&mut o, quote) }
            "pre" if !close && !pre => { brk(&mut o, 0); o += "```\n"; pre = true }
            "pre" if close && pre => { while o.ends_with('\n') { o.pop(); } o += "\n```\n\n"; pre = false }
            "b" | "strong" if !pre && !heading => mark(&mut o, "**", close),
            "i" | "em" | "cite" if !pre => mark(&mut o, "*", close),
            "a" if !pre => if close { if let Some((at, url)) = links.pop() && at <= o.len() { let label = o.split_off(at); if label.contains("\n\n") || !url.starts_with("http") && !url.starts_with("mailto:") { o += &label } else { o += &link(&label, &url); if label.ends_with(' ') { o.push(' ') } } } } else { links.push((o.len(), tag_attr(tag, "href").unwrap_or_default())) },
            "img" | "image" => if let Some(a) = tag_attr(tag, "src").or_else(|| tag_attr(tag, "href")).or_else(|| tag_attr(tag, "xlink:href")).and_then(|s| pic(&s)) { o += &format!("![picture](<{a}>)") },
            "table" => if close { if let Some((rows, at)) = tbl.take() { o.truncate(at); brk(&mut o, 0); let rows: Vec<_> = rows.into_iter().filter(|r| !r.is_empty()).collect(); if !rows.is_empty() { o += &table(&rows) } } } else if tbl.is_none() { links.clear(); tbl = Some((vec![], o.len())) },
            "tr" if !close => if let Some(t) = &mut tbl { t.0.push(vec![]) },
            "td" | "th" => if let Some((rows, at)) = &mut tbl { let cell = o.split_off((*at).min(o.len())); if close { if rows.is_empty() { rows.push(vec![]) } rows.last_mut().unwrap().push(cell) } },
            _ => {}
        }
    }
    if pre { o += "\n```\n" }
    o
}
/// Emphasis markers must touch the text they apply to.
fn mark(o: &mut String, m: &str, close: bool) {
    if !close { *o += m; return }
    let n = o.trim_end_matches(' ').len();
    let space = o.len() > n;
    o.truncate(n);
    if o.ends_with(m) { o.truncate(n - m.len()) } else { *o += m }
    if space { o.push(' ') }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn h(s: &str) -> String { html(s, &mut |s| Some(s.into())).trim().into() }
    #[test]
    fn html_structure() {
        assert_eq!(h("<h1>Hi &amp; bye</h1><p>One <b>two</b> <a href='http://x.y'>link</a>.</p><script>alert('<p>')</script>"), "# Hi \\& bye\n\nOne **two** [link](<http://x.y>).");
        assert_eq!(h("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>"), "- a\n    - b\n- c");
        assert_eq!(h("<table><tr><th>a</th><th>b</th></tr><tr><td>1</td><td>2|3</td></tr></table>"), "| a | b |\n| --- | --- |\n| 1 | 2\\|3 |");
        assert_eq!(h("<pre>x  y\n z</pre>"), "```\nx  y\n z\n```");
    }
    #[test]
    fn html_survives_garbage() { for s in ["<", "<a", "&", "&#xffffffff;", "</td></table></a>", "<table><tr><td>é", "a<é>b", "<pre></pre></pre>", "<b></b><!--"] { h(s); } }
    #[test]
    fn package_paths() { assert_eq!(join("ppt/slides", "../media/a.png"), "ppt/media/a.png"); assert_eq!(join("word", "/x/y"), "x/y"); assert_eq!(percent("a%20b%"), "a b%") }
    #[test]
    fn plain_text_is_not_markup() { assert_eq!(guard("1. x"), "1\\. x"); assert_eq!(guard("- x"), "\\- x"); assert_eq!(escape("a*b"), "a\\*b") }
}
