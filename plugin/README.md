# yazi-rclone Yazi plugin (v0.1)

Plugin Lua para Yazi que consume el daemon `yazi-rclone` por Unix Domain Socket.

## Instalación (Yazi)

1. Compilá el binario CLI:
   ```sh
   cargo install --path crates/cli
   ```
2. Copiá este directorio a tu config de Yazi:
   ```sh
   mkdir -p ~/.config/yazi/plugins/yazi-rclone
   cp -r plugin/* ~/.config/yazi/plugins/yazi-rclone/
   ```
3. Asegurate de que `rclone` está instalado y al menos un remoto configurado
   (`rclone listremotes` debe listarlos).

## Uso desde keybindings

```lua
-- ~/.config/yazi/init.lua
require("yazi-rclone"):sync(function() end)
```

## API (para la CLI/IPC)

- `GET /health`    → `{ "status": "ok" }`
- `GET /version`   → `{ "version": "<rclone version>" }`
- `GET /remotes`   → `RcloneInfo` serializado (name, kind, config_path)

Próximos: usar el IPC nativo de Yazi (`ya.io.spawn`) en vez de sh+`nohup`,
para evitar el alias shell y poder reportar progreso.
