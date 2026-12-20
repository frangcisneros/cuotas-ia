#!/usr/bin/env python3
"""Cuotas IA — panel local de cuota de Antigravity y OpenCode Go.

Dos fuentes, ninguna gasta cuota:

  Antigravity   agy --print "/quota"        -> TSV de 4 filas (semanal y 5 h)
  OpenCode Go   GET opencode.ai/zen/go/v1/usage -> rolling (5 h), weekly, monthly

La credencial de OpenCode Go se lee de la base local de OpenCode
(credential/integration_id = 'opencode'), la misma que guarda /connect.

Ambas tardan (agy ~22 s). Se consultan bajo demanda (actualización manual).
El HTTP solo sirve el snapshot en memoria.

    python server.py            # 127.0.0.1:8765
    python server.py --port N
"""

import calendar
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HOST = "127.0.0.1"
PORT = 8765
FETCH_TIMEOUT = 120      # tope duro por fuente
BASE = os.path.dirname(os.path.abspath(__file__))
NO_WINDOW = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0

if os.name == "nt":
    AGY = os.path.expandvars(r"%LOCALAPPDATA%\agy\bin\agy.exe")
else:
    # Linux: el CLI de Antigravity se instala como "agy".
    AGY = shutil.which("agy") or os.path.expanduser("~/.local/bin/agy")
OPENCODE_DB = os.path.join(
    os.path.expanduser("~"), ".local", "share", "opencode", "opencode.db"
)
OPENCODE_USAGE_URL = "https://opencode.ai/zen/go/v1/usage"
USER_AGENT = "cuotas-ia/1.0"
HISTORY_DB = os.path.join(os.path.expanduser("~"), ".local", "state", "cuotas-ia", "history.db")
REFRESH_INTERVALS = {"opencode": 60, "antigravity": 300}


def _history_init():
    os.makedirs(os.path.dirname(HISTORY_DB), exist_ok=True)
    con = sqlite3.connect(HISTORY_DB, timeout=5)
    con.execute("PRAGMA journal_mode=WAL")
    con.execute("CREATE TABLE IF NOT EXISTS samples ("
                "provider TEXT, grp TEXT, window TEXT, ts REAL, remaining INTEGER, "
                "resets_at TEXT, PRIMARY KEY(provider, grp, window, ts))")
    con.commit()
    con.close()


def _record_history(name, data):
    rows = data.get("rows") if isinstance(data, dict) else data if isinstance(data, list) else []
    if not rows:
        return
    ts = time.time()
    try:
        con = sqlite3.connect(HISTORY_DB, timeout=5)
        for r in rows:
            con.execute("INSERT OR REPLACE INTO samples(provider, grp, window, ts, remaining, resets_at) "
                        "VALUES (?,?,?,?,?,?)",
                        (name, r.get("group", ""), r.get("window", ""), ts,
                         int(r.get("remaining", 0)), r.get("resets_at") or ""))
        con.commit()
        con.close()
    except Exception:
        pass


def _parse_iso(value):
    if not value:
        return None
    try:
        text = str(value)
        if text.endswith("Z"):
            text = text[:-1] + "+00:00"
        return datetime.fromisoformat(text).astimezone(timezone.utc).timestamp()
    except Exception:
        return None


def _period_start(window, end_ts):
    w = (window or "").lower()
    if "five hour" in w or "5 horas" in w or "5 hour" in w:
        return end_ts - 5 * 3600
    if "week" in w or "semanal" in w:
        return end_ts - 7 * 86400
    if "month" in w or "mensual" in w:
        dt = datetime.fromtimestamp(end_ts, timezone.utc)
        month = dt.month - 1
        year = dt.year
        if month == 0:
            month = 12
            year -= 1
        day = min(dt.day, calendar.monthrange(year, month)[1])
        return dt.replace(year=year, month=month, day=day).timestamp()
    return None


