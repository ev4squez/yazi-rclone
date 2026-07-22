# Changelog

Todas las versiones siguen [Semantic Versioning](https://semver.org/).

## [0.1.3] - 2026-07-21

### Added
- Plugin Lua: glifos Unicode por tipo de remoto.
    - ☁ para cloud (onedrive, google drive, dropbox, mega, icloud, box, etc.)
    - ⛁ para object storage (s3, azure blob, b2, gcs, oracle)
    - ⌬ para servicios tradicionales (sftp, ftp, smb, webdav, http)
    - ↪ para alias, ◊ para local, ? como fallback
- Plugin Lua: muestra el kind del remoto (ej. "onedriver onedrive") para
  contexto.

### Fixed
- Daemon `rclone::parse_remote_line`: soportaba solo el formato antiguo
  de rclone `[onedrive]` y devolvía `kind=None` para el formato nuevo
  `<name>: <kind>`. Ahora parsea ambos formatos. Esto afecta a todos los
  usuarios que tengan rclone v1.55+ con backends que devuelven tipo.

## [0.1.2] - 2026-07-21

### Fixed
- Plugin Lua reescrito bajo la API real de Yazi 26.x. El plugin v0.1.1
  era una librería de funciones que Yazi no sabía cómo invocar (lo
  cargaba, pero no había `entry` para mostrar nada). Ahora sigue el
  patrón canónico `return { entry = function(_, job) ... end }`.

### Added
- Daemon: endpoint `GET /remotes-lines` (text/plain con `nombre\ttipo`
  por línea). Permite a clientes sin parser JSON (ej. plugin Lua)
  consumir la lista de remotos sin pelearse con la sintaxis JSON.
- Plugin Lua: usa `Command` (expuesto por Yazi) en vez de `ya.spawn`.
- User config: nuevo keymap `c-r` para listar remotos.

## [0.1.1] - 2026-07-21

### Fixed
- Plugin Lua: reemplazado `exec 3<>>$SOCK` (no portable) por `socat` con
  fallback a `nc -U`. `socat` sí viene en el sistema objetivo.
- Plugin Lua: `_daemon_alive()` ahora consulta `/health` en lugar de
  `io.open($SOCK, 'r')` que devuelve `ENXIO` sobre Unix sockets.
- Plugin Lua: quitado `os.execute("sleep")` que era stall infinito.

### Added
- Documentación del plugin con la nueva ruta de transporte.

## [0.1.0] - 2026-07-21

### Added
- Workspace Cargo con `crates/daemon` y `crates/cli`.
- `yazi-rclone-daemon`: librería Rust con detección de rclone + remotos.
- Servidor IPC sobre Unix Domain Socket con protocolo HTTP/1.0 mínimo.
- Endpoints `GET /health`, `GET /version`, `GET /remotes`.
- Binario `yazi-rclone` con subcomandos `serve`, `doctor`, `remotes`.
- Plugin Lua (`plugin/main.lua`) que arranca el daemon si no está vivo.
- 3 tests unitarios (parsing de `listremotes --long`).
- Verifier ad-hoc `/tmp/hermes-verify-yazi-rclone-v01.sh` (PASS=13/FAIL=0).
- `clippy -D warnings` limpio.
- Documentación: `README`, `LICENSE`, `CHANGELOG`, `CODE_OF_CONDUCT`, `docs/`.

### Roadmap inmediato (v0.2)
- Navegación remota real (listar directorios remotos).
- Reemplazar spawn sh por client nativo en el plugin Lua.
- Soporte para barra de progreso.
