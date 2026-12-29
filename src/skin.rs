use crate::plugin_info::{cache_stamp, inspect, Inspection};
use fl_plugin_manager_rust::{
    canonical_root, default_roots, discover_fl_installations,
    discovery::{new_first, Discovery},
    favorites, metadata, path_key,
    plugin_database::{self, Database},
    quarantine, scan, search_key, uninstall, Format,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type H = isize;
type Proc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;
const TITLE_BUTTON: i32 = 40;
const SETTINGS_WIDTH: i32 = 82;
const FOOT_BUTTONS: [(i32, i32, &str); 6] = [
    (320, 400, "Select all"),
    (404, 458, "Clear"),
    (462, 510, "Star"),
    (514, 575, "Unstar"),
    (579, 688, "Remove from DB"),
    (692, 778, "Uninstall"),
];
fn title_start(w: i32) -> i32 {
    w - 3 * TITLE_BUTTON
}
fn settings_start(w: i32) -> i32 {
    title_start(w) - SETTINGS_WIDTH
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
struct Message {
    hwnd: H,
    msg: u32,
    wp: usize,
    lp: isize,
    time: u32,
    pt: Point,
    private: u32,
}
#[repr(C)]
struct Class {
    style: u32,
    proc: Option<Proc>,
    extra: i32,
    wnd_extra: i32,
    instance: H,
    icon: H,
    cursor: H,
    background: H,
    menu: *const u16,
    name: *const u16,
}
#[repr(C)]
struct MinMax {
    reserved: Point,
    max_size: Point,
    max_pos: Point,
    min: Point,
    max: Point,
}
#[repr(C)]
struct Browse {
    owner: H,
    root: *const c_void,
    display: *mut u16,
    title: *const u16,
    flags: u32,
    callback: *const c_void,
    param: isize,
    image: i32,
}

#[link(name = "user32")]
extern "system" {
    fn CreatePopupMenu() -> H;
    fn AppendMenuW(menu: H, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(
        menu: H,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        owner: H,
        rect: *const Rect,
    ) -> u32;
    fn DestroyMenu(menu: H) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn RegisterClassW(c: *const Class) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: H,
        menu: H,
        instance: H,
        param: *const c_void,
    ) -> H;
    fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn LoadCursorW(h: H, name: *const u16) -> H;
    fn ShowWindow(h: H, cmd: i32) -> i32;
    fn SetForegroundWindow(h: H) -> i32;
    fn GetForegroundWindow() -> H;
    fn GetWindowThreadProcessId(h: H, process: *mut u32) -> u32;
    fn AttachThreadInput(from: u32, to: u32, attach: i32) -> i32;
    fn BringWindowToTop(h: H) -> i32;
    fn IsIconic(h: H) -> i32;
    fn UpdateWindow(h: H) -> i32;
    fn GetMessageW(m: *mut Message, h: H, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const Message) -> i32;
    fn DispatchMessageW(m: *const Message) -> isize;
    fn PostQuitMessage(n: i32);
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn GetClientRect(h: H, r: *mut Rect) -> i32;
    fn GetWindowRect(h: H, r: *mut Rect) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn EnableWindow(h: H, enabled: i32) -> i32;
    fn DestroyWindow(h: H) -> i32;
    fn IsWindow(h: H) -> i32;
    fn IsDialogMessageW(h: H, m: *mut Message) -> i32;
    fn ScreenToClient(h: H, p: *mut Point) -> i32;
    fn InvalidateRect(h: H, r: *const Rect, erase: i32) -> i32;
    fn BeginPaint(h: H, p: *mut Paint) -> H;
    fn EndPaint(h: H, p: *const Paint) -> i32;
    fn FillRect(dc: H, r: *const Rect, brush: H) -> i32;
    fn DrawTextW(dc: H, s: *const u16, n: i32, r: *mut Rect, flags: u32) -> i32;
    fn MoveWindow(h: H, x: i32, y: i32, w: i32, ht: i32, repaint: i32) -> i32;
    fn GetWindowTextLengthW(h: H) -> i32;
    fn GetWindowTextW(h: H, s: *mut u16, n: i32) -> i32;
    fn SetFocus(h: H) -> H;
    fn SetCapture(h: H) -> H;
    fn ReleaseCapture() -> i32;
    fn IsZoomed(h: H) -> i32;
    fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, ht: i32, flags: u32) -> i32;
    fn GetDpiForWindow(h: H) -> u32;
    fn GetDpiForSystem() -> u32;
    fn SetProcessDpiAwarenessContext(ctx: H) -> i32;
    fn MessageBoxW(h: H, text: *const u16, title: *const u16, flags: u32) -> i32;
    fn GetKeyState(key: i32) -> i16;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}
#[repr(C)]
struct Paint {
    dc: H,
    erase: i32,
    rect: Rect,
    restore: i32,
    inc: i32,
    reserved: [u8; 32],
}
#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(index: i32) -> H;
    fn CreateSolidBrush(c: u32) -> H;
    fn DeleteObject(h: H) -> i32;
    fn CreateCompatibleDC(dc: H) -> H;
    fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    fn SelectObject(dc: H, h: H) -> H;
    fn DeleteDC(dc: H) -> i32;
    fn BitBlt(dc: H, x: i32, y: i32, w: i32, h: i32, src: H, sx: i32, sy: i32, op: u32) -> i32;
    fn SetTextColor(dc: H, c: u32) -> u32;
    fn SetBkColor(dc: H, c: u32) -> u32;
    fn SetBkMode(dc: H, mode: i32) -> i32;
    fn GetTextExtentPoint32W(dc: H, s: *const u16, count: i32, size: *mut Point) -> i32;
    fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        under: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> H;
    fn Polygon(dc: H, points: *const Point, count: i32) -> i32;
    fn Ellipse(dc: H, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn CreatePen(style: i32, width: i32, color: u32) -> H;
}

thread_local! {
    static PREVIEW_ACCEPTED: Cell<bool> = const { Cell::new(false) };
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(s: *const u16) -> H;
}
#[link(name = "shell32")]
extern "system" {
    fn SHBrowseForFolderW(b: *mut Browse) -> *mut c_void;
    fn SHGetPathFromIDListEx(id: *const c_void, path: *mut u16, size: u32, flags: u32) -> i32;
    fn SHGetFolderPathW(owner: H, folder: i32, token: H, flags: u32, path: *mut u16) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(p: *const c_void, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoTaskMemFree(p: *mut c_void);
}

const CREATE: u32 = 1;
const DESTROY: u32 = 2;
const SIZE: u32 = 5;
const PAINT: u32 = 15;
const ERASE: u32 = 20;
const NCHITTEST: u32 = 0x84;
const NCCALCSIZE: u32 = 0x83;
const GETMINMAX: u32 = 0x24;
const COMMAND: u32 = 0x111;
const CTLEDIT: u32 = 0x133;
const DOWN: u32 = 0x201;
const UP: u32 = 0x202;
const MOVE: u32 = 0x200;
const WHEEL: u32 = 0x20a;
const KEY: u32 = 0x100;
const SCANNED: u32 = 0x8001;
const ACTIVATE_CATALOG: u32 = 0x8003;
const FAVORITES_REFRESHED: u32 = 0x8004;
const UNINSTALL_DONE: u32 = 0x8005;
const DPI_CHANGED: u32 = 0x2e0;
const BG: u32 = 0x00515a5e;
const PANEL: u32 = 0x003b4549;
const TAB: u32 = 0x00343e42;
const EDGE: u32 = 0x002a3438;
const LIGHT: u32 = 0x00d6d9d9;
const MUTED: u32 = 0x00a4afb3;
const ROW: u32 = 0x00313c40;
const ROW2: u32 = 0x002f393d;
const NEW_ROW: u32 = 0x00483f33;
const NEW_ACCENT: u32 = 0x00e5a152;
const NEW_TEXT: u32 = 0x00ffd194;
const HEAD: u32 = 0x00242c2f;
const BLUE: u32 = 0x001379c8;
const GOLD: u32 = 0x00ffca6e;
const fn rgb(hex: u32) -> u32 {
    ((hex & 0xff) << 16) | (hex & 0xff00) | ((hex >> 16) & 0xff)
}
const EDIT_ID: H = 101;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn scale(n: i32, dpi: u32) -> i32 {
    ((n as i64 * dpi as i64 + 48) / 96) as i32
}
fn logical(n: i32, dpi: u32) -> i32 {
    n * 96 / dpi.max(1) as i32
}
fn invalidate(h: H) {
    unsafe {
        InvalidateRect(h, std::ptr::null(), 0);
    }
}
fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}
fn inside(r: Rect, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

struct Canvas {
    dc: H,
    dpi: u32,
    font: H,
    small_font: H,
    title_font: H,
}
impl Canvas {
    fn rect(&self, r: Rect) -> Rect {
        rect(
            scale(r.left, self.dpi),
            scale(r.top, self.dpi),
            scale(r.right, self.dpi),
            scale(r.bottom, self.dpi),
        )
    }
    fn fill(&self, r: Rect, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(rgb(color));
            FillRect(self.dc, &self.rect(r), brush);
            DeleteObject(brush);
        }
    }
    fn frame(&self, r: Rect, color: u32, border: u32) {
        self.fill(r, border);
        self.fill(
            rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
            color,
        );
    }
    fn text(&self, r: Rect, s: &str, color: u32, align: u32) {
        self.text_font(r, s, color, align, self.font);
    }
    fn fit(&self, r: Rect, s: &str, color: u32, align: u32) {
        unsafe {
            let old = SelectObject(self.dc, self.font);
            let text = wide(s);
            let mut size = Point::default();
            GetTextExtentPoint32W(self.dc, text.as_ptr(), (text.len() - 1) as i32, &mut size);
            SelectObject(self.dc, old);
            let font = if size.x > scale(r.right - r.left, self.dpi) {
                self.small_font
            } else {
                self.font
            };
            self.text_font(r, s, color, align, font);
        }
    }
    fn text_font(&self, r: Rect, s: &str, color: u32, align: u32, font: H) {
        unsafe {
            let old = SelectObject(self.dc, font);
            SetBkMode(self.dc, 1);
            SetTextColor(self.dc, rgb(color));
            let mut r = self.rect(r);
            DrawTextW(
                self.dc,
                wide(s).as_ptr(),
                -1,
                &mut r,
                0x20 | 0x04 | 0x8000 | 0x800 | align,
            );
            SelectObject(self.dc, old);
        }
    }
    fn poly(&self, points: &[(i32, i32)], color: u32) {
        unsafe {
            let pts: Vec<_> = points
                .iter()
                .map(|&(x, y)| Point {
                    x: scale(x, self.dpi),
                    y: scale(y, self.dpi),
                })
                .collect();
            let brush = CreateSolidBrush(rgb(color));
            let pen = CreatePen(0, 1, rgb(color));
            let old_b = SelectObject(self.dc, brush);
            let old_p = SelectObject(self.dc, pen);
            Polygon(self.dc, pts.as_ptr(), pts.len() as i32);
            SelectObject(self.dc, old_p);
            SelectObject(self.dc, old_b);
            DeleteObject(pen);
            DeleteObject(brush);
        }
    }
    fn led(&self, x: i32, y: i32, on: bool) {
        unsafe {
            for (inset, c) in [
                (0, EDGE),
                (2, 0x00616c70),
                (4, if on { 0x00ef7449 } else { 0x00313a3d }),
                (6, if on { 0x00ffc59f } else { 0x00515c60 }),
            ] {
                let brush = CreateSolidBrush(rgb(c));
                let pen = CreatePen(0, 1, rgb(c));
                let ob = SelectObject(self.dc, brush);
                let op = SelectObject(self.dc, pen);
                let r = self.rect(rect(x + inset, y + inset, x + 15 - inset, y + 15 - inset));
                Ellipse(self.dc, r.left, r.top, r.right, r.bottom);
                SelectObject(self.dc, op);
                SelectObject(self.dc, ob);
                DeleteObject(pen);
                DeleteObject(brush);
            }
        }
    }
    fn section(&self, r: Rect, title: &str, tab_width: i32) {
        self.fill(r, PANEL);
        self.fill(rect(r.left, r.top, r.right, r.top + 1), EDGE);
        self.poly(
            &[
                (r.left, r.top),
                (r.left + tab_width, r.top),
                (r.left + tab_width - 9, r.top + 17),
                (r.left, r.top + 17),
            ],
            TAB,
        );
        self.fit(
            rect(r.left + 3, r.top, r.left + tab_width - 7, r.top + 18),
            title,
            LIGHT,
            0,
        );
    }
    fn folder(&self, x: i32, y: i32, plus: i32) {
        self.poly(
            &[
                (x, y + 3),
                (x + 8, y + 3),
                (x + 11, y + 6),
                (x + 18, y + 6),
                (x + 18, y + 14),
                (x, y + 14),
            ],
            MUTED,
        );
        self.poly(
            &[
                (x + 2, y + 5),
                (x + 7, y + 5),
                (x + 10, y + 8),
                (x + 16, y + 8),
                (x + 16, y + 12),
                (x + 2, y + 12),
            ],
            PANEL,
        );
        if plus != 0 {
            self.text(
                rect(x + 11, y + 5, x + 25, y + 21),
                if plus > 0 { "+" } else { "×" },
                LIGHT,
                1,
            );
        }
    }
}

#[derive(Clone)]
struct Root {
    path: PathBuf,
    kind: &'static str,
    enabled: bool,
}
#[derive(Clone)]
struct Row {
    name: String,
    path: PathBuf,
    format: &'static str,
    bits: &'static str,
    kind: &'static str,
    vendor: String,
    status: &'static str,
}

fn demo_rows() -> Vec<Row> {
    [
        ("Amber Keys", "Synth", "VST3"),
        ("Aurora Delay", "Effect", "VST3"),
        ("Cobalt Compressor", "Effect", "VST3"),
        ("Crystal Bass", "Synth", "VST3"),
        ("Echo Chamber", "Effect", "VST3"),
        ("Glass Keys", "Synth", "VST3"),
        ("Horizon Pad", "Synth", "VST3"),
        ("Lattice EQ", "Effect", "VST3"),
        ("Lumen Piano", "Synth", "VST3"),
        ("Mirror Chorus", "Effect", "VST3"),
        ("Neon Pulse", "Synth", "VST3"),
        ("Orbit Filter", "Effect", "VST3"),
        ("Quartz Drive", "Effect", "VST3"),
        ("Ribbon Reverb", "Effect", "VST3"),
        ("Silver Organ", "Synth", "VST3"),
        ("Solar Pluck", "Synth", "VST3"),
        ("Stereo Field", "Effect", "VST3"),
        ("Velvet Strings", "Synth", "VST3"),
    ]
    .into_iter()
    .map(|(name, kind, format)| Row {
        name: name.into(),
        path: PathBuf::from(format!(r"C:\Audio\VST3\{name}.vst3")),
        format,
        bits: "64",
        kind,
        vendor: "Demo Audio".into(),
        status: "export",
    })
    .collect()
}
type Cache = HashMap<String, (u64, Option<SystemTime>, Inspection)>;
type FavoritesRefresh = (PathBuf, Option<Database>, HashSet<String>, Option<String>);
struct ScanData {
    rows: Vec<Row>,
    errors: Vec<String>,
    cache: Cache,
    database: Option<Database>,
    favorites: HashSet<String>,
    db_error: Option<String>,
}

// Plug-in code is never loaded into the UI process. A stalled or crashing
// probe is discarded and its result is cached until the file changes.
fn probe_metadata(path: &Path, vst3: bool) -> Option<metadata::Metadata> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe()
        .ok()?
        .parent()?
        .join("plugin-scan.exe");
    let mut child = Command::new(exe)
        .arg("--probe-metadata")
        .arg(if vst3 { "vst3" } else { "vst2" })
        .arg(path)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (output_tx, output_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(8192).read_to_end(&mut bytes).map(|_| bytes);
        let _ = output_tx.send(result);
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let bytes = output_rx
                    .recv_timeout(Duration::from_millis(200))
                    .ok()?
                    .ok()?;
                let text = std::str::from_utf8(&bytes).ok()?;
                let json: serde_json::Value = serde_json::from_str(text.lines().last()?).ok()?;
                return Some(metadata::Metadata {
                    kind: json.get("kind")?.as_str()?.to_owned(),
                    vendor: json
                        .get("vendor")?
                        .as_str()?
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(256)
                        .collect(),
                });
            }
            Ok(None) if start.elapsed() < Duration::from_secs(4) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn enrich_metadata(rows: &mut [Row], db: Option<&Database>, probe: bool) {
    use std::sync::Mutex;
    type ProbeCache = HashMap<String, (String, String)>;
    let cache: ProbeCache =
        serde_json::from_str(&load("skin-metadata-v1.json")).unwrap_or_default();
    let old = &cache;
    let next = Mutex::new(ProbeCache::new());
    let mut db_kinds = HashMap::new();
    for r in db.into_iter().flat_map(|d| d.records.iter()) {
        let kind = match r.kind {
            plugin_database::Kind::Effect => "Effect",
            plugin_database::Kind::Generator => "Synth",
        };
        db_kinds
            .entry(path_key(&r.binary))
            .and_modify(|v| *v = None)
            .or_insert(Some(kind));
    }
    let kinds = &db_kinds;
    let next_ref = &next;
    let chunk = rows.len().div_ceil(4).max(1);
    std::thread::scope(|scope| {
        for rows in rows.chunks_mut(chunk) {
            scope.spawn(move || {
                for row in rows {
                    if row.format == "FL" {
                        continue;
                    }
                    let mut info = metadata::inspect(&row.path);
                    if info.kind.is_empty() {
                        if let Some(Some(kind)) = kinds.get(&path_key(&row.path)) {
                            info.kind = (*kind).into();
                        }
                    }
                    if probe
                        && (info.kind.is_empty() || info.vendor.is_empty())
                        && row.bits != "32"
                        && inspect(&row.path, row.format == "VST3", true).status == "export"
                    {
                        let stamp = cache_stamp(&row.path);
                        let manifests: Vec<_> = metadata::module_info_paths(&row.path)
                            .iter()
                            .map(|p| {
                                std::fs::metadata(p)
                                    .ok()
                                    .map(|m| (m.len(), m.modified().ok()))
                            })
                            .collect();
                        let key = format!("{}|{:?}|{:?}", path_key(&row.path), stamp, manifests);
                        let found = old
                            .get(&key)
                            .cloned()
                            .or_else(|| {
                                probe_metadata(&row.path, row.format == "VST3")
                                    .map(|m| (m.kind, m.vendor))
                            })
                            .unwrap_or_default();
                        next_ref.lock().unwrap().insert(key, found.clone());
                        if info.kind.is_empty() {
                            info.kind = found.0;
                        }
                        if info.vendor.is_empty() {
                            info.vendor = found.1;
                        }
                    }
                    row.kind = match info.kind.as_str() {
                        "Effect" => "Effect",
                        "Synth" => "Synth",
                        "Effect/Synth" => "Effect/Synth",
                        _ => "?",
                    };
                    row.vendor = if info.vendor.is_empty() {
                        "?".into()
                    } else {
                        info.vendor
                    };
                }
            });
        }
    });
    if probe {
        if let Some(dir) = config() {
            if let Ok(data) = serde_json::to_string(&next.into_inner().unwrap()) {
                let _ = std::fs::create_dir_all(&dir)
                    .and_then(|_| std::fs::write(dir.join("skin-metadata-v1.json"), data));
            }
        }
    }
}
struct App {
    hwnd: H,
    edit: H,
    font: H,
    small_font: H,
    title_font: H,
    dpi: u32,
    w: i32,
    h: i32,
    fl: PathBuf,
    roots: Vec<Root>,
    selected_root: usize,
    root_scroll: usize,
    rows: Vec<Row>,
    visible: Vec<usize>,
    selected: usize,
    selected_rows: HashSet<usize>,
    anchor: Option<usize>,
    scroll: usize,
    favorites: HashSet<String>,
    discovery: Discovery,
    db_root: PathBuf,
    database: Option<Database>,
    db_error: Option<String>,
    options: [bool; 8],
    probe_metadata: bool,
    plugin_tab: bool,
    query: String,
    scanning: bool,
    clear_on_scan: bool,
    last_scan: Option<Instant>,
    errors: Vec<String>,
    cache: Cache,
    sort: usize,
    descending: bool,
    dragging: bool,
    receiver: Option<Receiver<ScanData>>,
    favorites_receiver: Option<Receiver<FavoritesRefresh>>,
    uninstall_receiver: Option<Receiver<String>>,
}
thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

fn config() -> Option<PathBuf> {
    if demo_mode() {
        return None;
    }
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("RustPluginCatalog"))
}
pub(crate) fn demo_mode() -> bool {
    std::env::args_os().any(|arg| arg == "--demo")
        || (cfg!(debug_assertions)
            && std::env::current_exe().ok().is_some_and(|p| {
                p.file_stem()
                    .is_some_and(|s| s.eq_ignore_ascii_case("fl-rust-plugin-manager-demo"))
            }))
}
fn load(name: &str) -> String {
    config()
        .and_then(|p| std::fs::read_to_string(p.join(name)).ok())
        .unwrap_or_default()
}
fn save(name: &str, data: &str) {
    if let Some(dir) = config() {
        if let Err(e) =
            std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(name), data))
        {
            unsafe {
                MessageBoxW(
                    0,
                    wide(&e.to_string()).as_ptr(),
                    wide("Save settings").as_ptr(),
                    0x10,
                );
            }
        }
    }
}
fn load_cache() -> Cache {
    decode_cache(&load("skin-cache-v2.tsv"))
}
fn decode_cache(data: &str) -> Cache {
    data.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let key = fields.next()?.to_owned();
            let size = fields.next()?.parse().ok()?;
            let nanos: u128 = fields.next()?.parse().ok()?;
            let seconds = u64::try_from(nanos / 1_000_000_000).ok()?;
            let modified =
                UNIX_EPOCH.checked_add(Duration::new(seconds, (nanos % 1_000_000_000) as u32))?;
            let bits = match fields.next()? {
                "32" => "32",
                "64" => "64",
                "32/64" => "32/64",
                "?" => "?",
                _ => return None,
            };
            let status = match fields.next()? {
                "export" => "export",
                "found" => "found",
                "error" => "error",
                _ => return None,
            };
            Some((key, (size, Some(modified), Inspection { bits, status })))
        })
        .collect()
}
fn encode_cache(cache: &Cache) -> String {
    let mut lines = String::new();
    for (key, (size, modified, info)) in cache {
        let Some(elapsed) = modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok()) else {
            continue;
        };
        lines.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            key,
            size,
            elapsed.as_nanos(),
            info.bits,
            info.status
        ));
    }
    lines
}
fn save_cache(cache: &Cache) {
    let Some(dir) = config() else { return };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let temp = dir.join(format!("skin-cache-v2-{}.tmp", std::process::id()));
    if std::fs::write(&temp, encode_cache(cache)).is_ok()
        && std::fs::rename(&temp, dir.join("skin-cache-v2.tsv")).is_err()
    {
        let _ = std::fs::remove_file(temp);
    }
}
fn find_fl() -> PathBuf {
    let bases: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    discover_fl_installations(&bases).pop().unwrap_or_default()
}
fn default_database() -> PathBuf {
    let saved = load("skin-fl-db.txt");
    if !saved.is_empty() {
        return PathBuf::from(saved.trim());
    }
    let mut buf = vec![0u16; 32768];
    let ok = unsafe { SHGetFolderPathW(0, 5, 0, 0, buf.as_mut_ptr()) };
    if ok != 0 {
        return PathBuf::new();
    }
    let end = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
    PathBuf::from(String::from_utf16_lossy(&buf[..end]))
        .join("Image-Line/FL Studio/Presets/Plugin database")
}
fn initial_roots(fl: &Path) -> Vec<Root> {
    let mut roots = Vec::new();
    if !fl.as_os_str().is_empty() {
        for (dir, kind) in [("Generators", "FL synth"), ("Effects", "FL effect")] {
            let path = fl.join("Plugins/Fruity").join(dir);
            if path.is_dir() {
                roots.push(Root {
                    path,
                    kind,
                    enabled: true,
                });
            }
        }
    }
    roots.extend(default_roots().into_iter().map(|path| Root {
        path,
        kind: "VST",
        enabled: true,
    }));
    roots
}
fn command_roots() -> Result<Vec<Root>, String> {
    let mut args = std::env::args_os().skip(1);
    let mut roots = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--demo" {
            continue;
        }
        if arg != "--root" {
            return Err(
                "FL Rust Plugin Manager\nUsage: fl-rust-plugin-manager.exe [--demo | --root FOLDER ...]"
                    .into(),
            );
        }
        let path = args.next().ok_or("Missing folder after --root")?;
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        roots.push(Root {
            path,
            kind: "VST",
            enabled: true,
        });
    }
    Ok(roots)
}
fn clean_name(s: &str) -> String {
    for suffix in ["_x64", "_x86", " (64-bit)", " (32-bit)"] {
        if s.to_ascii_lowercase().ends_with(suffix) {
            return s[..s.len() - suffix.len()].to_owned();
        }
    }
    s.to_owned()
}
fn scan_rows(roots: Vec<Root>, options: [bool; 8], mut cache: Cache) -> ScanData {
    let active: Vec<_> = roots
        .iter()
        .filter(|r| r.enabled)
        .map(|r| r.path.clone())
        .collect();
    let result = scan(&active);
    let mut rows = Vec::new();
    let mut used_keys = HashSet::new();
    for c in result.candidates {
        let native = roots
            .iter()
            .find(|r| r.enabled && c.path.starts_with(&r.path) && r.kind.starts_with("FL"));
        let name = clean_name(&c.name);
        if native.is_some() {
            let parent = c
                .path
                .parent()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy());
            if !parent
                .as_ref()
                .is_some_and(|p| p.eq_ignore_ascii_case(&name))
            {
                continue;
            }
        }
        let key = format!("{}|{}|{}", path_key(&c.path), options[0], native.is_some());
        used_keys.insert(key.clone());
        let stamp = cache_stamp(&c.path);
        let force = options[1]
            || (options[2] && cache.get(&key).is_some_and(|v| v.2.status == "error"))
            || (options[6] && path_key(&c.path).contains("waves"));
        let info = if !force
            && stamp.1.is_some()
            && cache.get(&key).is_some_and(|v| (v.0, v.1) == stamp)
        {
            cache[&key].2
        } else {
            let info = inspect(
                &c.path,
                c.format == Format::Vst3,
                options[0] && native.is_none(),
            );
            cache.insert(key, (stamp.0, stamp.1, info));
            info
        };
        if (c.format == Format::Vst3 && !options[4]) || (info.bits == "32" && !options[5]) {
            continue;
        }
        let format = if native.is_some() {
            "FL"
        } else if c.format == Format::Vst3 {
            "VST3"
        } else {
            "VST"
        };
        let kind = match native.map(|r| r.kind) {
            Some("FL synth") => "Synth",
            Some("FL effect") => "Effect",
            _ => "?",
        };
        rows.push(Row {
            name,
            path: c.path,
            format,
            bits: info.bits,
            kind,
            vendor: if native.is_some() {
                "Image-Line".into()
            } else {
                String::new()
            },
            status: info.status,
        });
    }
    cache.retain(|key, _| used_keys.contains(key));
    rows.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    ScanData {
        rows,
        errors: result.errors,
        cache,
        database: None,
        favorites: HashSet::new(),
        db_error: None,
    }
}
fn choose(owner: H) -> Option<PathBuf> {
    unsafe {
        let mut display = vec![0u16; 260];
        let title = wide("Select folder");
        let mut b = Browse {
            owner,
            root: std::ptr::null(),
            display: display.as_mut_ptr(),
            title: title.as_ptr(),
            flags: 0x41,
            callback: std::ptr::null(),
            param: 0,
            image: 0,
        };
        let id = SHBrowseForFolderW(&mut b);
        if id.is_null() {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let ok = SHGetPathFromIDListEx(id, path.as_mut_ptr(), path.len() as u32, 0);
        CoTaskMemFree(id);
        if ok == 0 {
            return None;
        }
        let end = path.iter().position(|x| *x == 0).unwrap_or(path.len());
        canonical_root(&PathBuf::from(String::from_utf16_lossy(&path[..end]))).ok()
    }
}

struct Layout {
    w: i32,
    h: i32,
}
impl Layout {
    fn path_bottom(&self) -> i32 {
        self.h - 268
    }
    fn table(&self) -> Rect {
        rect(320, 35, self.w - 10, self.h - 72)
    }
    fn body(&self) -> Rect {
        rect(320, 54, self.w - 23, self.h - 72)
    }
    fn page(&self) -> usize {
        ((self.h - 126) / 19).max(1) as usize
    }
    fn cols(&self) -> [i32; 9] {
        let available = self.w - 342;
        let extra = available - 716;
        [
            320,
            345,
            495 + extra * 3 / 10,
            555 + extra * 3 / 10,
            620 + extra * 3 / 10,
            670 + extra * 3 / 10,
            750 + extra * 3 / 10,
            900 + extra * 6 / 10,
            self.w - 23,
        ]
    }
}
impl App {
    fn layout(&self) -> Layout {
        Layout {
            w: self.w,
            h: self.h,
        }
    }
    fn persist(&self) {
        save(
            "skin-options.txt",
            &self
                .options
                .iter()
                .map(|v| if *v { '1' } else { '0' })
                .collect::<String>(),
        );
        save("skin-fl.txt", &self.fl.to_string_lossy());
        let paths = self
            .roots
            .iter()
            .map(|r| {
                format!(
                    "{}\t{}\t{}",
                    r.kind,
                    if r.enabled { "1" } else { "0" },
                    r.path.display()
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        save("skin-paths.txt", &paths);
    }
    fn filter(&mut self) {
        let q = search_key(&self.query);
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.name.to_lowercase().contains(&q) || path_key(&r.path).contains(&q))
            .map(|(i, _)| i)
            .collect();
        let col = self.sort;
        let is_new: Vec<_> = self
            .rows
            .iter()
            .map(|r| self.discovery.is_new(&path_key(&r.path)))
            .collect();
        self.visible.sort_by(|&a, &b| {
            let value = |r: &Row| -> String {
                match col {
                    0 => self.favorites.contains(&path_key(&r.path)).to_string(),
                    2 => r.status.into(),
                    3 => r.format.into(),
                    4 => r.bits.into(),
                    5 => r.kind.into(),
                    6 => r.vendor.to_lowercase(),
                    7 => r.path.to_string_lossy().to_lowercase(),
                    _ => r.name.to_lowercase(),
                }
            };
            let order = value(&self.rows[a]).cmp(&value(&self.rows[b]));
            new_first(is_new[a], is_new[b], order, self.descending)
        });
        self.selected = usize::MAX;
        self.selected_rows.clear();
        self.anchor = None;
        self.scroll = 0;
        invalidate(self.hwnd);
    }
    fn start(&mut self) {
        if demo_mode() {
            self.rows = demo_rows();
            let baseline = self.rows.len().saturating_sub(2);
            self.discovery
                .refresh(self.rows.iter().take(baseline).map(|r| path_key(&r.path)));
            let paths = self.rows.iter().map(|r| path_key(&r.path));
            if self.clear_on_scan {
                self.discovery.observe(paths);
            } else {
                self.discovery.refresh(paths);
            }
            self.clear_on_scan = false;
            self.filter();
            return;
        }
        if self.scanning {
            return;
        }
        self.favorites_receiver = None;
        crate::bridge::set_ready(false);
        self.scanning = true;
        let roots = self.roots.clone();
        let options = self.options;
        let probe = self.probe_metadata;
        let hwnd = self.hwnd;
        let db_root = self.db_root.clone();
        let fl = self.fl.clone();
        let cache = std::mem::take(&mut self.cache);
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        std::thread::spawn(move || {
            let data = std::panic::catch_unwind(|| {
                let mut data = scan_rows(roots, options, cache);
                match Database::read(&db_root, &fl) {
                    Ok(db) => {
                        data.favorites = favorites::starred_paths(&db_root, &db);
                        data.database = Some(db);
                    }
                    Err(e) => data.db_error = Some(e.to_string()),
                }
                enrich_metadata(&mut data.rows, data.database.as_ref(), probe);
                data
            })
            .unwrap_or_else(|_| ScanData {
                rows: Vec::new(),
                errors: vec!["The scan failed unexpectedly. Please try again.".into()],
                cache: HashMap::new(),
                database: None,
                favorites: HashSet::new(),
                db_error: Some("Catalog scan failed".into()),
            });
            let _ = tx.send(data);
            unsafe {
                PostMessageW(hwnd, SCANNED, 0, 0);
            }
        });
        invalidate(self.hwnd);
    }
    fn refresh_if_stale(&mut self) {
        if !demo_mode()
            && !self.scanning
            && self
                .last_scan
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(30))
        {
            self.start();
        } else {
            self.refresh_favorites();
        }
    }
    fn refresh_favorites(&mut self) {
        if demo_mode() || self.scanning || self.favorites_receiver.is_some() {
            return;
        }
        let root = self.db_root.clone();
        let fl = self.fl.clone();
        let hwnd = self.hwnd;
        let (tx, rx) = mpsc::channel();
        self.favorites_receiver = Some(rx);
        std::thread::spawn(move || {
            let result = match Database::read(&root, &fl) {
                Ok(db) => {
                    let stars = favorites::starred_paths(&root, &db);
                    (root, Some(db), stars, None)
                }
                Err(e) => (root, None, HashSet::new(), Some(e.to_string())),
            };
            let _ = tx.send(result);
            unsafe {
                PostMessageW(hwnd, FAVORITES_REFRESHED, 0, 0);
            }
        });
    }
    fn select(&mut self, index: usize, ctrl: bool, shift: bool) {
        let Some(&row) = self.visible.get(index) else {
            return;
        };
        if shift {
            let anchor = self.anchor.unwrap_or(index).min(self.visible.len() - 1);
            if !ctrl {
                self.selected_rows.clear();
            }
            for &i in &self.visible[anchor.min(index)..=anchor.max(index)] {
                self.selected_rows.insert(i);
            }
        } else if ctrl {
            if !self.selected_rows.remove(&row) {
                self.selected_rows.insert(row);
            }
            self.anchor = Some(index);
        } else {
            self.selected_rows.clear();
            self.selected_rows.insert(row);
            self.anchor = Some(index);
        }
        self.selected = index;
        invalidate(self.hwnd);
    }
    fn select_all(&mut self) {
        self.selected_rows = self.visible.iter().copied().collect();
        self.selected = if self.visible.is_empty() {
            usize::MAX
        } else {
            0
        };
        self.anchor = (!self.visible.is_empty()).then_some(0);
        invalidate(self.hwnd);
    }
    fn clear_selection(&mut self) {
        self.selected_rows.clear();
        self.selected = usize::MAX;
        self.anchor = None;
        invalidate(self.hwnd);
    }
    fn clamp_scroll(&mut self) {
        self.scroll = self
            .scroll
            .min(self.visible.len().saturating_sub(self.layout().page()));
    }
    fn paint(&self, c: &Canvas) {
        let l = self.layout();
        let w = l.w;
        let h = l.h;
        c.fill(rect(0, 0, w, h), BG);
        c.fill(rect(0, 0, w, 30), BG);
        c.text_font(
            rect(8, 0, 440, 30),
            "FL Rust Plugin Manager",
            LIGHT,
            0,
            c.title_font,
        );
        c.frame(
            rect(settings_start(w), 2, title_start(w) - 3, 28),
            PANEL,
            EDGE,
        );
        c.text(
            rect(settings_start(w), 2, title_start(w) - 3, 28),
            "Settings",
            LIGHT,
            1,
        );
        for (i, s) in ["–", "□", "×"].iter().enumerate() {
            let x = title_start(w) + i as i32 * TITLE_BUTTON;
            c.text_font(rect(x, 0, x + TITLE_BUTTON, 29), s, LIGHT, 1, c.title_font);
        }
        c.frame(rect(12, 35, 302, 64), HEAD, EDGE);
        c.fill(rect(14, 37, 300, 38), 0x00424c50);
        c.fill(rect(14, 61, 300, 62), 0x001f282c);
        c.text(
            rect(15, 35, 299, 64),
            if self.scanning {
                "Scanning…"
            } else {
                "Find installed plugins"
            },
            LIGHT,
            1,
        );
        for (x, r, label, active) in [
            (12, 65, "Options", !self.plugin_tab),
            (65, 108, "Plugin", self.plugin_tab),
        ] {
            c.frame(rect(x, 80, r, 109), if active { HEAD } else { PANEL }, EDGE);
            c.text(
                rect(x + 2, 80, r - 2, 109),
                label,
                if active { GOLD } else { LIGHT },
                1,
            );
        }
        c.led(207, 87, self.options[0]);
        c.fit(rect(225, 80, 302, 109), "Verify plugins", LIGHT, 0);
        if self.plugin_tab {
            c.section(rect(12, 117, 302, h - 28), "Plugin", 62);
            if let Some(row) = self
                .visible
                .get(self.selected)
                .and_then(|i| self.rows.get(*i))
            {
                for (i, s) in [
                    row.name.as_str(),
                    row.format,
                    row.bits,
                    row.kind,
                    row.vendor.as_str(),
                    row.status,
                ]
                .iter()
                .enumerate()
                {
                    c.text(
                        rect(20, 145 + i as i32 * 23, 294, 166 + i as i32 * 23),
                        s,
                        LIGHT,
                        0,
                    );
                }
                c.text(
                    rect(20, 295, 294, 320),
                    "Ctrl / Shift to select multiple",
                    MUTED,
                    0,
                );
                c.text(
                    rect(20, 320, 294, 345),
                    "Export checks do not load plugins",
                    MUTED,
                    0,
                );
                c.text(
                    rect(20, 350, 294, 375),
                    &row.path.to_string_lossy(),
                    LIGHT,
                    0,
                );
            } else {
                c.text(rect(20, 140, 294, 165), "Select a plugin", LIGHT, 0);
            }
            c.text(rect(20, 395, 294, 418), "FL Plugin database", LIGHT, 0);
            c.fit(
                rect(20, 418, 294, 441),
                &self.db_root.to_string_lossy(),
                MUTED,
                0,
            );
            c.frame(rect(20, 447, 153, 473), PANEL, EDGE);
            c.text(rect(20, 447, 153, 473), "Choose folder", LIGHT, 1);
            c.frame(rect(158, 447, 294, 473), PANEL, EDGE);
            c.text(rect(158, 447, 294, 473), "Restore backup", LIGHT, 1);
            if let Some(error) = &self.db_error {
                c.fit(rect(20, 477, 294, 500), error, GOLD, 0);
            }
        } else {
            c.section(rect(12, 117, 302, 178), "FL Studio folder", 110);
            c.frame(rect(18, 145, 52, 170), TAB, EDGE);
            c.folder(25, 150, 0);
            c.fit(
                rect(59, 144, 297, 172),
                &format!("{}\\", self.fl.display()),
                LIGHT,
                0,
            );
            let bottom = l.path_bottom();
            c.section(rect(12, 185, 302, bottom), "", 155);
            c.fit(rect(91, 185, 239, 203), "Plugin search paths", LIGHT, 0);
            c.frame(rect(15, 182, 50, 208), TAB, EDGE);
            c.frame(rect(52, 182, 87, 208), TAB, EDGE);
            c.folder(25, 190, 1);
            c.folder(62, 190, -1);
            c.frame(
                rect(17, 209, 297, bottom - 5),
                PANEL,
                if self.selected_root < self.roots.len() {
                    BLUE
                } else {
                    EDGE
                },
            );
            let count = ((bottom - 218) / 19).max(0) as usize;
            for (line, root) in self
                .roots
                .iter()
                .enumerate()
                .skip(self.root_scroll)
                .take(count)
            {
                let y = 211 + (line - self.root_scroll) as i32 * 19;
                let kind = if root.kind.starts_with("FL") {
                    "FL"
                } else if root
                    .path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("vst3")
                {
                    "VST3"
                } else {
                    "VST"
                };
                c.text(
                    rect(23, y, 40, y + 19),
                    if root.enabled { "✓" } else { "" },
                    LIGHT,
                    0,
                );
                c.text(rect(42, y, 90, y + 19), kind, LIGHT, 0);
                let path = short_path(&root.path);
                c.text(rect(92, y, 287, y + 19), &path, LIGHT, 0);
            }
            if self.roots.len() > count {
                c.text(rect(283, 210, 295, 226), "⌃", MUTED, 1);
                c.text(rect(283, bottom - 22, 295, bottom - 6), "⌄", MUTED, 1);
            }
            let sy = bottom + 8;
            c.section(rect(12, sy, 302, h - 96), "Scan options", 94);
            let labels = [
                "Rescan previously verified plugins",
                "Rescan plugins with errors",
                "Try to prevent popup windows",
                "Show VST3 plugins",
                "Show 32 bit plugins",
                "Always rescan Waves plugins",
            ];
            for (i, label) in labels.iter().enumerate() {
                let y = sy + 32 + i as i32 * 21;
                c.led(26, y, self.options[i + 1]);
                c.fit(rect(44, y - 2, 299, y + 17), label, LIGHT, 0);
            }
            c.section(rect(12, h - 88, 302, h - 28), "Options", 63);
            c.led(26, h - 57, self.options[7]);
            c.text(rect(44, h - 59, 295, h - 39), "Always on top", LIGHT, 0);
        }
        let t = l.table();
        let cols = l.cols();
        c.fill(t, ROW);
        c.fill(rect(t.left, t.top, t.right, 54), HEAD);
        for (i, label) in [
            "F",
            "Name",
            "Status",
            "Format",
            "Bits",
            "Effect/Synth",
            "Vendor",
            "Filename",
        ]
        .iter()
        .enumerate()
        {
            c.fit(rect(cols[i] + 4, 35, cols[i + 1] - 2, 54), label, MUTED, 0);
        }
        let page = l.page();
        for (line, &index) in self.visible.iter().skip(self.scroll).take(page).enumerate() {
            let row = &self.rows[index];
            let is_new = self.discovery.is_new(&path_key(&row.path));
            let y = 54 + line as i32 * 19;
            c.fill(
                rect(320, y, w - 23, y + 19),
                if self.selected_rows.contains(&index) {
                    0x00534432
                } else if is_new {
                    NEW_ROW
                } else if line % 2 == 0 {
                    ROW
                } else {
                    ROW2
                },
            );
            if is_new {
                c.fill(rect(320, y, 323, y + 19), NEW_ACCENT);
            }
            let fav = self.favorites.contains(&path_key(&row.path));
            let filename = row.path.file_name().unwrap_or_default().to_string_lossy();
            let values = [
                if fav { "★" } else { "☆" },
                row.name.as_str(),
                row.status,
                row.format,
                row.bits,
                row.kind,
                row.vendor.as_str(),
                &filename,
            ];
            for (i, value) in values.iter().enumerate() {
                c.text(
                    rect(cols[i] + 4, y, cols[i + 1] - 2, y + 19),
                    value,
                    if i == 0 && !fav {
                        0x00616b6f
                    } else if is_new {
                        NEW_TEXT
                    } else {
                        LIGHT
                    },
                    0,
                );
            }
        }
        c.fill(rect(w - 23, 35, w - 10, h - 72), HEAD);
        c.text(rect(w - 23, 35, w - 10, 52), "⌃", MUTED, 1);
        c.text(rect(w - 23, h - 90, w - 10, h - 72), "⌄", MUTED, 1);
        let track = (h - 146).max(1);
        let thumb =
            (track * page as i32 / self.visible.len().max(page) as i32).clamp(20, track.max(20));
        let max = self.visible.len().saturating_sub(page).max(1);
        let y = 54 + (track - thumb).max(0) * self.scroll as i32 / max as i32;
        c.fill(rect(w - 19, y, w - 15, y + thumb), 0x00404a4e);
        let status = if self.scanning {
            "Scanning…".to_owned()
        } else if !self.errors.is_empty() {
            format!("{} plugins · Scan warnings", self.visible.len())
        } else if self.query.is_empty() {
            format!("{} plugins", self.visible.len())
        } else {
            format!("{} of {} plugins", self.visible.len(), self.rows.len())
        };
        let new_visible = self
            .visible
            .iter()
            .take_while(|&&i| self.discovery.is_new(&path_key(&self.rows[i].path)))
            .count();
        for (x, right, label) in FOOT_BUTTONS {
            c.frame(rect(x, h - 68, right, h - 43), PANEL, EDGE);
            c.text(rect(x, h - 68, right, h - 43), label, LIGHT, 1);
        }
        let new_label = if new_visible > 0 {
            format!(" · {new_visible} new")
        } else {
            String::new()
        };
        c.fit(
            rect(320, h - 39, w - 252, h - 12),
            &format!(
                "{status}{new_label} · {} selected",
                self.selected_rows.len()
            ),
            LIGHT,
            0,
        );
        c.text(rect(w - 246, h - 39, w - 217, h - 12), "Find", LIGHT, 0);
        c.frame(rect(w - 216, h - 38, w - 10, h - 14), PANEL, EDGE);
    }
}
fn short_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    let chars: Vec<_> = s.chars().collect();
    if chars.len() <= 31 {
        return s.into_owned();
    }
    format!(
        "{}..{}",
        chars[..13].iter().collect::<String>(),
        chars[chars.len() - 16..].iter().collect::<String>()
    )
}

fn make_font(dpi: u32, size: i32) -> H {
    unsafe {
        CreateFontW(
            -scale(size, dpi),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    }
}
fn window_size(h: H, dpi: u32) -> (i32, i32) {
    unsafe {
        let mut r = Rect::default();
        GetClientRect(h, &mut r);
        (logical(r.right, dpi), logical(r.bottom, dpi))
    }
}
fn place_edit(app: &App) {
    unsafe {
        MoveWindow(
            app.edit,
            scale(app.w - 212, app.dpi),
            scale(app.h - 35, app.dpi),
            scale(198, app.dpi),
            scale(19, app.dpi),
            1,
        );
    }
}
fn topmost(h: H, on: bool) {
    unsafe {
        SetWindowPos(h, if on { -1 } else { -2 }, 0, 0, 0, 0, 0x13);
    }
}

unsafe fn activate_catalog(h: H) {
    ShowWindow(h, if IsIconic(h) != 0 { 9 } else { 5 });
    SetWindowPos(h, 0, 0, 0, 0, 0, 0x43);
    if SetForegroundWindow(h) == 0 && GetForegroundWindow() != h {
        let foreground = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
        let current = GetCurrentThreadId();
        let attached =
            thread != 0 && thread != current && AttachThreadInput(current, thread, 1) != 0;
        BringWindowToTop(h);
        SetForegroundWindow(h);
        if attached {
            AttachThreadInput(current, thread, 0);
        }
    }
    crate::bridge::log(if GetForegroundWindow() == h {
        "Catalog activated"
    } else {
        "Windows did not grant catalog foreground focus"
    });
}
fn read_edit(h: H) -> String {
    unsafe {
        let len = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0; len + 1];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buf[..n])
    }
}
fn coordinate(lp: isize) -> Point {
    Point {
        x: (lp as u16 as i16) as i32,
        y: ((lp as usize >> 16) as u16 as i16) as i32,
    }
}
enum Action {
    None,
    Add,
    FlFolder,
    Remove,
    Close,
    Minimize,
    Maximize,
    Top(bool),
    Errors,
    Favorite(Option<usize>, bool),
    DbFolder,
    Restore,
    Uninstall,
    Settings,
    RemoveDatabase,
}

