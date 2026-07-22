use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("rclone no está instalado o no se encuentra en el PATH")]
    RcloneNotFound,

    #[error("fallo al ejecutar rclone: {0}")]
    RcloneInvoke(String),

    #[error("no se pudo parsear la salida de rclone: {0}")]
    RcloneParse(String),

    #[error("error de E/S: {0}")]
    Io(#[from] std::io::Error),

    #[error("socket IPC: {0}")]
    Ipc(String),

    #[error("formato de socket inválido: {0}")]
    InvalidSocketFormat(String),

    #[error("error de serialización JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("error de configuración TOML: {0}")]
    Toml(#[from] toml::de::Error),
}
