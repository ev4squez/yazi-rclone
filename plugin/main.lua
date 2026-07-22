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

-- unix domain socket client.
-- Usa `ya.io.spawn` (Yazi ≥ 0.4) para ejecutar un subproceso que hable
-- con el socket. Si Yazi no expone `ya.io.spawn` (versiones viejas),
-- caemos a `io.popen` que sí está en Lua 5.1+.
local function _ya_spawn(argv)
  if type(ya) == "table" and type(ya.io) == "table" and type(ya.io.spawn) == "function" then
    return ya.io.spawn(argv)
  end
  -- Fallback: io.popen ("sh" -c "<comando>") → ok, stdout
  local cmd = argv[1] or ""
  if argv[2] == "-c" then
    cmd = argv[3] or ""
  else
    for i = 2, #argv do cmd = cmd .. " " .. shell_quote(argv[i]) end
  end
  local pipe = io.popen(cmd .. " 2>/dev/null; echo __RC__$?")
  if not pipe then return nil end
  local out = pipe:read("*a") or ""
  pipe:close()
  local body, code = out:match("^(.*)__RC__(%d+)%s*$")
  return { stdout = body or out, ok = (tonumber(code) or 0) == 0 }
end

local function shell_quote(s)
  return "'" .. tostring(s):gsub("'", "'\\''") .. "'"
end

--- Habla con el daemon por Unix socket. Devuelve (code:int, body:string).
local function http_get(sock, path)
  -- Preferimos `socat` (más portable para hablar HTTP sobre Unix socket).
  -- Fallback: `nc -U <sock>` (netcat-openbsd).
  local script
  local have = io.popen("command -v socat"); local r1 = have:read("*l"); have:close()
  if r1 and r1 ~= "" then
    script = string.format(
      "printf 'GET %s\\n' | socat - UNIX-CONNECT:%s,shut-down",
      path, sock
    )
  else
    have = io.popen("command -v nc"); local r2 = have:read("*l"); have:close()
    if r2 and r2 ~= "" then
      script = string.format(
        "printf 'GET %s\\n' | nc -U 5 '%s'",
        path, sock
      )
    else
      return 0, ""
    end
  end

  local result = _ya_spawn({ "sh", "-c", script })
  if not result or not result.stdout then
    return 0, ""
  end
  -- Parseamos status line "HTTP/1.0 200 ok" si está presente
  local raw = result.stdout
  local code = 200
  local first_line = raw:match("^([^\r\n]+)") or ""
  local m = first_line:match("HTTP/1%.%d (%d+)")
  if m then code = tonumber(m) or 0 end
  local body = raw:match("\r\n\r\n(.*)$") or raw
  return code, body
end

-- IPC simple: delega HTTP al subproceso sh, parsea en Lua.
local function query(path)
  local sock = socket_path()
  local code, body = http_get(sock, path)

  local ok, decoded = pcall(function() return ya.json_decode(body) end)
  if not ok or not decoded then
    return { ok = false, error = "decode failed", raw = body, status = code }
  end
  return { ok = code == 200, data = decoded, status = code }
end

-- Intenta arrancar el daemon si no responde. Devuelve true si hay daemon vivo.
-- (io.open sobre Unix sockets falla con ENXIO, así que probamos /health).
local function _daemon_alive(sock)
  local code, body = http_get(sock, "/health")
  return code == 200 and body and body:match('"status":"ok"') ~= nil
end

local function ensure_daemon()
  local sock = socket_path()
  if _daemon_alive(sock) then return true end

  -- daemon no presente: lo lanzamos via ya.io.spawn / io.popen.
  -- Como es un servidor de larga duración, NO esperamos a que termine;
  -- usamos `&` en el shell y redirigimos a /dev/null.
  local script = "yazi-rclone serve >/dev/null 2>&1 &"
  _ya_spawn({ "sh", "-c", script })

  -- breve espera con reintentos (max ~2 s)
  for _ = 1, 20 do
    if _daemon_alive(sock) then return true end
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
