//! Wrapper sobre el binario `rclone` para v0.1.
//!
//! Solo usamos: `rclone version` y `rclone listremotes --long`.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

/// Información del binario rclone detectado.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RcloneInfo {
    pub path: PathBuf,
    pub version: String,
    pub remotes: Vec<Remote>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Remote {
    pub name: String,
    /// Tipo (`onedrive`, `google drive`, `s3`, ...). `None` si rclone no lo devuelve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Ruta al `rclone.conf` parseado (si fue posible detectarlo).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_path: Option<PathBuf>,
}

/// Busca el binario rclone. Devuelve `Err(RcloneNotFound)` si no está.
pub fn find_rclone() -> Result<PathBuf> {
    let path = which::which("rclone").map_err(|_| Error::RcloneNotFound)?;
    Ok(path)
}

/// Lee la versión de rclone (`rclone version` => primera línea).
pub fn rclone_version(bin: &std::path::Path) -> Result<String> {
    let out = Command::new(bin)
        .arg("version")
        .output()
        .map_err(|e| Error::RcloneInvoke(format!("version: {e}")))?;
    if !out.status.success() {
        return Err(Error::RcloneInvoke(format!(
            "version exited with {:?}",
            out.status.code()
        )));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let first = stdout.lines().next().unwrap_or("").trim().to_string();
    if first.is_empty() {
        return Err(Error::RcloneParse("version output empty".into()));
    }
    Ok(first)
}

/// Lista los remotos configurados (`rclone listremotes --long`).
///
/// `--long` produce líneas tipo `remote_name:<resto>`. Solo conservamos el nombre
/// y, si está presente, el tipo entre corchetes (`[type]`).
pub fn list_remotes(bin: &std::path::Path) -> Result<Vec<Remote>> {
    let out = Command::new(bin)
        .args(["listremotes", "--long"])
        .output()
        .map_err(|e| Error::RcloneInvoke(format!("listremotes: {e}")))?;
    if !out.status.success() {
        return Err(Error::RcloneInvoke(format!(
            "listremotes exited with {:?}",
            out.status.code()
        )));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let config_path = locate_rclone_conf();

    let mut remotes = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, kind) = parse_remote_line(line);
        if name.is_empty() {
            continue;
        }
        remotes.push(Remote {
            name,
            kind,
            config_path: config_path.clone(),
        });
    }
    Ok(remotes)
}

/// Detección rápida. Hace todo en una sola llamada.
pub fn detect() -> Result<RcloneInfo> {
    let path = find_rclone()?;
    let version = rclone_version(&path)?;
    let remotes = list_remotes(&path)?;
    Ok(RcloneInfo {
        path,
        version,
        remotes,
    })
}

fn parse_remote_line(line: &str) -> (String, Option<String>) {
    // rclone listremotes --long tiene DOS formatos según versión:
    //
    //   Formato A (v1.55+): "<name>: <kind>"  (2 tokens separados por \t o espacio)
    //       ej: "onedriver:        onedrive"
    //
    //   Formato B (algunos builds): "<name>:\n\tpath=/...\n[<kind>]"
    //       ej: "onedriver: \tpath=/... \n[onedrive]"
    //
    // Buscamos:
    //   - nombre = primera palabra sin ":" al final
    //   - kind   = segunda palabra que NO empiece con / o path=, o algo entre []
    let mut parts = line.split_whitespace();
    let name = parts
        .next()
        .and_then(|tok| tok.strip_suffix(':'))
        .unwrap_or("")
        .to_string();

    let mut kind: Option<String> = None;
    for tok in parts {
        // Ignorar metadata tipo "path=/..." o ":/..."
        if tok.starts_with("path=") || tok.starts_with(":") {
            continue;
        }
        // Extraer contenido entre [ ] si los hay (formato B).
        //   "[onedrive]"          -> "onedrive"
        //   "something"           -> "something"
        let inner = if tok.starts_with('[') {
            tok.trim_start_matches('[').trim_end_matches(']')
        } else {
            tok
        };
        if !inner.is_empty() {
            kind = Some(inner.to_string());
            break;
        }
    }

    (name, kind)
}

fn locate_rclone_conf() -> Option<PathBuf> {
    // rclone guarda config por OS; dejamos solo el helper de UNIX para v0.1.
    #[cfg(unix)]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        for cand in [
            home.join(".config").join("rclone").join("rclone.conf"),
            home.join(".rclone.conf"),
        ] {
            if cand.exists() {
                return Some(cand);
            }
        }
        None
    }
    #[cfg(not(unix))]
    {
        let _ = std::path::PathBuf::new();
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_simple() {
        let (name, kind) = parse_remote_line("mi_onedrive:");
        assert_eq!(name, "mi_onedrive");
        assert_eq!(kind, None);
    }

    #[test]
    fn parse_with_kind_format_a() {
        // Formato A: "name: kind" separado por whitespace.
        // (rclone v1.74+ real output)
        let (name, kind) = parse_remote_line("onedriver:        onedrive");
        assert_eq!(name, "onedriver");
        assert_eq!(kind, Some("onedrive".into()));
    }

    #[test]
    fn parse_with_kind_format_b_brackets() {
        // Formato B legacy con [kind].
        let (name, kind) = parse_remote_line("mi_drive: path=/tmp/x  [onedrive]");
        assert_eq!(name, "mi_drive");
        assert_eq!(kind, Some("onedrive".into()));
    }

    #[test]
    fn parse_ignores_trailing_colon_token() {
        let (name, _) = parse_remote_line("");
        assert_eq!(name, "");
    }
}
