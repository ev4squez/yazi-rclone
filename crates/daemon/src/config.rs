//! Configuración cargada desde `~/.config/yazi-rclone/config.toml`.
//!
//! Si el archivo no existe, devuelve un `Config::default()`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Directorio del caché local (~/.cache/yazi-rclone).
    #[serde(default = "default_cache_dir")]
    pub cache_dir: PathBuf,

    /// Tamaño máximo del caché, formato humano ("50GB", "1.5TB").
    #[serde(default = "default_max_cache_size")]
    pub max_cache_size: String,

    /// Descargas paralelas (1-16 sensato).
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

    /// Algoritmo de hash por defecto (md5, sha1, sha256).
    #[serde(default = "default_hash_algo")]
    pub hash_algo: String,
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
            hash_algo: default_hash_algo(),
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

fn default_hash_algo() -> String {
    "md5".to_string()
}

/// Decodifica el max_cache_size como bytes. Si falla el parse, devuelve
/// 50GB (default razonable).
pub fn max_cache_bytes(cfg: &Config) -> i64 {
    crate::cache::parse_size(&cfg.max_cache_size).unwrap_or(50 * 1024 * 1024 * 1024)
}

/// Carga el config desde `~/.config/yazi-rclone/config.toml`. Si no
/// existe, devuelve Default. Si hay error de parse, también Default (no
/// es fatal — el usuario puede haber editado mal).
pub fn load() -> Config {
    let path = config_path();
    if !path.exists() {
        return Config::default();
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| toml::from_str(&raw).ok())
        .unwrap_or_default()
}

fn config_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join(".config").join("yazi-rclone").join("config.toml")
}

/// Resuelve la ruta de socket: env > config > default.
pub fn resolve_socket_path(cfg: &Config) -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("YAZI_RCLONE_SOCKET") {
        return Ok(PathBuf::from(p));
    }
    if let Some(p) = &cfg.socket_path {
        return Ok(p.clone());
    }
    Ok(default_socket_path())
}

/// Devuelve la ruta del socket IPC default por plataforma.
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

/// Stub para tipos en otras plataformas donde los credenciales podrian
/// variar. v0.1 solo UNIX, asi que dejamos vacio.
#[allow(dead_code)]
pub fn credentials_path() -> Result<PathBuf> {
    Err(Error::RcloneInvoke(
        "credentials_path: solo Unix en v0.1".into(),
    ))
}