unsafe fn message(h: H, title: &str, body: &str, flags: u32) -> i32 {
    MessageBoxW(h, wide(body).as_ptr(), wide(title).as_ptr(), flags)
}

unsafe extern "system" fn preview_proc(h: H, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        COMMAND if wp & 0xffff == 1 || wp & 0xffff == 2 => {
            PREVIEW_ACCEPTED.with(|v| v.set(wp & 0xffff == 1));
            DestroyWindow(h);
            0
        }
        0x10 => {
            DestroyWindow(h);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Show the complete immutable operation plan in a scrollable, cancelable window.
unsafe fn confirm_preview(owner: H, title: &str, text: &str) -> bool {
    static REGISTERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let instance = GetModuleHandleW(std::ptr::null());
    let class_name = wide("FlRustFavoritesPreview");
    if !*REGISTERED.get_or_init(|| {
        let class = Class {
            style: 0,
            proc: Some(preview_proc),
            extra: 0,
            wnd_extra: 0,
            instance,
            icon: 0,
            cursor: LoadCursorW(0, 32512usize as *const u16),
            background: 16,
            menu: std::ptr::null(),
            name: class_name.as_ptr(),
        };
        RegisterClassW(&class) != 0
    }) {
        return false;
    }
    let dpi = GetDpiForWindow(owner).max(96);
    let mut bounds = Rect::default();
    GetWindowRect(owner, &mut bounds);
    let width = scale(780, dpi).min(GetSystemMetrics(0) - 24).max(320);
    let height = scale(480, dpi).min(GetSystemMetrics(1) - 48).max(240);
    let x =
        ((bounds.left + bounds.right - width) / 2).clamp(0, (GetSystemMetrics(0) - width).max(0));
    let y =
        ((bounds.top + bounds.bottom - height) / 2).clamp(0, (GetSystemMetrics(1) - height).max(0));
    PREVIEW_ACCEPTED.with(|v| v.set(false));
    let dialog = CreateWindowExW(
        1,
        class_name.as_ptr(),
        wide(title).as_ptr(),
        0x80c80000,
        x,
        y,
        width,
        height,
        owner,
        0,
        instance,
        std::ptr::null(),
    );
    if dialog == 0 {
        return false;
    }
    let mut client = Rect::default();
    GetClientRect(dialog, &mut client);
    let margin = scale(12, dpi);
    let button_w = scale(100, dpi);
    let button_h = scale(30, dpi);
    let bottom = client.bottom - margin - button_h;
    let edit = CreateWindowExW(
        0x200,
        wide("EDIT").as_ptr(),
        wide("").as_ptr(),
        0x50b108c4,
        margin,
        margin,
        client.right - margin * 2,
        bottom - margin * 2,
        dialog,
        0,
        instance,
        std::ptr::null(),
    );
    let cancel = CreateWindowExW(
        0,
        wide("BUTTON").as_ptr(),
        wide("Cancel").as_ptr(),
        0x50010000,
        client.right - margin - button_w,
        bottom,
        button_w,
        button_h,
        dialog,
        2,
        instance,
        std::ptr::null(),
    );
    let apply = CreateWindowExW(
        0,
        wide("BUTTON").as_ptr(),
        wide("Apply").as_ptr(),
        0x50010000,
        client.right - margin * 2 - button_w * 2,
        bottom,
        button_w,
        button_h,
        dialog,
        1,
        instance,
        std::ptr::null(),
    );
    if edit == 0 || cancel == 0 || apply == 0 {
        DestroyWindow(dialog);
        return false;
    }
    let font = GetStockObject(17);
    for control in [edit, cancel, apply] {
        SendMessageW(control, 0x30, font as usize, 1);
    }
    SendMessageW(edit, 0x00c5, 0x7ffffffe, 0);
    SendMessageW(
        edit,
        0x000c,
        0,
        wide(&text.replace('\n', "\r\n")).as_ptr() as isize,
    );
    EnableWindow(owner, 0);
    ShowWindow(dialog, 5);
    SetFocus(cancel);
    let mut msg: Message = std::mem::zeroed();
    while IsWindow(dialog) != 0 {
        let result = GetMessageW(&mut msg, 0, 0, 0);
        if result <= 0 {
            DestroyWindow(dialog);
            if result == 0 {
                PostQuitMessage(msg.wp as i32);
            }
            break;
        }
        if IsDialogMessageW(dialog, &mut msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    EnableWindow(owner, 1);
    SetFocus(owner);
    PREVIEW_ACCEPTED.with(Cell::get)
}

unsafe fn favorite_action(h: H, single: Option<usize>, star: bool) {
    let snapshot = APP.with(|c| {
        let state = c.borrow();
        let a = state.as_ref()?;
        if a.scanning {
            return None;
        }
        let rows: Vec<_> = if let Some(i) = single {
            a.visible
                .get(i)
                .and_then(|r| a.rows.get(*r))
                .map(|r| vec![r.path.clone()])
                .unwrap_or_default()
        } else {
            a.visible
                .iter()
                .filter(|r| a.selected_rows.contains(r))
                .map(|r| a.rows[*r].path.clone())
                .collect()
        };
        Some((
            a.db_root.clone(),
            a.fl.clone(),
            a.database.clone(),
            a.db_error.clone(),
            rows,
        ))
    });
    let Some((root, fl, db, error, paths)) = snapshot else {
        return;
    };
    if paths.is_empty() {
        message(h, "Favorites", "Select one or more plugins first.", 0x40);
        return;
    }
    if demo_mode() {
        APP.with(|c| {
            if let Some(a) = c.borrow_mut().as_mut() {
                for path in paths {
                    if star {
                        a.favorites.insert(path_key(&path));
                    } else {
                        a.favorites.remove(&path_key(&path));
                    }
                }
                invalidate(h);
            }
        });
        return;
    }
    let Some(db) = db else {
        message(
            h,
            "FL Plugin database",
            &format!(
                "{}\nOpen Plugin → Choose folder to select the FL Plugin database.",
                error.unwrap_or_else(|| "FL Plugin database is unavailable.".into())
            ),
            0x30,
        );
        return;
    };
    let plan = match favorites::plan(&root, &db, &paths, star) {
        Ok(p) => p,
        Err(e) => {
            message(h, "Favorites", &e.to_string(), 0x10);
            return;
        }
    };
    if plan.items.is_empty() {
        if !plan.skipped.is_empty() {
            message(h, "Favorites", &plan.skipped.join("\n"), 0x40);
        }
        return;
    }
    // Recheck identity before applying the requested star change.
    let refreshed = Database::read(&root, &fl).and_then(|database| {
        let next = favorites::plan(&root, &database, &paths, star)?;
        let mut old_items = plan.items.clone();
        let mut new_items = next.items;
        old_items.sort_by(|a, b| a.path.cmp(&b.path).then(a.hash.cmp(&b.hash)));
        new_items.sort_by(|a, b| a.path.cmp(&b.path).then(a.hash.cmp(&b.hash)));
        let mut old_skipped = plan.skipped.clone();
        let mut new_skipped = next.skipped;
        old_skipped.sort();
        new_skipped.sort();
        if old_items != new_items || old_skipped != new_skipped {
            return Err(std::io::Error::other(
                "The FL database changed after the preview. Please review the selection again.",
            ));
        }
        Ok(database)
    });
    let db = match refreshed {
        Ok(database) => database,
        Err(e) => {
            message(h, "Favorites", &e.to_string(), 0x30);
            APP.with(|c| {
                if let Some(a) = c.borrow_mut().as_mut() {
                    a.start();
                }
            });
            return;
        }
    };
    let result = if star {
        config()
            .ok_or_else(|| std::io::Error::other("No journal location available"))
            .and_then(|base| {
                favorites::star(&root, &db, &paths, &plan.items, &base.join("backups"))
            })
            .map(|n| format!("Added {n} favorite file(s)."))
    } else {
        config()
            .ok_or_else(|| std::io::Error::other("No backup location available"))
            .and_then(|base| favorites::unstar(&root, &base.join("backups"), &plan.items))
            .map(|dir| format!("Favorites removed. Backup:\n{}", dir.display()))
    };
    match result {
        Ok(_) => {
            if !plan.skipped.is_empty() {
                message(
                    h,
                    "Favorites",
                    &format!("Some plugins were skipped:\n{}", plan.skipped.join("\n")),
                    0x30,
                );
            }
        }
        Err(e) => {
            message(h, "Favorites", &format!("Operation stopped: {e}"), 0x10);
        }
    }
    // Reload even after an error, since a partial operation may have completed.
    APP.with(|c| {
        if let Some(a) = c.borrow_mut().as_mut() {
            a.start();
        }
    });
}

unsafe fn settings_menu(h: H) {
    let (enabled, scanning) = APP.with(|c| {
        c.borrow()
            .as_ref()
            .map(|a| (a.probe_metadata, a.scanning))
            .unwrap_or((false, true))
    });
    let menu = CreatePopupMenu();
    if menu == 0 {
        return;
    }
    AppendMenuW(
        menu,
        (if enabled { 8 } else { 0 }) | (if scanning { 1 } else { 0 }),
        1,
        wide("Read missing metadata in isolated process").as_ptr(),
    );
    AppendMenuW(
        menu,
        if scanning { 1 } else { 0 },
        2,
        wide("Refresh metadata cache").as_ptr(),
    );
    let mut point = Point::default();
    GetCursorPos(&mut point);
    let command = TrackPopupMenu(
        menu,
        0x100 | 0x80 | 2,
        point.x,
        point.y,
        0,
        h,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    if command == 1 || command == 2 {
        if command == 2 {
            save("skin-metadata-v1.json", "{}");
        }
        APP.with(|c| {
            if let Some(a) = c.borrow_mut().as_mut() {
                if command == 1 {
                    a.probe_metadata = !a.probe_metadata;
                    save(
                        "skin-settings-v1.txt",
                        if a.probe_metadata {
                            "probe=1"
                        } else {
                            "probe=0"
                        },
                    );
                }
                a.start();
            }
        });
    }
}

unsafe fn remove_database_action(h: H) {
    let snapshot = APP.with(|c| {
        let state = c.borrow();
        let a = state.as_ref()?;
        if a.scanning {
            return None;
        }
        let paths = a
            .selected_rows
            .iter()
            .filter_map(|&i| a.rows.get(i).map(|r| r.path.clone()))
            .collect::<Vec<_>>();
        Some((a.db_root.clone(), a.fl.clone(), paths))
    });
    let Some((root, fl, paths)) = snapshot else {
        return;
    };
    if paths.is_empty() {
        message(
            h,
            "Remove from FL database",
            "Select one or more plugins first.",
            0x40,
        );
        return;
    }
    if demo_mode() {
        return;
    }
    let make_plan =
        || Database::read(&root, &fl).and_then(|db| favorites::plan_remove(&root, &db, &paths));
    let items = match make_plan() {
        Ok(items) => items,
        Err(e) => {
            message(h, "Remove from FL database", &e.to_string(), 0x30);
            return;
        }
    };
    let mut preview = String::from("Remove these FL database records and their matching favorites?\nPlugin binaries will remain installed. A backup will be created.\n\n");
    for item in &items {
        preview.push_str(&format!("{}\n", item.path.display()));
    }
    if !confirm_preview(h, "Remove from FL database", &preview) {
        return;
    }
    let result = make_plan().and_then(|fresh| {
        let mut old = items.clone();
        let mut fresh = fresh;
        old.sort_by(|a, b| a.path.cmp(&b.path));
        fresh.sort_by(|a, b| a.path.cmp(&b.path));
        if old != fresh {
            return Err(std::io::Error::other(
                "Database changed. Please review again.",
            ));
        }
        let base = config().ok_or_else(|| std::io::Error::other("No backup location"))?;
        favorites::remove_records(&root, &base.join("backups"), &fresh)
    });
    if let Err(e) = result {
        message(h, "Remove from FL database", &e.to_string(), 0x10);
    }
    APP.with(|c| {
        if let Some(a) = c.borrow_mut().as_mut() {
            a.start();
        }
    });
}

unsafe fn database_folder(h: H) {
    let Some(path) = choose(h) else { return };
    if !plugin_database::valid_root(&path) {
        message(
            h,
            "FL Plugin database",
            "Select the Plugin database folder containing Installed, Effects and Generators.",
            0x30,
        );
        return;
    }
    if demo_mode() {
        return;
    }
    save("skin-fl-db.txt", &path.to_string_lossy());
    APP.with(|c| {
        if let Some(a) = c.borrow_mut().as_mut() {
            a.db_root = path;
            a.database = None;
            a.favorites.clear();
            a.start();
        }
    });
}

enum Removal {
    Product(uninstall::Product, Vec<(String, PathBuf)>),
    File(PathBuf, String),
}

fn protected_plugin(path: &Path, fl: &Path) -> bool {
    let key = path_key(path);
    if key.contains("/image-line/fl studio ") || key.contains("/image-line/fl studio/") {
        return true;
    }
    let system = std::env::var_os("SystemRoot").map(PathBuf::from);
    std::iter::once(fl.to_owned()).chain(system).any(|root| {
        if root.as_os_str().is_empty() {
            return false;
        }
        let root = path_key(&root);
        key == root || key.starts_with(&format!("{}/", root.trim_end_matches('/')))
    })
}

unsafe fn uninstall_action(h: H) {
    let snapshot = APP.with(|c| {
        let state = c.borrow();
        let a = state.as_ref()?;
        if a.scanning || a.uninstall_receiver.is_some() {
            return None;
        }
        let rows: Vec<_> = a
            .visible
            .iter()
            .filter(|i| a.selected_rows.contains(i))
            .map(|i| a.rows[*i].clone())
            .collect();
        Some((rows, a.fl.clone(), a.db_root.clone(), a.database.clone()))
    });
    let Some((rows, fl, db_root, db)) = snapshot else {
        return;
    };
    if rows.is_empty() {
        message(h, "Uninstall", "Select one or more plugins first.", 0x40);
        return;
    }
    if demo_mode() {
        message(
            h,
            "Uninstall",
            "Demo mode never changes installed plugins.",
            0x40,
        );
        return;
    }
    let Some(base) = config() else {
        message(h, "Uninstall", "The backup folder is unavailable.", 0x10);
        return;
    };
    let products = uninstall::products();
    let mut jobs: Vec<Removal> = Vec::new();
    let mut skipped = Vec::new();
    let mut preview = String::from(
        "Review the selected plugins before continuing.\n\
        A vendor uninstaller may remove the entire product or suite, including other formats.\n\
        Close FL Studio and other audio hosts before uninstalling.\n\n",
    );
    let mut paths = Vec::new();
    for row in rows {
        let path = row.path;
        if row.format == "FL" || protected_plugin(&path, &fl) || !plugin_database::plain_path(&path)
        {
            skipped.push(format!("{} — FL, system or linked path", path.display()));
            continue;
        }
        match uninstall::match_product(&row.name, &path, &products) {
            Err(e) => skipped.push(format!("{} — {e}", path.display())),
            Ok(Some(product)) => {
                if let Some(Removal::Product(_, entries)) = jobs
                    .iter_mut()
                    .find(|j| matches!(j, Removal::Product(p, _) if p == product))
                {
                    entries.push((row.name, path.clone()));
                } else {
                    jobs.push(Removal::Product(
                        product.clone(),
                        vec![(row.name, path.clone())],
                    ));
                }
                paths.push(path);
            }
            Ok(None) => {
                // Only an individually verified, standalone binary is eligible for reversible removal.
                let info = inspect(&path, row.format == "VST3", true);
                if !path.is_file() || info.status != "export" {
                    skipped.push(format!("{} — no unique vendor uninstaller; bundles and unverified files are left untouched", path.display()));
                    continue;
                }
                match quarantine::fingerprint(&path) {
                    Ok(hash) => {
                        jobs.push(Removal::File(path.clone(), hash));
                        paths.push(path);
                    }
                    Err(e) => skipped.push(format!("{} — {e}", path.display())),
                }
            }
        }
    }
    for job in &jobs {
        match job {
            Removal::Product(product, entries) => {
                preview.push_str(&format!("Vendor product: {}\n", product.name));
                if let Some(code) = &product.msi_code {
                    preview.push_str(&format!("Windows Installer: {code}\n"));
                } else {
                    preview.push_str(&format!("Registered command: {}\n", product.command));
                }
                for (_, p) in entries { preview.push_str(&format!("  {}\n", p.display())); }
                preview.push('\n');
            }
            Removal::File(path, _) => preview.push_str(&format!(
                "Standalone file: {}\n  Back up and remove this file only. Other product data may remain.\n\n", path.display())),
        }
    }
    if !skipped.is_empty() {
        preview.push_str("Skipped:\n");
        for s in &skipped {
            preview.push_str(&format!("{s}\n"));
        }
    }
    if jobs.is_empty() {
        confirm_preview(h, "No supported uninstall action", &preview);
        return;
    }
    let favorite_items = db
        .as_ref()
        .and_then(|db| favorites::plan(&db_root, db, &paths, false).ok())
        .map(|p| p.items)
        .unwrap_or_default();
    if !favorite_items.is_empty() {
        preview.push_str(
            "\nAfter a plugin disappears, remove its matching FL favorites with a backup:\n",
        );
        for item in &favorite_items {
            preview.push_str(&format!("  {}\n", item.path.display()));
        }
    }
    preview.push_str(&format!(
        "\nStandalone backups: {}\n",
        base.join("uninstall-backups").display()
    ));
    if !confirm_preview(h, "Confirm plugin removal", &preview) {
        return;
    }
    let (tx, rx) = mpsc::channel();
    APP.with(|c| {
        if let Some(a) = c.borrow_mut().as_mut() {
            a.uninstall_receiver = Some(rx);
        }
    });
    std::thread::spawn(move || {
        let mut results = Vec::new();
        let mut removed = Vec::new();
        for job in jobs {
            match job {
                Removal::Product(product, entries) => {
                    let current = uninstall::products();
                    let valid = entries.iter().all(|(name, path)| {
                        uninstall::match_product(name, path, &current)
                            .ok()
                            .flatten()
                            == Some(&product)
                    });
                    if !valid {
                        results.push(format!("{} — registration changed; skipped", product.name));
                        continue;
                    }
                    match uninstall::launch(&product) {
                        Ok(code) => results.push(format!(
                            "{} — uninstaller exited with code {code}",
                            product.name
                        )),
                        Err(e) => results.push(format!("{} — {e}", product.name)),
                    }
                    removed.extend(entries.into_iter().map(|(_, p)| p).filter(|p| !p.exists()));
                }
                Removal::File(path, hash) => {
                    let vst3 = path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("vst3"));
                    if protected_plugin(&path, &fl) || inspect(&path, vst3, true).status != "export"
                    {
                        results.push(format!("{} — plugin changed; skipped", path.display()));
                        continue;
                    }
                    match quarantine::quarantine(&path, &hash, &base.join("uninstall-backups")) {
                        Ok(dir) => {
                            results.push(format!(
                                "Removed {}. Backup: {}",
                                path.display(),
                                dir.display()
                            ));
                            removed.push(path);
                        }
                        Err(e) => results.push(format!("{} — {e}", path.display())),
                    }
                }
            }
        }
        if !removed.is_empty() && !favorite_items.is_empty() {
            let cleanup = Database::read(&db_root, &fl)
                .and_then(|db| favorites::plan(&db_root, &db, &removed, false))
                .and_then(|plan| {
                    let items: Vec<_> = plan
                        .items
                        .into_iter()
                        .filter(|i| favorite_items.contains(i))
                        .collect();
                    if items.is_empty() {
                        return Ok(None);
                    }
                    favorites::unstar(&db_root, &base.join("backups"), &items).map(Some)
                });
            match cleanup {
                Ok(Some(dir)) => {
                    results.push(format!("FL favorites backed up to {}", dir.display()))
                }
                Ok(None) => {}
                Err(e) => results.push(format!("FL favorites were not fully updated: {e}")),
            }
        }
        results.push("Refresh the catalog after any vendor uninstaller finishes.".into());
        let _ = tx.send(results.join("\n\n"));
        PostMessageW(h, UNINSTALL_DONE, 0, 0);
    });
    invalidate(h);
}

unsafe fn restore_backup(h: H) {
    if demo_mode() {
        return;
    }
    let Some(dir) = choose(h) else { return };
    if config().is_some_and(|p| dir.parent() == Some(p.join("uninstall-backups").as_path()))
        && plugin_database::plain_path(&dir)
    {
        if message(
            h,
            "Restore plugin",
            &format!(
                "Restore the standalone plugin from {}? Existing files will never be overwritten.",
                dir.display()
            ),
            0x124,
        ) == 6
        {
            match quarantine::restore(&dir) {
                Ok(path) => {
                    message(
                        h,
                        "Restore plugin",
                        &format!("Restored {}", path.display()),
                        0x40,
                    );
                }
                Err(e) => {
                    message(h, "Restore plugin", &e.to_string(), 0x10);
                }
            }
            APP.with(|c| {
                if let Some(a) = c.borrow_mut().as_mut() {
                    a.start();
                }
            });
        }
        return;
    }
    let Some(base) = config().map(|p| p.join("backups")) else {
        return;
    };
    if dir.parent() != Some(base.as_path()) || !plugin_database::plain_path(&dir) {
        message(
            h,
            "Restore backup",
            &format!("Choose an operation folder inside:\n{}", base.display()),
            0x30,
        );
        return;
    }
    let root = APP
        .with(|c| c.borrow().as_ref().map(|a| a.db_root.clone()))
        .unwrap_or_default();
    if message(
        h,
        "Restore backup",
        &format!(
            "Restore missing favorites from {}?\nExisting files will not be overwritten.",
            dir.display()
        ),
        0x124,
    ) != 6
    {
        return;
    }
    match favorites::restore(&root, &dir) {
        Ok(n) => {
            message(h, "Restore backup", &format!("Restored {n} file(s)."), 0x40);
        }
        Err(e) => {
            message(h, "Restore backup", &e.to_string(), 0x10);
        }
    }
    APP.with(|c| {
        if let Some(a) = c.borrow_mut().as_mut() {
            a.start();
        }
    });
}
impl App {
    fn click(&mut self, x: i32, y: i32) -> Action {
        if y < 30 && x >= title_start(self.w) {
            return match (x - title_start(self.w)) / TITLE_BUTTON {
                0 => Action::Minimize,
                1 => Action::Maximize,
                _ => Action::Close,
            };
        }
        if y < 30 && x >= settings_start(self.w) {
            return Action::Settings;
        }
        if inside(rect(12, 35, 302, 64), x, y) {
            if !self.scanning {
                self.clear_on_scan = true;
                self.start();
            }
            return Action::None;
        }
        if inside(rect(12, 80, 65, 109), x, y) {
            self.plugin_tab = false;
        } else if inside(rect(65, 80, 108, 109), x, y) {
            self.plugin_tab = true;
        } else if inside(rect(210, 80, 303, 109), x, y) {
            self.options[0] = !self.options[0];
            self.persist();
            self.start();
        } else if self.plugin_tab && inside(rect(20, 447, 153, 473), x, y) && !self.scanning {
            return Action::DbFolder;
        } else if self.plugin_tab && inside(rect(158, 447, 294, 473), x, y) && !self.scanning {
            return Action::Restore;
        } else if !self.plugin_tab && inside(rect(18, 142, 55, 174), x, y) && !self.scanning {
            return Action::FlFolder;
        } else if !self.plugin_tab && inside(rect(15, 182, 87, 208), x, y) && !self.scanning {
            return if x < 51 { Action::Add } else { Action::Remove };
        } else if !self.plugin_tab
            && inside(rect(17, 209, 297, self.layout().path_bottom() - 5), x, y)
            && !self.scanning
        {
            let i = self.root_scroll + ((y - 211).max(0) / 19) as usize;
            if i < self.roots.len() {
                self.selected_root = i;
                if x < 40 {
                    self.roots[i].enabled = !self.roots[i].enabled;
                    self.persist();
                    self.start();
                }
            }
        } else if !self.plugin_tab
            && inside(
                rect(12, self.layout().path_bottom() + 8, 302, self.h - 96),
                x,
                y,
            )
        {
            let first = self.layout().path_bottom() + 8 + 32;
            let i = (y - first + 2) / 21;
            if (0..6).contains(&i) && y >= first - 2 {
                let i = i as usize + 1;
                self.options[i] = !self.options[i];
                self.persist();
                if i >= 4 {
                    self.start();
                }
            }
        } else if !self.plugin_tab && inside(rect(12, self.h - 88, 302, self.h - 28), x, y) {
            self.options[7] = !self.options[7];
            self.persist();
            return Action::Top(self.options[7]);
        } else if inside(rect(320, 35, self.w - 23, 54), x, y) {
            let cols = self.layout().cols();
            if let Some(i) = (0..8).find(|&i| x >= cols[i] && x < cols[i + 1]) {
                if self.sort == i {
                    self.descending = !self.descending;
                } else {
                    self.sort = i;
                    self.descending = false;
                }
                self.filter();
            }
        } else if inside(
            rect(
                FOOT_BUTTONS[0].0,
                self.h - 68,
                FOOT_BUTTONS[0].1,
                self.h - 43,
            ),
            x,
            y,
        ) {
            self.select_all();
        } else if inside(
            rect(
                FOOT_BUTTONS[1].0,
                self.h - 68,
                FOOT_BUTTONS[1].1,
                self.h - 43,
            ),
            x,
            y,
        ) {
            self.clear_selection();
        } else if inside(
            rect(
                FOOT_BUTTONS[2].0,
                self.h - 68,
                FOOT_BUTTONS[2].1,
                self.h - 43,
            ),
            x,
            y,
        ) && !self.scanning
        {
            return Action::Favorite(None, true);
        } else if inside(
            rect(
                FOOT_BUTTONS[3].0,
                self.h - 68,
                FOOT_BUTTONS[3].1,
                self.h - 43,
            ),
            x,
            y,
        ) && !self.scanning
        {
            return Action::Favorite(None, false);
        } else if inside(
            rect(
                FOOT_BUTTONS[4].0,
                self.h - 68,
                FOOT_BUTTONS[4].1,
                self.h - 43,
            ),
            x,
            y,
        ) && !self.scanning
        {
            return Action::RemoveDatabase;
        } else if inside(
            rect(
                FOOT_BUTTONS[5].0,
                self.h - 68,
                FOOT_BUTTONS[5].1,
                self.h - 43,
            ),
            x,
            y,
        ) && !self.scanning
            && self.uninstall_receiver.is_none()
        {
            return Action::Uninstall;
        } else if !self.errors.is_empty() && inside(rect(320, self.h - 39, 550, self.h - 10), x, y)
        {
            return Action::Errors;
        } else if inside(self.layout().body(), x, y) {
            let i = self.scroll + ((y - 54) / 19) as usize;
            if i < self.visible.len() {
                if x < 345 && !self.scanning {
                    let row = &self.rows[self.visible[i]];
                    return Action::Favorite(
                        Some(i),
                        !self.favorites.contains(&path_key(&row.path)),
                    );
                }
                let keys = unsafe { (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0) };
                self.select(i, keys.0, keys.1);
            }
        } else if inside(rect(self.w - 23, 35, self.w - 10, self.h - 45), x, y) {
            let max = self.visible.len().saturating_sub(self.layout().page());
            if y < 54 {
                self.scroll = self.scroll.saturating_sub(1);
            } else if y >= self.h - 90 {
                self.scroll = (self.scroll + 1).min(max);
            } else {
                self.dragging = true;
                self.drag_scroll(y);
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
        }
        invalidate(self.hwnd);
        Action::None
    }
    fn drag_scroll(&mut self, y: i32) {
        let track = (self.h - 146).max(1);
        let max = self.visible.len().saturating_sub(self.layout().page());
        self.scroll = (((y - 54).clamp(0, track) as usize) * max / track as usize).min(max);
        invalidate(self.hwnd);
    }
    fn wheel(&mut self, x: i32, y: i32, delta: i32) {
        let step = if delta > 0 { -3 } else { 3 };
        if x < 302 && y >= 209 && y < self.layout().path_bottom() {
            let page = ((self.layout().path_bottom() - 218) / 19).max(1) as usize;
            self.root_scroll = (self.root_scroll as i32 + step)
                .clamp(0, self.roots.len().saturating_sub(page) as i32)
                as usize;
        } else if x >= 320 {
            self.scroll = (self.scroll as i32 + step).max(0) as usize;
            self.clamp_scroll();
        }
        invalidate(self.hwnd);
    }
    fn key(&mut self, key: usize) -> Action {
        let ctrl = unsafe { GetKeyState(0x11) < 0 };
        let shift = unsafe { GetKeyState(0x10) < 0 };
        if ctrl && key == b'A' as usize {
            self.select_all();
            return Action::None;
        }
        if key == 0x1b {
            self.clear_selection();
            return Action::None;
        }
        if key == 9 {
            unsafe {
                SetFocus(self.edit);
            }
            return Action::None;
        }
        if self.visible.is_empty() {
            return Action::None;
        }
        if key == 0x20 && !self.scanning && self.selected < self.visible.len() {
            let row = &self.rows[self.visible[self.selected]];
            return Action::Favorite(
                Some(self.selected),
                !self.favorites.contains(&path_key(&row.path)),
            );
        }
        if self.selected == usize::MAX {
            self.select(0, false, false);
            return Action::None;
        }
        let next = match key {
            0x26 => self.selected.saturating_sub(1),
            0x28 => (self.selected + 1).min(self.visible.len() - 1),
            0x21 => self.selected.saturating_sub(self.layout().page()),
            0x22 => (self.selected + self.layout().page()).min(self.visible.len() - 1),
            0x24 => 0,
            0x23 => self.visible.len() - 1,
            _ => return Action::None,
        };
        if ctrl && !shift {
            self.selected = next;
        } else {
            self.select(next, false, shift);
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        if self.selected >= self.scroll + self.layout().page() {
            self.scroll = self.selected + 1 - self.layout().page();
        }
        invalidate(self.hwnd);
        Action::None
    }
    fn accept_folder(&mut self, action: Action, path: PathBuf) {
        match action {
            Action::Add => {
                if !self
                    .roots
                    .iter()
                    .any(|r| path_key(&r.path) == path_key(&path))
                {
                    self.roots.push(Root {
                        path,
                        kind: "VST",
                        enabled: true,
                    });
                    self.selected_root = self.roots.len() - 1;
                    self.root_scroll = self.selected_root.saturating_sub(
                        ((self.layout().path_bottom() - 218) / 19).max(1) as usize - 1,
                    );
                }
            }
            Action::FlFolder => {
                self.fl = path;
                self.roots.retain(|r| !r.kind.starts_with("FL"));
                let mut native = Vec::new();
                for (dir, kind) in [("Generators", "FL synth"), ("Effects", "FL effect")] {
                    let p = self.fl.join("Plugins/Fruity").join(dir);
                    if p.is_dir() {
                        native.push(Root {
                            path: p,
                            kind,
                            enabled: true,
                        });
                    }
                }
                native.append(&mut self.roots);
                self.roots = native;
                self.selected_root = 0;
                self.root_scroll = 0;
            }
            _ => return,
        }
        self.persist();
        self.start();
    }
    fn remove_root(&mut self) {
        if self.selected_root < self.roots.len() {
            self.roots.remove(self.selected_root);
            self.selected_root = self.selected_root.min(self.roots.len().saturating_sub(1));
            self.root_scroll = self.root_scroll.min(self.selected_root);
            self.persist();
            self.start();
        }
    }
    fn finish(&mut self) {
        let selected_paths: HashSet<_> = self
            .selected_rows
            .iter()
            .filter_map(|&i| self.rows.get(i))
            .map(|r| path_key(&r.path))
            .collect();
        let focused_path = self
            .visible
            .get(self.selected)
            .and_then(|&i| self.rows.get(i))
            .map(|r| path_key(&r.path));
        let old_scroll = self.scroll;
        if let Some(data) = self.receiver.take().and_then(|r| r.try_recv().ok()) {
            // A failed empty scan must not establish an empty baseline.
            if !data.rows.is_empty() || data.errors.is_empty() {
                let paths = data.rows.iter().map(|r| path_key(&r.path));
                let changed = if self.clear_on_scan {
                    self.discovery.observe(paths)
                } else {
                    self.discovery.refresh(paths)
                };
                if changed {
                    save("skin-discovery-v1.txt", &self.discovery.encode());
                }
            }
            self.rows = data.rows;
            self.errors = data.errors;
            self.cache = data.cache;
            self.database = data.database;
            self.favorites = data.favorites;
            self.db_error = data.db_error;
            save_cache(&self.cache);
        }
        self.scanning = false;
        self.clear_on_scan = false;
        self.last_scan = Some(Instant::now());
        self.filter();
        for (position, &index) in self.visible.iter().enumerate() {
            let key = path_key(&self.rows[index].path);
            if selected_paths.contains(&key) {
                self.selected_rows.insert(index);
            }
            if focused_path.as_ref() == Some(&key) {
                self.selected = position;
                self.anchor = Some(position);
            }
        }
        self.scroll = old_scroll;
        self.clamp_scroll();
        crate::bridge::set_ready(true);
    }
}

static mut EDIT_BRUSH: H = 0;
unsafe fn paint_window(h: H) {
    let mut ps: Paint = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    APP.with(|cell| {
        if let Ok(state) = cell.try_borrow() {
            if let Some(app) = state.as_ref() {
                let mut r = Rect::default();
                GetClientRect(h, &mut r);
                let mem = CreateCompatibleDC(dc);
                let bmp = CreateCompatibleBitmap(dc, r.right.max(1), r.bottom.max(1));
                let old = SelectObject(mem, bmp);
                app.paint(&Canvas {
                    dc: mem,
                    dpi: app.dpi,
                    font: app.font,
                    small_font: app.small_font,
                    title_font: app.title_font,
                });
                BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, 0x00cc0020);
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
            }
        }
    });
    EndPaint(h, &ps);
}
unsafe extern "system" fn wnd(h: H, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        0x0006 if wp & 0xffff != 0 => {
            APP.with(|c| {
                if let Ok(mut state) = c.try_borrow_mut() {
                    if let Some(a) = state.as_mut() {
                        a.refresh_if_stale();
                    }
                }
            });
            DefWindowProcW(h, msg, wp, lp)
        }
        FAVORITES_REFRESHED => {
            APP.with(|c| {
                if let Ok(mut state) = c.try_borrow_mut() {
                    if let Some(a) = state.as_mut() {
                        let data = a
                            .favorites_receiver
                            .as_ref()
                            .and_then(|r| r.try_recv().ok());
                        if let Some((root, db, stars, error)) = data {
                            a.favorites_receiver = None;
                            if root == a.db_root && !a.scanning {
                                a.database = db;
                                a.favorites = stars;
                                a.db_error = error;
                                invalidate(h);
                            }
                        }
                    }
                }
            });
            0
        }
        UNINSTALL_DONE => {
            let result = APP.with(|c| {
                let mut state = c.borrow_mut();
                let a = state.as_mut()?;
                let result = a.uninstall_receiver.take()?.try_recv().ok();
                a.start();
                result
            });
            if let Some(result) = result {
                message(h, "Plugin removal", &result, 0x40);
            }
            0
        }
        0x0010
            if APP.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|s| s.as_ref().map(|a| a.uninstall_receiver.is_some()))
                    .unwrap_or(false)
            }) =>
        {
            message(
                h,
                "Plugin removal",
                "Wait for the current uninstaller to finish.",
                0x40,
            );
            0
        }
        ACTIVATE_CATALOG => {
            activate_catalog(h);
            APP.with(|c| {
                if let Ok(mut state) = c.try_borrow_mut() {
                    if let Some(a) = state.as_mut() {
                        a.refresh_if_stale();
                    }
                }
            });
            0
        }
        CREATE => {
            let dpi = GetDpiForWindow(h).max(96);
            let font = make_font(dpi, 14);
            let edit = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                wide("").as_ptr(),
                0x40000000 | 0x10000000 | 0x00010000 | 0x0080,
                0,
                0,
                10,
                10,
                h,
                EDIT_ID,
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            SendMessageW(edit, 0x30, font as usize, 1);
            let fl_saved = load("skin-fl.txt");
            let fl = if demo_mode() {
                PathBuf::from(r"C:\Program Files\Image-Line\FL Studio 12")
            } else if !fl_saved.is_empty() && Path::new(&fl_saved).is_dir() {
                PathBuf::from(fl_saved)
            } else {
                find_fl()
            };
            let paths = load("skin-paths.txt");
            let launch_roots = command_roots().unwrap_or_default();
            let roots = if demo_mode() {
                [
                    (
                        r"C:\Program Files\Image-Line\FL Studio 12\Plugins\Fruity\Generators",
                        "FL synth",
                    ),
                    (
                        r"C:\Program Files\Image-Line\FL Studio 12\Plugins\Fruity\Effects",
                        "FL effect",
                    ),
                    (r"C:\Audio\VST3", "VST"),
                    (r"C:\Audio\VST2", "VST"),
                    (r"D:\Studio\Plugins", "VST"),
                ]
                .into_iter()
                .map(|(path, kind)| Root {
                    path: path.into(),
                    kind,
                    enabled: true,
                })
                .collect()
            } else if !launch_roots.is_empty() {
                launch_roots
            } else if paths.is_empty() {
                initial_roots(&fl)
            } else {
                paths
                    .lines()
                    .filter_map(|line| {
                        let mut parts = line.splitn(3, '\t');
                        let kind = match parts.next()? {
                            "FL synth" => "FL synth",
                            "FL effect" => "FL effect",
                            "VST" => "VST",
                            _ => return None,
                        };
                        let enabled = parts.next()? == "1";
                        let path = PathBuf::from(parts.next()?);
                        Some(Root {
                            path,
                            kind,
                            enabled,
                        })
                    })
                    .collect()
            };
            let saved = load("skin-options.txt");
            let mut options = [true, false, false, false, true, true, true, true];
            for (i, b) in saved.bytes().take(8).enumerate() {
                options[i] = b == b'1';
            }
            let mut favorites = HashSet::new();
            if demo_mode() {
                for row in demo_rows().iter().step_by(3) {
                    favorites.insert(path_key(&row.path));
                }
            }
            let (w, ht) = window_size(h, dpi);
            let app = App {
                hwnd: h,
                edit,
                font,
                small_font: make_font(dpi, 12),
                title_font: make_font(dpi, 16),
                dpi,
                w,
                h: ht,
                fl,
                roots,
                selected_root: 0,
                root_scroll: 0,
                rows: Vec::new(),
                visible: Vec::new(),
                selected: 0,
                selected_rows: HashSet::new(),
                anchor: None,
                scroll: 0,
                favorites,
                discovery: Discovery::decode(&load("skin-discovery-v1.txt")).unwrap_or_default(),
                db_root: if demo_mode() {
                    PathBuf::new()
                } else {
                    default_database()
                },
                database: None,
                db_error: None,
                options,
                probe_metadata: load("skin-settings-v1.txt").trim() != "probe=0",
                plugin_tab: false,
                query: String::new(),
                scanning: false,
                clear_on_scan: false,
                last_scan: None,
                errors: Vec::new(),
                cache: load_cache(),
                sort: 1,
                descending: false,
                dragging: false,
                receiver: None,
                favorites_receiver: None,
                uninstall_receiver: None,
            };
            place_edit(&app);
            let on = app.options[7];
            APP.with(|c| *c.borrow_mut() = Some(app));
            topmost(h, on);
            APP.with(|c| {
                if let Some(a) = c.borrow_mut().as_mut() {
                    a.start();
                }
            });
            0
        }
        NCCALCSIZE if wp != 0 => 0,
        GETMINMAX => {
            let dpi = GetDpiForWindow(h).max(96);
            if lp != 0 {
                let p = &mut *(lp as *mut MinMax);
                p.min = Point {
                    x: scale(800, dpi),
                    y: scale(560, dpi),
                };
            }
            0
        }
        NCHITTEST => {
            let mut p = coordinate(lp);
            ScreenToClient(h, &mut p);
            let dpi = GetDpiForWindow(h).max(96);
            let (w, ht) = window_size(h, dpi);
            let x = logical(p.x, dpi);
            let y = logical(p.y, dpi);
            if IsZoomed(h) == 0 {
                let edge = 5;
                if y < edge && x < edge {
                    return 13;
                }
                if y < edge && x >= w - edge {
                    return 14;
                }
                if y >= ht - edge && x < edge {
                    return 16;
                }
                if y >= ht - edge && x >= w - edge {
                    return 17;
                }
                if x < edge {
                    return 10;
                }
                if x >= w - edge {
                    return 11;
                }
                if y < edge {
                    return 12;
                }
                if y >= ht - edge {
                    return 15;
                }
            }
            if y < 30 && x < settings_start(w) {
                return 2;
            }
            1
        }
        PAINT => {
            paint_window(h);
            0
        }
        ERASE => 1,
        CTLEDIT => {
            SetTextColor(wp as H, rgb(LIGHT));
            SetBkColor(wp as H, rgb(PANEL));
            EDIT_BRUSH
        }
        SIZE => {
            APP.with(|c| {
                if let Ok(mut state) = c.try_borrow_mut() {
                    if let Some(a) = state.as_mut() {
                        (a.w, a.h) = window_size(h, a.dpi);
                        place_edit(a);
                        a.clamp_scroll();
                    }
                }
            });
            invalidate(h);
            0
        }
        DPI_CHANGED => {
            APP.with(|c| {
                if let Ok(mut state) = c.try_borrow_mut() {
                    if let Some(a) = state.as_mut() {
                        a.dpi = (wp as u32 & 0xffff).max(96);
                        let old = [a.font, a.small_font, a.title_font];
                        a.font = make_font(a.dpi, 14);
                        a.small_font = make_font(a.dpi, 12);
                        a.title_font = make_font(a.dpi, 16);
                        SendMessageW(a.edit, 0x30, a.font as usize, 1);
                        for font in old {
                            DeleteObject(font);
                        }
                    }
                }
            });
            if lp != 0 {
                let r = *(lp as *const Rect);
                SetWindowPos(
                    h,
                    0,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    0x14,
                );
            }
            invalidate(h);
            0
        }
        COMMAND => {
            if (wp & 0xffff) == EDIT_ID as usize && (wp >> 16) == 0x300 {
                APP.with(|c| {
                    if let Ok(mut state) = c.try_borrow_mut() {
                        if let Some(a) = state.as_mut() {
                            a.query = read_edit(a.edit);
                            a.filter();
                        }
                    }
                });
            }
            0
        }
        DOWN => {
            let action = APP.with(|c| {
                let Ok(mut state) = c.try_borrow_mut() else {
                    return Action::None;
                };
                let Some(a) = state.as_mut() else {
                    return Action::None;
                };
                let p = coordinate(lp);
                let x = logical(p.x, a.dpi);
                let y = logical(p.y, a.dpi);
                SetFocus(h);
                a.click(x, y)
            });
            match action {
                Action::Add | Action::FlFolder => {
                    if let Some(path) = choose(h) {
                        APP.with(|c| {
                            if let Some(a) = c.borrow_mut().as_mut() {
                                a.accept_folder(action, path)
                            }
                        });
                    }
                }
                Action::Close => {
                    SendMessageW(h, 0x10, 0, 0);
                }
                Action::Minimize => {
                    ShowWindow(h, 6);
                }
                Action::Maximize => {
                    ShowWindow(h, if IsZoomed(h) != 0 { 9 } else { 3 });
                }
                Action::Top(on) => topmost(h, on),
                Action::Favorite(index, star) => favorite_action(h, index, star),
                Action::DbFolder => database_folder(h),
                Action::Restore => restore_backup(h),
                Action::Uninstall => uninstall_action(h),
                Action::Settings => settings_menu(h),
                Action::RemoveDatabase => remove_database_action(h),
                Action::Errors => {
                    let details = APP.with(|c| {
                        c.borrow()
                            .as_ref()
                            .map(|a| a.errors.join("\n"))
                            .unwrap_or_default()
                    });
                    MessageBoxW(
                        h,
                        wide(&details).as_ptr(),
                        wide("Scan warnings").as_ptr(),
                        0x30,
                    );
                }
                Action::Remove => APP.with(|c| {
                    if let Some(a) = c.borrow_mut().as_mut() {
                        a.remove_root()
                    }
                }),
                Action::None => {}
            }
            invalidate(h);
            0
        }
        UP => {
            APP.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    if let Some(a) = s.as_mut() {
                        if a.dragging {
                            a.dragging = false;
                            ReleaseCapture();
                        }
                    }
                }
            });
            0
        }
        MOVE => {
            APP.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    if let Some(a) = s.as_mut() {
                        if a.dragging {
                            a.drag_scroll(logical(coordinate(lp).y, a.dpi));
                        }
                    }
                }
            });
            0
        }
        WHEEL => {
            let mut p = coordinate(lp);
            ScreenToClient(h, &mut p);
            let delta = ((wp >> 16) as u16 as i16) as i32;
            APP.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    if let Some(a) = s.as_mut() {
                        a.wheel(logical(p.x, a.dpi), logical(p.y, a.dpi), delta);
                    }
                }
            });
            0
        }
        KEY => {
            let action = APP.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    if let Some(a) = s.as_mut() {
                        return a.key(wp);
                    }
                }
                Action::None
            });
            if let Action::Favorite(index, star) = action {
                favorite_action(h, index, star);
            }
            0
        }
        SCANNED => {
            APP.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    if let Some(a) = s.as_mut() {
                        a.finish();
                    }
                }
            });
            0
        }
        DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

