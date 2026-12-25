//! Linux and macOS versions of everything in `win.rs`, with the same names.
use crate::{doc, media};
use image::{DynamicImage, ImageReader, RgbaImage};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Runs a helper program quietly and tells whether it succeeded.
fn run(c: &mut Command) -> bool { c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) }

pub enum Want { Any, Icon, Thumbnail }
pub fn shell_image(path: &Path, size: i32, want: Want) -> Option<RgbaImage> {
    let small = |i: RgbaImage| { let s = size as u32; if i.width() <= s && i.height() <= s { i } else { DynamicImage::from(i).thumbnail(s, s).into_rgba8() } };
    // Thumbnails are made by third-party decoders from arbitrary files, so contain a crash.
    std::panic::catch_unwind(|| match want {
        Want::Icon => None,
        Want::Thumbnail => media::cover(path).map(small),
        Want::Any => match doc::by_name(path) {
            doc::Kind::Image => {
                if std::fs::metadata(path).ok()?.len() > 100 << 20 { return None }
                let plain = || {
                    let mut r = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
                    let mut l = image::Limits::default();
                    l.max_alloc = Some(512 << 20);
                    r.limits(l);
                    r.decode().ok()
                };
                plain().map(|i| i.into_rgba8()).or_else(|| wic_decode(path).ok()).map(small)
            }
            doc::Kind::Video => media::still(path, size as u32),
            doc::Kind::Audio => media::cover(path).map(small),
            doc::Kind::Pdf => pdf::open(path, "").ok()?.render(0, size as u32 * 3 / 4).ok(),
            _ => None,
        },
    }).ok().flatten()
}

/// Decodes the pictures that need help from outside: HEIC, AVIF, JPEG XL and camera RAW.
pub fn wic_decode(path: &Path) -> Result<RgbaImage, String> {
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let to = std::env::temp_dir().join(format!("hexaview-{}-{}.png", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let made = run(Command::new("/usr/bin/sips").args(["-s", "format", "png"]).arg(path).arg("--out").arg(&to));
        let img = if made { image::open(&to).ok() } else { None };
        let _ = std::fs::remove_file(&to);
        if let Some(i) = img { return Ok(i.into_rgba8()) }
    }
    crate::raw::preview(path).or_else(|| media::still(path, 0)).ok_or_else(|| if media::available() { "this picture format is not supported on this computer".into() } else { format!("this format needs FFmpeg. {}", media::INSTALL) })
}
/// Files that would run rather than open.
pub fn is_runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    const RUN: &[&str] = &["desktop", "appimage", "run", "sh", "command", "tool", "workflow", "scpt", "applescript", "action", "terminal", "app", "dmg", "pkg", "mpkg", "deb", "rpm", "flatpakref", "snap", "jar", "jnlp", "exe", "msi", "bat", "cmd", "com", "ps1", "vbs", "js", "py", "pyw", "rb", "pl", "webloc", "inetloc", "fileloc", "url"];
    let Ok(m) = std::fs::metadata(path) else { return true };
    RUN.contains(&doc::ext(path).as_str()) || m.is_file() && m.permissions().mode() & 0o111 != 0
}
const OPENER: &str = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
pub fn open_default(path: &Path) -> bool { !is_runnable(path) && run(Command::new(OPENER).arg(path)) }
pub fn reveal(path: &Path) -> bool {
    if cfg!(target_os = "macos") { return run(Command::new(OPENER).arg("-R").arg(path)) }
    use std::os::unix::ffi::OsStrExt;
    let uri: String = path.as_os_str().as_bytes().iter().map(|c| if c.is_ascii_alphanumeric() || b"/-_.~".contains(c) { (*c as char).to_string() } else { format!("%{c:02X}") }).collect();
    run(Command::new("dbus-send").args(["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "--type=method_call", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems", &format!("array:string:file://{uri}"), "string:"]))
        || path.parent().is_some_and(|d| run(Command::new(OPENER).arg(d)))
}

fn home(var: &str, rest: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(rest)))
}
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") { Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/HexaView")) } else { home("XDG_CONFIG_HOME", ".config").map(|d| d.join("hexaview")) }
}

/// The menu entry of the packages, changed to start `exe`.
pub fn desktop_entry(exe: &str) -> String {
    // Inside quotes, these characters have a meaning of their own; "%" always has.
    let mut q = String::new();
    for c in exe.chars() { match c { '"' | '`' | '$' => { q += "\\\\"; q.push(c) } '\\' => q += "\\\\\\\\", '%' => q += "%%", c => q.push(c) } }
    include_str!("../package/hexaview.desktop").replace("/usr/bin/hexaview", &q)
}
fn entry_files() -> Result<[PathBuf; 2], String> {
    let d = home("XDG_DATA_HOME", ".local/share").ok_or("no home folder")?;
    Ok([d.join("applications/hexaview.desktop"), d.join("icons/hicolor/128x128/apps/hexaview.png")])
}
/// Adds HexaView to the app menu and the "Open with" lists of the current user. Defaults are left alone.
pub fn register(exe: &Path, _: &[&str]) -> Result<(), String> {
    // An AppImage runs from a temporary folder; this is where the file itself is.
    let exe = std::env::var_os("APPIMAGE").map_or(exe.to_path_buf(), PathBuf::from);
    let [entry, icon] = entry_files()?;
    for p in [&entry, &icon] { std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())? }
    RgbaImage::from_raw(128, 128, hexa_ui::icon::rgba(&hexa_ui::VIEW, 128)).unwrap().save(&icon).map_err(|e| e.to_string())?;
    std::fs::write(&entry, desktop_entry(&exe.to_string_lossy())).map_err(|e| e.to_string())?;
    run(Command::new("update-desktop-database").arg(entry.parent().unwrap()));
    Ok(())
}
pub fn unregister() -> Result<(), String> {
    let [entry, icon] = entry_files()?;
    std::fs::remove_file(&entry).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(icon);
    run(Command::new("update-desktop-database").arg(entry.parent().unwrap()));
    Ok(())
}

pub use crate::pdf;

/// Seconds to add to UTC at the moment `t`, daylight saving included.
pub fn utc_offset(t: i64) -> i64 {
    // Safety: both pointers are valid for the call, and a zeroed `tm` is a valid value.
    unsafe {
        let (t, mut l) = (t as libc::time_t, std::mem::zeroed::<libc::tm>());
        if libc::localtime_r(&t, &mut l).is_null() { 0 } else { l.tm_gmtoff as i64 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_entry_quoting() { assert!(desktop_entry("/a b/50%/$x").contains("Exec=\"/a b/50%%/\\\\$x\" %f\n")) }
}

/// Linux and macOS: not asked. The "Animations" switch in the menu decides.
pub fn calm() -> bool { false }
