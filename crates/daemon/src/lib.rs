//! yazi-rclone daemon (entrega completa, sin versionado)
//!
//! Modulos:
//! - config      : configuración TOML (cache_dir, max_cache_size, etc.)
//! - error       : tipos Error / Result
//! - ipc         : servidor sobre Unix Domain Socket + dispatch HTTP/1.0
//! - rclone      : wrapper del binario rclone (version, remotos, ls, copy)
//! - cache       : cache LRU local persistido en JSON
//! - transfer    : cola de descargas / uploads con id y progreso
//! - metadata    : info detallada (size, mtime, hash) via rclone

pub mod cache;
pub mod config;
pub mod error;
pub mod ipc;
pub mod metadata;
pub mod rclone;
pub mod transfer;

pub use error::{Error, Result};
