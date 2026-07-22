# Contributing

¡Gracias por querer contribuir a **yazi-rclone**!

## Setup local

```sh
git clone https://github.com/ev4squez/yazi-rclone
cd yazi-rclone
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Antes de un PR

1. **Tests**: `cargo test --workspace` debe pasar.
2. **Clippy**: `cargo clippy --workspace --all-targets -- -D warnings` debe pasar.
3. **Format**: `cargo fmt --all`.
4. **Verifier**: ejecutá el verifier de la versión contra la que vas a PR (ver
   `verifiers/` si existe; v0.1 → `/tmp/hermes-verify-yazi-rclone-v01.sh`).
5. **CHANGELOG**: agregar entrada bajo la sección "Unreleased".

## Estilo

- Rust 2021 edition.
- Mensajes de commit imperativos (`add foo`, no `added foo`).
- Mantener los archivos `.md` en español para el documento de vision/roadmap.

## Proceso

1. Fork + branch (`feature/foo` o `fix/bar`).
2. Cambios chicos y enfocados.
3. PR con descripcion clara + referencia a issue si existe.
4. Esperar CI verde + review.

## Releases

- `v0.x.y` → bugfix / mejora interna
- `v0.x` → feature minor (rompe compatible? como minor)
- `v1.0` → primera versión "estable"
