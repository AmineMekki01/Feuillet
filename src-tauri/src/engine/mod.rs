//! File work. Nothing in here knows about Tauri.
pub mod assemble;
pub mod clean;
pub mod error;
pub mod images;
pub mod ocr;
pub mod output;
pub mod protect;
pub mod redact;
pub mod batch;
pub mod compress;
pub mod crop;
pub mod render;
pub mod sign;
pub mod source;
pub mod stamp;
#[cfg(test)]
pub mod testutil;
