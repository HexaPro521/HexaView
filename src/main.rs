#![windows_subsystem = "windows"]

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    hexaview::mac::listen();
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from).map(|p| std::path::absolute(&p).unwrap_or(p));
    eframe::run_native("HexaView", hexaview::app::options(), Box::new(|cc| Ok(Box::new(hexaview::app::App::new(&cc.egui_ctx, hexaview::sys::data_dir(), file)))))
}
