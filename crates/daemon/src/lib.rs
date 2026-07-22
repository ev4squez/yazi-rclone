//! yazi-rclone daemon (v0.1)
//!
//! Responsabilidades:
//! - Detectar binario `rclone` y su versión.
//! - Listar remotos configurados (rclone listremotes + rclone.conf).
//! - Servir esas capacidades por un Unix Domain Socket local.
//!
//! Toda la lógica pesada vive acá; el plugin Lua solo consume el socket.

pub mod config;
pub mod error;
pub mod ipc;
pub mod rclone;

pub use error::{Error, Result};
