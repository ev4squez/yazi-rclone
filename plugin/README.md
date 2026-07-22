# yazi-rclone Yazi plugin (v0.1.1)

Plugin Lua para Yazi que consume el daemon `yazi-rclone` por Unix Domain Socket.

## Instalación (Yazi)

1. Compilá el binario CLI:
   ```sh
   cargo install --path crates/cli --root ~/.local
   ```
2. Copiá este directorio a tu config de Yazi:
   ```sh
   mkdir -p ~/.config/yazi/plugins/yazi-rclone.yazi
   cp plugin/main.lua ~/.config/yazi/plugins/yazi-rclone.yazi/init.lua
   ```
3. Asegurate de que `rclone` está instalado, `socat` (o `nc`) para HTTP sobre
   Unix socket, y al menos un remoto configurado (`rclone listremotes` debe
   listarlos).
4. Iniciá el daemon (opcional — el plugin lo arranca solo si no está vivo):
   ```sh
   yazi-rclone serve
   ```

## Uso desde keybindings

Agregá a tu `~/.config/yazi/keymap.toml` dentro de `[mgr] prepend_keymap`:

```toml
{ on = [ "c", "r" ], run = "plugin yazi-rclone", desc = "Rclone: status" }
```

(El comando real depende de cómo querés invocar `sync({command=...})` —
  el plugin expone las 4 funciones; en v0.1 la integración por UI es mínima.)

## API (Lua)

```lua
local p = require("yazi-rclone")  -- o dofile según carga
local remotes, err = p.list_remotes()
local version, err  = p.version()
local ok            = p.health()
local result        = p.sync({ command = "list_remotes" | "version" | "health" })
```

## API (IPC)

- `GET /health`    → `{ "status": "ok" }`
- `GET /version`   → `{ "version": "<rclone version>" }`
- `GET /remotes`   → `RcloneInfo` serializado (name, kind, config_path)

## Transporte

v0.1.1 usa `socat - UNIX-CONNECT:<sock>,shut-down` si está disponible;
fallback a `nc -U 5`. v0.2 reemplaza por API nativa de Yazi (`ya.io.spawn`
+ conexión persistente).
