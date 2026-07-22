# Changelog

Todas las versiones siguen [Semantic Versioning](https://semver.org/).

## [0.2.4] - 2026-07-21

### Added
- Daemon: módulo cache cableado al download flow. Cada descarga
  exitosa se mueve a `~/.cache/yazi-rclone/files/<hash>` y se
  registra en `index.json` con LRU (last_access). Búsqueda rápida
  por hash determinístico de `remote|path`.
- Daemon: endpoint `GET /cache` que devuelve todas las entries del
  index con size y last_access.
- Daemon: cache hit en `GET /download/`. Si el archivo ya está
  cacheado localmente, lo copia a dst y devuelve 200 (sin re-download).
- Daemon: post-procesado del download — cuando termina OK, mueve
  el archivo fresco a cache_dir y registra la entry. Si ya estaba,
  actualiza last_access.
- CLI: `yazi-rclone ls` ahora consulta `/cache` y marca cada archivo:
  `✓` (cacheado localmente) o `☁` (solo remoto). Directorios siguen
  con `↪` como antes.
- Daemon: 2 tests nuevos (lookup + record) totalizan 18 tests.

### Notes
- El CLI `ls` ahora refleja el estado `☁/✓` SOLO cuando se invoca
  desde terminal. Yazi NO ve el cache (esto requiere integrar el
  estado con `ya.icon_set` que está fuera de alcance de v0.2).

## [0.2.3] - 2026-07-21

### Added
- Subcomando CLI `yazi-rclone download <remote>:<path>/<local>` lanza
  un transfer en background via el daemon. Auto-arranca el daemon si
  no está corriendo.
- Subcomando CLI `yazi-rclone upload <local>/<remote>:<path>` simétrico.
- Subcomando CLI `yazi-rclone queue` lista transfers activos via `/queue`.
- Endpoint daemon `GET /stat/<remote>:<path>`: metadata JSON.
- Endpoint daemon `GET /download/<remote>:<path>/<local>` con rclone
  copyto en background + parseo de `--progress` stdout.
- Endpoint daemon `GET /upload/<local>/<remote>:<path>` idem upload.
- Endpoint daemon `GET /queue` y `GET /queue/<id>` snapshot de cola.
- Módulo `cache.rs`: LRU persistente en JSON (`index.json`),
  `parse_size`, `disk_usage`. 5 tests.
- Módulo `transfer.rs`: `TransferQueue` con direction/status/summary.
  3 tests.
- Módulo `metadata.rs`: `rclone stat --json` + `rclone hash <algo>`.
  1 test.

### Fixed
- CLI download: parser con doble `//` para soportar path absoluto
  del destino (ej. `fakefs:/path//tmp/file.txt`).
- Plugin c-l keymap vía shell `yazi-rclone ls onedriver:/`.

### Verified
- 17 tests unitarios (cargo test --workspace, todos pasan).
- `cargo clippy --workspace --all-targets -- -D warnings` limpio.
- Tester ad-hoc `/tmp/hermes-verify-yazi-rclone-v023.sh` cubre parser,
  endpoints, help, daemon vivo, plugin, luac.



## [0.2.2] - 2026-07-21

### Fixed
- **Keymap `c-l`**: el plugin Lua fallaba con `pasame el path como
  argumento` porque `ya.input()` no está disponible en `entry()` desde
  plugins de Yazi 26.x. Reemplazamos por invocación directa al binario
  via shell: `c-l` → `yazi-rclone ls onedriver:/`, `c-L` → variante con
  input interactivo en terminal. El plugin Lua `c-r` queda para listar
  remotos.

### Added
- **Subcomando CLI `yazi-rclone ls <remote>:<path>`**: lista un path
  remoto con glifos Unicode (☁/⛁/⌬) y sizes humanizados (KB/MB/GB).
  Auto-levanta el daemon si hace falta. No requiere plugin.

## [0.2.1] - 2026-07-21

### Added
- Plugin Lua: glifos Unicode tambien en `ls <remote>:<path>`. Antes solo
  aparecía en la lista de remotos (`c-r`). Ahora cualquier navegación
  hereda el glyph del backend (☁ para onedrive, ⌬ para sftp, etc.).
- Plugin Lua: estado `LAST_KIND`/`LAST_REMOTE` para recordar el kind
  entre llamadas (no se reinicia entre dos `ls` consecutivos del
  mismo backend).

## [0.2.0] - 2026-07-21

### Added
- Daemon: `rclone::list_path()` (wrapping `rclone lsjson --max-depth 1`).
- Daemon: `Entry` struct con Deserialize custom que prioriza `Name`
  sobre `Path` y maneja el caso de "duplicate field Path" que rompía
  serde automáticamente (rclone lsjson emite ambos).
- Daemon: 2 endpoints nuevos:
    - `GET /ls/:remote:/<path>`    → JSON detallado (is_dir, size, mime, mod_time)
    - `GET /ls-lines/:remote:/<path>` → text/plain line-based para el plugin
        - `d<TAB>name`        (directorio)
        - `-<TAB>name<TAB>size` (archivo, size opcional)
- Daemon: `percent_decode()` para path encoding.
- Plugin Lua: comando `ls <remote>:<path>` con `ya.input()` prompt para
  pedir el path. Si el path viene como arg directo, se usa sin prompt.
- Plugin Lua: formateo de tamaño (B / KB / MB / GB) en notificaciones.
- User config: nuevo keymap `c-l` para invocar `ls`.

### Fixed
- Plugin Lua: `format_size` ya no es nil y maneja bytes=0 sin error.

### Verified
- 8 unit tests (`cargo test --workspace`): 4 originales + 4 nuevos
  para Entry deserialization (incluyendo el caso "duplicate field Path").
- `cargo clippy --workspace --all-targets -- -D warnings` limpio.
- Functional test contra `fakefs` (alias local): root lista 39 entries
  (14 dirs, 25 archivos); subdirs listan cientos de archivos con sizes.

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
- Navegación remota real (listar directorios remotos).  ← **ENTREGADO**
- Reemplazar spawn sh por client nativo en el plugin Lua.
- Soporte para barra de progreso.
