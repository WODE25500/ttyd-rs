//! A small Rust compatibility prototype for ttyd.

pub mod access;
pub mod auth;
pub mod cli;
pub mod config;
pub mod protocol;
pub mod rate_limit;
pub mod server;
pub mod terminal;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
