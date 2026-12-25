//! Lists and unpacks archives. ZIP and TAR are read here; everything else goes through
//! bsdtar, which ships with Windows and macOS and is a package on Linux (7z, RAR, CAB, ISO, XZ...).
use crate::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::process::{Command, Stdio};

#[derive(Clone, Debug)]
pub struct Entry { pub name: String, pub size: u64, pub dir: bool, pub date: String, pub locked: bool }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Format { Zip, Tar, TarGz, Gz, System }
#[derive(Clone, Debug)]
pub struct Archive { pub path: PathBuf, format: Format, pub entries: Vec<Entry> }

type Res<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String { e.to_string() }

pub fn open(path: &Path) -> Res<Archive> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut head = [0u8; 4];
    let _ = File::open(path).map_err(err)?.read(&mut head);
    let format = if head.starts_with(b"PK") { Format::Zip }
        else if head.starts_with(&[0x1f, 0x8b]) { if name.ends_with(".tgz") || name.ends_with(".tar.gz") { Format::TarGz } else { Format::Gz } }
        else if name.ends_with(".tar") { Format::Tar } else { Format::System };
    let mut a = Archive { path: path.into(), format, entries: vec![] };
    a.entries = match format {
        Format::Zip => match zip_list(path) { Ok(v) => v, Err(_) => { a.format = Format::System; system_list(path)? } },
        Format::Tar | Format::TarGz => {
            let mut t = tar::Archive::new(a.stream()?);
            let mut v = vec![];
            for e in t.entries().map_err(err)? {
                let e = e.map_err(err)?;
                v.push(Entry { name: e.path().map_err(err)?.to_string_lossy().replace('\\', "/"), size: e.size(), dir: e.header().entry_type().is_dir(), date: e.header().mtime().map_or(String::new(), |t| crate::doc::date(t as i64)), locked: false });
            }
            v
        }
        Format::Gz => {
            // The last four bytes hold the unpacked size, modulo 4 GiB.
            let mut f = File::open(path).map_err(err)?;
            let mut b = [0u8; 4];
            std::io::Seek::seek(&mut f, std::io::SeekFrom::End(-4)).and_then(|_| f.read_exact(&mut b)).map_err(err)?;
            vec![Entry { name: path.file_stem().unwrap_or_default().to_string_lossy().into(), size: u32::from_le_bytes(b) as u64, dir: false, date: String::new(), locked: false }]
        }
        Format::System => system_list(path)?,
    };
    Ok(a)
}
fn zip_list(path: &Path) -> Res<Vec<Entry>> {
    let mut z = zip::ZipArchive::new(BufReader::new(File::open(path).map_err(err)?)).map_err(err)?;
    (0..z.len()).map(|i| {
        let e = z.by_index_raw(i).map_err(err)?;
        let date = e.last_modified().map_or(String::new(), |d| format!("{:04}-{:02}-{:02} {:02}:{:02}", d.year(), d.month(), d.day(), d.hour(), d.minute()));
        Ok(Entry { name: e.name().map_err(err)?.replace('\\', "/"), size: e.size(), dir: e.is_dir(), date, locked: e.encrypted() })
    }).collect()
}
#[cfg(unix)]
fn system_tar() -> Command {
    // On macOS, "tar" is bsdtar. The locale makes it print names as UTF-8 and dates in English.
    let mut c = Command::new(if cfg!(target_os = "macos") { "/usr/bin/tar" } else { "bsdtar" });
    c.env("LC_ALL", if cfg!(target_os = "macos") { "en_US.UTF-8" } else { "C.UTF-8" }).stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped());
    c
}
#[cfg(windows)]
fn system_tar() -> Command {
    use std::os::windows::process::CommandExt;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let mut c = Command::new(format!("{root}\\System32\\tar.exe"));
    // CREATE_NO_WINDOW
    c.creation_flags(0x0800_0000).stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped());
    c
}
#[cfg(not(target_arch = "wasm32"))]
fn no_tar(e: std::io::Error) -> String {
    if cfg!(target_os = "linux") && e.kind() == std::io::ErrorKind::NotFound { "this archive format needs bsdtar. Install the package \"libarchive-tools\" or \"bsdtar\"".into() } else { err(e) }
}
#[cfg(target_arch = "wasm32")]
fn system_list(_: &Path) -> Res<Vec<Entry>> { Err("only ZIP, TAR and GZ archives can be read in the browser".into()) }
#[cfg(not(target_arch = "wasm32"))]
fn system_list(path: &Path) -> Res<Vec<Entry>> {
    let out = system_tar().arg("-tvf").arg(path).output().map_err(no_tar)?;
    let (text, _) = crate::doc::decode(&out.stdout);
    let v: Vec<Entry> = text.lines().filter_map(parse_line).collect();
    if v.is_empty() && !out.status.success() { return Err("this archive format is not supported".into()) }
    Ok(v)
}
#[cfg(not(target_arch = "wasm32"))]
fn parse_line(l: &str) -> Option<Entry> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^(\S)\S*\s+\d+\s+.*?(\d+)\s+((?:[^\d\s]\S*\s+\d+|\d+\s+[^\d\s]\S*)\s+(?:\d+:\d+|\d{4}))\s(.+)$").unwrap());
    let c = RE.captures(l)?;
    Some(Entry { dir: &c[1] == "d", size: c[2].parse().ok()?, date: c[3].split_whitespace().collect::<Vec<_>>().join(" "), name: c[4].trim_end().into(), locked: false })
}

