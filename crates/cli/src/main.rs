//! CLI binario principal de yazi-rclone.
//!
//! Subcomandos:
//!   serve     → arranca el daemon (Unix socket)
//!   doctor    → corre las verificaciones descritas en la vision.md
//!   remotes   → lista los remotos en JSON por stdout
//!   ls <path> → lista un path remoto con glifos Unicode + sizes
//!   help/version → información estática

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use tracing::info;
use tracing_subscriber::EnvFilter;

use yazi_rclone_daemon::{config, ipc, ipc::client};

/// urlencode minimal: solo % + non-ASCII chars + unsafe ASCII (espacio, ?, &, =).
/// No RFC3986 completo, alcanza para UNIX domain pathsockets sobre IPC.
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        let c = byte as char;
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '~' | '/' | ':' => {
                out.push(c);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[tokio::main]
async fn main() -> ExitCode {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("yazi_rclone=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args).await {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(2)
        }
    }
}

async fn run(args: &[String]) -> Result<ExitCode> {
    match args.first().map(String::as_str) {
        None | Some("help") | Some("-h") | Some("--help") => {
            print_help();
            Ok(ExitCode::SUCCESS)
        }
        Some("version") | Some("-V") | Some("--version") => {
            println!("yazi-rclone {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Some("serve") => {
            let socket = socket_path()?;
            info!(?socket, "starting daemon");
            ipc::serve(&socket).await?;
            Ok(ExitCode::SUCCESS)
        }
        Some("doctor") => doctor().await,
        Some("remotes") => remotes_json().await,
        Some("ls") => {
            // Capturamos el path tal cual (un solo argumento posicional).
            let rest: Vec<String> = args[1..].to_vec();
            ls_cmd(&rest).await
        }
        Some("download") => {
            let rest: Vec<String> = args[1..].to_vec();
            transfer_cmd(&rest, false).await
        }
        Some("upload") => {
            let rest: Vec<String> = args[1..].to_vec();
            transfer_cmd(&rest, true).await
        }
        Some("queue") => queue_cmd().await,
        Some(other) => {
            eprintln!("unknown subcommand: {other}");
            print_help();
            Ok(ExitCode::from(2))
        }
    }
}

fn print_help() {
    println!(
        "yazi-rclone {}\n\n\
         USO:\n  \
             yazi-rclone <SUBCOMANDO>\n\n\
         SUBCOMANDOS:\n  \
             serve        Arranca el daemon (Unix socket)\n  \
             doctor       Diagnostica rclone + cache + socket\n  \
             remotes      Lista los remotos en JSON\n  \
             ls <path>    Lista un path remoto (ej. 'onedriver:/')\n  \
             download <remote>:<path>/<local>   Lanza download\n  \
             upload <local>/<remote>:<path>     Lanza upload\n  \
             queue        Lista transfers activos\n  \
             help         Muestra esta ayuda\n  \
             version      Version del binario\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn socket_path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("YAZI_RCLONE_SOCKET") {
        return Ok(PathBuf::from(p));
    }
    Ok(config::default_socket_path())
}

/// Asegura que el daemon está corriendo. Si no, lo lanza y espera el socket.
async fn ensure_daemon_for_ls(socket: &PathBuf) -> Result<()> {
    if tokio::net::UnixStream::connect(socket).await.is_ok() {
        return Ok(());
    }
    let _ = std::process::Command::new("yazi-rclone")
        .arg("serve")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    for _ in 0..30 {
        if tokio::net::UnixStream::connect(socket).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    anyhow::bail!("daemon no arranca en {}", socket.display())
}

async fn ls_cmd(args: &[String]) -> Result<ExitCode> {
    if args.is_empty() {
        eprintln!("uso: yazi-rclone ls <remote>:<path>");
        eprintln!("ej.: yazi-rclone ls onedriver:/");
        return Ok(ExitCode::from(2));
    }
    let remote_path = args[0].clone();

    let socket = socket_path()?;
    ensure_daemon_for_ls(&socket).await?;

    // Codificamos solo '%' y espacio; ':' y '/' los dejamos literales
    // porque rclone los quiere así y el daemon los decodifica literal.
    let encoded = remote_path.replace('%', "%25").replace(' ', "%20");

    // Versión + remote kind (para el header con glyph).
    let (_v_code, v_body) = client::get(&socket, "/version").await?;
    let version = v_body
        .lines()
        .find(|l| l.contains("\"version\""))
        .and_then(|l| l.split("\"version\":\"").nth(1))
        .and_then(|s| s.split('"').next())
        .unwrap_or("?")
        .to_string();

    let (_r_code, r_body) = client::get(&socket, "/remotes-lines").await?;
    let remote = remote_path
        .split(':')
        .next()
        .unwrap_or("")
        .to_string();
    let kind = r_body
        .lines()
        .find(|l| {
            let line = l.trim();
            if line.is_empty() {
                return false;
            }
            line.split('\t').next() == Some(remote.as_str())
        })
        .map(|l| {
            l.split('\t')
                .nth(1)
                .map(|s| s.to_string())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let glyph = kind_glyph(&kind);

    // Listamos.
    let (code, body) = client::get(&socket, &format!("/ls-lines/{encoded}")).await?;
    if code != 200 {
        let err = body
            .lines()
            .find(|l| l.contains("\"error\""))
            .unwrap_or("(unknown)")
            .trim();
        eprintln!("{glyph} {remote_path} — error {code}: {err}");
        return Ok(ExitCode::FAILURE);
    }

    let mut n_dir = 0usize;
    let mut n_file = 0usize;
    let mut preview: Vec<String> = Vec::new();
    // consultamos el cache: el set de paths cacheados (sin duplicar).
    use std::collections::HashSet;
    let cached_paths: HashSet<String> = match client::get(&socket, "/cache").await {
        Ok((200, body)) => serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v.get("entries").cloned())
            .and_then(|arr| arr.as_array().cloned())
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| {
                        e.get("path")
                            .and_then(|p| p.as_str())
                            .map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => HashSet::new(),
    };

    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('d') {
            n_dir += 1;
            let name = rest.trim_start_matches('\t');
            preview.push(format!("  ↪ {name}/"));
        } else if let Some(rest) = line.strip_prefix('-') {
            n_file += 1;
            let mut parts = rest.trim_start_matches('\t').splitn(2, '\t');
            let name = parts.next().unwrap_or("").to_string();
            let size = parts.next().unwrap_or("").to_string();
            let size_str = match size.parse::<i64>().ok() {
                Some(n) if n > 0 => format!(" ({})", human_size(n)),
                _ => String::new(),
            };
            // Marker de cache: ✓ si cacheado, ☁ si solo remoto.
            // Formato: "✓ name (size)" o "☁ name (size)".
            let cache_marker = if cached_paths.contains(&name)
                || cached_paths.contains(&format!("/{name}"))
            {
                "✓"
            } else {
                "☁"
            };
            preview.push(format!("  {cache_marker} {name}{size_str}"));
        }
    }

    println!("{glyph} {remote_path}  ·  rclone {version}");
    println!("{n_dir} dirs, {n_file} archivos");
    println!();
    if preview.is_empty() {
        println!("(directorio vacío)");
        return Ok(ExitCode::SUCCESS);
    }
    let cap = 100;
    for (i, p) in preview.iter().enumerate() {
        if i == cap {
            println!("  ... ({} más)", preview.len() - cap);
            break;
        }
        println!("{p}");
    }
    Ok(ExitCode::SUCCESS)
}

fn human_size(bytes: i64) -> String {
    let n = bytes as f64;
    if n < 1024.0 {
        return format!("{n} B");
    }
    if n < 1024.0 * 1024.0 {
        return format!("{:.1} KB", n / 1024.0);
    }
    if n < 1024.0 * 1024.0 * 1024.0 {
        return format!("{:.1} MB", n / 1024.0 / 1024.0);
    }
    format!("{:.2} GB", n / 1024.0 / 1024.0 / 1024.0)
}

fn kind_glyph(kind: &str) -> &'static str {
    let k = kind.to_lowercase();
    if k.starts_with("onedrive")
        || k.starts_with("drive")
        || k.starts_with("dropbox")
        || k.starts_with("mega")
        || k.starts_with("proton")
        || k.starts_with("box")
        || k.starts_with("pcloud")
        || k.starts_with("icloud")
    {
        "☁"
    } else if k.starts_with("s3")
        || k.starts_with("azure")
        || k.starts_with("b2")
        || k.starts_with("gcs")
        || k.starts_with("oracle")
    {
        "⛁"
    } else if k.starts_with("sftp")
        || k.starts_with("ftp")
        || k.starts_with("smb")
        || k.starts_with("webdav")
        || k.starts_with("http")
    {
        "⌬"
    } else if k == "alias" {
        "↪"
    } else if k == "local" {
        "◊"
    } else {
        "?"
    }
}

async fn doctor() -> Result<ExitCode> {
    use yazi_rclone_daemon::rclone;

    println!("== yazi-rclone doctor ==");

    let mut ok = true;

    print_section("rclone");
    match rclone::find_rclone() {
        Ok(path) => println!("  binario  : {}", path.display()),
        Err(err) => {
            println!("  ✗ no encontrado ({err})");
            ok = false;
            return Ok(ExitCode::from(if ok { 0 } else { 1 }));
        }
    }
    let path = rclone::find_rclone()?;
    match rclone::rclone_version(&path) {
        Ok(v) => println!("  versión  : {v}"),
        Err(err) => {
            println!("  ✗ version: {err}");
            ok = false;
        }
    }
    match rclone::list_remotes(&path) {
        Ok(rs) => println!("  remotos  : {} configurado(s)", rs.len()),
        Err(err) => {
            println!("  ✗ remotos : {err}");
            ok = false;
        }
    }

    print_section("socket");
    let socket = socket_path()?;
    println!("  ruta     : {}", socket.display());
    match tokio::net::UnixStream::connect(&socket).await {
        Ok(stream) => {
            let _ = stream;
            println!("  ✓ alcanzable");
            match client::get(&socket, "/health").await {
                Ok((200, _)) => println!("  ✓ /health OK"),
                Ok((code, body)) => {
                    println!("  ✗ /health devolvió {code}: {body}");
                    ok = false;
                }
                Err(err) => {
                    println!("  ✗ /health falló: {err}");
                    ok = false;
                }
            }
            match client::get(&socket, "/remotes").await {
                Ok((200, _)) => println!("  ✓ /remotes OK"),
                Ok((code, body)) => {
                    println!("  ✗ /remotes devolvió {code}: {body}");
                    ok = false;
                }
                Err(err) => {
                    println!("  ✗ /remotes falló: {err}");
                    ok = false;
                }
            }
        }
        Err(err) => {
            println!("  ⚠ no hay daemon escuchando: {err}");
            println!("    iniciá uno con `yazi-rclone serve`");
        }
    }

    print_section("caché");
    let cache_dir = config::Config::default().cache_dir;
    println!("  dir      : {}", cache_dir.display());
    match std::fs::create_dir_all(&cache_dir) {
        Ok(_) => println!("  ✓ escribible"),
        Err(err) => {
            println!("  ✗ no escribible: {err}");
            ok = false;
        }
    }

    println!();
    if ok {
        println!("OK");
        Ok(ExitCode::SUCCESS)
    } else {
        println!("FAIL");
        Ok(ExitCode::FAILURE)
    }
}

fn print_section(title: &str) {
    println!();
    println!("[{title}]");
}

async fn remotes_json() -> Result<ExitCode> {
    match yazi_rclone_daemon::rclone::detect() {
        Ok(info) => {
            println!("{}", serde_json::to_string_pretty(&info)?);
            Ok(ExitCode::SUCCESS)
        }
        Err(err) => {
            eprintln!("{err}");
            Ok(ExitCode::FAILURE)
        }
    }
}

// =====================================================================
// Transfer: download / upload / queue
// =====================================================================

/// download: splittea el argumento `remote>:<path>/<local>`.
///
/// Regla: dividimos en el PRIMER `:/` (no `:` solo, sino `:/`). Lo de la
/// izquierda es el `remote_name`. Lo de la derecha arranca con `/`
/// (porque `<path>` empieza con `/` en formato rclone). La parte derecha
/// tiene la forma `<path>/<local>`. El ÚLTIMO `/` marca el límite entre
/// `<path>` y `<local>`, salvo cuando el destino es path absoluto:
/// `<path>/<local>` puede ser `Documents/foo.txt//tmp/bar.txt`. Aquí el
/// `//` parece doble pero es solo "path terminó en /, después arranca
/// destino absoluto". Nuestro split por `:/` es el delimitador correcto.
fn split_download_arg(combined: &str) -> Option<(String, String)> {
    // First `:/` separates remote name from path.
    let sep = combined.find(":/")?;
    let remote_name = combined[..sep].to_string();
    let after_colon = &combined[sep + 1..]; // "/<path>/<local>"
    if !after_colon.starts_with('/') {
        return None;
    }
    let after_slash = &after_colon[1..]; // "<path>/<local>"

    // Estrategia de separacion path/local:
    // 1) Preferir `//` (doble barra) si existe: marca el limite confiable
    //    cuando el destino es path absoluto. La PRIMER `/` de la doble
    //    pertenece al destino (es la inicial del path absoluto).
    // 2) Si no hay `//`, usar el ULTIMO `/` simple (destino relativo).
    let (remote_path, local_dest) = if let Some(double_pos) = after_slash.find("//") {
        let rp = after_slash[..double_pos].to_string();
        // el local arranca con "/" (la primera de la doble)
        let ld = format!("/{}", &after_slash[double_pos + 2..]);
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

/// upload: splittea `<local>/<remote>:<path>`. Más simple: primer `/`.
fn split_upload_arg(combined: &str) -> Option<(String, String)> {
    let first_slash = combined.find('/')?;
    let src = combined[..first_slash].to_string();
    let dst = combined[first_slash + 1..].to_string();
    if src.is_empty() || dst.is_empty() {
        return None;
    }
    Some((src, dst))
}

fn split_src_dst(args: &[String], mode_upload: bool, arg_name_hint: &str) -> Option<(String, String)> {
    if args.is_empty() {
        eprintln!(
            "uso: yazi-rclone {} {}",
            if mode_upload { "upload" } else { "download" },
            arg_name_hint
        );
        return None;
    }
    let combined = args[0].as_str();
    let result = if mode_upload {
        split_upload_arg(combined)
    } else {
        split_download_arg(combined)
    };
    if result.is_none() {
        eprintln!(
            "argumento invalido: {:?}; esperaba {} (download: <remote>:<path>/<local>; upload: <local>/<remote>:<path>)",
            combined, arg_name_hint
        );
    }
    result
}

async fn transfer_cmd(args: &[String], mode_upload: bool) -> Result<ExitCode> {
    let (src, dst) = match split_src_dst(
        args,
        mode_upload,
        "<src>/<dst> con el formato que corresponda",
    ) {
        Some(p) => p,
        None => return Ok(ExitCode::from(2)),
    };

    // asegura daemon
    let socket = socket_path()?;
    ensure_daemon_for_ls(&socket).await?;

    let endpoint = if mode_upload {
        format!("/upload/{}", url_encode(&format!("{src}/{dst}")))
    } else {
        format!("/download/{}", url_encode(&format!("{src}/{dst}")))
    };
    let (code, body) = yazi_rclone_daemon::ipc::client::get(&socket, &endpoint).await?;
    if code != 202 && code != 200 {
        eprintln!("transfer fallo: {}", body);
        return Ok(ExitCode::FAILURE);
    }

    // extraer id y mostrar
    let id = body
        .lines()
        .find(|l| l.contains("\"id\""))
        .and_then(|l| l.split("\"id\":\"").nth(1))
        .and_then(|s| s.split('"').next())
        .unwrap_or("?")
        .to_string();

    println!("transfer iniciado: {id}");
    println!("direccion    : {}", if mode_upload { "upload" } else { "download" });
    println!("source       : {src}");
    println!("dest         : {dst}");
    println!();
    println!("monitorear con: yazi-rclone queue");

    Ok(ExitCode::SUCCESS)
}

async fn queue_cmd() -> Result<ExitCode> {
    let socket = socket_path()?;
    // si no hay daemon, intentar correr el subcomando sin daemon
    if tokio::net::UnixStream::connect(&socket).await.is_err() {
        eprintln!("daemon no esta corriendo (PID socket: {})", socket.display());
        return Ok(ExitCode::FAILURE);
    }
    let (code, body) = yazi_rclone_daemon::ipc::client::get(&socket, "/queue").await?;
    if code != 200 {
        eprintln!("queue fallo: {}", body);
        return Ok(ExitCode::FAILURE);
    }
    // parseamos "transfers" + "summary" del JSON y mostramos tabular.
    let summary_line = body
        .lines()
        .find(|l| l.contains("\"summary\""))
        .unwrap_or("");
    // Parseo por linea super simple: escupimos tal cual porque ya es JSON valido.
    println!("{}", body);
    let _ = summary_line; // unused guard
    Ok(ExitCode::SUCCESS)
}
