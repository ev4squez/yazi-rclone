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

/// Una entrada devuelta por `rclone lsjson` (un archivo o directorio).
///
/// `lsjson` (https://rclone.org/commands/rclone_lsjson/) emite muchas claves:
///   Path, Name, Size, MimeType, ModTime (RFC3339), IsDir, ID, URL, ...
///
/// El JSON tiene AMBOS `Path` y `Name` (son iguales), por eso no podemos
/// derivar Serialize/Deserialize directamente: el campo aparece dos veces y
/// serde aborta.
///
/// Implementamos Deserialize manual priorizando `Name` (basename) y
/// cayendo a `Path` cuando `Name` no esté.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_dir: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mod_time: Option<String>,
}

impl<'de> serde::Deserialize<'de> for Entry {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // Tomamos el JSON crudo y lo parseamos con serde_json::Value para
        // inspeccionar manualmente las claves que nos importan (Name vs Path).
        let v: serde_json::Value = serde_json::Value::deserialize(deserializer)?;
        let obj = v.as_object().ok_or_else(|| {
            serde::de::Error::custom("expected JSON object for lsjson entry")
        })?;
        let pick = |keys: &[&str]| -> Option<String> {
            for k in keys {
                if let Some(val) = obj.get(*k) {
                    if let Some(s) = val.as_str() {
                        return Some(s.to_string());
                    }
                }
            }
            None
        };
        let as_i64 = |keys: &[&str]| -> Option<i64> {
            for k in keys {
                if let Some(val) = obj.get(*k) {
                    if let Some(n) = val.as_i64() {
                        return Some(n);
                    }
                }
            }
            None
        };
        let as_bool = |keys: &[&str]| -> Option<bool> {
            for k in keys {
                if let Some(val) = obj.get(*k) {
                    if let Some(b) = val.as_bool() {
                        return Some(b);
                    }
                }
            }
            None
        };
        let name = pick(&["Name", "Path"])
            .ok_or_else(|| serde::de::Error::custom("lsjson entry missing Name/Path"))?;
        Ok(Entry {
            name,
            is_dir: as_bool(&["IsDir"]),
            size: as_i64(&["Size"]),
            mime_type: pick(&["MimeType"]),
            mod_time: pick(&["ModTime"]),
        })
    }
}

/// Lista el contenido de un path remoto via `rclone lsjson`.
///
/// Por seguridad NO recursa; pasamos `--max-depth 1` para evitar que un
/// `onedriver:` con 50k archivos genere MBs de respuesta.
///
/// `remote_path` puede ser "mi_drive:/Documents" o "mi_drive:" (raíz).
/// Devuelve Vec<Entry> posiblemente vacío (no es error si el dir está vacío).
pub fn list_path(bin: &std::path::Path, remote_path: &str) -> Result<Vec<Entry>> {
    let out = Command::new(bin)
        .args(["lsjson", "--max-depth", "1", remote_path])
        .output()
        .map_err(|e| Error::RcloneInvoke(format!("lsjson: {e}")))?;
    if !out.status.success() {
        return Err(Error::RcloneInvoke(format!(
            "lsjson exited with {:?} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let trimmed = stdout.trim();
    if trimmed.is_empty() || trimmed == "[]" {
        return Ok(Vec::new());
    }
    // lsjson por default emite cada objeto en una línea (JSON Lines), no
    // un array JSON único. Lo parseamos con from_reader → Vec<Entry>.
    let entries: Vec<Entry> = serde_json::from_reader(trimmed.as_bytes())
        .map_err(|e| Error::RcloneParse(format!("lsjson: {e}")))?;
    Ok(entries)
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

/// `rclone copyto <src> <dst>` y `rclone moveto <src> <dst>` — upload y
/// download. Devuelven un `Command` que se puede `.spawn()` y luego
/// `.wait()` para esperar la terminación.
///
/// Spawnear es no-bloqueante: el daemon puede registrar el transfer como
/// 'Running' y actualizar status al terminal.
pub fn copy_to(bin: &std::path::Path, src: &str, dst: &str) -> std::process::Command {
    let mut cmd = Command::new(bin);
    cmd.args(["copyto", "--progress", "--no-traverse", src, dst]);
    cmd
}

/// igual que copy_to pero para upload.
pub fn copyup_to(bin: &std::path::Path, src: &str, dst: &str) -> std::process::Command {
    let mut cmd = Command::new(bin);
    cmd.args(["copyto", "--progress", src, dst]);
    cmd
}

/// `rclone bisync` (v0.7 vision) — wrapper simple.
pub fn bisync(bin: &std::path::Path, path1: &str, path2: &str) -> std::process::Command {
    let mut cmd = Command::new(bin);
    cmd.args(["bisync", "sync", path1, path2]);
    cmd
}

/// `rclone rc` API check: arranca `rclone rcd --rc-no-auth` en otra conexion
/// y devuelve si responde. Solo arranca para validar, no persiste.
pub fn check_rc_api(bin: &std::path::Path) -> bool {
    let out = Command::new(bin)
        .args(["rc", "version", "--rc-no-auth"])
        .env("RCLONE_RC_URL", "http://127.0.0.1:5572")
        .output();
    match out {
        Ok(o) => o.status.success(),
        Err(_) => false,
    }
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

    // ---- Entry::deserialize (cover for the duplicate-`Path`-field case) ----

    #[test]
    fn entry_dup_name_and_path() {
        // rclone lsjson emite TANTO "Name" COMO "Path" con el mismo basename.
        // Antes, un #[derive(Deserialize)] directo fallaba con
        // "duplicate field Path". Ahora el Deserialize custom prioriza Name.
        let json = r#"{"Name":"mi_archivo.txt","Path":"mi_archivo.txt","Size":1234,"IsDir":false,"MimeType":"text/plain"}"#;
        let entry: Entry = serde_json::from_str(json).expect("debe deserializar");
        assert_eq!(entry.name, "mi_archivo.txt");
        assert_eq!(entry.size, Some(1234));
        assert_eq!(entry.is_dir, Some(false));
    }

    #[test]
    fn entry_only_path() {
        // Si rclone solo emite Path (sin Name), caemos a Path como fallback.
        let json = r#"{"Path":"folder/file.txt","Size":42,"IsDir":true}"#;
        let entry: Entry = serde_json::from_str(json).expect("debe deserializar");
        assert_eq!(entry.name, "folder/file.txt");
        assert_eq!(entry.is_dir, Some(true));
    }

    #[test]
    fn entry_minimal_path_only() {
        // Caso minimalista: solo Name+IsDir, sin Size ni MimeType.
        let json = r#"{"Name":"foo","Path":"foo","IsDir":true}"#;
        let entry: Entry = serde_json::from_str(json).expect("debe deserializar");
        assert_eq!(entry.name, "foo");
        assert_eq!(entry.size, None);
        assert_eq!(entry.mime_type, None);
        assert_eq!(entry.mod_time, None);
    }

    #[test]
    fn entry_missing_both_name_and_path_fails() {
        // Sin Name ni Path no podemos identificar la entrada.
        let json = r#"{"Size":1}"#;
        let res: std::result::Result<Entry, _> = serde_json::from_str(json);
        assert!(res.is_err(), "debe fallar sin Name/Path");
    }
}
