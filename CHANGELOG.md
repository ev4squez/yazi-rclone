# Changelog

Todas las versiones siguen [Semantic Versioning](https://semver.org/).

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
