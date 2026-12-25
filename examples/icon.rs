//! Writes the app icon as PNG: icon <size> <file>. Used by the scripts in `package`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: u32 = a[1].parse().unwrap();
    image::RgbaImage::from_raw(n, n, hexa_ui::icon::rgba(&hexa_ui::VIEW, n as usize)).unwrap().save(&a[2]).unwrap();
}
