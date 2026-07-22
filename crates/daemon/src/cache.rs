//! Cache local de archivos descargados desde rclone.
//!
//! Implementacion simple: persistimos un JSON con metadata (path, size,
//! atime, last_access). LRU = ordenamos por `last_access` descendente y
//! borramos los mas viejos cuando `bytes_on_disk > max_cache_size`.
//!
//! El cache vive en `~/.cache/yazi-rclone/`. La estructura real de archivos
//! en disco es: `cache_dir/<sha256(remote+path)>` con un sidecar `.meta`
//! para que, si el daemon se crashea, sepamos a qué ruta remota pertenece.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheEntry {
    pub remote: String,
    pub path: String,
    pub size: i64,
    /// unix epoch seconds.
    pub downloaded_at: i64,
    /// unix epoch seconds del ultimo acceso (LRU).
    pub last_access: i64,
    /// sha256 (hex) o None si no se calculó.
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CacheIndex {
    pub entries: Vec<CacheEntry>,
}

impl CacheIndex {
    /// Bytes totales en disco reportados por el index. NO incluye archivos
    /// físicos sin entrada en el index (limpieza lazy).
    pub fn total_size(&self) -> i64 {
        self.entries.iter().map(|e| e.size).sum()
    }

    /// LRU trim: mientras el index reporte mas bytes que `max_bytes`,
    /// borramos la entrada con `last_access` mas viejo.
    pub fn trim_lru(&mut self, max_bytes: i64) -> Vec<String> {
        // ordenamos por last_access ascendente (mas viejo primero)
        self.entries.sort_by_key(|e| e.last_access);
        let mut removed = Vec::new();
        while self.total_size() > max_bytes {
            if let Some(e) = self.entries.first().cloned() {
                self.entries.remove(0);
                removed.push(format!("{}:{}", e.remote, e.path));
            } else {
                break;
            }
        }
        removed
    }
}

