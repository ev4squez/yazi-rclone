//! Servidor IPC sobre Unix Domain Socket.
//!
//! Endpoints:
//!   GET  /health                     → healthcheck
//!   GET  /version                    → version de rclone
//!   GET  /remotes                    → lista remotos (JSON)
//!   GET  /remotes-lines             → lista remotos (text/plain)
//!   GET  /ls/<remote>:<path>         → listar (JSON)
//!   GET  /ls-lines/<remote>:<path>   → listar (text/plain)
//!   GET  /stat/<remote>:<path>       → metadata JSON (size, mtime, mime, hash opcional)
//!   GET  /download/<remote>:<path>/<dest>   → lanza download y devuelve transfer id
//!   GET  /upload/<local>/<remote>:<path>    → lanza upload y devuelve transfer id
//!   GET  /queue                       → estado cola de transfers
//!   GET  /queue/<id>                  → estado de un transfer
//!
//! Implementación: HTTP/1.0 line-based, una sola request por conexión.

use crate::{Error, Result, cache, config, metadata, rclone, transfer};
use crate::transfer::TransferQueue;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;
use tokio::time::{Duration, timeout};
use tracing::{debug, info, warn};

/// Estado en memoria compartido entre conexiones.
#[derive(Clone)]
pub struct State {
    inner: Arc<RwLock<rclone::RcloneInfo>>,
}

impl State {
    pub async fn current(&self) -> rclone::RcloneInfo {
        self.inner.read().await.clone()
    }
}

// Cache global del queue para que `TRANSFERS.get_or_init(...)` funcione
// en procesos sin tokio. Como `State` vive dentro del daemon y `dispatch`
// se ejecuta en tasks, necesitamos un puntero global. `OnceLock` resuelve.
pub static TRANSFERS: OnceLock<TransferQueue> = OnceLock::new();

/// Helper para `spawn_blocking`: necesitamos `&TransferQueue` (no `TransferQueue`
/// porque moveríamos). Como el queue está en `OnceLock` y nunca se reemplaza,
/// podemos devolverlo por `&` mediante una variable estática.
fn queue_ref() -> &'static TransferQueue {
    TRANSFERS.get_or_init(TransferQueue::new)
}

/// Levanta el daemon. Bloquea hasta que el listener falle.
pub async fn serve(socket_path: &Path) -> Result<()> {
    if socket_path.exists() {
        std::fs::remove_file(socket_path)?;
    }
    if let Some(parent) = socket_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let listener = UnixListener::bind(socket_path)?;
    info!(?socket_path, "daemon listening");

    // Snapshot inicial del estado (rclone info).
    let initial = rclone::detect().unwrap_or_else(|err| {
        warn!(?err, "initial detect failed; daemon serves empty snapshot");
        rclone::RcloneInfo {
            path: Default::default(),
            version: "unknown".into(),
            remotes: vec![],
        }
    });
    let state = State {
        inner: Arc::new(RwLock::new(initial)),
    };

    // Inicializar el queue global.
    let _ = TRANSFERS.get_or_init(TransferQueue::new);

    loop {
        let (stream, _addr) = match listener.accept().await {
            Ok(pair) => pair,
            Err(err) => {
                warn!(?err, "accept failed");
                continue;
            }
        };
        let st = state.clone();
        tokio::spawn(async move {
            if let Err(err) = handle_conn(stream, st).await {
                debug!(?err, "connection closed");
            }
        });
    }
}

async fn handle_conn(stream: UnixStream, state: State) -> Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut request = String::new();

    let read = match timeout(Duration::from_secs(10), reader.read_line(&mut request)).await {
        Ok(Ok(n)) => n,
        Ok(Err(err)) => return Err(err.into()),
        Err(_) => return Err(Error::Ipc("read timeout".into())),
    };
    if read == 0 {
        return Ok(());
    }
    let line = request.trim_end_matches(['\r', '\n']);
    debug!(?line, "request");

    let response = dispatch(line, &state).await;
    write_half.write_all(response.as_bytes()).await?;
    write_half.shutdown().await?;
    Ok(())
}

