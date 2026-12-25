//! Files: those of the computer or, on the web, those the visitor handed to the page.
#[cfg(target_arch = "wasm32")]
pub use crate::web::fs::*;
#[cfg(not(target_arch = "wasm32"))]
pub use std::fs::*;
#[cfg(not(target_arch = "wasm32"))]
pub fn exists(p: &std::path::Path) -> bool { p.exists() }