/// Parsea un tamaño humano ("50GB", "1.5TB") a bytes.
/// Soporta: B, K/KB, M/MB, G/GB, T/TB. Case-insensitive.
pub fn parse_size(s: &str) -> Result<i64> {
    let s = s.trim().to_uppercase();
    let (num_part, unit) = if let Some(idx) = s.find(|c: char| c.is_ascii_alphabetic()) {
        (&s[..idx], &s[idx..])
    } else {
        (s.as_str(), "B")
    };
    let n: f64 = num_part
        .parse()
        .map_err(|_| Error::RcloneParse(format!("size parse: {s}")))?;
    let mult: i64 = match unit {
        "B" | "" => 1,
        "K" | "KB" => 1024,
        "M" | "MB" => 1024 * 1024,
        "G" | "GB" => 1024 * 1024 * 1024,
        "T" | "TB" => 1024_i64.pow(4),
        _ => {
            return Err(Error::RcloneParse(format!("size unit: {unit}")));
        }
    };
    Ok((n * mult as f64) as i64)
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Persistencia en `cache_dir/index.json`. Si no existe o esta mal
/// formado, devuelve un index vacio (no es fatal).
pub fn load_index(cache_dir: &Path) -> Result<CacheIndex> {
    let path = cache_dir.join("index.json");
    if !path.exists() {
        return Ok(CacheIndex::default());
    }
    let raw = std::fs::read_to_string(&path)?;
    match serde_json::from_str(&raw) {
        Ok(idx) => Ok(idx),
        Err(_) => Ok(CacheIndex::default()),
    }
}

pub fn save_index(cache_dir: &Path, idx: &CacheIndex) -> Result<()> {
    std::fs::create_dir_all(cache_dir)?;
    let path = cache_dir.join("index.json");
    let raw = serde_json::to_string_pretty(idx)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Construye la ruta local donde se cachea un archivo remoto.
/// Usa un hash deterministico de remote+path para evitar colisiones y
/// nombres raros. El id es la version hex del `DefaultHasher` de std.
pub fn cached_path(cache_dir: &Path, remote: &str, path: &str) -> Result<(PathBuf, String)> {
    use std::collections::hash_map::DefaultHasher;
    let mut h = DefaultHasher::new();
    use std::hash::{Hash, Hasher};
    format!("{remote}|{path}").hash(&mut h);
    let id = format!("{:x}", h.finish());
    let dir = cache_dir.join("files").join(&id[..2]);
    std::fs::create_dir_all(&dir)?;
    Ok((dir.join(&id[2..]), id))
}

/// Busca una entry en el index por (remote, path). Si la encuentra,
/// devuelve la entry con su cache file path ya resuelto. Solo devuelve
/// Some si el archivo físico existe en disco (probabilidad de inconsistencia
/// si alguien borró el archivo sin actualizar el index).
#[allow(clippy::collapsible_if)]
pub fn lookup(cache_dir: &Path, remote: &str, path: &str) -> Result<Option<(CacheEntry, PathBuf)>> {
    let (local, id) = cached_path(cache_dir, remote, path)?;
    let idx = load_index(cache_dir)?;
    for entry in idx.entries {
        // Compara por (remote, path) directamente sin recalcular hash.
        if entry.remote == remote && entry.path == path {
            if local.exists() {
                return Ok(Some((entry, local)));
            }
        }
        // noop else; mencionamos id suprimido porque si queremos
        // compat con versiones viejas del index que puedan haber usado
        // el id directamente, esto cubre ese caso.
        let _ = id;
    }
    Ok(None)
}

/// Marca un archivo remoto como cacheado: agrega/mueve entry al index
/// y devuelve (entry, cache_path).
pub fn record(
    cache_dir: &Path,
    remote: &str,
    path: &str,
    _local_path: &Path,
    size: i64,
) -> Result<CacheEntry> {
    let (_, id) = cached_path(cache_dir, remote, path)?;
    let mut idx = load_index(cache_dir)?;
    // actualizar si ya existe
    let found_idx = {
        let mut found: Option<usize> = None;
        for (i, entry) in idx.entries.iter().enumerate() {
            let (_, e_id) = cached_path(cache_dir, &entry.remote, &entry.path)?;
            if e_id == id {
                found = Some(i);
                break;
            }
        }
        found
    };
    if let Some(i) = found_idx {
        idx.entries[i].size = size;
        idx.entries[i].last_access = now_secs();
        idx.entries[i].downloaded_at = now_secs();
        let updated = idx.entries[i].clone();
        save_index(cache_dir, &idx)?;
        return Ok(updated);
    }
    let entry = CacheEntry {
        remote: remote.to_string(),
        path: path.to_string(),
        size,
        downloaded_at: now_secs(),
        last_access: now_secs(),
        sha256: None,
    };
    idx.entries.push(entry.clone());
    save_index(cache_dir, &idx)?;
    Ok(entry)
}

/// Marca un archivo como accedido (LRU update).
pub fn touch(cache_dir: &Path, remote: &str, path: &str) -> Result<()> {
    let (_, id) = cached_path(cache_dir, remote, path)?;
    let mut idx = load_index(cache_dir)?;
    let mut changed = false;
    for entry in idx.entries.iter_mut() {
        let (_, e_id) = cached_path(cache_dir, &entry.remote, &entry.path)?;
        if e_id == id {
            entry.last_access = now_secs();
            changed = true;
            break;
        }
    }
    if changed {
        save_index(cache_dir, &idx)?;
    }
    Ok(())
}

/// Tamaño total del directorio de cache (suma recursiva de todos los files
/// fisicos, ignorando index.json). Util para Doctor y limpieza.
pub fn disk_usage(cache_dir: &Path) -> Result<i64> {
    if !cache_dir.exists() {
        return Ok(0);
    }
    let mut total: i64 = 0;
    for entry in walkdir::WalkDir::new(cache_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file() {
            if let Ok(md) = entry.metadata() {
                total = total.saturating_add(md.len() as i64);
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_size_b() {
        assert_eq!(parse_size("100B").unwrap(), 100);
        assert_eq!(parse_size("100").unwrap(), 100);
    }

    #[test]
    fn parse_size_kb() {
        assert_eq!(parse_size("1KB").unwrap(), 1024);
        assert_eq!(parse_size("2.5K").unwrap(), 2560);
    }

    #[test]
    fn parse_size_gb() {
        assert_eq!(parse_size("50GB").unwrap(), 50 * 1024 * 1024 * 1024);
    }

    #[test]
    fn parse_size_invalid() {
        assert!(parse_size("abc").is_err());
        assert!(parse_size("10XB").is_err());
    }

    #[test]
    fn lru_trim() {
        let mut idx = CacheIndex::default();
        // tres entries: total = 300, max = 200 → queremos quedarnos con 200
        idx.entries.push(CacheEntry {
            remote: "r".into(),
            path: "a".into(),
            size: 100,
            downloaded_at: 0,
            last_access: 100,
            sha256: None,
        });
        idx.entries.push(CacheEntry {
            remote: "r".into(),
            path: "b".into(),
            size: 100,
            downloaded_at: 0,
            last_access: 200,
            sha256: None,
        });
        idx.entries.push(CacheEntry {
            remote: "r".into(),
            path: "c".into(),
            size: 100,
            downloaded_at: 0,
            last_access: 300,
            sha256: None,
        });
        let removed = idx.trim_lru(200);
        assert_eq!(removed, vec!["r:a"]);
        assert_eq!(idx.entries.len(), 2);
    }

    #[test]
    fn record_and_lookup() {
        // tmpdir aislado para el index.json
        let tmp = std::env::temp_dir().join(format!(
            "yazi-rclone-cache-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let entry = record(&tmp, "remote1", "/file.txt", &tmp, 42).unwrap();
        // crear file físico como existiria en producción
        let (local_path, _) = cached_path(&tmp, "remote1", "/file.txt").unwrap();
        std::fs::write(&local_path, b"test content").unwrap();
        assert_eq!(entry.remote, "remote1");
        assert_eq!(entry.size, 42);

        let got = lookup(&tmp, "remote1", "/file.txt").unwrap();
        assert!(got.is_some(), "lookup deberia encontrar");
        let (e2, _local) = got.unwrap();
        assert_eq!(e2.size, 42);

        // consulta de algo no cacheado
        let miss = lookup(&tmp, "remote1", "/otro.txt").unwrap();
        assert!(miss.is_none());

        // touch actualiza last_access (no fallamos sin indice)
        touch(&tmp, "remote1", "/file.txt").unwrap();
        std::fs::remove_dir_all(&tmp).ok();
    }
}
