--- @since 25.5.31
--
-- yazi-rclone plugin para Yazi 26.x
--
-- Subcomandos invocables via keymap:
--   "plugin yazi-rclone"          → muestra estado del daemon + remotos
--   "plugin yazi-rclone version"  → muestra versión de rclone
--   "plugin yazi-rclone remotes"  → muestra la lista de remotos
--
-- Estructura de retorno obligatoria para Yazi 26.x: { entry = function(self, args) end }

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

local function shell_quote(s)
  return "'" .. tostring(s):gsub("'", "'\\''") .. "'"
end

-- Spawner: usa Command (expuesto por Yazi ≥ 0.4) con .spawn() + .read_to_end().
-- Devuelve { stdout = string, ok = bool }.
-- Si Yazi no expone Command (instalaciones raras), cae a io.popen.
local function _ya_spawn(argv)
  if type(Command) == "function" then
    local cmd = Command(argv[1])
    for i = 2, #argv do cmd:arg(argv[i]) end
    local child
    local ok_spawn, err = pcall(function()
      child = cmd:stdout(Command.PIPED):stderr(Command.PIPED):spawn()
    end)
    if not ok_spawn or not child then
      return { stdout = "", ok = false }
    end
    local out = child:read_to_end() or ""
    local _, status = child:wait()
    return { stdout = out, ok = status and status.success or false }
  end

  -- Fallback io.popen: sh -c "<comando>" → stdout
  -- Usamos un sentinel en stderr para no contaminar stdout:
  local cmdstr = argv[3] or "" -- asume argv = { "sh", "-c", "<script>" }
  local pipe = io.popen(cmdstr .. " 2>/dev/null; printf '\\n__HERMES_RC__%d\\n' $?")
  if not pipe then return nil end
  local out = pipe:read("*a") or ""
  pipe:close()
  local body, code = out:match("^(.*)\n__HERMES_RC__(%d+)\n%s*$")
  return { stdout = body or out, ok = (tonumber(code) or 1) == 0 }
end

--- Habla con el daemon por Unix socket. Devuelve (code:int, body:string).
local function http_get(sock, path)
  -- Preferimos socat (más portable para HTTP sobre Unix socket).
  -- Fallback: nc -U.
  local have = io.popen("command -v socat 2>/dev/null"):read("*l")
  local script
  if have and have ~= "" then
    script = string.format(
      "printf 'GET %s\\n' | socat - UNIX-CONNECT:%s,shut-down",
      path, sock
    )
  else
    local h2 = io.popen("command -v nc 2>/dev/null"):read("*l")
    if h2 and h2 ~= "" then
      script = string.format(
        "printf 'GET %s\\n' | nc -U 5 '%s'",
        path, sock
      )
    else
      return 0, ""
    end
  end

  local result = _ya_spawn({ "sh", "-c", script })
  if not result or not result.stdout or result.stdout == "" then
    return 0, ""
  end
  local raw = result.stdout
  local code = 200
  local first_line = raw:match("^([^\r\n]+)") or ""
  local m = first_line:match("HTTP/1%.%d (%d+)")
  if m then code = tonumber(m) or 0 end
  local body = raw:match("\r\n\r\n(.*)$") or raw
  return code, body
end

-- ¿Daemon vivo? Lo determinamos por GET /health (io.open sobre Unix socket
-- devuelve ENXIO, así que no funciona).
local function daemon_alive(sock)
  local code, body = http_get(sock, "/health")
  return code == 200 and body and body:match('"status":"ok"') ~= nil
end

local function ensure_daemon(sock)
  if daemon_alive(sock) then return true end
  -- Arrancamos yazi-rclone serve en background.
  local script = "yazi-rclone serve >/dev/null 2>&1 &"
  _ya_spawn({ "sh", "-c", script })
  for _ = 1, 20 do
    if daemon_alive(sock) then return true end
    os.execute("sleep 0.1")
  end
  return false
end

local function notify(level, title, content, timeout)
  ya.notify {
    title = title or "yazi-rclone",
    content = content or "",
    level = level or "info",
    timeout = timeout or 5,
  }
end

local function fail(s, ...)
  notify("error", "yazi-rclone", string.format(s, ...), 5)
end

-- Mapeo glifo por tipo de backend conocido en rclone.
-- Si el kind no matchea, usamos (?) como genérico.
local GLYPHS = {
  -- cloud storage
  ["onedrive"]          = "☁",
  ["onedrive business"] = "☁",
  ["drive"]             = "☁",
  ["google drive"]      = "☁",
  ["dropbox"]           = "☁",
  ["mega"]              = "☁",
  ["proton drive"]      = "☁",
  ["box"]               = "☁",
  ["pcloud"]            = "☁",
  ["icloud"]            = "☁",
  -- object storage
  ["s3"]                = "⛁",
  ["azure blob"]        = "⛁",
  ["azurefiles"]        = "⛁",
  ["b2"]                = "⛁",
  ["backblaze b2"]      = "⛁",
  ["gcs"]               = "⛁",
  ["google cloud storage"] = "⛁",
  ["oracle objectstorage"]= "⛁",
  -- traditional file services
  ["sftp"]              = "⌬",
  ["ftp"]               = "⌬",
  ["smb"]               = "⌬",
  ["webdav"]            = "⌬",
  ["http"]              = "⌬",
  -- archivo / alias / local
  ["alias"]             = "↪",
  ["local"]             = "◊",
}

