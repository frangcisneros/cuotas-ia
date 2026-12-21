#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::mem::zeroed;
use std::result::Result::Ok;
use std::ptr::null;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike, Utc};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// ---------- catálogo ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Src {
    Oc,
    Agy,
}

#[derive(Clone, Copy)]
struct Meta {
    id: &'static str,
    src: Src,
    name: &'static str,
}

const CATALOG: [Meta; 5] = [
    Meta { id: "oc-5h", src: Src::Oc, name: "5 horas" },
    Meta { id: "oc-week", src: Src::Oc, name: "semanal" },
    Meta { id: "oc-month", src: Src::Oc, name: "mensual" },
    Meta { id: "ag-gew", src: Src::Agy, name: "gemini · semanal" },
    Meta { id: "ag-ge5", src: Src::Agy, name: "gemini · 5 h" },
];

// paleta
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const GOOGLE: [[f32; 3]; 4] = [
    [0x42 as f32 / 255.0, 0x85 as f32 / 255.0, 0xF4 as f32 / 255.0],
    [0xEA as f32 / 255.0, 0x43 as f32 / 255.0, 0x35 as f32 / 255.0],
    [0xFB as f32 / 255.0, 0xBC as f32 / 255.0, 0x05 as f32 / 255.0],
    [0x34 as f32 / 255.0, 0xA8 as f32 / 255.0, 0x53 as f32 / 255.0],
];
/// opacidad de la parte gastada (el "tenue" que eligió Francisco)
const DIM: f32 = 0.35;
const DIM_OC: f32 = 0.55;

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
const C_BG: COLORREF = 0x1b1917; // #17191b
const C_LINE: COLORREF = 0x322e2a; // #2a2e32
const C_TEXT: COLORREF = 0xdbdfd9; // #d9dfdb
const C_DIMT: COLORREF = 0x979c94; // #949c97
const C_OKT: COLORREF = 0x9ad35f; // #5fd39a
const C_WARN: COLORREF = 0x41b3e3; // #e3b341
const C_BAD: COLORREF = 0x5c71f0; // #f0715c
const C_OC: COLORREF = 0x9ad35f;
const C_AG: COLORREF = 0xd4a979;
const C_HOVER: COLORREF = 0x232120;
const C_BTN: COLORREF = 0x2a2622;

fn tone(pct: u8) -> COLORREF {
    if pct >= 60 {
        C_OKT
    } else if pct >= 30 {
        C_WARN
    } else {
        C_BAD
    }
}

// ---------- datos ----------

#[derive(Clone, Copy, Default)]
struct Value {
    pct: u8,
    reset: Option<i64>,
}

struct App {
    slots: Vec<String>,
    values: [Option<Value>; 5],
    updated: Option<SystemTime>,
    error: Option<String>,
    hover: Option<usize>,
    visible: bool,
    /// qué ícono se está configurando (0 o 1)
    editing: usize,
    /// cuándo se pidió actualizar, para mostrar "actualizando…"
    refreshing: Option<Instant>,
    /// respuestas que faltan para terminar el refresco manual
    pending: u8,
}

static APP: OnceLock<Mutex<App>> = OnceLock::new();
static HWND_POPUP: AtomicIsize = AtomicIsize::new(0);
static HWND_HOVER: AtomicIsize = AtomicIsize::new(0);
static POPUP_CHART: OnceLock<Mutex<Option<Chart>>> = OnceLock::new();
static HOVER_CHART: OnceLock<Mutex<Option<Chart>>> = OnceLock::new();
static HOVER_STATE: OnceLock<Mutex<HoverState>> = OnceLock::new();
/// Generación de "actualizar ahora": cada pedido la incrementa y los dos workers
/// comparan contra la última que vieron.
static REFRESH: AtomicU64 = AtomicU64::new(0);

fn app() -> std::sync::MutexGuard<'static, App> {
    APP.get_or_init(|| {
        Mutex::new(App {
            slots: load_config(),
            values: [None; 5],
            updated: None,
            error: None,
            hover: None,
            visible: false,
            editing: 0,
            refreshing: None,
            pending: 0,
        })
    }).lock().unwrap()
}

enum Msg {
    Oc(Result<Vec<Row>, String>),
    Agy(Result<Vec<Row>, String>),
}

struct Row {
    id: &'static str,
    pct: u8,
    reset: Option<i64>,
}

fn epoch(value: &str) -> Option<i64> {
    let d = DateTime::parse_from_rfc3339(value).ok()?;
    if d.timestamp() <= 86400 {
        return None;
    }
    Some(d.timestamp())
}

fn until(reset: Option<i64>) -> String {
    let Some(ts) = reset else {
        return "—".to_string();
    };
    let left = ts - Utc::now().timestamp();
    if left <= 0 {
        return "ahora".to_string();
    }
    let m = left / 60;
    if m >= 1440 {
        format!("{}d {}h", m / 1440, (m % 1440) / 60)
    } else if m >= 60 {
        format!("{}h {}m", m / 60, m % 60)
    } else {
        format!("{m}m")
    }
}

fn when(reset: Option<i64>) -> String {
    let Some(ts) = reset else {
        return "—".to_string();
    };
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|d| d.with_timezone(&Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_else(|| "—".to_string())
}

fn ago(at: Option<SystemTime>) -> String {
    let Some(at) = at else {
        return "sin datos".to_string();
    };
    let s = SystemTime::now().duration_since(at).map(|d| d.as_secs()).unwrap_or(0);
    if s < 60 {
        "recién".to_string()
    } else if s < 3600 {
        format!("hace {} min", s / 60)
    } else {
        format!("hace {} h", s / 3600)
    }
}

fn env_dir(var: &str) -> Result<String, String> {
    std::env::var(var).map_err(|_| format!("falta {var}"))
}

fn opencode() -> Result<Vec<Row>, String> {
    let db = format!(
        "{}/.local/share/opencode/opencode.db",
        env_dir("USERPROFILE")?.replace('\\', "/")
    );
    let conn = rusqlite::Connection::open_with_flags(
        &db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("db de OpenCode: {e}"))?;
    let raw: String = conn
        .query_row(
            "select value from credential where integration_id = 'opencode' and active = 1 \
             order by time_updated desc limit 1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("credencial de OpenCode: {e}"))?;
    let cred: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("credencial ilegible: {e}"))?;
    let token = cred
        .get("access")
        .and_then(|v| v.as_str())
        .or_else(|| cred.get("key").and_then(|v| v.as_str()))
        .ok_or("la credencial de OpenCode no tiene token")?;

    let resp = ureq::get("https://opencode.ai/zen/go/v1/usage")
        .set("Authorization", &format!("Bearer {token}"))
        .set("User-Agent", "cuotas-ia/0.2")
        .set("Accept", "application/json")
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(401 | 403, _) => "OpenCode Go rechazó la credencial".to_string(),
            other => format!("OpenCode Go: {other}"),
        })?;
    let body: serde_json::Value = serde_json::from_str(
        &resp.into_string().map_err(|e| format!("OpenCode Go: {e}"))?,
    )
    .map_err(|e| format!("OpenCode Go devolvió algo inesperado: {e}"))?;

    let usage = body.get("usage").ok_or("la API no devolvió usage")?;
    let mut rows = Vec::new();
    for (key, id) in [("rolling", "oc-5h"), ("weekly", "oc-week"), ("monthly", "oc-month")] {
        let Some(entry) = usage.get(key) else { continue };
        let Some(percent) = entry.get("percent").and_then(|v| v.as_f64()) else {
            continue;
        };
        rows.push(Row {
            id,
            pct: (100.0 - percent.clamp(0.0, 100.0)).round() as u8,
            reset: entry.get("resetsAt").and_then(|v| v.as_str()).and_then(epoch),
        });
    }
    if rows.is_empty() {
        return Err("la API no devolvió ventanas".to_string());
    }
    Ok(rows)
}

