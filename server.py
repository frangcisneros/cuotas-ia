#!/usr/bin/env python3
"""Cuotas IA — panel local de cuota de Codex, Antigravity y OpenCode Go.

Tres fuentes, ninguna gasta cuota:

  Codex         codex app-server (stdio, JSON-RPC)
                -> account/rateLimits/read  -> usedPercent, ventana, resetsAt, plan
                -> account/usage/read       -> buckets diarios de tokens
  Antigravity   agy --print "/quota"        -> TSV de 4 filas (semanal y 5 h)
  OpenCode Go   GET opencode.ai/zen/go/v1/usage -> rolling (5 h), weekly, monthly

La credencial de OpenCode Go se lee de la base local de OpenCode
(credential/integration_id = 'opencode'), la misma que guarda /connect.

Todas tardan (agy ~22 s, app-server ~10 s). Se consultan bajo demanda
(actualización manual). El HTTP solo sirve el snapshot en memoria.

    python server.py            # 127.0.0.1:8765
    python server.py --port N
"""

import glob
import json
import os
import sqlite3
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HOST = "127.0.0.1"
PORT = 8765
FETCH_TIMEOUT = 120      # tope duro por fuente
BASE = os.path.dirname(os.path.abspath(__file__))
NO_WINDOW = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0

AGY = os.path.expandvars(r"%LOCALAPPDATA%\agy\bin\agy.exe")
OPENCODE_DB = os.path.expandvars(r"%USERPROFILE%\.local\share\opencode\opencode.db")
OPENCODE_USAGE_URL = "https://opencode.ai/zen/go/v1/usage"
USER_AGENT = "cuotas-ia/1.0"

# El binario de Codex vive en un directorio con hash que cambia con cada update,
# así que se resuelve por patrón, con el plugin host como respaldo.
CODEX_PATTERNS = (
    os.path.expandvars(r"%LOCALAPPDATA%\OpenAI\Codex\bin\*\codex.exe"),
    os.path.expandvars(r"%USERPROFILE%\.codex\plugins\.plugin-appserver\codex.exe"),
)


def find_codex():
    for pattern in CODEX_PATTERNS:
        hits = sorted(glob.glob(pattern), key=os.path.getmtime, reverse=True)
        if hits:
            return hits[0]
    return None


# --------------------------------------------------------------------------
# Codex: app-server por stdio
# --------------------------------------------------------------------------

def _rpc(exe, requests, timeout=60):
    """Levanta `codex app-server`, manda los requests y devuelve {id: result}."""
    proc = subprocess.Popen(
        [exe, "app-server"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        text=True, encoding="utf-8", errors="replace", cwd=BASE,
        creationflags=NO_WINDOW,
    )
    results = {}
    want = {r["id"] for r in requests}
    errors = []
    lock = threading.Lock()

    def pump():
        for raw in proc.stdout:
            try:
                msg = json.loads(raw)
            except ValueError:
                continue
            with lock:
                if "id" in msg and msg["id"] in want:
                    if "error" in msg:
                        errors.append(msg["error"])
                    else:
                        results[msg["id"]] = msg.get("result")

    reader = threading.Thread(target=pump, daemon=True)
    reader.start()

    try:
        for req in requests:
            proc.stdin.write(json.dumps(req) + "\n")
            proc.stdin.flush()
            if req["id"] == 1:
                # sin initialize el resto se descarta en silencio
                _wait_for(lambda: 1 in results, 15)
        _wait_for(lambda: len(results) + len(errors) >= len(want), timeout)
    finally:
        try:
            proc.stdin.close()
        except OSError:
            pass
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()

    if errors:
        raise RuntimeError("app-server devolvió error: %s" % errors[0])
    missing = want - set(results)
    if missing:
        raise RuntimeError("sin respuesta de los request %s" % sorted(missing))
    return results


def _wait_for(cond, timeout):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if cond():
            return True
        time.sleep(0.1)
    return False


def codex_quota():
    exe = find_codex()
    if not exe:
        raise RuntimeError("no se encontró codex.exe")

    res = _rpc(exe, [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize",
         "params": {"clientInfo": {"name": "cuotas-ia", "title": "cuotas-ia", "version": "1.0"}}},
        {"jsonrpc": "2.0", "id": 2, "method": "account/rateLimits/read", "params": {}},
        {"jsonrpc": "2.0", "id": 3, "method": "account/usage/read", "params": {}},
    ], timeout=FETCH_TIMEOUT)

    limits = res[2] or {}
    usage = res[3] or {}
    root = limits.get("rateLimits") or {}
    primary = root.get("primary") or {}

    out = {
        "used_percent": primary.get("usedPercent"),
        "window_minutes": primary.get("windowDurationMins"),
        "resets_at": primary.get("resetsAt"),
        "plan_type": root.get("planType"),
        "reached_type": root.get("rateLimitReachedType"),
        "spend_control_reached": root.get("spendControlReached"),
        "account_id": limits.get("accountId"),
        "daily": [
            {"date": b.get("startDate"), "tokens": b.get("tokens")}
            for b in (usage.get("dailyUsageBuckets") or [])
        ],
    }

    summary = usage.get("summary") or {}
    if summary:
        out["summary"] = summary

    credits = limits.get("rateLimitResetCredits") or {}
    out["reset_credits"] = {
        "available_count": credits.get("availableCount"),
        "credits": [
            {k: c.get(k) for k in ("title", "description", "status", "expiresAt", "grantedAt")}
            for c in (credits.get("credits") or [])
        ],
    }
    return out


