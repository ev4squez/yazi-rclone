use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Configuración del usuario (`.config/yazi-rclone/config.toml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Directorio del caché local.
    #[serde(default = "default_cache_dir")]
    pub cache_dir: PathBuf,

    /// Tamaño máximo del caché (formato humano: "50GB", "1.5TB").
    #[serde(default = "default_max_cache_size")]
    pub max_cache_size: String,

    /// Descargas paralelas.
    #[serde(default = "default_parallel_downloads")]
    pub parallel_downloads: u8,

    /// Notificaciones al completar transferencias.
    #[serde(default = "default_true")]
    pub notifications: bool,

    /// Iconos en el listado.
    #[serde(default = "default_true")]
    pub icons: bool,

    /// Ruta al socket IPC. Si está vacía, se usa la default por plataforma.
    #[serde(default)]
    pub socket_path: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cache_dir: default_cache_dir(),
            max_cache_size: default_max_cache_size(),
            parallel_downloads: default_parallel_downloads(),
            notifications: true,
            icons: true,
            socket_path: None,
        }
    }
}

fn default_cache_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join(".cache").join("yazi-rclone")
}

fn default_max_cache_size() -> String {
    "50GB".to_string()
}

fn default_parallel_downloads() -> u8 {
    4
}

fn default_true() -> bool {
    true
}

/// Devuelve la ruta del socket IPC.
///
/// Linux/macOS: `$XDG_RUNTIME_DIR/yazi-rclone.sock` o fallback a `~/.cache/yazi-rclone/daemon.sock`.
/// Windows: `%LOCALAPPDATA%\yazi-rclone\daemon.sock` (placeholder v1.0; v0.1 sólo Unix).
pub fn default_socket_path() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            return PathBuf::from(dir).join("yazi-rclone.sock");
        }
        default_cache_dir().join("daemon.sock")
    }

    #[cfg(not(unix))]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("yazi-rclone").join("daemon.sock")
    }
}
