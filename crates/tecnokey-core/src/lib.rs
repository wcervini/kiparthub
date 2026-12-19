//! Tipos, configuración, red, caché y persistencia compartida de TecnoKey Desktop.

pub mod cache;
pub mod catalog;
pub mod config;
pub mod error;
pub mod filters;
pub mod http;
pub mod lifecycle;
pub mod models;
pub mod providers;
pub mod rate_limit;

pub const APP_NAME: &str = "TecnoKey Desktop";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use error::{Result, TecnoKeyError};
