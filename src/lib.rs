//! This library supports the memi program and its tests and has no stable API.

pub mod cli;
pub mod client;
pub mod config;
pub mod embed;
pub mod error;
mod http;
pub mod lifecycle;
#[cfg(feature = "lua")]
mod lua;
mod mcp;
pub mod model;
pub mod ops;
pub mod package_file;
pub mod paths;
pub mod protocol;
pub mod render;
pub mod retrieval;
pub mod server;
pub mod store;
pub mod text;
pub mod typed;
#[cfg(feature = "ui")]
mod ui;
#[cfg(feature = "ui")]
#[doc(hidden)]
pub use ui::api_operations as ui_api_operations;
mod usage;
pub mod views;
pub mod vocab;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: &str = env!("MEMI_BUILD_SHA");
pub const VERSION_DISPLAY: &str =
    concat!(env!("CARGO_PKG_VERSION"), " (", env!("MEMI_BUILD_SHA"), ")");
