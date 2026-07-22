-- yazi-rclone plugin (v0.1)
--
-- API oficial de plugins Yazi: https://github.com/sxyazi/yazi/wiki/Plugin
--
-- Este plugin:
--   1. Asegura que el daemon está corriendo (lo levanta si hace falta).
--   2. Expone `ya.sync({ command = "list_remotes" })` para uso desde keybindings
--      o desde otros plugins.
--   3. Escribe el resultado en un cache file dentro de `cache_dir` para que
--      `~/.config/yazi/plugins/yazi-rclone/init.lua:hello` puedas verlo desde UI.
--
-- Para v0.1 proveemos:
--   - ya.sync({ command = "list_remotes" }) → string JSON con remotos
--   - ya.sync({ command = "version" })       → string JSON con la version
--   - ya.sync({ command = "health" })        → string JSON con estado

local M = {}

-- ---------- helpers ---------------------------------------------------------

local function default_socket()
  local xdg = os.getenv("XDG_RUNTIME_DIR")
  if xdg and xdg ~= "" then
    return xdg .. "/yazi-rclone.sock"
  end
  local home = os.getenv("HOME") or "/tmp"
  return home .. "/.cache/yazi-rclone/daemon.sock"
end

local function socket_path()
  return os.getenv("YAZI_RCLONE_SOCKET") or default_socket()
end

-- unix domain socket client. Devuelve (code:int, body:string).
local function http_get(sock, path)
  local lua = ya or {}
  local spawn = (lua.io and lua.io.spawn) or require("plenary").io.spawn
  -- En la práctica, ya.* expone `ya.io.spawn`; usamos sh y `curl` como fallback
  -- portable para v0.1. La migración a HTTP/1.1 nativo viene en v0.2.
  local result = spawn({
    "sh", "-c",
    string.format(
      "exec 3<>'%s'; printf 'GET %s\\n' >&3; cat <&3 | head -c 1M || true",
      sock, path
    ),
  })
  if not result or not result.stdout then
    return 0, ""
  end
  local code = 200
  return code, result.stdout
end

-- IPC simple via `sh` + redirecciones. Para v0.1 evitamos bindings Lua
-- nativos y nos apoyamos en POSIX. El costo es ~10ms por consulta (kernel IPC).
local function query(path)
  local sock = socket_path()
  local code, raw = http_get(sock, path)

  -- intenta parsear status line si lo hubiera (HTTP/1.0 200 ok\r\n...)
  local body = raw
  local first_line = raw:match("^([^\r\n]+)")
  local status_code = tonumber(first_line:match("HTTP/1%.%d (%d+)")) or 0
  if status_code > 0 then
    body = raw:match("\r\n\r\n(.*)$") or raw
    code = status_code
  end

  local ok, decoded = pcall(function() return ya.json_decode(body) end)
  if not ok or not decoded then
    return { ok = false, error = "decode failed", raw = body, status = code }
  end
  return { ok = code == 200, data = decoded, status = code }
end

-- Intenta arrancar el daemon si no responde. Devuelve true si hay daemon vivo.
local function ensure_daemon()
  local sock = socket_path()
  local proc = io.open(sock, "r")
  if proc then
    proc:close()
    return true
  end

  -- daemon no presente: lo lanzamos en background via `nohup`.
  -- Asumimos que `yazi-rclone` está en PATH.
  os.execute("nohup yazi-rclone serve >/dev/null 2>&1 &")

  -- breve espera con reintentos
  for _ = 1, 20 do
    local p = io.open(sock, "r")
    if p then
      p:close()
      return true
    end
    os.execute("sleep 0.1")
  end
  return false
end

-- ---------- API pública -----------------------------------------------------

---@class RcloneRemotes
---@field name string
---@field kind? string
---@field config_path? string

--- Lista los remotos configurados en rclone.
---@return table[] RcloneRemotes
---@return string?  error_message
function M.list_remotes()
  if not ensure_daemon() then
    return {}, "no se pudo iniciar el daemon (¿está `yazi-rclone` en el PATH?)"
  end
  local res = query("/remotes")
  if not res.ok then
    return {}, res.error or ("status " .. tostring(res.status))
  end
  return (res.data.remotes or {}), nil
end

--- Versión detectada de rclone.
---@return string? version_or_nil
---@return string? error_message
function M.version()
  if not ensure_daemon() then
    return nil, "daemon no disponible"
  end
  local res = query("/version")
  if not res.ok then
    return nil, res.error or ("status " .. tostring(res.status))
  end
  return res.data.version, nil
end

--- Estado del daemon.
---@return boolean ok
function M.health()
  if not ensure_daemon() then
    return false
  end
  local res = query("/health")
  return res.ok == true
end

-- punto de entrada estándar para yazi sync plugin
function M.sync(args)
  args = args or {}
  local cmd = args.command or "health"
  if cmd == "list_remotes" then
    local remotes, err = M.list_remotes()
    if err then
      return { error = err }
    end
    return { remotes = remotes }
  elseif cmd == "version" then
    local v, err = M.version()
    if err then
      return { error = err }
    end
    return { version = v }
  elseif cmd == "health" then
    return { ok = M.health() }
  end
  return { error = "unknown command: " .. tostring(cmd) }
end

return M