// ====================================================================
// Dispatch
// ====================================================================

async fn dispatch(line: &str, state: &State) -> String {
    let mut it = line.splitn(2, ' ');
    let method = it.next().unwrap_or("");
    let raw_path = it.next().unwrap_or("");

    if method != "GET" {
        return make_response(
            405,
            "method not allowed",
            Some(serde_json::json!({"error": "method not allowed"})),
        );
    }

    let path = raw_path;
    let decoded = if let Some(rest) = path.strip_prefix("/ls/") {
        return ls_endpoint(&percent_decode(rest), true);
    } else if let Some(rest) = path.strip_prefix("/ls-lines/") {
        return ls_endpoint(&percent_decode(rest), false);
    } else if let Some(rest) = path.strip_prefix("/stat/") {
        return stat_endpoint(&percent_decode(rest));
    } else if let Some(rest) = path.strip_prefix("/download/") {
        return download_endpoint(&percent_decode(rest));
    } else if let Some(rest) = path.strip_prefix("/upload/") {
        return upload_endpoint(&percent_decode(rest));
    } else if let Some(rest) = path.strip_prefix("/queue/") {
        return queue_one_endpoint(rest);
    } else {
        percent_decode(path).as_str() == ""
    };

    let _ = decoded;

    match path {
        "/health" => make_response(200, "ok", Some(serde_json::json!({"status": "ok"}))),
        "/" => make_response(
            200,
            "ok",
            Some(serde_json::json!({
                "name": "yazi-rclone-daemon",
                "endpoints": [
                    "/health", "/version",
                    "/remotes", "/remotes-lines",
                    "/ls/<remote>:/path", "/ls-lines/<remote>:/path",
                    "/stat/<remote>:/path",
                    "/download/<remote>:/<path>/<to_local>",
                    "/upload/<local>/<to_remote>:<path>",
                    "/queue", "/queue/<id>",
                ],
            })),
        ),
        "/version" => {
            let info = state.current().await;
            make_response(
                200,
                "ok",
                Some(serde_json::json!({ "version": info.version })),
            )
        }
        "/remotes" => {
            let info = state.current().await;
            match serde_json::to_string(&info) {
                Ok(body) => make_response(
                    200,
                    "ok",
                    Some(serde_json::from_str(&body).unwrap_or_default()),
                ),
                Err(err) => make_response(
                    500,
                    "encode",
                    Some(serde_json::json!({"error": err.to_string()})),
                ),
            }
        }
        "/remotes-lines" => {
            let info = state.current().await;
            let body: String = if info.remotes.is_empty() {
                String::new()
            } else {
                info.remotes
                    .iter()
                    .map(|r| match &r.kind {
                        Some(k) => format!("{}\t{}\n", r.name, k),
                        None => format!("{}\n", r.name),
                    })
                    .collect()
            };
            text_response(200, "ok", &body)
        }
        "/queue" => queue_endpoint(),
        "/cache" => queue_cache_endpoint(),
        _ => make_response(
            404,
            "not found",
            Some(serde_json::json!({"error": "no such endpoint", "path": path})),
        ),
    }
}

// ====================================================================
// Endpoints — estáticos, devuelven String (HTTP response)
// ====================================================================