local function glyph_for(kind)
  if not kind or kind == "" then return "?" end
  local lower = kind:lower()
  if GLYPHS[lower] then return GLYPHS[lower] end
  -- prefix match: "s3 v2.0.2 ..." -> "⛁"
  for prefix, g in pairs(GLYPHS) do
    if lower:find(prefix, 1, true) == 1 then return g end
  end
  return "?"
end

-- Estado: el último kind detectado (entre llamadas de `ls`).
-- Cuando entrás a `onedriver:/` por primera vez, lo guardamos. Mientras
-- navegás sub-carpetas, el header hereda ese kind.
LAST_KIND = LAST_KIND or nil
LAST_REMOTE = LAST_REMOTE or nil

local function remote_kind_for(remote_name)
  -- Pregunta al daemon por /remotes y devuelve el kind del remote_name.
  -- Cachea en LAST_KIND para llamadas siguientes.
  local sock = socket_path()
  if not ensure_daemon(sock) then return nil end
  local code, body = http_get(sock, "/remotes-lines")
  if code ~= 200 then return nil end
  for ln in body:gmatch("[^\r\n]+") do
    local name, kind = ln:match("^([^\t]+)\t(.*)$")
    if not name then name = ln end
    if name == remote_name then
      LAST_KIND = kind
      LAST_REMOTE = remote_name
      return kind
    end
  end
  return nil
end

-- Extrae el remote_name de un path rclone tipo "mi_drive:/Documents/foo".
local function split_remote_path(remote_path)
  local remote, sub = remote_path:match("^([^:]+):(.*)$")
  if not remote then return remote_path, "" end
  return remote, sub or ""
end

-- ---------- comando principal -----------------------------------------------