pub fn run() {
    unsafe {
        if let Err(message) = command_roots() {
            MessageBoxW(
                0,
                wide(&message).as_ptr(),
                wide("FL Rust Plugin Manager").as_ptr(),
                0x10,
            );
            return;
        }
        SetProcessDpiAwarenessContext(-4);
        let com = CoInitializeEx(std::ptr::null(), 2);
        let instance = GetModuleHandleW(std::ptr::null());
        EDIT_BRUSH = CreateSolidBrush(rgb(PANEL));
        let name = wide(if demo_mode() {
            "FlRustPluginManagerDemo"
        } else {
            "RustFlStyleCatalog"
        });
        let class = Class {
            style: 3,
            proc: Some(wnd),
            extra: 0,
            wnd_extra: 0,
            instance,
            icon: 0,
            cursor: LoadCursorW(0, 32512usize as *const u16),
            background: 0,
            menu: std::ptr::null(),
            name: name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let dpi = GetDpiForSystem().max(96);
        let h = CreateWindowExW(
            0x00040000,
            name.as_ptr(),
            wide("FL Rust Plugin Manager").as_ptr(),
            0x800f0000,
            -2147483648,
            -2147483648,
            scale(1068, dpi),
            scale(678, dpi),
            0,
            0,
            instance,
            std::ptr::null(),
        );
        if h != 0 {
            ShowWindow(h, 5);
            UpdateWindow(h);
            let mut msg: Message = std::mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        APP.with(|c| {
            if let Some(a) = c.borrow_mut().take() {
                for font in [a.font, a.small_font, a.title_font] {
                    DeleteObject(font);
                }
            }
        });
        DeleteObject(EDIT_BRUSH);
        if com >= 0 {
            CoUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "prints timings for a synthetic, isolated plugin folder"]
    fn measure_test_catalog_cache() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("catalog-bench-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut pe = vec![0u8; 2048];
        let put16 =
            |b: &mut [u8], at: usize, n: u16| b[at..at + 2].copy_from_slice(&n.to_le_bytes());
        let put32 =
            |b: &mut [u8], at: usize, n: u32| b[at..at + 4].copy_from_slice(&n.to_le_bytes());
        pe[0..2].copy_from_slice(b"MZ");
        put32(&mut pe, 0x3c, 0x80);
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        put16(&mut pe, 0x84, 0x8664);
        put16(&mut pe, 0x86, 1);
        put16(&mut pe, 0x94, 0xf0);
        put16(&mut pe, 0x98, 0x20b);
        put32(&mut pe, 0x98 + 112, 0x1000);
        let section = 0x98 + 0xf0;
        put32(&mut pe, section + 12, 0x1000);
        put32(&mut pe, section + 16, 0x600);
        put32(&mut pe, section + 20, 0x200);
        put32(&mut pe, 0x200 + 24, 1);
        put32(&mut pe, 0x200 + 32, 0x1040);
        put32(&mut pe, 0x240, 0x1080);
        pe[0x280..0x290].copy_from_slice(b"GetPluginFactory");
        for i in 0..128 {
            std::fs::write(dir.join(format!("Plugin{i:03}.vst3")), &pe).unwrap();
        }
        let roots = vec![Root {
            path: dir.clone(),
            kind: "VST3",
            enabled: true,
        }];
        let options = [true, false, false, false, true, true, false, true];
        let mut cache = HashMap::new();
        let mut expected = None;
        for run in 0..4 {
            let start = std::time::Instant::now();
            let data = scan_rows(roots.clone(), options, cache);
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(data.rows.len(), 128);
            assert!(data.rows.iter().all(|r| r.status == "export"));
            let paths: Vec<_> = data.rows.iter().map(|r| r.path.clone()).collect();
            if let Some(ref previous) = expected {
                assert_eq!(previous, &paths);
            } else {
                expected = Some(paths);
            }
            println!("run={} ms={elapsed:.2} rows={}", run + 1, data.rows.len());
            cache = decode_cache(&encode_cache(&data.cache));
        }
        for i in 0..128 {
            std::fs::remove_file(dir.join(format!("Plugin{i:03}.vst3"))).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn names_with_unicode_and_architecture_suffixes() {
        assert_eq!(clean_name("İnstrument_X64"), "İnstrument");
        assert_eq!(clean_name("Synth (32-bit)"), "Synth");
        assert_eq!(clean_name("Synth"), "Synth");
    }

    #[test]
    fn catalog_reports_invalid_files_and_missing_folders() {
        let dir = std::env::temp_dir().join(format!("catalog-skin-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("Alpha.vst3"), b"invalid").unwrap();
        std::fs::write(dir.join("Beta.dll"), b"invalid").unwrap();
        let roots = vec![
            Root {
                path: dir.clone(),
                kind: "VST",
                enabled: true,
            },
            Root {
                path: dir.join("missing"),
                kind: "VST",
                enabled: true,
            },
        ];
        let data = scan_rows(
            roots,
            [true, false, false, false, true, true, true, true],
            HashMap::new(),
        );
        assert_eq!(data.rows.len(), 2);
        assert!(data.rows.iter().all(|r| r.status == "error"));
        assert!(!data.errors.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cache_round_trips_and_rejects_bad_lines() {
        let mut cache = HashMap::new();
        let stamp = UNIX_EPOCH + Duration::new(1_700_000_000, 123);
        cache.insert(
            "c:/plugin.vst3|true|false".into(),
            (
                42,
                Some(stamp),
                Inspection {
                    bits: "32/64",
                    status: "export",
                },
            ),
        );
        let encoded = encode_cache(&cache);
        let decoded = decode_cache(&(encoded + "invalid\n"));
        let (size, modified, info) = decoded["c:/plugin.vst3|true|false"];
        assert_eq!(
            (size, modified, info.bits, info.status),
            (42, Some(stamp), "32/64", "export")
        );
        assert_eq!(decoded.len(), 1);
    }

    #[test]
    fn filters_32_bit_plugins_without_hiding_64_bit_bundles() {
        let dir = std::env::temp_dir().join(format!("catalog-bits-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let pe = |machine: u16| {
            let mut bytes = vec![0u8; 256];
            bytes[..2].copy_from_slice(b"MZ");
            bytes[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
            bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
            bytes[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
            bytes
        };
        std::fs::write(dir.join("Legacy.dll"), pe(0x14c)).unwrap();
        let bundle = dir.join("Dual.vst3");
        for (arch, machine) in [("x86-win", 0x14c), ("x86_64-win", 0x8664)] {
            let bin_dir = bundle.join("Contents").join(arch);
            std::fs::create_dir_all(&bin_dir).unwrap();
            std::fs::write(bin_dir.join("Dual.vst3"), pe(machine)).unwrap();
        }
        let roots = vec![Root {
            path: dir.clone(),
            kind: "VST",
            enabled: true,
        }];
        let mut options = [false; 8];
        options[4] = true;
        let hidden = scan_rows(roots.clone(), options, HashMap::new());
        assert_eq!(hidden.rows.len(), 1);
        assert_eq!(hidden.rows[0].bits, "32/64");
        options[5] = true;
        let visible = scan_rows(roots, options, hidden.cache);
        assert_eq!(visible.rows.len(), 2);
        assert!(visible.rows.iter().any(|row| row.bits == "32"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "measures the installed plugin folders on this machine"]
    fn measure_installed_catalog() {
        let roots = initial_roots(&find_fl());
        let options = [true, false, false, false, true, true, true, true];
        let mut cache = HashMap::new();
        let mut expected = None;
        for run in 0..4 {
            let start = std::time::Instant::now();
            let data = scan_rows(roots.clone(), options, std::mem::take(&mut cache));
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            let paths: Vec<_> = data.rows.iter().map(|r| r.path.clone()).collect();
            if let Some(ref previous) = expected {
                assert_eq!(previous, &paths);
            } else {
                expected = Some(paths);
            }
            println!(
                "run={} ms={:.1} rows={} warnings={}",
                run + 1,
                elapsed,
                data.rows.len(),
                data.errors.len()
            );
            // Exercise the same serialization used across application launches.
            cache = decode_cache(&encode_cache(&data.cache));
        }
    }

    #[test]
    #[ignore = "measures the saved catalog cache on this machine"]
    fn measure_saved_catalog() {
        let roots = initial_roots(&find_fl());
        let options = [true, false, false, false, true, true, true, true];
        let cache = load_cache();
        assert!(
            !cache.is_empty(),
            "Launch the catalog once to populate the cache"
        );
        let encoded = encode_cache(&cache);
        let mut expected = None;
        for run in 0..5 {
            let start = std::time::Instant::now();
            let data = scan_rows(roots.clone(), options, decode_cache(&encoded));
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            let paths: Vec<_> = data.rows.iter().map(|r| r.path.clone()).collect();
            if let Some(ref previous) = expected {
                assert_eq!(previous, &paths);
            } else {
                expected = Some(paths);
            }
            println!(
                "run={} ms={:.1} rows={} warnings={}",
                run + 1,
                elapsed,
                data.rows.len(),
                data.errors.len()
            );
        }
    }
}
