//! HexaView: one viewer for every kind of file.
pub mod app;
pub mod archive;
pub mod doc;
pub mod icon;
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(windows)]
pub mod media;
#[cfg(unix)]
#[path = "media_unix.rs"]
pub mod media;
pub mod mesh;
pub mod office;
pub mod text;
pub mod theme;
pub mod views;
#[cfg(windows)]
#[path = "win.rs"]
pub mod sys;
#[cfg(unix)]
#[path = "unix.rs"]
pub mod sys;
