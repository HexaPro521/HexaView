//! HexaView: one viewer for every kind of file.
pub mod app;
pub mod archive;
pub mod doc;
pub mod fs;
pub mod gpu;
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(windows)]
pub mod media;
#[cfg(unix)]
#[path = "media_unix.rs"]
pub mod media;
#[cfg(target_arch = "wasm32")]
#[path = "media_web.rs"]
pub mod media;
pub mod mesh;
pub mod office;
#[cfg(not(windows))]
pub mod pdf;
#[cfg(not(windows))]
pub mod raw;
pub mod task;
pub mod text;
pub mod theme;
pub mod views;
#[cfg(not(target_arch = "wasm32"))]
pub mod wave;
#[cfg(windows)]
#[path = "win.rs"]
pub mod sys;
#[cfg(unix)]
#[path = "unix.rs"]
pub mod sys;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(target_arch = "wasm32")]
pub use web as sys;
