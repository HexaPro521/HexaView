//! Writes the app icon as PNG: icon <size> <file>. Used by the scripts in `package`.
#[path = "../src/icon.rs"]
mod icon;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n = a[1].parse().unwrap();
    image::RgbaImage::from_raw(n, n, icon::rgba(n)).unwrap().save(&a[2]).unwrap();
}