/// A path from an archive, reduced to parts that stay inside the target folder.
fn safe(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    // Some archives made on Windows use backslashes.
    for c in Path::new(&name.replace('\\', "/")).components() {
        match c {
            Component::Normal(p) if cfg!(not(windows)) || !p.to_string_lossy().contains(':') => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}
/// Copies at most the announced size (plus slack), so a hostile archive cannot fill the disk.
fn copy(r: &mut dyn Read, to: &Path, size: u64) -> Res<()> {
    let limit = size.max(1 << 20).saturating_add(1 << 20);
    let mut f = File::create(to).map_err(err)?;
    let n = std::io::copy(&mut r.take(limit), &mut f).map_err(err)?;
    if n == limit { return Err("the archive is damaged: an item is larger than it claims".into()) }
    f.flush().map_err(err)
}

impl Archive {
    fn stream(&self) -> Res<Box<dyn Read>> {
        let f = BufReader::new(File::open(&self.path).map_err(err)?);
        Ok(if self.format == Format::Tar { Box::new(f) } else { Box::new(flate2::read::MultiGzDecoder::new(f)) })
    }
    /// Unpacks one item into `dir` (under its own file name only) and returns where it is.
    pub fn extract_one(&self, index: usize, dir: &Path) -> Res<PathBuf> {
        let e = &self.entries[index];
        if e.locked { return Err("This item is protected with a password.".into()) }
        let to = dir.join(safe(&e.name).and_then(|p| p.file_name().map(PathBuf::from)).ok_or("This item has an unusable name.")?);
        fs::create_dir_all(dir).map_err(err)?;
        match self.format {
            Format::Zip => {
                let mut z = zip::ZipArchive::new(BufReader::new(File::open(&self.path).map_err(err)?)).map_err(err)?;
                match z.by_index(index) {
                    Ok(mut f) => copy(&mut f, &to, e.size)?,
                    // A compression method only the system tool knows.
                    Err(_) => self.system_one(e, &to)?,
                }
            }
            Format::Tar | Format::TarGz => {
                let mut t = tar::Archive::new(self.stream()?);
                let mut f = t.entries().map_err(err)?.nth(index).ok_or("item not found")?.map_err(err)?;
                copy(&mut f, &to, e.size)?;
            }
            Format::Gz => { std::io::copy(&mut self.stream()?.take(4 << 30), &mut File::create(&to).map_err(err)?).map_err(err)?; }
            Format::System => self.system_one(e, &to)?,
        }
        Ok(to)
    }
    #[cfg(target_arch = "wasm32")]
    fn system_one(&self, _: &Entry, _: &Path) -> Res<()> { Err("This item is packed in a way the browser version cannot read.".into()) }
    #[cfg(not(target_arch = "wasm32"))]
    fn system_one(&self, e: &Entry, to: &Path) -> Res<()> {
        // tar treats these characters as wildcards.
        let mut pat = String::new();
        for c in e.name.chars() { if "*?[]\\".contains(c) { pat.push('\\') } pat.push(c) }
        let mut child = system_tar().stderr(Stdio::null()).arg("-xOf").arg(&self.path).arg("--").arg(pat).spawn().map_err(err)?;
        let copied = copy(&mut child.stdout.take().unwrap(), to, e.size);
        let _ = child.kill();
        let _ = child.wait();
        copied?;
        if e.size > 0 && fs::metadata(to).map_err(err)?.len() == 0 { return Err("This item could not be unpacked. It may be protected with a password.".into()) }
        Ok(())
    }
    /// Unpacks everything into a new folder inside `parent`. Never overwrites anything.
    pub fn extract_all(&self, parent: &Path) -> Res<PathBuf> {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy().trim_end_matches(".tar").trim().to_string();
        let stem = if stem.is_empty() { "archive".into() } else { stem };
        let dest = (1..).map(|i| parent.join(if i == 1 { stem.clone() } else { format!("{stem} ({i})") })).find(|p| !fs::exists(p)).unwrap();
        fs::create_dir(&dest).map_err(err)?;
        let place = |name: &str, dir: bool| -> Res<Option<PathBuf>> {
            let Some(p) = safe(name).map(|p| dest.join(p)) else { return Ok(None) };
            fs::create_dir_all(if dir { &p } else { p.parent().unwrap() }).map_err(err)?;
            Ok((!dir).then_some(p))
        };
        match self.format {
            Format::Zip => {
                let mut z = zip::ZipArchive::new(BufReader::new(File::open(&self.path).map_err(err)?)).map_err(err)?;
                for (i, e) in self.entries.iter().enumerate() {
                    if let Some(p) = place(&e.name, e.dir)? { copy(&mut z.by_index(i).map_err(|x| format!("{}: {x}", e.name))?, &p, e.size)? }
                }
            }
            Format::Tar | Format::TarGz => for f in tar::Archive::new(self.stream()?).entries().map_err(err)? {
                let mut f = f.map_err(err)?;
                let (name, kind, size) = (f.path().map_err(err)?.to_string_lossy().to_string(), f.header().entry_type(), f.size());
                if !kind.is_dir() && !kind.is_file() { continue }
                if let Some(p) = place(&name, kind.is_dir())? { copy(&mut f, &p, size)? }
            },
            Format::Gz => { self.extract_one(0, &dest)?; }
            #[cfg(target_arch = "wasm32")]
            Format::System => {}
            #[cfg(not(target_arch = "wasm32"))]
            Format::System => {
                // bsdtar itself refuses absolute paths and "..".
                let o = system_tar().arg("-xf").arg(&self.path).arg("-C").arg(&dest).output().map_err(err)?;
                if !o.status.success() { return Err(String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("unpacking failed").to_string()) }
            }
        }
        Ok(dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hostile_names_are_refused() {
        for n in ["../x", "a/../../x", "..\\x", "/etc/x", "\\\\srv\\share\\x", ""] { assert_eq!(safe(n), None, "{n}") }
        if cfg!(windows) { for n in ["C:\\x", "C:x", "a:stream"] { assert_eq!(safe(n), None, "{n}") } }
        assert_eq!(safe("a/./b.txt"), Some(PathBuf::from("a").join("b.txt")));
    }
    #[test]
    fn tar_listing_lines() {
        let e = parse_line("-rw-r--r--  0 frank  staff    1234 Dec 23 19:25 dir/my file 2.txt").unwrap();
        assert_eq!((e.size, e.name.as_str(), e.dir, e.date.as_str()), (1234, "dir/my file 2.txt", false, "Dec 23 19:25"));
        let e = parse_line("drwxrwxr-x  0 0      0           0 Jan  2  2024 dir/").unwrap();
        assert!(e.dir && e.name == "dir/" && e.size == 0);
        assert_eq!(parse_line("-rwxrwxrwx  0 0      0           7 23 Dec 19:25 a").unwrap().size, 7);
    }
}
