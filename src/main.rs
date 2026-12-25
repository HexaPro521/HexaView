#![windows_subsystem = "windows"]

#[cfg(target_arch = "wasm32")]
fn main() { hexaview::web::start() }
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    hexaview::mac::listen();
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from).map(|p| std::path::absolute(&p).unwrap_or(p));
    let r = eframe::run_native("HexaView", hexaview::app::options(), Box::new(|cc| {
        hexaview::gpu::init(cc);
        Ok(Box::new(hexaview::app::App::new(&cc.egui_ctx, hexaview::sys::data_dir(), file)))
    }));
    if r.is_err() && hexaview::gpu::retry() { return Ok(()) }
    r
}
