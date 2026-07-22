#!/usr/bin/env bash
# hermes-verify-yazi-rclone-v01
# Ad-hoc verifier para yazi-rclone v0.1.
# - Compila el binario.
# - Levanta el daemon con un rclone.conf controlado.
# - Testea /health, /version, /remotes por HTTP directo sobre el socket.
# - Corre `doctor` y `remotes` (binarios).
# - Mata el daemon y limpia temporales.

set -euo pipefail

REPO="/home/elvis/Projects/yazi-rclone"
BIN="$REPO/target/release/yazi-rclone"
SOCK="/tmp/hermes-yazi-rclone.sock"
CONF="$(mktemp /tmp/hermes-yazi-rclone.conf.XXXXXX)"

export RCLONE_CONFIG="$CONF"
export YAZI_RCLONE_SOCKET="$SOCK"

PASS=0
FAIL=0

cleanup() {
  if [[ -n "${DAEMON_PID:-}" ]] && kill -0 "$DAEMON_PID" 2>/dev/null; then
    kill "$DAEMON_PID" 2>/dev/null || true
    wait "$DAEMON_PID" 2>/dev/null || true
  fi
  rm -f "$SOCK"
  # preservamos $CONF para inspección si falló
  if [[ "$FAIL" -eq 0 ]]; then
    rm -f "$CONF"
  else
    echo "FAIL>0 — conservando $CONF para inspección"
  fi
}
trap cleanup EXIT

step() { echo; echo "==[ $* ]=="; }
ok() { echo "  PASS: $*"; PASS=$((PASS+1)); }
no() { echo "  FAIL: $*"; FAIL=$((FAIL+1)); }

# --- 1. Build ---------------------------------------------------------------
step "build"
if [[ ! -x "$BIN" ]]; then
  echo "Binary missing, building…"
  ( cd "$REPO" && cargo build --release --bin yazi-rclone ) >/tmp/hermes-build.log 2>&1 || {
    tail -20 /tmp/hermes-build.log; echo BUILD_FAIL; exit 1; }
fi
[[ -x "$BIN" ]] && ok "binary at $BIN" || no "binary missing"

# --- 2. Fixture rclone.conf -------------------------------------------------
cat > "$CONF" <<'CONF'
[fakeone]
type = alias
remote = /tmp

[faketwo]
type = sftp
host = example.com
user = demo
CONF
echo "rclone conf: $CONF"

# --- 3. Levanta daemon en background ---------------------------------------
step "daemon"
rm -f "$SOCK"
nohup "$BIN" serve >/tmp/hermes-daemon.log 2>&1 &
DAEMON_PID=$!
echo "daemon pid=$DAEMON_PID sock=$SOCK"

for _ in $(seq 1 30); do
  [[ -S "$SOCK" ]] && break
  sleep 0.1
done
if [[ ! -S "$SOCK" ]]; then
  echo "DAEMON DID NOT CREATE SOCK"
  tail -10 /tmp/hermes-daemon.log
  exit 1
fi
ok "socket file present"

# --- 4. Cliente IPC: una conexión por request usando un mini helper en python ---
ipc_get() { # $1=path → stdout = raw response
  python3 - "$1" "$SOCK" <<'PY'
import socket, sys, time
path, sock = sys.argv[1], sys.argv[2]
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.settimeout(2.0)
try:
    s.connect(sock)
    s.sendall(f"GET {path}\n".encode())
    buf = bytearray()
    # Leemos hasta EOF (el server cierra después de una request)
    deadline = time.monotonic() + 2.0
    while True:
        chunk = s.recv(4096)
        if not chunk:
            break
        buf.extend(chunk)
        if time.monotonic() > deadline:
            break
    sys.stdout.write(buf.decode("utf-8", errors="replace"))
finally:
    s.close()
PY
}

step "ipc GET /health"
body=$(ipc_get /health || true)
echo "$body" | head -3
if [[ "$body" == *'"status":"ok"'* ]]; then
  ok "/health returns ok"
else
  no "/health (got: $body)"
fi

step "ipc GET /version"
body=$(ipc_get /version || true)
echo "$body" | head -3
if [[ "$body" == *'rclone v'* ]]; then
  ok "/version mentions rclone"
else
  no "/version (got: $body)"
fi

step "ipc GET /remotes"
body=$(ipc_get /remotes || true)
echo "$body" | head -20
# separar body HTTP de la cabecera
status_line=$(echo "$body" | head -1)
body_only=$(echo "$body" | awk 'BEGIN{body=0} /^\r?$/{body=1; next} body{print}')
echo "  body_only: $(echo "$body_only" | head -3)"
if [[ "$body_only" == *'fakeone'* ]]; then ok "remotes contains fakeone"; else no "remotes missing fakeone"; fi
if [[ "$body_only" == *'faketwo'* ]]; then ok "remotes contains faketwo"; else no "remotes missing faketwo"; fi
if python3 -c "import json,sys; json.loads(sys.stdin.read())" 2>/dev/null <<<"$body_only"; then
  ok "/remotes body is valid JSON"
else
  no "/remotes body not valid JSON"
fi

# --- 5. Subcomando remotes -------------------------------------------------
step 'cli remotes (binario, formato JSON)'
out=$("$BIN" remotes 2>&1)
echo "$out" | head -10
if python3 -c "import json,sys; json.loads(sys.stdin.read())" 2>/dev/null <<<"$out"; then
  ok "bin remotes JSON válido"
else
  no "bin remotes no es JSON"
fi
if [[ "$out" == *'fakeone'* ]]; then ok "bin remotes contiene fakeone"; else no "bin remotes no contiene fakeone"; fi

# --- 6. Subcomando doctor -------------------------------------------------
step 'cli doctor (binario)'
"$BIN" doctor | tee /tmp/hermes-doctor.log
if grep -q "OK" /tmp/hermes-doctor.log; then ok "doctor OK"; else no "doctor no terminó OK"; fi
if grep -q "2 configurado" /tmp/hermes-doctor.log; then ok "doctor ve 2 remotos"; else no "doctor no ve 2 remotos"; fi
if grep -q "/health OK" /tmp/hermes-doctor.log; then ok "doctor probó /health"; else no "doctor no probó /health"; fi
if grep -q "/remotes OK" /tmp/hermes-doctor.log; then ok "doctor probó /remotes"; else no "doctor no probó /remotes"; fi

# --- 7. Apago el daemon ----------------------------------------------------
step "shutdown"
kill "$DAEMON_PID" 2>/dev/null || true
wait "$DAEMON_PID" 2>/dev/null || true
DAEMON_PID=

# --- 8. Summary ------------------------------------------------------------
step "summary"
echo "PASS=$PASS FAIL=$FAIL"
[[ "$FAIL" -eq 0 ]] && echo "ALL GREEN (ad-hoc verification)" || exit 1