def chart_data(provider, group, window):
    with _LOCK:
        raw = STATE.get(provider)
    rows = raw.get("rows") if isinstance(raw, dict) else raw if isinstance(raw, list) else []
    if group:
        rows = [r for r in rows if r.get("group") == group]
    if window:
        rows = [r for r in rows if r.get("window") == window]
    if not rows:
        return None
    row = rows[0]
    window = row.get("window", window)
    group = row.get("group", group)
    remaining = int(row.get("remaining", 0))
    used = max(0.0, 100.0 - remaining)
    end_ts = _parse_iso(row.get("resets_at"))
    start_ts = _period_start(window, end_ts) if end_ts else None
    now = time.time()
    base = {
        "provider": provider, "group": group, "window": window,
        "remaining": remaining, "used": round(used, 2),
        "resets_at": row.get("resets_at", ""), "now": now,
    }
    if end_ts is None or start_ts is None:
        base.update({"error": "Sin fecha de reinicio", "points": [], "predicted": used,
                     "daily_avg": 0, "days_total": 0, "start": now, "end": now,
                     "runout_at": None, "forecast_end": now, "forecast_used": used})
        return base
    if start_ts > now:
        span = end_ts - start_ts
        start_ts = now - span
    pts = []
    try:
        con = sqlite3.connect(HISTORY_DB, timeout=5)
        cur = con.execute(
            "SELECT ts, remaining FROM samples WHERE provider=? AND grp=? AND window=? "
            "AND ts>=? AND ts<=? ORDER BY ts",
            (provider, group, window, start_ts - 5, now + 5))
        for ts, rem in cur.fetchall():
            pts.append((float(ts), max(0.0, min(150.0, 100.0 - float(rem)))))
        con.close()
    except Exception:
        pass
    pts = [(t, u) for t, u in pts if start_ts - 1 <= t <= now + 1]
    if not pts or pts[0][0] > start_ts + max(60.0, 0.005 * (end_ts - start_ts)):
        pts.insert(0, (start_ts, 0.0))
    if not pts or pts[-1][0] < now - 1:
        pts.append((now, used))
    if len(pts) > 400:
        step = len(pts) / 400.0
        pts = [pts[int(i * step)] for i in range(400)] + [pts[-1]]
    elapsed_days = max((now - start_ts) / 86400.0, 0.0)
    total_days = max((end_ts - start_ts) / 86400.0, 1e-6)
    if elapsed_days >= total_days:
        projected = used
        daily = used / total_days
    elif elapsed_days > 0.001:
        daily = used / elapsed_days
        projected = daily * total_days
    else:
        daily = 0.0
        projected = used
    runout_at = None
    if projected > 100.0 and daily > 0 and elapsed_days < total_days:
        days_to_limit = max(0.0, (100.0 - used) / daily)
        runout_at = min(end_ts, now + days_to_limit * 86400.0)
    elif used >= 100.0:
        runout_at = now
    if runout_at is not None:
        forecast_end = runout_at
        forecast_used = 100.0
    else:
        forecast_end = end_ts
        forecast_used = projected
    base.update({
        "start": start_ts, "end": end_ts,
        "points": [[round(t, 2), round(u, 2)] for t, u in pts],
        "predicted": round(projected, 1),
        "daily_avg": round(daily, 2),
        "days_total": round(total_days, 2),
        "runout_at": runout_at,
        "forecast_end": forecast_end,
        "forecast_used": round(forecast_used, 1),
    })
    return base


# --------------------------------------------------------------------------
# Antigravity: agy --print "/quota"
# --------------------------------------------------------------------------

def antigravity_quota():
    if not AGY or not os.path.exists(AGY):
        raise RuntimeError("Antigravity no está disponible en esta plataforma")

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
    "antigravity": None, "antigravity_error": None,
    "opencode": None, "opencode_error": None,
    "updated_at": None, "refreshing": False,
}
_LOCK = threading.Lock()
_REFRESHING = {"opencode": False, "antigravity": False}
_LAST_FETCH = {"opencode": 0.0, "antigravity": 0.0}
SOURCES = {"opencode": opencode_quota, "antigravity": antigravity_quota}


def _run(name, fn):
    try:
        data = fn()
        with _LOCK:
            STATE[name] = data
            STATE[name + "_error"] = None
            STATE["updated_at"] = time.time()
        _record_history(name, data)
    except Exception as exc:  # una fuente caída no puede tumbar la otra
        with _LOCK:
            STATE[name + "_error"] = str(exc)
    finally:
        with _LOCK:
            _REFRESHING[name] = False
            _LAST_FETCH[name] = time.time()


def refresh_source(name, force=False):
    with _LOCK:
        if _REFRESHING[name]:
            return False
        if not force and time.time() - _LAST_FETCH[name] < REFRESH_INTERVALS[name]:
            return False
        _REFRESHING[name] = True
    threading.Thread(target=_run, args=(name, SOURCES[name]), daemon=True).start()
    return True


def refresh():
    for name in SOURCES:
        refresh_source(name, force=True)


def background_loop():
    while True:
        for name in list(SOURCES):
            refresh_source(name)
        time.sleep(5)


def snapshot():
    with _LOCK:
        data = dict(STATE)
        data["refreshing"] = any(_REFRESHING.values())
    if data["updated_at"]:
        data["age_seconds"] = round(time.time() - data["updated_at"])
    else:
        data["age_seconds"] = None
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
        elif path == "/api/chart":
            qs = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query)
            data = chart_data(qs.get("provider", [""])[0], qs.get("group", [""])[0], qs.get("window", [""])[0])
            if data is None:
                self._send(404, json.dumps({"error": "sin datos"}), "application/json; charset=utf-8")
            else:
                self._send(200, json.dumps(data, ensure_ascii=False), "application/json; charset=utf-8")
        elif path == "/api/refresh":
            refresh()
            self._send(200, '{"ok":true}\n', "application/json; charset=utf-8")
        elif path.startswith("/assets/"):
            self._file(path[1:])
        else:
            self._send(404, "no existe\n")


def main():
    global PORT
    if "--port" in sys.argv:
        PORT = int(sys.argv[sys.argv.index("--port") + 1])

    _history_init()
    threading.Thread(target=background_loop, daemon=True).start()
    srv = ThreadingHTTPServer((HOST, PORT), Handler)
    print("Cuotas IA -> http://%s:%d/" % (HOST, PORT))
    print("  agy.exe    %s" % (AGY if os.path.exists(AGY) else "NO ENCONTRADO"))
    print("  opencode   %s" % (OPENCODE_DB if os.path.exists(OPENCODE_DB) else "NO ENCONTRADO"))
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        print("\nfin")


if __name__ == "__main__":
    main()
