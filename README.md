# yazi-rclone

> Integración nativa entre **Yazi File Manager** y **rclone**.

Administrá tus remotos en la nube (OneDrive, Google Drive, Dropbox, S3, NAS…)
directo desde la terminal, con el rendimiento y UX de Yazi.

- Vision: [`docs/vision.md`](docs/vision.md) (la vision original vive en [`yazi-rclone-vision.md`](yazi-rclone-vision.md))
- Architecture: [`docs/architecture.md`](docs/architecture.md)
- Roadmap: [`docs/roadmap.md`](docs/roadmap.md)
- Contribución: [`docs/contributing.md`](docs/contributing.md)

---

## Estado actual: v0.1 — Bootstrap

> Detectamos `rclone`, sus remotos, los exponemos por socket y los listamos
> desde el plugin Lua.

Que hace el binario:

| comando              | proposito                                                |
| -------------------- | -------------------------------------------------------- |
| `yazi-rclone serve`  | Arranca el daemon (Unix socket).                         |
| `yazi-rclone doctor` | Diagnostica rclone, caché, socket, remotos.              |
| `yazi-rclone remotes`| Lista los remotos en JSON por stdout.                    |

Endpoints IPC (HTTP/1.0 sobre Unix socket):

| ruta         | respuesta                                              |
| ------------ | ------------------------------------------------------ |
| `GET /health`| `{"status":"ok"}`                                     |
| `GET /version`| `{"version":"rclone v…"}`                             |
| `GET /remotes`| `{"path":..., "version":..., "remotes":[{...}]}`      |

## Quick start

```sh
# 1. Compilar
cargo build --release --workspace

# 2. Asegurate de tener un remoto rclone configurado
rclone listremotes

# 3. Arrancá el daemon (opcional — el plugin lo hace solo)
./target/release/yazi-rclone serve

# 4. Verificá todo
./target/release/yazi-rclone doctor
```

## Plugin Lua

El plugin vive en [`plugin/`](plugin/) y se instala en
`~/.config/yazi/plugins/yazi-rclone/`. Lee su README para más detalle.

## Requisitos

- Rust ≥ 1.75
- `rclone` ≥ 1.50 (cualquier binario reciente)
- Yazi ≥ 0.4 (para el plugin Lua)
- Sistema Unix (Linux/macOS) — Windows viene en v1.0

## Licencia

MIT — ver [`LICENSE`](LICENSE).