fn ls_endpoint(remote_path: &str, json_mode: bool) -> String {
    if remote_path.is_empty() {
        return make_response(
            400,
            "bad request",
            Some(serde_json::json!({"error": "missing remote path"})),
        );
    }
    let bin = match rclone::find_rclone() {
        Ok(p) => p,
        Err(err) => {
            return make_response(
                500,
                "rclone not found",
                Some(serde_json::json!({"error": err.to_string()})),
            );
        }
    };
    let entries = match rclone::list_path(&bin, remote_path) {
        Ok(v) => v,
        Err(err) => {
            return make_response(
                500,
                "lsjson",
                Some(serde_json::json!({
                    "error": err.to_string(),
                    "remote_path": remote_path
                })),
            );
        }
    };

    if json_mode {
        let body = serde_json::json!({
            "remote_path": remote_path,
            "entries": entries,
        });
        match serde_json::to_string(&body) {
            Ok(s) => make_response(200, "ok", serde_json::from_str(&s).ok()),
            Err(err) => make_response(
                500,
                "encode",
                Some(serde_json::json!({"error": err.to_string()})),
            ),
        }
    } else {
        let mut body = String::new();
        for e in &entries {
            if e.is_dir == Some(true) {
                body.push_str(&format!("d\t{}\n", e.name));
            } else {
                let size = e.size.map(|n| n.to_string()).unwrap_or_default();
                body.push_str(&format!("-\t{}\t{}\n", e.name, size));
            }
        }
        text_response(200, "ok", &body)
    }
}

fn stat_endpoint(remote_path: &str) -> String {
    let bin = match rclone::find_rclone() {
        Ok(p) => p,
        Err(err) => {
            return make_response(
                500,
                "rclone not found",
                Some(serde_json::json!({"error": err.to_string()})),
            );
        }
    };
    match metadata::stat(&bin, remote_path) {
        Ok(info) => make_response(200, "ok", serde_json::to_value(info).ok()),
        Err(err) => make_response(
            500,
            "stat",
            Some(serde_json::json!({"error": err.to_string(), "path": remote_path})),
        ),
    }
}