# --------------------------------------------------------------------------
# Antigravity: agy --print "/quota"
# --------------------------------------------------------------------------

def antigravity_quota():
    if not os.path.exists(AGY):
        raise RuntimeError("no se encontró agy.exe")

    proc = subprocess.run(
        [AGY, "--print", "/quota"],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
        timeout=FETCH_TIMEOUT, cwd=BASE,
        creationflags=NO_WINDOW,
    )
    if proc.returncode != 0:
        tail = (proc.stderr or proc.stdout or "").strip().splitlines()
        raise RuntimeError("agy salió con %s: %s" % (
            proc.returncode, tail[-1] if tail else "sin mensaje"))

    rows = []
    for line in proc.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) != 4:
            continue
        group, window, remaining, resets_at = parts
        try:
            value = int(remaining.strip().rstrip("%"))
        except ValueError:
            continue
        rows.append({
            "group": group.strip(),
            "window": window.strip().replace(" Limit Remaining", "").strip(),
            "remaining": value,
            "resets_at": resets_at.strip(),
        })
    if not rows:
        raise RuntimeError("agy no devolvió filas parseables")
    return rows


# --------------------------------------------------------------------------
# OpenCode Go: endpoint de uso (misma credencial que /connect)
# --------------------------------------------------------------------------

def _opencode_credential():
    """Token activo de OpenCode Console y sus metadatos, desde la base local."""
    if not os.path.exists(OPENCODE_DB):
        raise RuntimeError("no se encontró la base de OpenCode")

    uri = "file:%s?mode=ro" % OPENCODE_DB.replace("\\", "/")
    con = sqlite3.connect(uri, uri=True, timeout=5)
    try:
        row = con.execute(
            "select value from credential "
            "where integration_id = 'opencode' and active = 1 "
            "order by time_updated desc limit 1"
        ).fetchone()
    finally:
        con.close()

    if not row:
        raise RuntimeError("no hay credencial de OpenCode Console")
    try:
        value = json.loads(row[0])
    except ValueError:
        raise RuntimeError("la credencial de OpenCode no es JSON válido")

    token = value.get("access") or value.get("key")
    if not token:
        raise RuntimeError("la credencial de OpenCode no tiene token")
    return token, (value.get("metadata") or {})