fn antigravity() -> Result<Vec<Row>, String> {
    let exe = format!("{}\\agy\\bin\\agy.exe", env_dir("LOCALAPPDATA")?);
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new(&exe)
        .args(["--print", "/quota"])
        // sin esto agy lanza "--bg-updater" -> "--version", que pide consola propia
        // y muestra una ventana cada 20 minutos
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("no se pudo correr agy: {e}"))?;
    if !out.status.success() {
        return Err(format!("agy salió con {}", out.status.code().unwrap_or(-1)));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut rows = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            continue;
        }
        let id = match (f[0].trim(), f[1].trim().starts_with("Weekly")) {
            ("Gemini Models", true) => "ag-gew",
            ("Gemini Models", false) => "ag-ge5",
            ("Claude and GPT models", true) => "ag-cw",
            ("Claude and GPT models", false) => "ag-c5",
            _ => continue,
        };
        let Some(pct) = f[2].trim().trim_end_matches('%').parse::<u8>().ok() else {
            continue;
        };
        rows.push(Row { id, pct: pct.min(100), reset: epoch(f[3].trim()) });
    }
    if rows.is_empty() {
        return Err("agy no devolvió filas parseables".to_string());
    }
    Ok(rows)
}

fn spawn_workers(tx: std::sync::mpsc::Sender<Msg>) {
    let tx2 = tx.clone();
    std::thread::spawn(move || {
        let mut last = Instant::now() - Duration::from_secs(9_000);
        let mut seen = 0u64;
        loop {
            let gen = REFRESH.load(Ordering::Relaxed);
            if gen != seen || last.elapsed() >= Duration::from_secs(60) {
                seen = gen;
                let res = opencode();
                last = Instant::now();
                if tx.send(Msg::Oc(res)).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
    std::thread::spawn(move || {
        let mut last = Instant::now() - Duration::from_secs(9_000);
        let mut seen = 0u64;
        loop {
            let on = app().slots.iter().any(|s| s.starts_with("ag-"));
            let gen = REFRESH.load(Ordering::Relaxed);
            if on {
                if gen != seen || last.elapsed() >= Duration::from_secs(600) {
                    seen = gen;
                    let res = antigravity();
                    last = Instant::now();
                    if tx2.send(Msg::Agy(res)).is_err() {
                        return;
                    }
                }
            } else {
                // si no está en uso, un pedido de refresco no queda pendiente
                seen = gen;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

fn apply(msg: Msg) {
    let mut a = app();
    let result = match msg {
        Msg::Oc(r) => r,
        Msg::Agy(r) => r,
    };
    let mut samples: Vec<(&'static str, u8, Option<i64>)> = Vec::new();
    match result {
        Ok(rows) => {
            for row in rows {
                if let Some(i) = CATALOG.iter().position(|m| m.id == row.id) {
                    a.values[i] = Some(Value { pct: row.pct, reset: row.reset });
                }
                if hist_key(row.id).is_some() {
                    samples.push((row.id, row.pct, row.reset));
                }
            }
            a.error = None;
            a.updated = Some(SystemTime::now());
            a.pending = a.pending.saturating_sub(1);
            if a.pending == 0 {
                a.refreshing = None;
            }
        }
        Err(e) => {
            a.error = Some(e);
            a.pending = 0;
            a.refreshing = None;
        }
    }
    drop(a);
    for (id, pct, reset) in samples {
        record_sample(id, pct, reset);
    }
}

// ---------- historial y predicción ----------

#[derive(Clone, Default)]
struct Chart {
    used: f32,
    predicted: f32,
    daily: f32,
    start: f64,
    end: f64,
    now: f64,
    points: Vec<(f64, f32)>,
    forecast_end: f64,
    forecast_used: f32,
    runout_at: Option<f64>,
    error: Option<String>,
}

fn hist_key(id: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match id {
        "oc-5h" => Some(("opencode", "OpenCode Go", "5 horas")),
        "oc-week" => Some(("opencode", "OpenCode Go", "semanal")),
        "oc-month" => Some(("opencode", "OpenCode Go", "mensual")),
        "ag-gew" => Some(("antigravity", "Gemini Models", "Weekly")),
        "ag-ge5" => Some(("antigravity", "Gemini Models", "Five Hour")),
        _ => None,
    }
}

fn history_path() -> Option<String> {
    let home = env_dir("USERPROFILE").ok()?.replace('\\', "/");
    let dir = format!("{home}/.local/state/cuotas-ia");
    let _ = std::fs::create_dir_all(&dir);
    Some(format!("{dir}/history.db"))
}

fn record_sample(id: &str, pct: u8, reset: Option<i64>) {
    let Some((provider, group, window)) = hist_key(id) else { return };
    let Some(path) = history_path() else { return };
    let now = Utc::now().timestamp_millis() as f64 / 1000.0;
    let resets = reset
        .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
        .map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default();
    let Ok(con) = rusqlite::Connection::open(&path) else { return };
    let _ = con.busy_timeout(Duration::from_millis(3000));
    let _ = con.execute(
        "CREATE TABLE IF NOT EXISTS samples (provider TEXT, grp TEXT, window TEXT, \
         ts REAL, remaining INTEGER, resets_at TEXT, PRIMARY KEY(provider, grp, window, ts))",
        [],
    );
    let _ = con.execute(
        "INSERT OR REPLACE INTO samples(provider, grp, window, ts, remaining, resets_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![provider, group, window, now, pct as i64, resets],
    );
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

fn period_start(window: &str, end_ts: i64) -> Option<i64> {
    let w = window.to_lowercase();
    if w.contains("five hour") || w.contains("5 horas") || w.contains("5 hour") {
        return Some(end_ts - 5 * 3600);
    }
    if w.contains("week") || w.contains("semanal") {
        return Some(end_ts - 7 * 86400);
    }
    if w.contains("month") || w.contains("mensual") {
        let dt = DateTime::<Utc>::from_timestamp(end_ts, 0)?;
        let (year, month) = if dt.month() == 1 {
            (dt.year() - 1, 12)
        } else {
            (dt.year(), dt.month() - 1)
        };
        let day = dt.day().min(days_in_month(year, month));
        let prev = Utc
            .with_ymd_and_hms(year, month, day, dt.hour(), dt.minute(), dt.second())
            .single()?;
        return Some(prev.timestamp());
    }
    None
}

fn build_chart(id: &str, val: Value) -> Chart {
    let Some((provider, group, window)) = hist_key(id) else {
        return Chart::default();
    };
    let now = Utc::now().timestamp_millis() as f64 / 1000.0;
    let used = (100.0 - val.pct as f32).max(0.0);
    let Some(end_ts) = val.reset else {
        return Chart {
            used,
            predicted: used,
            start: now,
            end: now,
            now,
            forecast_end: now,
            forecast_used: used,
            error: Some("Sin fecha de reinicio".to_string()),
            ..Default::default()
        };
    };
    let Some(mut start_ts) = period_start(window, end_ts) else {
        return Chart {
            used,
            predicted: used,
            start: now,
            end: end_ts as f64,
            now,
            forecast_end: end_ts as f64,
            forecast_used: used,
            error: Some("Sin fecha de reinicio".to_string()),
            ..Default::default()
        };
    };
    if start_ts as f64 > now {
        let span = end_ts - start_ts;
        start_ts = now as i64 - span;
    }

    let mut pts: Vec<(f64, f32)> = Vec::new();
    if let Some(path) = history_path() {
        if let Ok(con) = rusqlite::Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            let _ = con.busy_timeout(Duration::from_millis(2000));
            if let Ok(mut stmt) = con.prepare(
                "SELECT ts, remaining FROM samples WHERE provider=?1 AND grp=?2 AND window=?3 \
                 AND ts>=?4 AND ts<=?5 ORDER BY ts",
            ) {
                let start_f = start_ts as f64;
                if let Ok(rows) = stmt.query_map(
                    rusqlite::params![provider, group, window, start_f - 5.0, now + 5.0],
                    |r| Ok((r.get::<_, f64>(0)?, r.get::<_, i64>(1)?)),
                ) {
                    for (ts, rem) in rows.flatten() {
                        if ts >= start_f - 1.0 && ts <= now + 1.0 {
                            let u = (100.0 - rem as f32).clamp(0.0, 150.0);
                            pts.push((ts, u));
                        }
                    }
                }
            }
        }
    }
    let start_f = start_ts as f64;
    let end_f = end_ts as f64;
    if pts.first().map(|p| p.0 > start_f + 60.0_f64.max(0.005 * (end_f - start_f))).unwrap_or(true) {
        pts.insert(0, (start_f, 0.0));
    }
    if pts.last().map(|p| p.0 < now - 1.0).unwrap_or(true) {
        pts.push((now, used));
    }
    if pts.len() > 400 {
        let step = pts.len() as f64 / 400.0;
        let mut sampled = Vec::with_capacity(401);
        for i in 0..400 {
            sampled.push(pts[(i as f64 * step) as usize]);
        }
        sampled.push(*pts.last().unwrap());
        pts = sampled;
    }

    let elapsed_days = ((now - start_f) / 86400.0).max(0.0);
    let total_days = ((end_f - start_f) / 86400.0).max(1e-6);
    let (daily, projected) = if elapsed_days >= total_days {
        (used as f64 / total_days, used as f64)
    } else if elapsed_days > 0.001 {
        let d = used as f64 / elapsed_days;
        (d, d * total_days)
    } else {
        (0.0, used as f64)
    };
    let mut runout_at = None;
    if projected > 100.0 && daily > 0.0 && elapsed_days < total_days {
        let days_to_limit = ((100.0 - used as f64) / daily).max(0.0);
        runout_at = Some((now + days_to_limit * 86400.0).min(end_f));
    } else if used >= 100.0 {
        runout_at = Some(now);
    }
    let (forecast_end, forecast_used) = match runout_at {
        Some(t) => (t, 100.0),
        None => (end_f, projected as f32),
    };
    Chart {
        used,
        predicted: projected as f32,
        daily: daily as f32,
        start: start_f,
        end: end_f,
        now,
        points: pts,
        forecast_end,
        forecast_used,
        runout_at,
        error: None,
    }
}

fn chart_for_slot(idx: usize) -> Option<Chart> {
    let (id, val) = {
        let a = app();
        let id = a.slots.get(idx)?.clone();
        let ci = CATALOG.iter().position(|m| m.id == id)?;
        let val = a.values[ci].unwrap_or_default();
        (id, val)
    };
    Some(build_chart(&id, val))
}

fn set_chart(slot: &OnceLock<Mutex<Option<Chart>>>, idx: usize) {
    *slot.get_or_init(|| Mutex::new(None)).lock().unwrap() = chart_for_slot(idx);
}

// ---------- config ----------

#[derive(serde::Serialize, serde::Deserialize)]
struct Config {
    slots: Vec<String>,
}

fn config_path() -> Option<std::path::PathBuf> {
    let base = std::env::var("APPDATA").ok()?;
    let dir = std::path::Path::new(&base).join("cuotas-ia-bar");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("config.json"))
}

fn load_config() -> Vec<String> {
    let fallback = || vec!["oc-month".to_string(), "ag-gew".to_string()];
    let Some(path) = config_path() else { return fallback() };
    let Ok(text) = std::fs::read_to_string(path) else { return fallback() };
    let Ok(cfg) = serde_json::from_str::<Config>(&text) else { return fallback() };
    let mut slots: Vec<String> = cfg
        .slots
        .into_iter()
        .filter(|id| CATALOG.iter().any(|m| m.id == id))
        .take(2)
        .collect();
    while slots.len() < 2 {
        slots.push(fallback()[slots.len()].clone());
    }
    slots
}

fn save_config(slots: &[String]) {
    let Some(path) = config_path() else { return };
    let cfg = Config { slots: slots.to_vec() };
    if let Ok(text) = serde_json::to_string_pretty(&cfg) {
        let _ = std::fs::write(path, text);
    }
}

// ---------- íconos ----------

fn icon_for(src: Src, pct: u8) -> isize {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB as u32;

        let mut bits: *mut std::ffi::c_void = null::<std::ffi::c_void>() as *mut _;
        let screen = GetDC(std::ptr::null_mut());
        let hbm = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        ReleaseDC(std::ptr::null_mut(), screen);
        if hbm.is_null() {
            return 0;
        }

        let s = size as f32;
        let c = s / 2.0;
        let r_out = s / 2.0 - 0.5;
        let stroke = (s * 0.14).max(2.0);
        let r_mid = r_out - stroke / 2.0;
        let filled = pct as f32 * 3.6;
        let px: *mut u8 = bits as *mut u8;
        // Windows trata el DIB como alfa recto: el color va sin premultiplicar y
        // el alfa solo lleva la cobertura. El gastado se ve gris en tema claro.
        let spent_oc = [0.52, 0.52, 0.55];

        const SS: usize = 8;
        let n = (SS * SS) as f32;
        for y in 0..size {
            for x in 0..size {
                let mut acc = [0f32; 3];
                let mut cov = 0f32;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let fx = x as f32 + (sx as f32 + 0.5) / SS as f32;
                        let fy = y as f32 + (sy as f32 + 0.5) / SS as f32;
                        let dx = fx - c;
                        let dy = fy - c;
                        let r = (dx * dx + dy * dy).sqrt();
                        if (r - r_mid).abs() > stroke / 2.0 {
                            continue;
                        }
                        let a = (dy.atan2(dx).to_degrees() + 90.0 + 360.0) % 360.0;
                        let onboard = a < filled;
                        let (col, alpha) = match src {
                            Src::Oc => (
                                if onboard { WHITE } else { spent_oc },
                                if onboard { 1.0 } else { DIM_OC },
                            ),
                            Src::Agy => {
                                let q = (a / 90.0) as usize % 4;
                                (GOOGLE[q], if onboard { 1.0 } else { DIM })
                            }
                        };
                        acc[0] += col[0] * alpha;
                        acc[1] += col[1] * alpha;
                        acc[2] += col[2] * alpha;
                        cov += alpha;
                    }
                }
                let off = ((y * size + x) * 4) as isize;
                let to = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                let (r, g, b) = if cov > 0.0 {
                    (acc[0] / cov, acc[1] / cov, acc[2] / cov)
                } else {
                    (0.0, 0.0, 0.0)
                };
                *px.offset(off) = to(b);         // B
                *px.offset(off + 1) = to(g);     // G
                *px.offset(off + 2) = to(r);     // R
                *px.offset(off + 3) = to(cov / n); // A
            }
        }

        let mask = CreateBitmap(size, size, 1, 1, std::ptr::null());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: hbm,
        };
        let hicon = CreateIconIndirect(&info);
        DeleteObject(hbm);
        DeleteObject(mask);
        hicon as isize
    }
}

// ---------- bandeja ----------

const TRAY_MSG: u32 = WM_APP + 1;
const DATA_MSG: u32 = WM_APP + 2;
const MENU_UPDATE: usize = 1;
const MENU_QUIT: usize = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn tray_data(uid: u32, hwnd: HWND, hicon: isize, tip: &str) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = uid;
    // el globo nativo taparía el gráfico propio que aparece al pasar el mouse
    d.uFlags = NIF_ICON | NIF_MESSAGE;
    d.uCallbackMessage = TRAY_MSG;
    d.hIcon = hicon as HICON;
    let t: Vec<u16> = tip.encode_utf16().take(127).collect();
    d.szTip[..t.len()].copy_from_slice(&t);
    d
}

fn tray_update(hwnd: HWND) {
    let (slots, values) = {
        let a = app();
        (a.slots.clone(), a.values)
    };
    for uid in 1..=2u32 {
        let idx = (uid - 1) as usize;
        if idx >= slots.len() {
            let d = tray_data(uid, hwnd, 0, "");
            unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
            continue;
        }
        let m = CATALOG.iter().find(|m| m.id == slots[idx]).copied();
        let Some(m) = m else { continue };
        let v = values[CATALOG.iter().position(|x| x.id == m.id).unwrap()].unwrap_or_default();
        let hicon = icon_for(m.src, v.pct);
        let tip = format!("{} · {} — {} % · reset {}", source_name(m.src), m.name, v.pct, until(v.reset));
        let d = tray_data(uid, hwnd, hicon, &tip);
        let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
        if ok == 0 {
            unsafe { Shell_NotifyIconW(NIM_ADD, &d) };
        }
        if hicon != 0 {
            unsafe { DestroyIcon(hicon as HICON) };
        }
    }
}

fn source_name(src: Src) -> &'static str {
    match src {
        Src::Oc => "OpenCode Go",
        Src::Agy => "Antigravity",
    }
}

// ---------- popover ----------

const W: i32 = 520;
const H: i32 = 584;
const ROW_H: i32 = 28;
const CHART_H: i32 = 310;
const SELECT_Y: i32 = 348;
const HOVER_W: i32 = 520;
const HOVER_H: i32 = 310;

const fn gpc(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

const GP_BG: u32 = gpc(255, 255, 255);
const GP_INK: u32 = gpc(17, 24, 39);
const GP_BODY: u32 = gpc(55, 65, 81);
const GP_MUTED: u32 = gpc(107, 114, 128);
const GP_FAINT: u32 = gpc(156, 163, 175);
const GP_BORDER: u32 = gpc(229, 231, 235);
const GP_DIVIDER: u32 = gpc(238, 240, 243);
const GP_GRID: u32 = gpc(238, 240, 243);
const GP_LIMIT_LINE: u32 = gpc(196, 203, 213);
const GP_VLINE: u32 = gpc(226, 230, 235);
const GP_STRIP: u32 = gpc(244, 245, 247);
const GP_HOVER_BG: u32 = gpc(244, 245, 247);
const GP_GREEN: u32 = gpc(31, 138, 83);
const GP_GREEN_FILL: u32 = gpc(241, 250, 244);
const GP_GREEN_TEXT: u32 = gpc(31, 122, 77);
const GP_GREEN_BG: u32 = gpc(234, 246, 239);
const GP_AMBER: u32 = gpc(201, 148, 27);
const GP_AMBER_FILL: u32 = gpc(252, 247, 234);
const GP_AMBER_TEXT: u32 = gpc(164, 110, 18);
const GP_AMBER_BG: u32 = gpc(251, 243, 226);
const GP_RED: u32 = gpc(190, 42, 34);
const GP_RED_BG: u32 = gpc(253, 236, 234);

const MONTHS_ES: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];
const MONTHS_TICK: [&str; 12] = [
    "ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC",
];

fn long_date(ts: Option<i64>) -> String {
    let Some(ts) = ts else { return "—".to_string() };
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|d| {
            let l = d.with_timezone(&Local);
            format!("{} {} {}", l.day(), MONTHS_ES[(l.month() - 1) as usize], l.year())
        })
        .unwrap_or_else(|| "—".to_string())
}

fn tick_label(ts: f64) -> String {
    DateTime::<Utc>::from_timestamp(ts as i64, 0)
        .map(|d| {
            let l = d.with_timezone(&Local);
            format!("{} {}", l.day(), MONTHS_TICK[(l.month() - 1) as usize])
        })
        .unwrap_or_else(|| "—".to_string())
}

fn rows_layout() -> Vec<(usize, RECT)> {
    let mut out = Vec::new();
    let mut y = SELECT_Y;
    for (i, _) in CATALOG.iter().enumerate() {
        if i == 0 {
            y += 16;
        }
        if i == 3 {
            y += 22;
        }
        out.push((i, RECT { left: 5, top: y, right: W - 5, bottom: y + ROW_H }));
        y += ROW_H;
    }
    out
}

fn agy_header_y() -> i32 {
    SELECT_Y + 16 + 3 * ROW_H + 6
}

fn btn_rect() -> RECT {
    RECT { left: W - 120, top: H - 44, right: W - 24, bottom: H - 18 }
}

unsafe fn gp_graphics(hdc: HDC) -> *mut GpGraphics {
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if GdipCreateFromHDC(hdc, &mut g) != 0 || g.is_null() {
        return std::ptr::null_mut();
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);
    g
}

unsafe fn gp_clear(g: *mut GpGraphics, color: u32) {
    GdipGraphicsClear(g, color);
}

unsafe fn gp_fill_rect(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, color: u32) {
    let mut b: *mut GpSolidFill = std::ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 {
        GdipFillRectangle(g, b as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(b as *mut GpBrush);
    }
}

unsafe fn gp_round_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    let mut path: *mut GpPath = std::ptr::null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
        return std::ptr::null_mut();
    }
    let d = r * 2.0;
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn gp_fill_round(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    let path = gp_round_path(x, y, w, h, r);
    if path.is_null() {
        return;
    }
    let mut b: *mut GpSolidFill = std::ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 {
        GdipFillPath(g, b as *mut GpBrush, path);
        GdipDeleteBrush(b as *mut GpBrush);
    }
    GdipDeletePath(path);
}

unsafe fn gp_pen(color: u32, width: f32, dash: DashStyle) -> *mut GpPen {
    let mut p: *mut GpPen = std::ptr::null_mut();
    if GdipCreatePen1(color, width, UnitPixel, &mut p) != 0 {
        return std::ptr::null_mut();
    }
    if dash != 0 {
        GdipSetPenDashStyle(p, dash);
    }
    GdipSetPenLineCap197819(p, LineCapRound, LineCapRound, DashCapRound);
    p
}

unsafe fn gp_stroke_round(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32, width: f32) {
    let path = gp_round_path(x, y, w, h, r);
    if path.is_null() {
        return;
    }
    let pen = gp_pen(color, width, 0);
    if !pen.is_null() {
        GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
}

unsafe fn gp_line(g: *mut GpGraphics, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32, dash: DashStyle) {
    let pen = gp_pen(color, width, dash);
    if !pen.is_null() {
        GdipDrawLine(g, pen, x1, y1, x2, y2);
        GdipDeletePen(pen);
    }
}

unsafe fn gp_poly_fill(g: *mut GpGraphics, pts: &[PointF], color: u32) {
    if pts.len() < 3 {
        return;
    }
    let mut b: *mut GpSolidFill = std::ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 {
        GdipFillPolygon2(g, b as *mut GpBrush, pts.as_ptr(), pts.len() as i32);
        GdipDeleteBrush(b as *mut GpBrush);
    }
}

unsafe fn gp_poly_line(g: *mut GpGraphics, pts: &[PointF], color: u32, width: f32) {
    if pts.len() < 2 {
        return;
    }
    let pen = gp_pen(color, width, 0);
    if !pen.is_null() {
        GdipDrawLines(g, pen, pts.as_ptr(), pts.len() as i32);
        GdipDeletePen(pen);
    }
}

unsafe fn gp_circle(g: *mut GpGraphics, cx: f32, cy: f32, r: f32, fill: u32, stroke: u32, sw: f32) {
    let x = cx - r;
    let y = cy - r;
    let d = r * 2.0;
    let mut b: *mut GpSolidFill = std::ptr::null_mut();
    if GdipCreateSolidFill(fill, &mut b) == 0 {
        GdipFillEllipse(g, b as *mut GpBrush, x, y, d, d);
        GdipDeleteBrush(b as *mut GpBrush);
    }
    if sw > 0.0 {
        let pen = gp_pen(stroke, sw, 0);
        if !pen.is_null() {
            GdipDrawEllipse(g, pen, x, y, d, d);
            GdipDeletePen(pen);
        }
    }
}

unsafe fn gp_family() -> *mut GpFontFamily {
    let name = wide("Segoe UI");
    let mut fam: *mut GpFontFamily = std::ptr::null_mut();
    if GdipCreateFontFamilyFromName(name.as_ptr(), std::ptr::null_mut(), &mut fam) != 0 {
        return std::ptr::null_mut();
    }
    fam
}

unsafe fn gp_font(fam: *mut GpFontFamily, size: f32, bold: bool) -> *mut GpFont {
    if fam.is_null() {
        return std::ptr::null_mut();
    }
    let mut font: *mut GpFont = std::ptr::null_mut();
    let style = if bold { FontStyleBold } else { FontStyleRegular };
    if GdipCreateFont(fam, size, style, UnitPixel, &mut font) != 0 {
        return std::ptr::null_mut();
    }
    font
}

unsafe fn gp_text(
    g: *mut GpGraphics,
    font: *mut GpFont,
    color: u32,
    s: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    align: StringAlignment,
) {
    if font.is_null() || s.is_empty() {
        return;
    }
    let mut fmt: *mut GpStringFormat = std::ptr::null_mut();
    if GdipCreateStringFormat(0, 0, &mut fmt) != 0 {
        return;
    }
    GdipSetStringFormatAlign(fmt, align);
    GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
    GdipSetStringFormatFlags(fmt, StringFormatFlagsNoWrap);
    GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
    let mut b: *mut GpSolidFill = std::ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 {
        let text = wide(s);
        let rect = RectF { X: x, Y: y, Width: w, Height: h };
        GdipDrawString(g, text.as_ptr(), -1, font, &rect, fmt, b as *const GpBrush);
        GdipDeleteBrush(b as *mut GpBrush);
    }
    GdipDeleteStringFormat(fmt);
}

unsafe fn draw_chart_card(g: *mut GpGraphics, m: &Meta, v: Value, chart: Option<&Chart>) {
    let fam = gp_family();
    if fam.is_null() {
        return;
    }
    let f_title = gp_font(fam, 20.0, true);
    let f_sub = gp_font(fam, 11.5, false);
    let f_pill = gp_font(fam, 10.0, true);
    let f_axis = gp_font(fam, 9.5, false);
    let f_legend = gp_font(fam, 9.5, false);
    let f_value = gp_font(fam, 9.5, true);

    let used = chart.map(|c| c.used).unwrap_or(100.0 - v.pct as f32);
    let window_label = m
        .name
        .split('·')
        .last()
        .unwrap_or(m.name)
        .trim()
        .replace("5 h", "5 horas");
    gp_text(
        g,
        f_title,
        GP_INK,
        &format!("{} % de la cuota {} consumida", used.round() as i32, window_label),
        24.0,
        14.0,
        382.0,
        30.0,
        StringAlignmentNear,
    );

    let (pbg, pfg) = if v.pct >= 60 {
        (GP_GREEN_BG, GP_GREEN_TEXT)
    } else if v.pct >= 30 {
        (GP_AMBER_BG, GP_AMBER_TEXT)
    } else {
        (GP_RED_BG, GP_RED)
    };
    gp_fill_round(g, W as f32 - 110.0, 19.0, 86.0, 22.0, 11.0, pbg);
    gp_text(
        g,
        f_pill,
        pfg,
        &format!("{} % queda", v.pct),
        W as f32 - 110.0,
        19.0,
        86.0,
        22.0,
        StringAlignmentCenter,
    );

    gp_text(
        g,
        f_sub,
        GP_MUTED,
        &format!("Uso de {} · se renueva el {}", source_name(m.src), long_date(v.reset)),
        24.0,
        45.0,
        W as f32 - 48.0,
        17.0,
        StringAlignmentNear,
    );

    let (forecast_line, forecast_color) = match chart {
        Some(c) if c.error.is_some() => (
            c.error.clone().unwrap_or_else(|| "Sin historial".to_string()),
            GP_MUTED,
        ),
        Some(c) => match c.runout_at {
            Some(_) if c.used >= 99.5 => ("Ya alcanzaste el límite".to_string(), GP_RED),
            Some(ts) => (
                format!("Al ritmo actual, alcanzarás el límite el {}", long_date(Some(ts as i64))),
                GP_AMBER_TEXT,
            ),
            None => (
                "Al ritmo actual, no alcanzás el límite antes del reset".to_string(),
                GP_GREEN_TEXT,
            ),
        },
        None => ("Sin historial todavía".to_string(), GP_MUTED),
    };
    gp_text(
        g,
        f_sub,
        forecast_color,
        &forecast_line,
        24.0,
        62.0,
        W as f32 - 48.0,
        17.0,
        StringAlignmentNear,
    );

    let plot_l = 64.0_f32;
    let plot_r = (W - 24) as f32;
    let plot_t = 102.0_f32;
    let plot_b = 228.0_f32;
    let plot_w = plot_r - plot_l;
    let plot_h = plot_b - plot_t;

    let mut y_max = 100.0_f32;
    if let Some(c) = chart {
        if c.error.is_none() {
            y_max = y_max
                .max(c.used)
                .max(c.predicted)
                .max(c.points.iter().map(|p| p.1).fold(0.0, f32::max));
        }
    }
    y_max = (((y_max / 50.0).ceil() * 50.0).max(100.0)).min(300.0);

    let map_y = |u: f32, ymax: f32| plot_b - (u.clamp(0.0, ymax) / ymax) * plot_h;

    let valid_chart = chart.filter(|c| c.error.is_none());
    if let Some(c) = valid_chart {
        let span = (c.end - c.start).max(1.0);
        let map_x = |t: f64| plot_l + (((t - c.start) / span).clamp(0.0, 1.0) as f32) * plot_w;
        let last = c.points.last().copied().unwrap_or((c.now, c.used));

        if c.points.len() >= 2 {
            let mut poly = Vec::with_capacity(c.points.len() + 2);
            poly.push(PointF { X: map_x(c.points[0].0), Y: plot_b });
            for &(t, u) in &c.points {
                poly.push(PointF { X: map_x(t), Y: map_y(u, y_max) });
            }
            poly.push(PointF { X: map_x(last.0), Y: plot_b });
            gp_poly_fill(g, &poly, GP_GREEN_FILL);
        }
        if c.end > last.0 + 0.001 {
            let poly = [
                PointF { X: map_x(last.0), Y: map_y(last.1, y_max) },
                PointF { X: map_x(c.end), Y: map_y(c.predicted, y_max) },
                PointF { X: map_x(c.end), Y: plot_b },
                PointF { X: map_x(last.0), Y: plot_b },
            ];
            gp_poly_fill(g, &poly, GP_AMBER_FILL);
        }
    }

    let mut yv = 0.0_f32;
    while yv <= y_max + 0.1 {
        let gy = plot_b - (yv / y_max) * plot_h;
        let is_limit = (yv - 100.0).abs() < 1.0;
        gp_line(
            g,
            plot_l,
            gy,
            plot_r,
            gy,
            if is_limit { GP_LIMIT_LINE } else { GP_GRID },
            1.0,
            if is_limit { 1 } else { 0 },
        );
        gp_text(
            g,
            f_axis,
            GP_MUTED,
            &format!("{:.0} %", yv),
            22.0,
            gy - 8.0,
            plot_l - 32.0,
            16.0,
            StringAlignmentFar,
        );
        yv += 50.0;
    }

    if let Some(c) = valid_chart {
        let span = (c.end - c.start).max(1.0);
        let map_x = |t: f64| plot_l + (((t - c.start) / span).clamp(0.0, 1.0) as f32) * plot_w;
        let last = c.points.last().copied().unwrap_or((c.now, c.used));

        if c.now > c.start && c.now < c.end {
            gp_line(g, map_x(c.now), plot_t, map_x(c.now), plot_b, GP_VLINE, 1.0, 1);
        }
        if let Some(runout) = c.runout_at {
            if runout > c.start && runout < c.end {
                gp_line(g, map_x(runout), plot_t, map_x(runout), plot_b, GP_LIMIT_LINE, 1.0, 1);
            }
        }

        if c.points.len() >= 2 {
            let pts: Vec<PointF> = c
                .points
                .iter()
                .map(|&(t, u)| PointF { X: map_x(t), Y: map_y(u, y_max) })
                .collect();
            gp_poly_line(g, &pts, GP_GREEN, 2.2);
        }
        if c.end > last.0 + 0.001 {
            let fc = [
                PointF { X: map_x(last.0), Y: map_y(last.1, y_max) },
                PointF { X: map_x(c.end), Y: map_y(c.predicted, y_max) },
            ];
            gp_poly_line(g, &fc, GP_AMBER, 2.2);
        }

        if let Some(runout) = c.runout_at {
            if runout > c.now + 60.0 && runout > c.start && runout < c.end {
                let rx = map_x(runout);
                let ry = map_y(100.0, y_max);
                gp_circle(g, rx, ry, 3.5, GP_BG, GP_AMBER, 2.0);
            }
        }
        let cx = map_x(last.0);
        let cy = map_y(last.1, y_max);
        gp_circle(g, cx, cy, 3.5, GP_BG, GP_GREEN, 2.0);

        let ex = map_x(c.end);
        let ey = map_y(c.predicted, y_max);
        gp_circle(g, ex, ey, 3.5, GP_BG, GP_AMBER, 2.0);
        let lx = (ex - 22.0).clamp(plot_l, plot_r - 44.0);
        let ly = (ey - 22.0).max(plot_t - 2.0);
        gp_text(
            g,
            f_value,
            GP_AMBER_TEXT,
            &format!("{} %", c.predicted.round() as i32),
            lx,
            ly,
            48.0,
            16.0,
            StringAlignmentCenter,
        );

        let strip_w = plot_w;
        gp_fill_round(g, plot_l, 236.0, strip_w, 22.0, 8.0, GP_STRIP);
        let mut ticks = vec![c.start, c.start + span / 3.0, c.start + 2.0 * span / 3.0, c.end];
        if let Some(r) = c.runout_at {
            if r > c.start + 0.06 * span && r < c.end - 0.04 * span {
                ticks.push(r);
            }
        }
        ticks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut clean: Vec<f64> = Vec::new();
        for t in ticks {
            if clean.last().map(|l| (t - *l).abs() < 0.06 * span).unwrap_or(false) {
                continue;
            }
            clean.push(t);
        }
        for t in clean {
            let tx = map_x(t);
            let (left, width, align) = if (t - c.start).abs() < 1.0 {
                (plot_l + 2.0, 70.0, StringAlignmentNear)
            } else if (t - c.end).abs() < 1.0 {
                (plot_r - 72.0, 70.0, StringAlignmentFar)
            } else {
                (
                    (tx - 32.0).clamp(plot_l + 2.0, plot_r - 66.0),
                    64.0,
                    StringAlignmentCenter,
                )
            };
            gp_text(g, f_legend, GP_MUTED, &tick_label(t), left, 236.0, width, 22.0, align);
        }
    } else {
        let msg = chart
            .and_then(|c| c.error.as_deref())
            .unwrap_or("Sin historial todavía");
        gp_text(
            g,
            f_sub,
            GP_MUTED,
            msg,
            plot_l,
            (plot_t + plot_b) / 2.0 - 10.0,
            plot_w,
            20.0,
            StringAlignmentCenter,
        );
    }

    let avg = chart
        .map(|c| format!("Promedio de {} % al día", format!("{:.1}", c.daily).replace('.', ",")))
        .unwrap_or_else(|| "Sin historial".to_string());
    gp_text(g, f_legend, GP_MUTED, &avg, 24.0, 270.0, 250.0, 18.0, StringAlignmentNear);

    gp_line(g, 334.0, 279.0, 346.0, 279.0, GP_GREEN, 2.0, 0);
    gp_text(g, f_legend, GP_BODY, "Uso", 350.0, 270.0, 30.0, 18.0, StringAlignmentNear);
    gp_line(g, 386.0, 279.0, 398.0, 279.0, GP_AMBER, 2.0, 0);
    gp_text(g, f_legend, GP_BODY, "Previsión", 402.0, 270.0, 56.0, 18.0, StringAlignmentNear);
    gp_line(g, 467.0, 272.0, 467.0, 286.0, GP_LIMIT_LINE, 1.0, 2);
    gp_text(g, f_legend, GP_BODY, "Límite", 472.0, 270.0, 30.0, 18.0, StringAlignmentNear);

    GdipDeleteFont(f_title);
    GdipDeleteFont(f_sub);
    GdipDeleteFont(f_pill);
    GdipDeleteFont(f_axis);
    GdipDeleteFont(f_legend);
    GdipDeleteFont(f_value);
    GdipDeleteFontFamily(fam);
}

unsafe fn draw_popover(hwnd: HWND) {
    let a = app();
    let hdc = GetDC(hwnd);
    let g = gp_graphics(hdc);
    if g.is_null() {
        ReleaseDC(hwnd, hdc);
        return;
    }
    gp_clear(g, GP_BG);
    gp_stroke_round(g, 0.5, 0.5, (W - 1) as f32, (H - 1) as f32, 16.0, GP_BORDER, 1.0);

    let editing = a.editing;
    if let Some(slot_id) = a.slots.get(editing) {
        if let Some(m) = CATALOG.iter().find(|m| m.id == slot_id).copied() {
            let ci = CATALOG.iter().position(|x| x.id == m.id).unwrap();
            let v = a.values[ci].unwrap_or_default();
            let chart_guard = POPUP_CHART.get_or_init(|| Mutex::new(None)).lock().unwrap();
            draw_chart_card(g, &m, v, chart_guard.as_ref());
        }
    }

    gp_line(g, 24.0, 318.0, (W - 24) as f32, 318.0, GP_DIVIDER, 1.0, 0);

    let fam = gp_family();
    let f_head = gp_font(fam, 10.0, true);
    let f_group = gp_font(fam, 9.5, true);
    let f_row = gp_font(fam, 12.5, false);
    let f_small = gp_font(fam, 10.0, false);
    let f_pct = gp_font(fam, 12.5, true);
    gp_text(
        g,
        f_head,
        GP_MUTED,
        "QUÉ MUESTRA ESTE ÍCONO",
        24.0,
        326.0,
        280.0,
        16.0,
        StringAlignmentNear,
    );
    gp_text(
        g,
        f_head,
        GP_FAINT,
        &format!("ícono {}", a.editing + 1),
        (W - 100) as f32,
        326.0,
        76.0,
        16.0,
        StringAlignmentFar,
    );

    gp_text(
        g,
        f_group,
        GP_GREEN_TEXT,
        "OPENCODE GO",
        24.0,
        SELECT_Y as f32,
        160.0,
        16.0,
        StringAlignmentNear,
    );
    gp_text(
        g,
        f_group,
        GP_AMBER_TEXT,
        "ANTIGRAVITY",
        24.0,
        agy_header_y() as f32,
        160.0,
        16.0,
        StringAlignmentNear,
    );

    for (i, r) in rows_layout() {
        let m = &CATALOG[i];
        let on = a.slots.get(a.editing).map(|s| s == m.id).unwrap_or(false);
        if a.hover == Some(i) {
            gp_fill_round(g, 18.0, r.top as f32 + 1.0, (W - 36) as f32, (ROW_H - 2) as f32, 8.0, GP_HOVER_BG);
        }
        let cy = (r.top + r.bottom) as f32 / 2.0;
        if on {
            gp_circle(g, 38.0, cy, 7.0, GP_BG, GP_GREEN, 2.0);
            gp_circle(g, 38.0, cy, 3.5, GP_GREEN, GP_GREEN, 0.0);
        } else {
            gp_circle(g, 38.0, cy, 7.0, GP_BG, gpc(203, 213, 225), 1.5);
        }
        gp_text(
            g,
            f_row,
            GP_INK,
            m.name,
            58.0,
            r.top as f32,
            252.0,
            ROW_H as f32,
            StringAlignmentNear,
        );
        let v = a.values[i];
        gp_text(
            g,
            f_small,
            GP_MUTED,
            &when(v.and_then(|x| x.reset)),
            320.0,
            r.top as f32,
            110.0,
            ROW_H as f32,
            StringAlignmentFar,
        );
        let pct_color = match v.map(|x| x.pct) {
            Some(p) if p >= 60 => GP_GREEN_TEXT,
            Some(p) if p >= 30 => GP_AMBER_TEXT,
            Some(_) => GP_RED,
            None => GP_MUTED,
        };
        gp_text(
            g,
            f_pct,
            pct_color,
            &match v {
                Some(x) => format!("{}%", x.pct),
                None => "—".to_string(),
            },
            438.0,
            r.top as f32,
            58.0,
            ROW_H as f32,
            StringAlignmentFar,
        );
    }

    gp_line(g, 24.0, (H - 50) as f32, (W - 24) as f32, (H - 50) as f32, GP_DIVIDER, 1.0, 0);
    let busy = a
        .refreshing
        .map(|t| t.elapsed() < Duration::from_secs(40))
        .unwrap_or(false);
    let status = if busy {
        "actualizando…".to_string()
    } else {
        match &a.error {
            Some(e) => e.clone(),
            None => format!("actualizado {}", ago(a.updated)),
        }
    };
    gp_text(
        g,
        f_small,
        if a.error.is_some() { GP_AMBER_TEXT } else { GP_MUTED },
        &status,
        24.0,
        (H - 44) as f32,
        (W - 152) as f32,
        26.0,
        StringAlignmentNear,
    );
    let btn = btn_rect();
    gp_fill_round(
        g,
        btn.left as f32,
        btn.top as f32,
        (btn.right - btn.left) as f32,
        (btn.bottom - btn.top) as f32,
        10.0,
        GP_BG,
    );
    gp_stroke_round(
        g,
        btn.left as f32,
        btn.top as f32,
        (btn.right - btn.left) as f32,
        (btn.bottom - btn.top) as f32,
        10.0,
        GP_BORDER,
        1.0,
    );
    gp_text(
        g,
        f_head,
        if busy { GP_FAINT } else { GP_INK },
        "actualizar",
        btn.left as f32,
        btn.top as f32,
        (btn.right - btn.left) as f32,
        (btn.bottom - btn.top) as f32,
        StringAlignmentCenter,
    );

    GdipDeleteFont(f_head);
    GdipDeleteFont(f_group);
    GdipDeleteFont(f_row);
    GdipDeleteFont(f_small);
    GdipDeleteFont(f_pct);
    GdipDeleteFontFamily(fam);
    GdipDeleteGraphics(g);
    ReleaseDC(hwnd, hdc);
}

struct HoverState {
    pending: Option<(u32, Instant)>,
    shown: Option<u32>,
    last_pos: (i32, i32),
}

fn hover_state() -> std::sync::MutexGuard<'static, HoverState> {
    HOVER_STATE
        .get_or_init(|| Mutex::new(HoverState {
            pending: None,
            shown: None,
            last_pos: (i32::MIN, i32::MIN),
        }))
        .lock()
        .unwrap()
}

fn tray_rect(hwnd: HWND, uid: u32) -> Option<RECT> {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: uid,
        guidItem: unsafe { zeroed() },
    };
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if unsafe { Shell_NotifyIconGetRect(&id, &mut r) } == 0 {
        Some(r)
    } else {
        None
    }
}

unsafe fn draw_hover(hwnd: HWND) {
    let uid = hover_state().shown.unwrap_or(1);
    let idx = (uid.saturating_sub(1) as usize).min(1);
    let (slot, val) = {
        let a = app();
        let slot = a.slots.get(idx).cloned();
        let ci = slot
            .as_ref()
            .and_then(|id| CATALOG.iter().position(|m| m.id == id))
            .unwrap_or(0);
        (slot, a.values[ci].unwrap_or_default())
    };
    let meta = slot
        .as_deref()
        .and_then(|id| CATALOG.iter().find(|m| m.id == id).copied());
    let hdc = GetDC(hwnd);
    let g = gp_graphics(hdc);
    if g.is_null() {
        ReleaseDC(hwnd, hdc);
        return;
    }
    gp_clear(g, GP_BG);
    gp_stroke_round(
        g,
        0.5,
        0.5,
        (HOVER_W - 1) as f32,
        (HOVER_H - 1) as f32,
        16.0,
        GP_BORDER,
        1.0,
    );
    if let Some(m) = meta {
        let chart_guard = HOVER_CHART.get_or_init(|| Mutex::new(None)).lock().unwrap();
        draw_chart_card(g, &m, val, chart_guard.as_ref());
    } else {
        let fam = gp_family();
        let f = gp_font(fam, 12.0, false);
        gp_text(
            g,
            f,
            GP_MUTED,
            "sin datos",
            0.0,
            0.0,
            HOVER_W as f32,
            HOVER_H as f32,
            StringAlignmentCenter,
        );
        GdipDeleteFont(f);
        GdipDeleteFontFamily(fam);
    }
    GdipDeleteGraphics(g);
    ReleaseDC(hwnd, hdc);
}

unsafe extern "system" fn hover_wndproc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            BeginPaint(hwnd, &mut ps);
            draw_hover(hwnd);
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn clamp_popup(anchor: RECT, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let mon = MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST);
    let (mut left, mut top, mut right, mut bottom) = (
        0,
        0,
        GetSystemMetrics(SM_CXSCREEN),
        GetSystemMetrics(SM_CYSCREEN),
    );
    if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
        left = mi.rcWork.left;
        top = mi.rcWork.top;
        right = mi.rcWork.right;
        bottom = mi.rcWork.bottom;
    }
    (
        x.max(left + 8).min(right - w - 8).max(left),
        y.max(top + 8).min(bottom - h - 8).max(top),
    )
}