fn download_endpoint(rest: &str) -> String {
    // Parseamos "remote>:<path>/<local>" usando la misma regla del CLI:
    // split por `:/`, luego por `//` o por último `/`.
    let (src, dst) = match parse_dl_arg(rest) {
        Some(p) => p,
        None => {
            return make_response(
                400,
                "bad request",
                Some(serde_json::json!({
                    "error": "esperado <remote>:<path>/<local> con // separando cuando el destino es path absoluto"
                })),
            )
        }
    };
    if src.is_empty() || dst.is_empty() {
        return make_response(
            400,
            "bad request",
            Some(serde_json::json!({"error": "src/dst vacios"})),
        );
    }

    let config = config::load();
    let cache_dir = config.cache_dir.clone();

    // Separamos `remote` y `path` del src.
    let (remote, remote_path) = match src.find(":/") {
        Some(sep) => (src[..sep].to_string(), src[sep + 1..].to_string()),
        None => (src.clone(), "/".to_string()),
    };

    // Si ya está en cache, copiamos a dst y devolvemos 200 (no download).
    match cache::lookup(&cache_dir, &remote, &remote_path) {
        Ok(Some((entry, cached_file))) => {
            let _ = cache::touch(&cache_dir, &remote, &remote_path);
            // Copiamos desde cache a dst. Si el archivo está en la
            // misma filesystem, sería ideal un hardlink, pero copy es
            // suficiente y portable.
            match std::fs::copy(&cached_file, &dst) {
                Ok(bytes) => {
                    let queue = queue_ref();
                    let transfer = transfer::Transfer::new(
                        transfer::Direction::Download,
                        src.clone(),
                        dst.clone(),
                    );
                    let id = queue.insert(transfer);
                    queue.update(&id, |t| {
                        t.bytes_done = entry.size;
                        t.bytes_total = entry.size;
                        t.status = transfer::Status::Done;
                        t.finished_at = Some(cache::now_secs());
                    });
                    return make_response(
                        200,
                        "cache hit",
                        Some(serde_json::json!({
                            "id": id,
                            "source": src,
                            "dest": dst,
                            "cached": true,
                            "size": bytes,
                        })),
                    );
                }
                Err(err) => {
                    return make_response(
                        500,
                        "copy from cache failed",
                        Some(serde_json::json!({"error": err.to_string()})),
                    );
                }
            }
        }
        Ok(None) => {
            // cache miss → seguimos al path normal de rclone
        }
        Err(err) => {
            // lookup falló (probablemente cache_dir no escribible).
            // seguimos y el cache no se llena en este caso.
            tracing::warn!(?err, "cache lookup failed");
        }
    }

    let bin = match rclone::find_rclone() {
        Ok(p) => p,
        Err(err) => {
            return make_response(
                500,
                "rclone not found",
                Some(serde_json::json!({"error": err.to_string()})),
            );
        }
    };

    let queue = queue_ref();
    let transfer = transfer::Transfer::new(
        transfer::Direction::Download,
        src.clone(),
        dst.clone(),
    );
    let id = queue.insert(transfer);

    // Lanzamos rclone copyto en background. Si falla el spawn, marcamos error.
    let mut child = rclone::copy_to(&bin, &src, &dst);
    let spawn_res = child
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    match spawn_res {
        Ok(child) => {
            queue.update(&id, |t| {
                t.status = transfer::Status::Running;
            });
            let id2 = id.clone();
            let dst_clone = dst.clone();
            let cache_dir_clone = cache_dir.clone();
            let remote_clone = remote.clone();
            let remote_path_clone = remote_path.clone();
            tokio::task::spawn_blocking(move || {
                drive_transfer(child, id2.clone(), DirectionT::Download);
                // post-procesado del cache: si terminó OK, mover a cache.
                let q = queue_ref();
                let ok_state = q.get(&id2).map(|t| t.status == transfer::Status::Done).unwrap_or(false);
                if ok_state {
                    if let Ok((cache_path, _id)) = cache::cached_path(&cache_dir_clone, &remote_clone, &remote_path_clone) {
                        // mover de dst → cache_path (es por-archivo).
                        if let Err(_e) = std::fs::rename(&dst_clone, &cache_path) {
                            // si falló (cross-device?), caemos a copy + delete.
                            if std::fs::copy(&dst_clone, &cache_path).is_ok() {
                                let _ = std::fs::remove_file(&dst_clone);
                            }
                        } else {
                            // reescribimos dst como symlink al cache si queremos
                            // (más elegante) o dejamos el dst como copia y creamos el cache.
                            // Por simplicidad copiamos también a dst (no movemos).
                            let _ = std::fs::copy(&cache_path, &dst_clone);
                        }
                        let size = std::fs::metadata(&cache_path).map(|m| m.len() as i64).unwrap_or(0);
                        let _ = cache::record(
                            &cache_dir_clone,
                            &remote_clone,
                            &remote_path_clone,
                            &cache_path,
                            size,
                        );
                    }
                }
            });
            make_response(
                202,
                "started",
                Some(serde_json::json!({
                    "id": id,
                    "source": src,
                    "dest": dst,
                    "cached": false,
                })),
            )
        }
        Err(err) => {
            queue.update(&id, |t| {
                t.status = transfer::Status::Error;
                t.error = Some(err.to_string());
            });
            make_response(
                500,
                "spawn failed",
                Some(serde_json::json!({"error": err.to_string()})),
            )
        }
    }
}

/// Parser compartido: split por `:/` (remote name | path), luego separar
/// path de local por `//` o último `/`.
fn parse_dl_arg(combined: &str) -> Option<(String, String)> {
    let sep = combined.find(":/")?;
    let remote_name = combined[..sep].to_string();
    let after_colon = &combined[sep + 1..]; // "/<path>/<local>"
    if !after_colon.starts_with('/') {
        return None;
    }
    let after_slash = &after_colon[1..]; // "<path>/<local>"
    let (remote_path, local_dest) = if let Some(double) = after_slash.find("//") {
        let rp = after_slash[..double].to_string();
        // la primer '/' de la doble pertenece al destino.
        let ld = format!("/{}", &after_slash[double + 2..]);
        if rp.is_empty() || ld.is_empty() {
            return None;
        }
        (rp, ld)
    } else {
        let last = after_slash.rfind('/');
        match last {
            None => return None,
            Some(0) => ("".to_string(), after_slash.to_string()),
            Some(i) => (after_slash[..i].to_string(), after_slash[i + 1..].to_string()),
        }
    };
    if remote_name.is_empty() || local_dest.is_empty() {
        return None;
    }
    let src = if remote_path.is_empty() {
        format!("{remote_name}:")
    } else {
        format!("{remote_name}:/{remote_path}")
    };
    Some((src, local_dest.to_string()))
}

