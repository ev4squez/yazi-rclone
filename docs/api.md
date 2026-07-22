# API IPC (v0.1)

Transporte: Unix Domain Socket (Linux/macOS).
Protocolo: HTTP/1.0 line-based. Una sola request por conexion.

## Endpoints

### `GET /health`

Devuelve estado del daemon.

```http
GET /health HTTP/1.0
```

Respuesta:

```json
{"status":"ok"}
```

### `GET /version`

Devuelve la version detectada de `rclone`.

```json
{"version":"rclone v1.74.4"}
```

### `GET /remotes`

Devuelve el snapshot actual: binario rclone, version y remotos.

```json
{
  "path": "/usr/bin/rclone",
  "version": "rclone v1.74.4",
  "remotes": [
    {"name": "onedriver", "config_path": "/home/user/.config/rclone/rclone.conf"},
    {"name": "dropbox",   "kind": "dropbox", "config_path": "..."}
  ]
}
```

- `name` — nombre del remoto (con o sin `:` segun version de rclone).
- `kind` — opcional, solo si rclone lo devuelvió como `[tipo]` en `listremotes --long`.
- `config_path` — opcional, ruta al `rclone.conf` detectado.

## Errores

Errores 4xx/5xx devuelven JSON estructurado:

```json
{"error":"no such endpoint","path":"/foo"}
```

## Cliente Unix en Rust (ejemplo)

```rust
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

let mut s = UnixStream::connect("/tmp/yazi-rclone.sock").await?;
s.write_all(b"GET /remotes\n").await?;
let mut buf = String::new();
s.read_to_string(&mut buf).await?;
```

## Cliente Python (ejemplo)

```python
import socket
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.connect("/tmp/yazi-rclone.sock")
s.sendall(b"GET /remotes\n")
print(s.recv(1_000_000).decode())
```