unsafe fn show_hover(hover_hwnd: HWND, uid: u32) {
    set_chart(&HOVER_CHART, (uid.saturating_sub(1) as usize).min(1));
    let main = HWND_POPUP.load(Ordering::Relaxed) as HWND;
    let rect = tray_rect(main, uid);
    let anchor = rect.unwrap_or_else(|| {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 }
    });
    let (mut x, mut y) = match rect {
        Some(r) => (
            r.left + (r.right - r.left - HOVER_W) / 2,
            r.top - HOVER_H - 8,
        ),
        None => {
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            (p.x - HOVER_W / 2, p.y - HOVER_H - 8)
        }
    };
    if y < 0 {
        y = rect.map(|r| r.bottom + 8).unwrap_or(8);
    }
    let (x, y) = clamp_popup(anchor, x, y, HOVER_W, HOVER_H);
    SetWindowPos(
        hover_hwnd,
        HWND_TOPMOST,
        x,
        y,
        HOVER_W,
        HOVER_H,
        SWP_SHOWWINDOW | SWP_NOACTIVATE,
    );
    ShowWindow(hover_hwnd, SW_SHOWNOACTIVATE);
    InvalidateRect(hover_hwnd, std::ptr::null(), 1);
}

unsafe fn hide_hover_window(hover_hwnd: HWND) {
    if IsWindowVisible(hover_hwnd) != 0 {
        ShowWindow(hover_hwnd, SW_HIDE);
    }
}