fn upload_endpoint(rest: &str) -> String {
    let first_slash = match rest.find('/') {
        Some(i) => i,
        None => {
            return make_response(
                400,
                "bad request",
                Some(serde_json::json!({"error": "esperado <local>/<remote>:<path>"})),
            )
        }
    };
    let src = rest[..first_slash].to_string();
    let dst = rest[first_slash + 1..].to_string();
    if src.is_empty() || dst.is_empty() {
        return make_response(
            400,
            "bad request",
            Some(serde_json::json!({"error": "src/dst vacios"})),
        );
    }

    let bin = match rclone::find_rclone() {
        Ok(p) => p,
        Err(err) => {
            return make_response(
                500,
                "rclone not found",
                Some(serde_json::json!({"error": err.to_string()})),
            );
        }
    };

    let queue = queue_ref();
    let transfer = transfer::Transfer::new(
        transfer::Direction::Upload,
        src.clone(),
        dst.clone(),
    );
    let id = queue.insert(transfer);

    let mut child = rclone::copyup_to(&bin, &src, &dst);
    let spawn_res = child
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    match spawn_res {
        Ok(child) => {
            queue.update(&id, |t| {
                t.status = transfer::Status::Running;
            });
            let id2 = id.clone();
            tokio::task::spawn_blocking(move || drive_transfer(child, id2, DirectionT::Upload));
            make_response(
                202,
                "started",
                Some(serde_json::json!({
                    "id": id,
                    "source": src,
                    "dest": dst,
                })),
            )
        }
        Err(err) => {
            queue.update(&id, |t| {
                t.status = transfer::Status::Error;
                t.error = Some(err.to_string());
            });
            make_response(
                500,
                "spawn failed",
                Some(serde_json::json!({"error": err.to_string()})),
            )
        }
    }
}

// Tag discriminatorio interno (no se serializa, solo para el driver).
#[derive(Copy, Clone)]
enum DirectionT {
    Download,
    Upload,
}

/// Función que se ejecuta en `spawn_blocking` tras `spawn`. Lee el stdout
/// de rclone (que tiene lineas `Transferred: xB / yB, z%`), parsea y
/// actualiza el `Transfer` con bytes_done/bytes_total. Al final marca
/// Done o Error según el exit code del child.
fn drive_transfer(
    mut child: std::process::Child,
    id: String,
    _dir: DirectionT,
) {
    use std::io::{BufRead, BufReader};
    let q = queue_ref();
    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(|r| r.ok()) {
            if let Some((done, total)) = parse_progress(&line) {
                q.update(&id, |t| {
                    t.bytes_done = done;
                    if total > t.bytes_total {
                        t.bytes_total = total;
                    }
                });
            }
        }
    }
    match child.wait() {
        Ok(es) => {
            let ok = es.success();
            q.update(&id, |t| {
                t.status = if ok {
                    transfer::Status::Done
                } else {
                    transfer::Status::Error
                };
                t.finished_at = Some(cache::now_secs());
            });
        }
        Err(_) => {
            q.update(&id, |t| {
                t.status = transfer::Status::Error;
                t.error = Some("wait failed".into());
            });
        }
    }
}

/// Parsea "Transferred:   12.345 MiB / 100 MiB, 12%, ..." → (done, total) bytes.
fn parse_progress(line: &str) -> Option<(i64, i64)> {
    let line = line.trim();
    if !line.starts_with("Transferred") {
        return None;
    }
    let parts: Vec<&str> = line.split(',').collect();
    let first = parts.first()?;
    let inner = first.strip_prefix("Transferred:")?.trim();
    let pieces: Vec<&str> = inner.split('/').collect();
    if pieces.len() != 2 {
        return None;
    }
    Some((parse_size_str(pieces[0].trim())?, parse_size_str(pieces[1].trim())?))
}

