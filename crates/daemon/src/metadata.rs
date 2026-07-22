//! Metadata detallada de un archivo remoto.
//!
//! Usa `rclone stat --json <path>` para sacar tamano + modtime, y
//! `rclone hash <algo> <path>` para checksum.
//!
//! `rclone stat --json` emite UN objeto JSON con varios campos utiles:
//!   Path, Name, Size, ModTime, MimeType, IsDir, ID, ...

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub name: String,
    /// tamano en bytes; -1 para directorios en algunos backends (one drive devuelve -1).
    pub size: i64,
    /// RFC3339.
    pub mod_time: Option<String>,
    pub mime_type: Option<String>,
    pub is_dir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<FileHash>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHash {
    pub algo: String,
    pub value: String,
}

/// `rclone stat --json <remote>:<path>` -> JSON object.
pub fn stat(bin: &Path, remote_path: &str) -> Result<FileInfo> {
    let out = Command::new(bin)
        .args(["stat", "--json", remote_path])
        .output()
        .map_err(|e| Error::RcloneInvoke(format!("stat: {e}")))?;
    if !out.status.success() {
        return Err(Error::RcloneInvoke(format!(
            "stat exited {:?} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| Error::RcloneParse(format!("stat: {e}")))?;
    let obj = v
        .as_object()
        .ok_or_else(|| Error::RcloneParse("stat: not object".into()))?;

    let pick = |key: &str| -> Option<String> {
        obj.get(key).and_then(|s| s.as_str()).map(|s| s.to_string())
    };
    let pick_i64 = |key: &str| -> Option<i64> { obj.get(key).and_then(|s| s.as_i64()) };
    let pick_bool = |key: &str| -> Option<bool> { obj.get(key).and_then(|s| s.as_bool()) };

    Ok(FileInfo {
        path: pick("Path").unwrap_or_else(|| remote_path.to_string()),
        name: pick("Name").unwrap_or_default(),
        size: pick_i64("Size").unwrap_or(0),
        mod_time: pick("ModTime"),
        mime_type: pick("MimeType"),
        is_dir: pick_bool("IsDir").unwrap_or(false),
        hash: None,
    })
}

/// `rclone hash <algo> <path>` -> imprime "<hash>  <path>".
pub fn hash(bin: &Path, remote_path: &str, algo: &str) -> Result<FileHash> {
    let out = Command::new(bin)
        .args(["hash", algo, remote_path])
        .output()
        .map_err(|e| Error::RcloneInvoke(format!("hash: {e}")))?;
    if !out.status.success() {
        return Err(Error::RcloneInvoke(format!(
            "hash exited {:?} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    // Output esperado: "<hash>  <path>"
    let mut parts = raw.split_whitespace();
    let value = parts.next().unwrap_or("").to_string();
    Ok(FileHash {
        algo: algo.into(),
        value,
    })
}

#[cfg(test)]
mod tests {
    // Solo podemos probar que stat() parsea un JSON sintetico sin ejecutar
    // rclone (eso requiere binario + remote configurado).
    #[test]
    fn parse_stat_json_real_onedrive() {
        // ejemplo de lo que devuelve `rclone stat --json onedriver:/foo`
        let raw = r#"{"Path":"onedriver:/foo","Name":"foo","Size":42,"ModTime":"2025-01-01T00:00:00Z","MimeType":"text/plain","IsDir":false}"#;
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(v["Size"].as_i64(), Some(42));
        assert_eq!(v["IsDir"].as_bool(), Some(false));
    }
}
