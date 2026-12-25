//! Camera RAW files carry a finished JPEG of the picture. This finds the largest one.
use crate::{doc, fs};
use image::RgbaImage;
use std::path::Path;

pub fn preview(path: &Path) -> Option<RgbaImage> {
    const RAW: &[&str] = &["cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "dng", "raf", "rw2", "orf", "pef", "srw", "3fr", "erf", "mrw", "x3f"];
    if !RAW.contains(&doc::ext(path).as_str()) || fs::metadata(path).ok()?.len() > doc::MAX_FILE { return None }
    let b = fs::read(path).ok()?;
    let at = (0..b.len().saturating_sub(4)).filter(|i| b[*i..].starts_with(&[0xff, 0xd8, 0xff])).filter_map(|i| Some((jpeg_area(&b[i..])?, i))).max()?.1;
    let mut img = image::load_from_memory_with_format(&b[at..], image::ImageFormat::Jpeg).ok()?;
    let turn = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&b)).ok().and_then(|e| e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0));
    if let Some(o) = turn.and_then(|t| image::metadata::Orientation::from_exif(t as u8)) { img.apply_orientation(o) }
    Some(img.into_rgba8())
}
fn jpeg_area(b: &[u8]) -> Option<u64> {
    let mut i = 2;
    for _ in 0..100 {
        let h = b.get(i..i + 9)?;
        if h[0] != 0xff { return None }
        match h[1] {
            0xc0..=0xc2 => return Some(u16::from_be_bytes([h[5], h[6]]) as u64 * u16::from_be_bytes([h[7], h[8]]) as u64),
            // Lossless: the sensor data itself.
            0xc3 | 0xda => return None,
            _ => i += 2 + u16::from_be_bytes([h[2], h[3]]) as usize,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn largest_raw_preview() {
        let jpg = |w, h| { let mut b = std::io::Cursor::new(vec![]); image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30])).write_to(&mut b, image::ImageFormat::Jpeg).unwrap(); b.into_inner() };
        let p = std::env::temp_dir().join(format!("hexaview-test-{}.nef", std::process::id()));
        std::fs::write(&p, [b"II*\0junk".to_vec(), jpg(16, 8), vec![0xff, 0xd8, 0xff, 1], jpg(64, 48), vec![7; 50]].concat()).unwrap();
        let i = preview(&p).map(|i| i.dimensions());
        std::fs::remove_file(&p).unwrap();
        assert_eq!(i, Some((64, 48)));
    }
}
