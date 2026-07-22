//! Binario principal `yazi-rclone` (v0.1).
//!
//! Subcomandos:
//! - serve    → arranca el daemon (Unix socket)
//! - doctor   → corre las verificaciones descritas en la vision.md
//! - remotes  → lista los remotos y los imprime por stdout (JSON)
//! - help/version → información estática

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
             help      Muestra esta ayuda\n  \
             version   Versión del binario\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn socket_path() -> Result<PathBuf> {
    // Override por env var para tests / instancias múltiples
    if let Some(p) = std::env::var_os("YAZI_RCLONE_SOCKET") {
        return Ok(PathBuf::from(p));
    }
    Ok(config::default_socket_path())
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
    // Para doctor, si el daemon no está corriendo lo marcamos como warning,
    // no error — puede que solo queramos validar la ruta.
    match tokio::net::UnixStream::connect(&socket).await {
        Ok(stream) => {
            let _ = stream; // cerramos de inmediato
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
