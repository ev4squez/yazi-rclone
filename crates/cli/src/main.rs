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
             serve     Arranca el daemon (Unix socket)\n  \
             doctor    Diagnostica rclone + caché + socket\n  \
             remotes   Lista los remotos en JSON\n  \
             ls <path> Lista un path remoto (ej. 'onedriver:/')\n  \
             help      Muestra esta ayuda\n  \
             version   Versión del binario\n",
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
            preview.push(format!("  • {name}{size_str}"));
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