fn clear_hover() {
    let mut st = hover_state();
    st.pending = None;
    st.shown = None;
    st.last_pos = (i32::MIN, i32::MIN);
}

unsafe fn update_hover(main_hwnd: HWND, hover_hwnd: HWND) {
    let popup_visible = app().visible;
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    let now = Instant::now();
    let mut st = hover_state();
    if popup_visible {
        if IsWindowVisible(hover_hwnd) != 0 {
            ShowWindow(hover_hwnd, SW_HIDE);
        }
        st.pending = None;
        st.shown = None;
        st.last_pos = (i32::MIN, i32::MIN);
        return;
    }
    let pos = (p.x, p.y);
    if st.last_pos == pos {
        if let Some((uid, since)) = st.pending {
            if now.duration_since(since) >= Duration::from_millis(260) {
                st.pending = None;
                st.shown = Some(uid);
                drop(st);
                show_hover(hover_hwnd, uid);
            }
        }
        return;
    }
    st.last_pos = pos;
    let mut under: Option<u32> = None;
    for uid in 1..=2u32 {
        if let Some(r) = tray_rect(main_hwnd, uid) {
            if p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom {
                under = Some(uid);
                break;
            }
        }
    }
    let visible = IsWindowVisible(hover_hwnd) != 0;
    match under {
        Some(uid) => {
            if st.shown == Some(uid) {
                return;
            }
            if visible {
                ShowWindow(hover_hwnd, SW_HIDE);
                st.shown = None;
            }
            st.pending = Some((uid, now));
        }
        None => {
            st.pending = None;
            if visible || st.shown.is_some() {
                if visible {
                    ShowWindow(hover_hwnd, SW_HIDE);
                }
                st.shown = None;
            }
        }
    }
}