fn parse_size_str(s: &str) -> Option<i64> {
    let mut iter = s.split_whitespace();
    let n_str = iter.next()?;
    let unit = iter.next().unwrap_or("B");
    let n: f64 = n_str.parse().ok()?;
    let mult: i64 = match unit.to_uppercase().as_str() {
        "B" => 1,
        "KIB" | "KB" => 1024,
        "MIB" | "MB" => 1024 * 1024,
        "GIB" | "GB" => 1024 * 1024 * 1024,
        "TIB" | "TB" => 1024_i64.pow(4),
        _ => return None,
    };
    Some((n * mult as f64) as i64)
}

fn queue_endpoint() -> String {
    let q = queue_ref();
    let list = q.list();
    let summary = q.summary();
    make_response(
        200,
        "ok",
        Some(serde_json::json!({
            "transfers": list,
            "summary": summary,
        })),
    )
}

fn queue_one_endpoint(id: &str) -> String {
    let q = queue_ref();
    match q.get(id) {
        Some(t) => make_response(200, "ok", serde_json::to_value(t).ok()),
        None => make_response(
            404,
            "not found",
            Some(serde_json::json!({"error": "no such transfer", "id": id})),
        ),
    }
}

/// Devuelve el listado de `CacheEntry` que tiene la config actual.
fn queue_cache_endpoint() -> String {
    let cfg = config::load();
    match cache::load_index(&cfg.cache_dir) {
        Ok(idx) => make_response(
            200,
            "ok",
            Some(serde_json::json!({
                "count": idx.entries.len(),
                "total_bytes": idx.total_size(),
                "entries": idx.entries,
            })),
        ),
        Err(err) => make_response(
            500,
            "cache index",
            Some(serde_json::json!({"error": err.to_string()})),
        ),
    }
}

// ====================================================================
// HTTP helpers
// ====================================================================

#[derive(Serialize, Deserialize, Default)]
#[allow(dead_code)]
struct StatusBody {
    status: &'static str,
}

/// Ejecuta `rclone lsjson --max-depth 1 <remote_path>` y devuelve la respuesta.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                out.push((a * 16 + b) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn text_response(code: u16, reason: &str, body: &str) -> String {
    format!(
        "HTTP/1.0 {code} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}",
        code = code,
        reason = reason,
        len = body.len(),
        body = body,
    )
}

fn make_response(code: u16, reason: &str, body: Option<serde_json::Value>) -> String {
    let payload = body.unwrap_or(serde_json::Value::Null);
    let body_json = serde_json::to_string(&payload).unwrap_or_else(|_| "null".into());
    format!(
        "HTTP/1.0 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}",
        code = code,
        reason = reason,
        len = body_json.len(),
        body = body_json,
    )
}

// ====================================================================
// Cliente IPC (uso de la CLI: doctor, etc.)
// ====================================================================

pub mod client {
    use crate::{Error, Result};
    use std::path::Path;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::UnixStream;
    use tokio::time::{Duration, timeout};

    pub async fn get(socket_path: &Path, path: &str) -> Result<(u16, String)> {
        let mut stream = timeout(Duration::from_secs(3), UnixStream::connect(socket_path))
            .await
            .map_err(|_| Error::Ipc("connect timeout".into()))??;
        let req = format!("GET {path}\n");
        stream.write_all(req.as_bytes()).await?;

        let mut buf = String::new();
        stream.read_to_string(&mut buf).await?;
        drop(stream.shutdown());

        let mut split = buf.splitn(2, "\r\n\r\n");
        let status = split.next().unwrap_or("");
        let body = split.next().unwrap_or("").to_string();

        let code = status
            .split_whitespace()
            .nth(1)
            .and_then(|t| t.parse::<u16>().ok())
            .unwrap_or(0);

        Ok((code, body))
    }
}
