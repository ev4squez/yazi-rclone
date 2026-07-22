# Architecture

```
        +---------------------+
        |   Yazi (frontend)   |
        +----------+----------+
                   | carga plugin
                   v
        +---------------------+
        | plugin/main.lua     |  <-- IPC cliente
        +----------+----------+
                   |
        Unix      |       single connection
        socket    |       per request
                   v
        +---------------------+
        | yazi-rclone-daemon  |  <-- Tokio + rclone CLI/RC
        | crates/daemon       |
        +----------+----------+
                   |
                   v
        +---------------------+
        |  rclone (CLI / RC)  |
        +---------------------+
```

## Crates

| crate                  | rol                                              |
| ---------------------- | ------------------------------------------------ |
| `yazi-rclone-daemon`   | Libreria Rust: deteccion rclone + IPC server.    |
| `yazi-rclone`          | Binario CLI con subcomandos (`serve`/`doctor`/...).|

## IPC (v0.1)

- Transporte: Unix Domain Socket (Linux/macOS). Windows = Named Pipes (futuro).
- Protocolo: HTTP/1.0 line-based.
- Una request por conexion.
- Timeouts defensivos (10s server, 3s client).

## Stack

- **Backend**: Rust, Tokio, Serde, TOML, Anyhow, ThisError, Tracing.
- **Frontend**: Lua, API oficial de Yazi.
- **Cloud**: rclone CLI + rclone RC API.