unsafe fn show_popup(hwnd: HWND, uid: u32) {
    let rect = tray_rect(hwnd, uid);
    let (x, mut y) = if let Some(r) = rect {
        (r.right - W, r.top - H - 8)
    } else {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        (p.x - W + 24, p.y - H - 8)
    };
    if y < 0 {
        y = rect.map(|r| r.bottom + 8).unwrap_or(8);
    }
    let editing = (uid.saturating_sub(1) as usize).min(1);
    app().editing = editing;
    set_chart(&POPUP_CHART, editing);
    let anchor = rect.unwrap_or(RECT { left: x, top: y, right: x + 1, bottom: y + 1 });
    let (x, y) = clamp_popup(anchor, x, y, W, H);
    SetWindowPos(hwnd, HWND_TOPMOST, x, y, W, H, SWP_SHOWWINDOW | SWP_NOACTIVATE);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    app().visible = true;
    InvalidateRect(hwnd, std::ptr::null(), 1);
}

unsafe fn hide_popup(hwnd: HWND) {
    ShowWindow(hwnd, SW_HIDE);
    app().visible = false;
}

fn hit(x: i32, y: i32) -> Option<usize> {
    for (i, r) in rows_layout() {
        if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
            return Some(i);
        }
    }
    None
}

// ---------- ventana ----------

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => 0,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            BeginPaint(hwnd, &mut ps);
            draw_popover(hwnd);
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let x = (lp & 0xffff) as i16 as i32;
            let y = ((lp >> 16) & 0xffff) as i16 as i32;
            let h = hit(x, y);
            let mut a = app();
            if a.hover != h {
                a.hover = h;
                drop(a);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let x = (lp & 0xffff) as i16 as i32;
            let y = ((lp >> 16) & 0xffff) as i16 as i32;
            let b = btn_rect();
            if x >= b.left && x <= b.right && y >= b.top && y <= b.bottom {
                REFRESH.fetch_add(1, Ordering::Relaxed);
                {
                    let mut a = app();
                    a.pending = if a.slots.iter().any(|s| s.starts_with("ag-")) { 2 } else { 1 };
                    a.refreshing = Some(Instant::now());
                }
                InvalidateRect(hwnd, std::ptr::null(), 0);
            } else if let Some(i) = hit(x, y) {
                {
                    let mut a = app();
                    let e = a.editing;
                    let id = CATALOG[i].id.to_string();
                    if let Some(slot) = a.slots.get_mut(e) {
                        *slot = id;
                    }
                    save_config(&a.slots);
                }
                tray_update(hwnd);
                hide_popup(hwnd);
            }
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_ACTIVATE => {
            if (wp & 0xffff) as u32 == WA_INACTIVE {
                hide_popup(hwnd);
            }
            0
        }
        WM_KEYDOWN => {
            if wp == 0x1B {
                hide_popup(hwnd);
            }
            0
        }
        TRAY_MSG => {
            let ev = (lp & 0xffff) as u32;
            if ev == WM_LBUTTONUP || ev == WM_RBUTTONUP {
                let hover_hwnd = HWND_HOVER.load(Ordering::Relaxed) as HWND;
                if !hover_hwnd.is_null() {
                    hide_hover_window(hover_hwnd);
                }
                clear_hover();
                let uid = (wp & 0xffff) as u32;
                let uid = if uid == 0 { 1 } else { uid };
                if ev == WM_LBUTTONUP {
                    if app().visible {
                        hide_popup(hwnd);
                    } else {
                        show_popup(hwnd, uid);
                    }
                } else {
                    let menu = CreatePopupMenu();
                    let w1 = wide("actualizar");
                    let w2 = wide("salir");
                    AppendMenuW(menu, MF_STRING, MENU_UPDATE, w1.as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                    AppendMenuW(menu, MF_STRING, MENU_QUIT, w2.as_ptr());
                    let mut p = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut p);
                    SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_RETURNCMD, p.x, p.y, 0, hwnd, std::ptr::null());
                    DestroyMenu(menu);
                    if cmd as usize == MENU_UPDATE {
                        REFRESH.fetch_add(1, Ordering::Relaxed);
                    } else if cmd as usize == MENU_QUIT {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
            }
            0
        }
        DATA_MSG => {
            tray_update(hwnd);
            let editing = app().editing;
            set_chart(&POPUP_CHART, editing);
            if app().visible {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            let hover_hwnd = HWND_HOVER.load(Ordering::Relaxed) as HWND;
            let shown = hover_state().shown;
            if let Some(uid) = shown {
                if !hover_hwnd.is_null() && IsWindowVisible(hover_hwnd) != 0 {
                    set_chart(&HOVER_CHART, (uid.saturating_sub(1) as usize).min(1));
                    InvalidateRect(hover_hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_DESTROY => {
            for uid in 1..=2u32 {
                let d = tray_data(uid, hwnd, 0, "");
                Shell_NotifyIconW(NIM_DELETE, &d);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    unsafe {
        SetProcessDPIAware();
        let mut gdiplus_token: usize = 0;
        let startup = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        GdiplusStartup(&mut gdiplus_token, &startup, std::ptr::null_mut());
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("cuotas-ia-bar");
        let wc = WNDCLASSW {
            style: 0x0002_0000,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst as _,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);

        let title = wide("cuotas-ia");
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0, 0, W, H,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst as _,
            std::ptr::null(),
        );
        HWND_POPUP.store(hwnd as isize, Ordering::Relaxed);
        SetWindowLongW(hwnd, GWL_EXSTYLE, (WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as i32);
        let region = CreateRoundRectRgn(0, 0, W + 1, H + 1, 24, 24);
        SetWindowRgn(hwnd, region, 1);

        let hover_class = wide("cuotas-ia-hover");
        let wc_hover = WNDCLASSW {
            style: 0x0002_0000,
            lpfnWndProc: Some(hover_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst as _,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: hover_class.as_ptr(),
        };
        RegisterClassW(&wc_hover);
        let hover_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            hover_class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0, 0, HOVER_W, HOVER_H,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst as _,
            std::ptr::null(),
        );
        HWND_HOVER.store(hover_hwnd as isize, Ordering::Relaxed);
        let hregion = CreateRoundRectRgn(0, 0, HOVER_W + 1, HOVER_H + 1, 24, 24);
        SetWindowRgn(hover_hwnd, hregion, 1);

        let first_run = config_path().map(|p| !p.exists()).unwrap_or(false);
        if first_run {
            let slots = app().slots.clone();
            save_config(&slots);
        }
        let (tx, rx) = std::sync::mpsc::channel::<Msg>();
        spawn_workers(tx);
        tray_update(hwnd);

        let mut msg: MSG = zeroed();
        loop {
            if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(m) => {
                        apply(m);
                        PostMessageW(hwnd, DATA_MSG, 0, 0);
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => break,
                }
            }
            update_hover(hwnd, hover_hwnd);
        }
    }
}