local function show_remotes()
  local sock = socket_path()
  if not ensure_daemon(sock) then
    return fail("no se pudo iniciar el daemon (¿está `yazi-rclone` en el PATH?)")
  end
  -- /remotes-lines: text/plain con formato "name\tkind\n" o "name\n" por línea.
  -- Evita parsear JSON en Lua (no asumimos cjson/dkjson instalados).
  local code, body = http_get(sock, "/remotes-lines")
  if code ~= 200 then return fail("/remotes-lines devolvió %d", code) end

  local version_code, version_body = http_get(sock, "/version")
  local rclone_version = "?"
  if version_code == 200 then
    -- body trae toda la respuesta HTTP. Buscamos el token "version":"..." en el body.
    rclone_version = version_body:match('"version"%s*:%s*"([^"]+)"') or "?"
  end

  local lines = {}
  local n = 0
  for ln in body:gmatch("[^\r\n]+") do
    local name, kind = ln:match("^([^\t]+)\t(.*)$")
    if not name then name = ln end
    n = n + 1
    local g = glyph_for(kind)
    local kind_str = kind and (" " .. kind) or ""
    lines[#lines + 1] = string.format("  %s %s%s", g, name, kind_str)
  end

  if n == 0 then
    return notify("info", "yazi-rclone", "No hay remotos configurados en rclone", 3)
  end

  -- También consultamos el cache para mostrar el resumen ☁/✓ al final.
  -- body de /cache: {"count":N,"total_bytes":N,"entries":[...]}
  local cache_summary = ""
  local cache_code, cache_body = http_get(sock, "/cache")
  if cache_code == 200 then
    local count = tonumber(cache_body:match('"count"%s*:%s*(%d+)'))
    if count then
      cache_summary = string.format("\n  ✓ %d archivos cacheados localmente", count)
    end
  end

  local header = string.format("%s — %d remoto(s):", rclone_version, n)
  notify("info", "yazi-rclone", header .. "\n" .. table.concat(lines, "\n") .. cache_summary, 8)
end

local function show_version()
  local sock = socket_path()
  if not ensure_daemon(sock) then return fail("daemon no disponible") end
  local code, body = http_get(sock, "/version")
  if code ~= 200 then return fail("/version devolvió %d", code) end
  -- La respuesta JSON llega como una sola línea; el valor está en el body
  -- (HTTP/1.0 200 ok\r\n...\r\n\r\n{"version":"rclone vX.Y.Z"}).
  local ver = body:match('"version"%s*:%s*"([^"]+)"')
  if not ver then return fail("no pude extraer versión del daemon") end
  notify("info", "yazi-rclone", "rclone: " .. ver, 3)
end

-- ls <remote>:<path>  => muestra entradas del directorio remoto
local function format_size(bytes)
  if not bytes or bytes <= 0 then return "" end
  if bytes < 1024 then return bytes .. " B" end
  if bytes < 1024 * 1024 then return string.format("%.1f KB", bytes / 1024) end
  if bytes < 1024 * 1024 * 1024 then return string.format("%.1f MB", bytes / 1024 / 1024) end
  return string.format("%.2f GB", bytes / 1024 / 1024 / 1024)
end

local function show_ls(remote_path)
  if not remote_path or remote_path == "" then
    return fail("uso: plugin yazi-rclone ls <remote>:<path>")
  end
  if not remote_path:find(":", 1, true) then
    return fail("path inválido: debe ser de la forma <remote>:<path> (ej. 'mi_drive:/Documents')")
  end
  local socket = socket_path()
  if not ensure_daemon(socket) then return fail("daemon no disponible") end

  -- /ls-lines/:remote:/path  → usa path URL-encoded (espacios, /, :)
  local encoded = remote_path:gsub("%%", "%%25"):gsub(" ", "%%20")
  local code, body = http_get(socket, "/ls-lines/" .. encoded)
  if code ~= 200 then
    local err = body:match('"error"%s*:%s*"([^"]+)"') or body:sub(1, 80)
    return fail("/ls devolvio %d: %s", code, err)
  end

  -- Detectamos el kind del backend para el glyph del header.
  local remote_name = split_remote_path(remote_path)
  local kind = LAST_KIND
  if not kind or LAST_REMOTE ~= remote_name then
    kind = remote_kind_for(remote_name)
  end
  local header_glyph = glyph_for(kind or "")

  local lines = {}
  local n_dir, n_file = 0, 0
  for ln in body:gmatch("[^\r\n]+") do
    if ln == "" then goto continue end
    local kind_char, rest = ln:match("^([%-d])%s*(.*)$")
    if not kind_char then
      goto continue
    end
    if kind_char == "d" then
      n_dir = n_dir + 1
      local name = rest:match("^([^\t]+)") or rest
      lines[#lines + 1] = string.format("  ↪ %s/", name)
    else
      n_file = n_file + 1
      local name, size = rest:match("^([^\t]+)\t(.*)$")
      if not name then name = rest end
      local sz = tonumber(size)
      local size_str = sz and sz > 0 and (" (" .. format_size(sz) .. ")") or ""
      lines[#lines + 1] = string.format("  • %s%s", name, size_str)
    end
    ::continue::
  end

  if #lines == 0 then
    return notify("info", "yazi-rclone", remote_path .. " (directorio vacío)", 3)
  end

  local header = string.format("%s %s — %d entradas (%d dirs, %d archivos)",
    header_glyph, remote_path, n_dir + n_file, n_dir, n_file)
  local preview = table.concat(lines, "\n")
  if #preview > 1500 then
    preview = preview:sub(1, 1500) .. "\n  ... (truncado, hay más)"
  end
  notify("info", "yazi-rclone", header .. "\n" .. preview, 10)
end

-- action: dispara el flujo completo (input + ls).
-- Se llama desde el keymap `plugin yazi-rclone ls` (con args={"ls"}).
-- args[2] es el path directo (cuando viene del shell via custom command);
-- si no, abrimos un prompt para que el usuario lo tipee.
local function action_ls(args)
  args = args or {}
  -- El path puede venir como un solo token (con espacios raros)
  -- o pegado tipo "fakefs:/Documents/Cosas". Yazi le pasa args[2] tal cual.
  local path = args[2]
  if path and path ~= "" then
    return show_ls(path)
  end
  -- Si no hay path, abrimos un input prompt de Yazi.
  if type(ya) == "table" and type(ya.input) == "function" then
    local value, event = ya.input {
      title = "yazi-rclone: remote path",
      pos = { "top-center", y = 3, w = 50 },
    }
    if not value or value == "" then return end
    if event == 1 then -- esc / cancel
      return
    end
    return show_ls(value)
  end
  return fail("pasame el path como argumento: plugin yazi-rclone ls <remote>:<path>")
end

-- entry point: Yazi invoca esto cuando corre `plugin <nombre>` desde keymap.
-- La firma real en Yazi 26.x es `entry(_, job)` con `job.args` como argv posicional.
local function entry(_, job)
  job = job or {}
  local args = job.args or {}
  local sub = args[1]
  if sub == "version" or sub == "--version" or sub == "-v" then
    return show_version()
  elseif sub == "list-remotes" or sub == "remotes" then
    return show_remotes()
  elseif sub == "ls" or sub == "list" then
    -- Sin más args: prompt para path. Con path: directo.
    return action_ls(args)
  end
  -- Sin sub: lista de remotos (comportamiento por defecto)
  return show_remotes()
end

return {
  entry = entry,
}