def opencode_quota():
    token, meta = _opencode_credential()
    req = urllib.request.Request(
        OPENCODE_USAGE_URL,
        headers={
            "Authorization": "Bearer " + token,
            # Cloudflare rechaza el User-Agent por defecto de urllib con 403/1010
            "User-Agent": USER_AGENT,
            "Accept": "application/json",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=FETCH_TIMEOUT) as resp:
            body = json.loads(resp.read().decode("utf-8", "replace"))
    except urllib.error.HTTPError as exc:
        if exc.code in (401, 403):
            raise RuntimeError("OpenCode Go rechazó la credencial")
        raise RuntimeError("OpenCode Go respondió HTTP %s" % exc.code)

    usage = body.get("usage") or {}
    rows = []
    for key, label in (("rolling", "5 horas"), ("weekly", "semanal"),
                       ("monthly", "mensual")):
        entry = usage.get(key) or {}
        percent = entry.get("percent")
        if percent is None:
            continue
        try:
            used = max(0.0, min(100.0, float(percent)))
        except (TypeError, ValueError):
            continue
        rows.append({
            "group": "OpenCode Go",
            "window": label,
            "remaining": int(round(100 - used)),
            "resets_at": entry.get("resetsAt"),
        })

    if not rows:
        raise RuntimeError("la API no devolvió ventanas de cuota")

    return {
        "rows": rows,
        "account": meta.get("email"),
        "org": meta.get("orgName"),
    }


# --------------------------------------------------------------------------
# Snapshot en background
# --------------------------------------------------------------------------

STATE = {
    "codex": None, "codex_error": None,
    "antigravity": None, "antigravity_error": None,
    "opencode": None, "opencode_error": None,
    "updated_at": None, "refreshing": False,
}
_LOCK = threading.Lock()


def _run(name, fn):
    try:
        data = fn()
        with _LOCK:
            STATE[name] = data
            STATE[name + "_error"] = None
    except Exception as exc:  # una fuente caída no puede tumbar la otra
        with _LOCK:
            STATE[name + "_error"] = str(exc)


def refresh():
    with _LOCK:
        if STATE["refreshing"]:
            return
        STATE["refreshing"] = True
    try:
        threads = [
            threading.Thread(target=_run, args=("codex", codex_quota), daemon=True),
            threading.Thread(target=_run, args=("antigravity", antigravity_quota), daemon=True),
            threading.Thread(target=_run, args=("opencode", opencode_quota), daemon=True),
        ]
        for t in threads:
            t.start()
        for t in threads:
            t.join(timeout=FETCH_TIMEOUT + 15)
        with _LOCK:
            STATE["updated_at"] = time.time()
    finally:
        with _LOCK:
            STATE["refreshing"] = False


def snapshot():
    with _LOCK:
        data = dict(STATE)
    if data["updated_at"]:
        data["age_seconds"] = round(time.time() - data["updated_at"])
    else:
        data["age_seconds"] = None
    data["refresh_seconds"] = None
    return data


# --------------------------------------------------------------------------
# HTTP
# --------------------------------------------------------------------------

MIME = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".woff2": "font/woff2",
    ".json": "application/json; charset=utf-8",
    ".svg": "image/svg+xml",
}


class Handler(BaseHTTPRequestHandler):
    server_version = "cuotas-ia/1.0"

    def log_message(self, fmt, *args):
        # el panel pide /api/quota cada 15 s: solo se loguea lo que rompe
        # (404, 500, primera carga de /)
        line = fmt % args
        if "/api/quota" not in line and "/assets/" not in line:
            print(line, flush=True)

    def _send(self, code, body, content_type="text/plain; charset=utf-8", cache=False):
        payload = body if isinstance(body, bytes) else body.encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store" if not cache else "public, max-age=3600")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        try:
            self.wfile.write(payload)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _file(self, rel):
        path = os.path.normpath(os.path.join(BASE, rel))
        if not path.startswith(BASE) or not os.path.isfile(path):
            self._send(404, "no existe\n")
            return
        ext = os.path.splitext(path)[1].lower()
        with open(path, "rb") as fh:
            self._send(200, fh.read(), MIME.get(ext, "application/octet-stream"),
                       cache=ext == ".woff2")

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path in ("/", "/index.html"):
            self._file("panel.html")
        elif path == "/api/quota":
            if not STATE["updated_at"] and not STATE["refreshing"]:
                threading.Thread(target=refresh, daemon=True).start()
            self._send(200, json.dumps(snapshot(), ensure_ascii=False),
                       "application/json; charset=utf-8")
        elif path == "/api/refresh":
            if not STATE["refreshing"]:
                threading.Thread(target=refresh, daemon=True).start()
            self._send(200, '{"ok":true}\n', "application/json; charset=utf-8")
        elif path.startswith("/assets/"):
            self._file(path[1:])
        else:
            self._send(404, "no existe\n")


def main():
    global PORT
    if "--port" in sys.argv:
        PORT = int(sys.argv[sys.argv.index("--port") + 1])

    srv = ThreadingHTTPServer((HOST, PORT), Handler)
    print("Cuotas IA -> http://%s:%d/" % (HOST, PORT))
    print("  codex.exe  %s" % (find_codex() or "NO ENCONTRADO"))
    print("  agy.exe    %s" % (AGY if os.path.exists(AGY) else "NO ENCONTRADO"))
    print("  opencode   %s" % (OPENCODE_DB if os.path.exists(OPENCODE_DB) else "NO ENCONTRADO"))
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        print("\nfin")


if __name__ == "__main__":
    main()
