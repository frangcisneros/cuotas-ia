#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::mem::zeroed;
use std::ptr::null;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local, Utc};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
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
    match result {
        Ok(rows) => {
            for row in rows {
                if let Some(i) = CATALOG.iter().position(|m| m.id == row.id) {
                    a.values[i] = Some(Value { pct: row.pct, reset: row.reset });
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

        for y in 0..size {
            for x in 0..size {
                let mut acc = [0f32; 4];
                for sy in 0..4 {
                    for sx in 0..4 {
                        let fx = x as f32 + (sx as f32 + 0.5) / 4.0;
                        let fy = y as f32 + (sy as f32 + 0.5) / 4.0;
                        let dx = fx - c;
                        let dy = fy - c;
                        let r = (dx * dx + dy * dy).sqrt();
                        if (r - r_mid).abs() > stroke / 2.0 {
                            continue;
                        }
                        let a = (dy.atan2(dx).to_degrees() + 90.0 + 360.0) % 360.0;
                        let (col, alpha) = match src {
                            Src::Oc => (WHITE, if a < filled { 1.0 } else { DIM }),
                            Src::Agy => {
                                let q = (a / 90.0) as usize % 4;
                                (GOOGLE[q], if a < filled { 1.0 } else { DIM })
                            }
                        };
                        acc[0] += col[0] * alpha;
                        acc[1] += col[1] * alpha;
                        acc[2] += col[2] * alpha;
                        acc[3] += alpha;
                    }
                }
                let n = 16.0;
                let off = ((y * size + x) * 4) as isize;
                let to = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                *px.offset(off) = to(acc[2] / n);     // B
                *px.offset(off + 1) = to(acc[1] / n); // G
                *px.offset(off + 2) = to(acc[0] / n); // R
                *px.offset(off + 3) = to(acc[3] / n); // A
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
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = TRAY_MSG;
    d.hIcon = hicon as HICON;
    let t: Vec<u16> = tip.encode_utf16().take(127).collect();
    d.szTip[..t.len()].copy_from_slice(&t);
    d
}

fn tray_hint(hwnd: HWND) {
    let mut d = tray_data(1, hwnd, 0, "");
    d.uFlags = NIF_INFO;
    let title: Vec<u16> = "Cuotas IA".encode_utf16().collect();
    let body: Vec<u16> = "Los íconos quedaron en el cajón (^). Arrastralos a la barra para verlos siempre."
        .encode_utf16()
        .take(255)
        .collect();
    d.szInfoTitle[..title.len()].copy_from_slice(&title);
    d.szInfo[..body.len()].copy_from_slice(&body);
    d.dwInfoFlags = NIIF_INFO;
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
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

const W: i32 = 310;
const H: i32 = 262;
const ROW_H: i32 = 28;

fn fonts() -> &'static [isize; 4] {
    static F: OnceLock<[isize; 4]> = OnceLock::new();
    F.get_or_init(|| {
        let face = wide("Consolas");
        let make = |h: i32, weight: i32| unsafe {
            CreateFontW(
                h, 0, 0, 0, weight, 0, 0, 0,
                DEFAULT_CHARSET as u32, OUT_TT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32, (DEFAULT_PITCH | FF_MODERN) as u32,
                face.as_ptr(),
            ) as isize
        };
        [make(-14, 400), make(-14, 700), make(-11, 400), make(-11, 400)]
    })
}

unsafe fn fill(hdc: HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(hdc, &r, brush);
    DeleteObject(brush);
}

unsafe fn text(hdc: HDC, s: &str, r: RECT, flags: u32, color: COLORREF, font: isize) {
    let mut rr = r;
    let old = SelectObject(hdc, font as HGDIOBJ);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color);
    let w = wide(s);
    DrawTextW(hdc, w.as_ptr(), -1, &mut rr, flags);
    SelectObject(hdc, old);
}

fn rows_layout() -> Vec<(usize, RECT)> {
    let mut out = Vec::new();
    let mut y = 58;
    for (i, m) in CATALOG.iter().enumerate() {
        if i == 3 {
            y += 20;
        }
        out.push((
            i,
            RECT { left: 5, top: y, right: W - 5, bottom: y + ROW_H },
        ));
        y += ROW_H;
        let _ = m;
    }
    out
}

fn btn_rect() -> RECT {
    RECT { left: W - 78, top: H - 29, right: W - 12, bottom: H - 7 }
}

unsafe fn draw_popover(hwnd: HWND) {
    let a = app();
    let hdc = GetDC(hwnd);
    let full = RECT { left: 0, top: 0, right: W, bottom: H };
    fill(hdc, full, C_BG);

    let f = fonts();
    let (f13, f13b, f10) = (f[0], f[1], f[3]);
    text(hdc, "QUÉ MUESTRA ESTE ÍCONO",
         RECT { left: 13, top: 12, right: W - 60, bottom: 32 },
         DT_LEFT | DT_VCENTER | DT_SINGLELINE, C_TEXT, f13b);
    text(hdc, &format!("ícono {}", a.editing + 1),
         RECT { left: W - 80, top: 12, right: W - 13, bottom: 32 },
         DT_RIGHT | DT_VCENTER | DT_SINGLELINE, C_DIMT, f10);
    fill(hdc, RECT { left: 0, top: 38, right: W, bottom: 39 }, C_LINE);

    for (gi, src) in [Src::Oc, Src::Agy].iter().enumerate() {
        let gy = if gi == 0 { 44 } else { 146 };
        text(hdc, if *src == Src::Oc { "oc" } else { "agy" },
             RECT { left: 13, top: gy, right: 40, bottom: gy + 16 },
             DT_LEFT | DT_VCENTER | DT_SINGLELINE, if *src == Src::Oc { C_OC } else { C_AG }, f10);
        text(hdc, if *src == Src::Oc { "opencode go" } else { "antigravity" },
             RECT { left: 40, top: gy, right: 200, bottom: gy + 16 },
             DT_LEFT | DT_VCENTER | DT_SINGLELINE, C_DIMT, f10);
    }

    for (i, r) in rows_layout() {
        let m = &CATALOG[i];
        let on = a.slots.get(a.editing).map(|s| s == m.id).unwrap_or(false);
        if a.hover == Some(i) {
            let rr = RECT { left: r.left + 6, top: r.top + 3, right: r.right - 6, bottom: r.bottom - 3 };
            let brush = CreateSolidBrush(C_HOVER);
            let pen = CreatePen(PS_NULL, 0, 0);
            let ob = SelectObject(hdc, brush);
            let op = SelectObject(hdc, pen);
            RoundRect(hdc, rr.left, rr.top, rr.right, rr.bottom, 8, 8);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(brush);
            DeleteObject(pen);
        }
        // radio
        let bx = r.left + 13;
        let by = (r.top + r.bottom) / 2;
        let pen = CreatePen(PS_SOLID, 1, if on { C_OKT } else { rgb(0x4a, 0x50, 0x55) });
        let inside = CreateSolidBrush(rgb(0x0f, 0x12, 0x11));
        let ob = SelectObject(hdc, inside);
        let op = SelectObject(hdc, pen);
        Ellipse(hdc, bx - 6, by - 6, bx + 6, by + 6);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        DeleteObject(pen);
        DeleteObject(inside);
        if on {
            let dot = CreateSolidBrush(C_OKT);
            let ob = SelectObject(hdc, dot);
            let pen = CreatePen(PS_NULL, 0, 0);
            let op = SelectObject(hdc, pen);
            Ellipse(hdc, bx - 3, by - 3, bx + 3, by + 3);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(dot);
            DeleteObject(pen);
        }

        text(hdc, m.name, RECT { left: r.left + 32, top: r.top, right: r.right - 128, bottom: r.bottom },
             DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS, C_TEXT, f13);
        let v = a.values[i];
        text(hdc, &when(v.and_then(|x| x.reset)),
             RECT { left: r.right - 140, top: r.top, right: r.right - 44, bottom: r.bottom },
             DT_RIGHT | DT_VCENTER | DT_SINGLELINE, rgb(0x6b, 0x74, 0x70), f10);
        text(hdc, &match v { Some(x) => format!("{}%", x.pct), None => "—".to_string() },
             RECT { left: r.right - 42, top: r.top, right: r.right - 8, bottom: r.bottom },
             DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
             v.map(|x| tone(x.pct)).unwrap_or(C_DIMT), f13b);
    }

    fill(hdc, RECT { left: 0, top: H - 34, right: W, bottom: H - 33 }, C_LINE);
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
    text(hdc, &status, RECT { left: 13, top: H - 28, right: W - 86, bottom: H - 8 },
         DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
         if a.error.is_some() { C_WARN } else { C_DIMT }, f10);
    let btn = btn_rect();
    fill(hdc, btn, C_BTN);
    text(hdc, "actualizar", btn, DT_CENTER | DT_VCENTER | DT_SINGLELINE,
         if busy { C_DIMT } else { C_TEXT }, f10);

    ReleaseDC(hwnd, hdc);
}

unsafe fn show_popup(hwnd: HWND, uid: u32) {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: uid,
        guidItem: zeroed(),
    };
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = Shell_NotifyIconGetRect(&id, &mut r);
    let (x, mut y) = if ok == 0 {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        (p.x - W + 24, p.y - H - 8)
    } else {
        (r.right - W, r.top - H - 8)
    };
    if y < 0 {
        y = r.bottom + 8;
    }
    app().editing = (uid.saturating_sub(1) as usize).min(1);
    SetWindowPos(hwnd, HWND_TOPMOST, x.max(0), y.max(0), W, H, SWP_SHOWWINDOW | SWP_NOACTIVATE);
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
            if app().visible {
                InvalidateRect(hwnd, std::ptr::null(), 0);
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
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("cuotas-ia-bar");
        let wc = WNDCLASSW {
            style: 0,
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
        let region = CreateRoundRectRgn(0, 0, W + 1, H + 1, 14, 14);
        SetWindowRgn(hwnd, region, 1);

        let first_run = config_path().map(|p| !p.exists()).unwrap_or(false);
        let (tx, rx) = std::sync::mpsc::channel::<Msg>();
        spawn_workers(tx);
        tray_update(hwnd);
        if first_run {
            tray_hint(hwnd);
        }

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
        }
    }
}
