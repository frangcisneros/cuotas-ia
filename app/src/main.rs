#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local, Utc};
use egui::{Align2, Color32, FontFamily, FontId, Rect, Rounding, Sense, Stroke};

// ---------- catálogo ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Src {
    Oc,
    Agy,
}

struct Meta {
    id: &'static str,
    src: Src,
    short: &'static str,
    name: &'static str,
}

const CATALOG: [Meta; 7] = [
    Meta { id: "oc-5h", src: Src::Oc, short: "5h", name: "5 horas" },
    Meta { id: "oc-week", src: Src::Oc, short: "7d", name: "semanal" },
    Meta { id: "oc-month", src: Src::Oc, short: "mes", name: "mensual" },
    Meta { id: "ag-gew", src: Src::Agy, short: "7d", name: "gemini · semanal" },
    Meta { id: "ag-ge5", src: Src::Agy, short: "5h", name: "gemini · 5 h" },
    Meta { id: "ag-cw", src: Src::Agy, short: "7d", name: "claude/gpt · semanal" },
    Meta { id: "ag-c5", src: Src::Agy, short: "5h", name: "claude/gpt · 5 h" },
];

const W: f32 = 310.0;
const POP_H: f32 = 296.0;
const AIRE: i32 = 14;
/// Borde izquierdo del widget de música, medido leyendo la taskbar. 0 = sin medir.
static BOUNDARY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

// palette de DESIGN.md
const C_TEXT: Color32 = Color32::from_rgb(0xd9, 0xdf, 0xdb);
const C_DIM: Color32 = Color32::from_rgb(0x94, 0x9c, 0x97);
const C_OK: Color32 = Color32::from_rgb(0x5f, 0xd3, 0x9a);
const C_WARN: Color32 = Color32::from_rgb(0xe3, 0xb3, 0x41);
const C_BAD: Color32 = Color32::from_rgb(0xf0, 0x71, 0x5c);
const C_TRACK: Color32 = Color32::from_rgb(0x31, 0x35, 0x3a);
const C_POP: Color32 = Color32::from_rgb(0x17, 0x19, 0x1b);
const C_POP_LINE: Color32 = Color32::from_rgb(0x2a, 0x2e, 0x32);
const C_POP_BORDER: Color32 = Color32::from_rgb(0x34, 0x38, 0x3c);

fn src_color(src: Src) -> Color32 {
    match src {
        Src::Oc => C_OK,
        Src::Agy => Color32::from_rgb(0x79, 0xa9, 0xd4),
    }
}

fn tone(pct: u8) -> Color32 {
    if pct >= 60 {
        C_OK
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

struct Row {
    id: &'static str,
    pct: u8,
    reset: Option<i64>,
}

enum Msg {
    Oc(Result<Vec<Row>, String>),
    Agy(Result<Vec<Row>, String>),
}

fn meta(id: &str) -> Option<&'static Meta> {
    CATALOG.iter().find(|m| m.id == id)
}

fn epoch(value: &str) -> Option<i64> {
    let d = DateTime::parse_from_rfc3339(value).ok()?;
    // agy devuelve 1970 cuando la ventana no tiene reset real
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
        return "reset".to_string();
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
    let secs = SystemTime::now()
        .duration_since(at)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if secs < 60 {
        "recién".to_string()
    } else if secs < 3600 {
        format!("hace {} min", secs / 60)
    } else {
        format!("hace {} h", secs / 3600)
    }
}

// ---------- fuentes ----------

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
        .set("User-Agent", "cuotas-ia-bar/0.1")
        .set("Accept", "application/json")
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(401 | 403, _) => "OpenCode Go rechazó la credencial".to_string(),
            other => format!("OpenCode Go: {other}"),
        })?;

    let body: serde_json::Value = serde_json::from_str(
        &resp
            .into_string()
            .map_err(|e| format!("OpenCode Go: {e}"))?,
    )
    .map_err(|e| format!("OpenCode Go devolvió algo inesperado: {e}"))?;

    let usage = body.get("usage").ok_or("la API no devolvió usage")?;
    let mut rows = Vec::new();
    for (key, id) in [("rolling", "oc-5h"), ("weekly", "oc-week"), ("monthly", "oc-month")] {
        let Some(entry) = usage.get(key) else { continue };
        let Some(percent) = entry.get("percent").and_then(|v| v.as_f64()) else {
            continue;
        };
        let used = percent.clamp(0.0, 100.0);
        rows.push(Row {
            id,
            pct: (100.0 - used).round() as u8,
            reset: entry
                .get("resetsAt")
                .and_then(|v| v.as_str())
                .and_then(epoch),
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
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("no se pudo correr agy: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "agy salió con {}",
            out.status.code().unwrap_or(-1)
        ));
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut rows = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            continue;
        }
        let group = f[0].trim();
        let window = f[1].trim();
        let id = match (group, window.starts_with("Weekly")) {
            ("Gemini Models", true) => "ag-gew",
            ("Gemini Models", false) => "ag-ge5",
            ("Claude and GPT models", true) => "ag-cw",
            ("Claude and GPT models", false) => "ag-c5",
            _ => continue,
        };
        let Some(pct) = f[2].trim().trim_end_matches('%').parse::<u8>().ok() else {
            continue;
        };
        rows.push(Row {
            id,
            pct: pct.min(100),
            reset: epoch(f[3].trim()),
        });
    }
    if rows.is_empty() {
        return Err("agy no devolvió filas parseables".to_string());
    }
    Ok(rows)
}

