#[path = "src/icon.rs"]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return }
    let sizes = [16u32, 24, 32, 48, 64, 128];
    let mut head = vec![0u8, 0, 1, 0, sizes.len() as u8, 0];
    let mut body: Vec<u8> = vec![];
    for s in sizes {
        let px = icon::rgba(s);
        let mask = (s.div_ceil(32) * 4 * s) as usize;
        let len = 40 + (s * s * 4) as usize + mask;
        let offset = 6 + 16 * sizes.len() + body.len();
        head.extend([s as u8, s as u8, 0, 0, 1, 0, 32, 0]);
        head.extend((len as u32).to_le_bytes());
        head.extend((offset as u32).to_le_bytes());
        // BITMAPINFOHEADER; the height counts the colour and mask planes.
        for v in [40, s, s * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            body.extend(v.to_le_bytes());
        }
        for row in px.chunks_exact((s * 4) as usize).rev() {
            for p in row.chunks_exact(4) {
                body.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        body.extend(vec![0u8; mask]);
    }
    head.extend(body);
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.ico");
    std::fs::write(&path, head).unwrap();
    let mut res = winresource::WindowsResource::new();
    res.set_icon(path.to_str().unwrap());
    res.set("ProductName", "HexaView");
    res.set("FileDescription", "HexaView file viewer");
    // The icon needs the Windows SDK; the viewer works without it.
    if let Err(e) = res.compile() {
        println!("cargo:warning=no exe icon: {e}");
    }
}
