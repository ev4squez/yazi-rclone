//! Servidor IPC mínimo sobre Unix Domain Socket.
//!
//! Protocolo (v0.1): line-based, una request por conexión.
//!
//! Request:
//!   GET <path>\n
//! Response:
//!   HTTP/1.0 <code> <reason>\r\n
//!   Content-Type: application/json\r\n
//!   Content-Length: N\r\n
//!   Connection: close\r\n
//!   \r\n
//!   <body json>
//!
//! Endpoints:
//!   - GET /health      → `{"status":"ok"}`
//!   - GET /version     → versión detectada de rclone
//!   - GET /remotes     → snapshot de remotos (RcloneInfo serializado)
//!   - GET /            → índice con los endpoints disponibles
//!
//! Errores devuelven 4xx/5xx con cuerpo JSON estructurado.

use crate::{Result, rclone};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;
use tokio::time::{Duration, timeout};
use tracing::{debug, info, warn};

use crate::Error as DaemonError;

/// Estado en memoria compartido entre conexiones. El snapshot puede
/// refrescarse con [`State::refresh`] (lazy en v0.1).
#[derive(Clone)]
pub struct State {
    inner: Arc<RwLock<rclone::RcloneInfo>>,
}

impl State {
    pub async fn current(&self) -> rclone::RcloneInfo {
        self.inner.read().await.clone()
    }

    pub async fn refresh(&self) -> Result<()> {
        let info = rclone::detect()?;
        *self.inner.write().await = info;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[allow(dead_code)] // expuesto por /health, listo para ampliarlo.
struct StatusBody {
    status: &'static str,
}

/// Levanta el servidor IPC. Bloquea hasta que el listener devuelva un error.
pub async fn serve(socket_path: &Path) -> Result<()> {
    if socket_path.exists() {
        std::fs::remove_file(socket_path)?;
    }
    if let Some(parent) = socket_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let listener = UnixListener::bind(socket_path)?;
    info!(?socket_path, "daemon listening");

    // Snapshot inicial; si falla, seguimos aunque con estado vacío.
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

    // Leemos la primera línea con un timeout defensivo (no bloquear forever).
    let read = match timeout(Duration::from_secs(10), reader.read_line(&mut request)).await {
        Ok(Ok(n)) => n,
        Ok(Err(err)) => return Err(err.into()),
        Err(_) => return Err(DaemonError::Ipc("read timeout".into())),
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

async fn dispatch(line: &str, state: &State) -> String {
    // línea esperada: "METHOD PATH"
    let mut it = line.splitn(2, ' ');
    let method = it.next().unwrap_or("");
    let path = it.next().unwrap_or("");

    if method != "GET" {
        return make_response(
            405,
            "method not allowed",
            Some(serde_json::json!({"error": "method not allowed"})),
        );
    }

    match path {
        "/health" => make_response(200, "ok", Some(serde_json::json!({"status": "ok"}))),
        "/" => make_response(
            200,
            "ok",
            Some(serde_json::json!({
                "name": "yazi-rclone-daemon",
                "endpoints": ["/health", "/version", "/remotes"],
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
            // Endpoint liviano: solo nombres, uno por línea, sin JSON.
            // Pensado para clientes sin parser JSON (ej. plugin Lua básico).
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
            // Cuerpo plain/text.
            let len = body.len();
            format!(
                "HTTP/1.0 200 ok\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}",
                len = len,
                body = body
            )
        }
        _ => make_response(
            404,
            "not found",
            Some(
                serde_json::json!({"error": "no such endpoint", "path": path}),
            ),
        ),
    }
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

/// Cliente IPC mínimo, útil para tests y para la CLI `doctor`.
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

        // Leemos todo hasta EOF y separamos status line del cuerpo HTTP.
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