fn spawn_source<F>(fetch: F, mut send: impl FnMut(Result<Vec<Row>, String>) -> Msg + Send + 'static, tx: Sender<Msg>, force: Arc<AtomicBool>, enabled: Option<Arc<AtomicBool>>, every: Duration)
where
    F: Fn() -> Result<Vec<Row>, String> + Send + 'static,
{
    std::thread::spawn(move || {
        let mut last = Instant::now() - every - Duration::from_secs(1);
        loop {
            let on = enabled.as_ref().map(|e| e.load(Ordering::Relaxed)).unwrap_or(true);
            let forced = force.swap(false, Ordering::Relaxed);
            if on && (forced || last.elapsed() >= every) {
                let result = fetch();
                last = Instant::now();
                if tx.send(send(result)).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

// ---------- config ----------

#[derive(serde::Serialize, serde::Deserialize)]
struct Config {
    slots: Vec<String>,
    /// posición de la tira respecto del borde izquierdo de la bandeja
    #[serde(default)]
    dx: Option<i32>,
    /// quedó pegada al widget: sigue su borde aunque cambie el ancho
    #[serde(default)]
    hug: bool,
}

fn config_path() -> Option<std::path::PathBuf> {
    let base = std::env::var("APPDATA").ok()?;
    let dir = std::path::Path::new(&base).join("cuotas-ia-bar");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("config.json"))
}

fn load_config() -> (Vec<String>, Option<i32>, bool) {
    let fallback = || vec!["oc-month".to_string(), "ag-gew".to_string()];
    let Some(path) = config_path() else {
        return (fallback(), None, false);
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return (fallback(), None, false);
    };
    let Ok(cfg) = serde_json::from_str::<Config>(&text) else {
        return (fallback(), None, false);
    };
    let slots: Vec<String> = cfg
        .slots
        .into_iter()
        .filter(|id| meta(id).is_some())
        .take(2)
        .collect();
    let slots = if slots.is_empty() { fallback() } else { slots };
    (slots, cfg.dx, cfg.hug)
}

fn save_config(slots: &[String], dx: Option<i32>, hug: bool) {
    let Some(path) = config_path() else { return };
    let cfg = Config { slots: slots.to_vec(), dx, hug };
    if let Ok(text) = serde_json::to_string_pretty(&cfg) {
        let _ = std::fs::write(path, text);
    }
}

// ---------- ventana Win32 ----------

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn find(title: &str) -> Option<isize> {
        let t = wide(title);
        let h = unsafe { FindWindowW(std::ptr::null(), t.as_ptr()) };
        (!h.is_null()).then_some(h as isize)
    }

    fn rect_of(h: HWND) -> Option<(i32, i32, i32, i32)> {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        (unsafe { GetWindowRect(h, &mut r) } != 0).then_some((r.left, r.top, r.right, r.bottom))
    }

    fn tray_window() -> Option<HWND> {
        let class = wide("Shell_TrayWnd");
        let bar = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        if bar.is_null() {
            return None;
        }
        let notify = wide("TrayNotifyWnd");
        let tray = unsafe { FindWindowExW(bar, std::ptr::null_mut(), notify.as_ptr(), std::ptr::null()) };
        Some(if tray.is_null() { bar } else { tray })
    }

    /// Rect físico del área de la bandeja: (left, top, right, bottom).
    pub fn tray_rect() -> Option<(i32, i32, i32, i32)> {
        rect_of(tray_window()?)
    }

    /// La tira no se activa ni aparece en Alt+Tab; sin esto el clic deja que la
    /// taskbar se levante por encima.
    pub fn make_passive(hwnd: isize) {
        let h = hwnd as HWND;
        let style = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
        let want = (style | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW;
        if want == style {
            return;
        }
        unsafe {
            SetWindowLongPtrW(h, GWL_EXSTYLE, want as isize);
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// La taskbar es topmost y se sube sola cuando la tocás: si quedó por encima,
    /// se la vuelve a pasar abajo.
    pub fn keep_on_top(hwnd: isize) {
        let h = hwnd as HWND;
        let bar = {
            let class = wide("Shell_TrayWnd");
            unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) }
        };
        if bar.is_null() {
            return;
        }
        let above = unsafe { GetWindow(h, GW_HWNDPREV) };
        let taskbar_above = !above.is_null() && (above == bar || unsafe { IsChild(bar, above) } != 0);
        if taskbar_above {
            unsafe {
                SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    /// La taskbar también es topmost: hay que volver a ganarle el z-order.
    pub fn raise(hwnd: isize) {
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn cursor_pos() -> Option<(i32, i32)> {
        let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
    }

    pub fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
        rect_of(hwnd as HWND)
    }

    /// El widget de música no tiene ventana propia (lo pinta FluentFlyout sobre toda
    /// la taskbar), así que se mide leyendo una fila de píxeles. Se camina desde la
    /// bandeja hacia la izquierda: el borde es el último píxel que no es fondo antes
    /// de un hueco mayor que BRIDGE. No depende de dónde esté la tira, así que no
    /// puede realimentarse y correrse sola.
    pub fn widget_left(tray_left: i32, y: i32, skip: (i32, i32)) -> Option<i32> {
        use std::collections::HashMap;
        use windows_sys::Win32::Graphics::Gdi::*;

        const START: i32 = 900; // a la derecha de los íconos fijos
        const BRIDGE: i32 = 10; // hueco máximo dentro del widget
        let width = tray_left - 1 - START;
        if width < 20 {
            return None;
        }
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, width, 1);
            let old = SelectObject(mem, bmp);
            let copied = BitBlt(mem, 0, 0, width, 1, screen, START, y, SRCCOPY | CAPTUREBLT);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -1;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut buf = vec![0u8; (width * 4) as usize];
            let lines = GetDIBits(
                mem,
                bmp,
                0,
                1,
                buf.as_mut_ptr() as *mut _,
                &mut info,
                DIB_RGB_COLORS,
            );
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            if copied == 0 || lines == 0 {
                return None;
            }

            // el color más repetido de la fila es el fondo de la taskbar
            let mut counts: HashMap<u32, u32> = HashMap::new();
            for i in 0..width as usize {
                let c = u32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], 0]);
                *counts.entry(c).or_insert(0) += 1;
            }
            let (bg, _) = counts.into_iter().max_by_key(|(_, n)| *n)?;
            let (b0, g0, r0) = (
                (bg & 0xff) as i32,
                ((bg >> 8) & 0xff) as i32,
                ((bg >> 16) & 0xff) as i32,
            );

            let mut seen = false;
            let mut gap = 0;
            let mut last = 0;
            for i in (0..width as usize).rev() {
                let x = START + i as i32;
                if x >= skip.0 && x <= skip.1 {
                    continue; // nuestra tira: no cuenta ni como fondo ni como widget
                }
                let (b, g, r) = (
                    buf[i * 4] as i32,
                    buf[i * 4 + 1] as i32,
                    buf[i * 4 + 2] as i32,
                );
                if (b - b0).abs() + (g - g0).abs() + (r - r0).abs() > 14 {
                    seen = true;
                    gap = 0;
                    last = x;
                } else if seen {
                    gap += 1;
                    if gap > BRIDGE {
                        break;
                    }
                }
            }
            (seen && tray_left - last <= 600).then_some(last)
        }
    }

    pub fn client_size(hwnd: isize) -> Option<(i32, i32)> {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        (unsafe { GetClientRect(hwnd as HWND, &mut r) } != 0).then_some((r.right, r.bottom))
    }

    pub fn place(hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

// ---------- app ----------

struct App {
    slots: Vec<String>,
    values: [Option<Value>; 7],
    dx: Option<i32>,
    hug: bool,
    drag: Option<(i32, i32)>,
    dragging: bool,
    open: bool,
    error: Option<String>,
    updated: Option<SystemTime>,
    hwnd: Option<isize>,
    placed: Option<(i32, i32, i32, i32)>,
    frame_w: i32,
    frame_h: i32,
    last_sync: Instant,
    outside_since: Option<Instant>,
    rx: Receiver<Msg>,
    force_oc: Arc<AtomicBool>,
    force_agy: Arc<AtomicBool>,
    agy_on: Arc<AtomicBool>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let (slots, dx, hug) = load_config();
        let (tx, rx) = channel();

        let force_oc = Arc::new(AtomicBool::new(true));
        let force_agy = Arc::new(AtomicBool::new(true));
        let agy_on = Arc::new(AtomicBool::new(slots.iter().any(|id| id.starts_with("ag-"))));

        spawn_source(opencode, Msg::Oc, tx.clone(), force_oc.clone(), None, Duration::from_secs(60));
        spawn_source(
            antigravity,
            Msg::Agy,
            tx,
            force_agy.clone(),
            Some(agy_on.clone()),
            Duration::from_secs(600),
        );

        Self {
            slots,
            values: [None; 7],
            dx,
            hug,
            drag: None,
            dragging: false,
            open: false,
            error: None,
            updated: None,
            hwnd: None,
            placed: None,
            frame_w: 0,
            frame_h: 0,
            last_sync: Instant::now() - Duration::from_secs(10),
            outside_since: None,
            rx,
            force_oc,
            force_agy,
            agy_on,
        }
    }

    fn value(&self, id: &str) -> Option<Value> {
        let i = CATALOG.iter().position(|m| m.id == id)?;
        self.values[i]
    }

    fn toggle_slot(&mut self, id: &str) {
        if let Some(i) = self.slots.iter().position(|s| s == id) {
            self.slots.remove(i);
        } else if self.slots.len() < 2 {
            self.slots.push(id.to_string());
        } else {
            return;
        }
        self.agy_on
            .store(self.slots.iter().any(|s| s.starts_with("ag-")), Ordering::Relaxed);
        save_config(&self.slots, self.dx, self.hug);
        self.placed = None;
    }

    fn drain(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            let result = match msg {
                Msg::Oc(r) => r,
                Msg::Agy(r) => r,
            };
            match result {
                Ok(rows) => {
                    for row in rows {
                        if let Some(i) = CATALOG.iter().position(|m| m.id == row.id) {
                            self.values[i] = Some(Value { pct: row.pct, reset: row.reset });
                        }
                    }
                    self.error = None;
                    self.updated = Some(SystemTime::now());
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    /// Mantiene la ventana pegada a la bandeja y del alto justo.
    fn sync_window(&mut self, ctx: &egui::Context) {
        if self.hwnd.is_none() {
            self.hwnd = win::find("cuotas-ia-bar");
            if let Some(h) = self.hwnd {
                win::make_passive(h);
            }
        }
        let Some(hwnd) = self.hwnd else { return };
        HWND.store(hwnd, Ordering::Relaxed);
        win::make_passive(hwnd);
        win::raise(hwnd);
        let Some((left, top, right, bottom)) = win::tray_rect() else { return };
        if self.dragging {
            return;
        }

        let ppp = ctx.pixels_per_point();
        let inner_w = (W * ppp).round() as i32;
        let inner_h = bottom - top + if self.open { (POP_H * ppp).round() as i32 } else { 0 };

        // el marco invisible de la ventana come pixeles: se mide y se compensa
        for _ in 0..2 {
            let w = inner_w + self.frame_w;
            let h = inner_h + self.frame_h;
            // la tira va justo a la izquierda de la bandeja; si no entra, al borde
            // techo duro: nunca a la derecha del borde medido del widget
            let measured = BOUNDARY.load(Ordering::Relaxed);
            let boundary = if measured > 0 { measured } else { left };
            let limit = (boundary - w - AIRE).clamp(0, (right - w).max(0));
            let x = if self.hug {
                limit
            } else {
                match self.dx {
                    Some(dx) => (left + dx).clamp(0, limit),
                    None => limit,
                }
            };
            let target = (x, bottom - h, w, h);
            if self.placed != Some(target) {
                win::place(hwnd, x, target.1, w, h);
                self.placed = Some(target);
            }
            match win::client_size(hwnd) {
                Some((cw, ch)) if cw > 0 && ch > 0 => {
                    let (fw, fh) = (w - cw, h - ch);
                    if fw == self.frame_w && fh == self.frame_h {
                        break;
                    }
                    self.frame_w = fw;
                    self.frame_h = fh;
                }
                _ => break,
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain();
        if self.last_sync.elapsed() >= Duration::from_secs(2) {
            self.last_sync = Instant::now();
            self.sync_window(ctx);
        } else if self.placed.is_none() {
            self.sync_window(ctx);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let strip_h = if self.open {
                    (full.height() - POP_H).max(20.0)
                } else {
                    full.height()
                };
                let strip = Rect::from_min_max(
                    egui::pos2(full.left(), full.bottom() - strip_h),
                    full.max,
                );

                if self.open {
                    let pop = Rect::from_min_max(
                        full.min,
                        egui::pos2(full.right(), full.bottom() - strip_h - 6.0),
                    );
                    self.draw_popover(ui, pop);
                }
                self.draw_strip(ui, strip);
            });

        if self.dragging && !ctx.input(|i| i.pointer.any_down()) {
            self.dragging = false;
            self.drag = None;
            self.placed = None;
            save_config(&self.slots, self.dx, self.hug);
        }

        // cerrar al dejar de apuntar al panel
        let inside = ctx
            .input(|i| i.pointer.hover_pos())
            .map(|p| ctx.screen_rect().contains(p))
            .unwrap_or(false);
        if !self.open {
            self.outside_since = None;
        } else if inside {
            self.outside_since = None;
        } else {
            let start = *self.outside_since.get_or_insert_with(Instant::now);
            if start.elapsed() > Duration::from_millis(2200) {
                self.open = false;
                self.placed = None;
                self.outside_since = None;
            }
        }

        // en reposo solo se redibuja para mover el contador de reset
        ctx.request_repaint_after(Duration::from_millis(if self.open { 250 } else { 30_000 }));
    }
}

impl App {
    fn draw_strip(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter();
        let resp = ui
            .interact(rect, egui::Id::new("strip"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Grab);

        // arrastre: el delta sale del cursor absoluto, no de la ventana (que se mueve)
        if resp.drag_started() {
            if let (Some((cx, _)), Some((left, _t, _r, _b)), Some(placed)) =
                (win::cursor_pos(), win::tray_rect(), self.placed)
            {
                self.drag = Some((cx, placed.0));
                self.dragging = true;
                let _ = left;
            }
        }
        if resp.dragged() {
            if let (Some((start_cx, win_x)), Some((cx, _)), Some((left, _t, right, _b)), Some(placed)) =
                (self.drag, win::cursor_pos(), win::tray_rect(), self.placed)
            {
                let (_, y, w, h) = placed;
                let measured = BOUNDARY.load(Ordering::Relaxed);
                let boundary = if measured > 0 { measured } else { left };
                let limit = (boundary - w - AIRE).clamp(0, (right - w).max(0));
                let x = (win_x + (cx - start_cx)).clamp(0, limit);
                self.hug = false;
                if let Some(hwnd) = self.hwnd {
                    win::place(hwnd, x, y, w, h);
                    self.placed = Some((x, y, w, h));
                    self.dx = Some(x - left);
                }
            }
        }
        if resp.drag_stopped() {
            self.dragging = false;
            self.drag = None;
            // si la soltaste contra el tope, queda pegada al widget
            if let (Some((left, _t, right, _b)), Some((x, _y, w, _h))) =
                (win::tray_rect(), self.placed)
            {
                let measured = BOUNDARY.load(Ordering::Relaxed);
                let boundary = if measured > 0 { measured } else { left };
                let limit = (boundary - w - AIRE).clamp(0, (right - w).max(0));
                self.hug = x >= limit - 8;
            }
            self.placed = None;
            save_config(&self.slots, self.dx, self.hug);
        }
        if resp.clicked() {
            self.open = !self.open;
            self.placed = None;
            self.outside_since = None;
        }

        let rows = self.slots.len().max(1);
        let row_h = rect.height() / rows as f32;
        for (i, id) in self.slots.clone().iter().enumerate() {
            let y = rect.top() + row_h * (i as f32 + 0.5);
            self.draw_row(ui, painter, rect, y, id);
        }
        if self.slots.is_empty() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "elegí 2 límites",
                FontId::new(10.5, FontFamily::Monospace),
                C_DIM,
            );
        }
    }

    fn draw_row(&self, ui: &egui::Ui, painter: &egui::Painter, rect: Rect, y: f32, id: &str) {
        let Some(m) = meta(id) else { return };
        let v = self.value(id);
        let pad = 6.0;
        let tag_w = 26.0;
        let label_w = 22.0;
        let value_w = 66.0;
        let gap = 6.0;

        let row = Rect::from_min_max(
            egui::pos2(rect.left() + 2.0, y - 10.0),
            egui::pos2(rect.right() - 2.0, y + 10.0),
        );
        if ui
            .interact(row, egui::Id::new(("row", id)), Sense::hover())
            .hovered()
            && self.open
        {
            painter.rect_filled(row, Rounding::same(4.0_f32), Color32::from_white_alpha(8));
        }

        painter.text(
            egui::pos2(rect.left() + pad + tag_w, y),
            Align2::RIGHT_CENTER,
            match m.src {
                Src::Oc => "oc",
                Src::Agy => "agy",
            },
            FontId::new(10.0, FontFamily::Monospace),
            src_color(m.src),
        );
        painter.text(
            egui::pos2(rect.left() + pad + tag_w + gap, y),
            Align2::LEFT_CENTER,
            m.short,
            FontId::new(10.5, FontFamily::Monospace),
            C_DIM,
        );

        let blocks_x = rect.left() + pad + tag_w + gap + label_w + gap;
        let blocks_w = rect.right() - pad - value_w - gap - blocks_x;
        let bw = ((blocks_w - 9.0 * 2.0) / 10.0).max(3.0);
        let pct = v.map(|x| x.pct).unwrap_or(0);
        let color = tone(pct);
        for b in 0..10 {
            let x0 = blocks_x + b as f32 * (bw + 2.0);
            let br = Rect::from_min_size(egui::pos2(x0, y - 4.0), egui::vec2(bw, 8.0));
            let on = v.is_some() && pct >= ((b + 1) * 10) as u8;
            painter.rect_filled(br, Rounding::same(1.5_f32), if on { color } else { C_TRACK });
        }

        let text = match v {
            Some(x) => format!("{}% · {}", x.pct, until(x.reset)),
            None => "—".to_string(),
        };
        painter.text(
            egui::pos2(rect.right() - pad, y),
            Align2::RIGHT_CENTER,
            text,
            FontId::new(10.5, FontFamily::Monospace),
            C_TEXT,
        );
    }

    fn draw_popover(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, Rounding::same(8.0_f32), C_POP);
        painter.rect_stroke(rect, Rounding::same(8.0_f32), Stroke::new(1.0_f32, C_POP_BORDER));

        let pad = 13.0;
        let mut y = rect.top() + 16.0;

        painter.text(
            egui::pos2(rect.left() + pad, y),
            Align2::LEFT_CENTER,
            "EN LA BARRA",
            bold(10.0),
            C_TEXT,
        );
        painter.text(
            egui::pos2(rect.right() - pad, y),
            Align2::RIGHT_CENTER,
            format!("{} de 2", self.slots.len()),
            FontId::new(10.0, FontFamily::Monospace),
            C_DIM,
        );
        y += 16.0;
        painter.line_segment(
            [
                egui::pos2(rect.left(), y),
                egui::pos2(rect.right(), y),
            ],
            Stroke::new(1.0_f32, C_POP_LINE),
        );
        y += 12.0;

        for (group, src) in [("opencode go", Src::Oc), ("antigravity", Src::Agy)] {
            painter.text(
                egui::pos2(rect.left() + pad, y),
                Align2::LEFT_CENTER,
                match src {
                    Src::Oc => "oc",
                    Src::Agy => "agy",
                },
                FontId::new(9.5, FontFamily::Monospace),
                src_color(src),
            );
            painter.text(
                egui::pos2(rect.left() + pad + 27.0, y),
                Align2::LEFT_CENTER,
                group,
                FontId::new(9.5, FontFamily::Monospace),
                C_DIM,
            );
            y += 17.0;

            for m in CATALOG.iter().filter(|m| m.src == src) {
                let row = Rect::from_min_max(
                    egui::pos2(rect.left() + 5.0, y - 12.0),
                    egui::pos2(rect.right() - 5.0, y + 12.0),
                );
                let on = self.slots.iter().any(|s| s == m.id);
                let full = !on && self.slots.len() >= 2;
                let resp = ui.interact(
                    row,
                    egui::Id::new(("opt", m.id)),
                    if full { Sense::hover() } else { Sense::click() },
                );
                if resp.hovered() && !full {
                    painter.rect_filled(row, Rounding::same(4.0_f32), Color32::from_white_alpha(8));
                }
                if resp.clicked() {
                    self.toggle_slot(m.id);
                }

                let box_rect = Rect::from_center_size(
                    egui::pos2(row.left() + 17.0, y),
                    egui::vec2(13.0, 13.0),
                );
                let box_fill = if on { C_OK } else { Color32::from_rgb(0x0f, 0x12, 0x11) };
                let box_line = if on {
                    C_OK
                } else if full {
                    Color32::from_rgb(0x2c, 0x31, 0x35)
                } else {
                    Color32::from_rgb(0x4a, 0x50, 0x55)
                };
                painter.rect_filled(box_rect, Rounding::same(3.0_f32), box_fill);
                painter.rect_stroke(box_rect, Rounding::same(3.0_f32), Stroke::new(1.0_f32, box_line));
                if on {
                    painter.line_segment(
                        [
                            egui::pos2(box_rect.left() + 3.0, y),
                            egui::pos2(box_rect.left() + 5.5, y + 2.5),
                        ],
                        Stroke::new(1.8_f32, C_POP),
                    );
                    painter.line_segment(
                        [
                            egui::pos2(box_rect.left() + 5.5, y + 2.5),
                            egui::pos2(box_rect.left() + 10.0, y - 2.5),
                        ],
                        Stroke::new(1.8_f32, C_POP),
                    );
                }

                let name_color = if full { C_DIM } else { C_TEXT };
                painter.text(
                    egui::pos2(row.left() + 30.0, y),
                    Align2::LEFT_CENTER,
                    m.name,
                    FontId::new(12.0, FontFamily::Monospace),
                    name_color,
                );
                let v = self.value(m.id);
                painter.text(
                    egui::pos2(row.right() - 6.0, y),
                    Align2::RIGHT_CENTER,
                    match v {
                        Some(x) => format!("{}%", x.pct),
                        None => "—".to_string(),
                    },
                    FontId::new(12.0, bold_family()),
                    if full {
                        C_DIM
                    } else {
                        v.map(|x| tone(x.pct)).unwrap_or(C_DIM)
                    },
                );
                if let Some(x) = v {
                    painter.text(
                        egui::pos2(row.right() - 44.0, y),
                        Align2::RIGHT_CENTER,
                        when(x.reset),
                        FontId::new(10.0, FontFamily::Monospace),
                        Color32::from_rgb(0x6b, 0x74, 0x70),
                    );
                }
                y += 24.0;
            }
            y += 6.0;
        }

        // pie
        let foot_y = rect.bottom() - 17.0;
        painter.line_segment(
            [
                egui::pos2(rect.left(), foot_y - 15.0),
                egui::pos2(rect.right(), foot_y - 15.0),
            ],
            Stroke::new(1.0_f32, C_POP_LINE),
        );
        let status = match &self.error {
            Some(e) => e.clone(),
            None => format!("actualizado {}", ago(self.updated)),
        };
        let color = if self.error.is_some() { C_WARN } else { C_DIM };
        painter.text(
            egui::pos2(rect.left() + pad, foot_y),
            Align2::LEFT_CENTER,
            status,
            FontId::new(10.0, FontFamily::Monospace),
            color,
        );

        let btn = Rect::from_min_max(
            egui::pos2(rect.right() - pad - 66.0, foot_y - 9.0),
            egui::pos2(rect.right() - pad, foot_y + 9.0),
        );
        let resp = ui.interact(btn, egui::Id::new("refresh"), Sense::click());
        painter.rect_filled(
            btn,
            Rounding::same(4.0_f32),
            if resp.hovered() {
                Color32::from_rgb(0x2a, 0x2f, 0x34)
            } else {
                Color32::from_rgb(0x22, 0x26, 0x2a)
            },
        );
        painter.rect_stroke(btn, Rounding::same(4.0_f32), Stroke::new(1.0_f32, C_POP_BORDER));
        painter.text(
            btn.center(),
            Align2::CENTER_CENTER,
            "actualizar",
            FontId::new(10.0, FontFamily::Monospace),
            C_TEXT,
        );
        if resp.clicked() {
            self.force_oc.store(true, Ordering::Relaxed);
            if self.agy_on.load(Ordering::Relaxed) {
                self.force_agy.store(true, Ordering::Relaxed);
            }
        }
    }
}

fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("mono".to_owned(), egui::FontData::from_owned(bytes));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "mono".to_owned());
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consolab.ttf") {
        fonts
            .font_data
            .insert("monob".to_owned(), egui::FontData::from_owned(bytes));
        fonts
            .families
            .insert(FontFamily::Name("bold".into()), vec!["monob".to_owned()]);
    }
    ctx.set_fonts(fonts);
}

static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

fn main() -> eframe::Result<()> {
    // vigilante: z-order cada 300 ms y medida del widget cada 1,2 s
    std::thread::spawn(|| {
        let mut tick: u32 = 0;
        loop {
            let h = HWND.load(Ordering::Relaxed);
            if h != 0 {
                win::make_passive(h);
                win::keep_on_top(h);
                if tick % 2 == 0 {
                    if let (Some((left, top, _r, bottom)), Some((wl, _wt, wr, _wb))) =
                        (win::tray_rect(), win::window_rect(h))
                    {
                        let y = top + (bottom - top) / 2;
                        let found = win::widget_left(left, y, (wl - 2, wr + 2));
                        // un "widget" de más de 600 px es un falso positivo (iconos)
                        let boundary = found.filter(|x| left - x <= 600).unwrap_or(left);
                        BOUNDARY.store(boundary, Ordering::Relaxed);
                        let w = wr - wl;
                        if wr > boundary - AIRE {
                            win::place(h, boundary - w - AIRE, _wt, w, _wb - _wt);
                        }
                    }
                }
            }
            tick = tick.wrapping_add(1);
            std::thread::sleep(Duration::from_millis(300));
        }
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("cuotas-ia-bar")
            .with_inner_size([W, 48.0])
            .with_position([0.0, 0.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false),
        ..Default::default()
    };
    eframe::run_native(
        "cuotas-ia-bar",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
