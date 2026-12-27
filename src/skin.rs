use crate::plugin_info::{binary_path, inspect, Inspection};
use fl_plugin_manager_rust::{
    canonical_root, default_roots, discover_fl_installations, path_key, scan, search_key, Format,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type H = isize;
type Proc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;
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
    fn UpdateWindow(h: H) -> i32;
    fn GetMessageW(m: *mut Message, h: H, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const Message) -> i32;
    fn DispatchMessageW(m: *const Message) -> isize;
    fn PostQuitMessage(n: i32);
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn GetClientRect(h: H, r: *mut Rect) -> i32;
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
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(s: *const u16) -> H;
}
#[link(name = "shell32")]
extern "system" {
    fn SHBrowseForFolderW(b: *mut Browse) -> *mut c_void;
    fn SHGetPathFromIDListEx(id: *const c_void, path: *mut u16, size: u32, flags: u32) -> i32;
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
const DPI_CHANGED: u32 = 0x2e0;
const BG: u32 = 0x00515a5e;
const PANEL: u32 = 0x003b4549;
const TAB: u32 = 0x00343e42;
const EDGE: u32 = 0x002a3438;
const LIGHT: u32 = 0x00d6d9d9;
const MUTED: u32 = 0x00a4afb3;
const ROW: u32 = 0x00313c40;
const ROW2: u32 = 0x002f393d;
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
    vendor: &'static str,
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
        vendor: "Demo Audio",
        status: "export",
    })
    .collect()
}
type Cache = HashMap<String, (u64, Option<SystemTime>, Inspection)>;
struct ScanData {
    rows: Vec<Row>,
    errors: Vec<String>,
    cache: Cache,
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
    scroll: usize,
    favorites: HashSet<String>,
    options: [bool; 8],
    plugin_tab: bool,
    query: String,
    scanning: bool,
    errors: Vec<String>,
    cache: Cache,
    sort: usize,
    descending: bool,
    dragging: bool,
    receiver: Option<Receiver<ScanData>>,
}
thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

fn config() -> Option<PathBuf> {
    if demo_mode() {
        return None;
    }
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("RustPluginCatalog"))
}
fn demo_mode() -> bool {
    std::env::args_os().any(|arg| arg == "--demo")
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
    decode_cache(&load("skin-cache-v1.tsv"))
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
    let temp = dir.join(format!("skin-cache-v1-{}.tmp", std::process::id()));
    if std::fs::write(&temp, encode_cache(cache)).is_ok()
        && std::fs::rename(&temp, dir.join("skin-cache-v1.tsv")).is_err()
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
                "FL Rust Plugin Manager\nUsage: plugin-catalog.exe [--demo | --root FOLDER ...]"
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
        let meta = std::fs::metadata(binary_path(&c.path)).ok();
        let stamp = (
            meta.as_ref().map_or(0, |m| m.len()),
            meta.and_then(|m| m.modified().ok()),
        );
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
            vendor: if native.is_some() { "Image-Line" } else { "?" },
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
    if options[4] || options[5] {
        let mut merged: Vec<Row> = Vec::new();
        for row in rows {
            let match_at = merged.iter().position(|old| {
                old.name.eq_ignore_ascii_case(&row.name)
                    && old.format != "FL"
                    && row.format != "FL"
                    && ((options[4] && old.format != row.format && old.bits == row.bits)
                        || (options[5] && old.format == row.format && old.bits != row.bits))
            });
            if let Some(i) = match_at {
                if (row.format == "VST3", row.bits == "64")
                    > (merged[i].format == "VST3", merged[i].bits == "64")
                {
                    merged[i] = row;
                }
            } else {
                merged.push(row);
            }
        }
        rows = merged;
    }
    ScanData {
        rows,
        errors: result.errors,
        cache,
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
        rect(320, 35, self.w - 10, self.h - 45)
    }
    fn body(&self) -> Rect {
        rect(320, 54, self.w - 23, self.h - 45)
    }
    fn page(&self) -> usize {
        ((self.h - 99) / 19).max(1) as usize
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
        self.visible.sort_by(|&a, &b| {
            let value = |r: &Row| -> String {
                match col {
                    0 => self.favorites.contains(&path_key(&r.path)).to_string(),
                    2 => r.status.into(),
                    3 => r.format.into(),
                    4 => r.bits.into(),
                    5 => r.kind.into(),
                    6 => r.vendor.into(),
                    7 => r.path.to_string_lossy().to_lowercase(),
                    _ => r.name.to_lowercase(),
                }
            };
            let order = value(&self.rows[a]).cmp(&value(&self.rows[b]));
            if self.descending {
                order.reverse()
            } else {
                order
            }
        });
        self.selected = usize::MAX;
        self.scroll = 0;
        invalidate(self.hwnd);
    }
    fn start(&mut self) {
        if demo_mode() {
            self.rows = demo_rows();
            self.filter();
            return;
        }
        if self.scanning {
            return;
        }
        self.scanning = true;
        let roots = self.roots.clone();
        let options = self.options;
        let hwnd = self.hwnd;
        let cache = std::mem::take(&mut self.cache);
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        std::thread::spawn(move || {
            let data = std::panic::catch_unwind(|| scan_rows(roots, options, cache))
                .unwrap_or_else(|_| ScanData {
                    rows: Vec::new(),
                    errors: vec!["The scan failed unexpectedly. Please try again.".into()],
                    cache: HashMap::new(),
                });
            let _ = tx.send(data);
            unsafe {
                PostMessageW(hwnd, SCANNED, 0, 0);
            }
        });
        invalidate(self.hwnd);
    }
    fn toggle_favorite(&mut self, index: usize) {
        if let Some(row) = self.visible.get(index).and_then(|i| self.rows.get(*i)) {
            let key = path_key(&row.path);
            if !self.favorites.remove(&key) {
                self.favorites.insert(key);
            }
            let mut values: Vec<_> = self.favorites.iter().cloned().collect();
            values.sort();
            save("favorites.txt", &values.join("\n"));
            invalidate(self.hwnd);
        }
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
        for (i, s) in ["–", "□", "×"].iter().enumerate() {
            let x = w - 54 + i as i32 * 18;
            c.text(rect(x, 0, x + 18, 29), s, LIGHT, 1);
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
                    row.vendor,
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
                    "Click the star to mark a favorite",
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
            c.fit(rect(58, 185, 164, 203), "Plugin search paths", LIGHT, 0);
            c.folder(14, 190, 1);
            c.folder(35, 190, -1);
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
                "Combine VST and VST3 versions of a plugin",
                "Combine 32 and 64 bit versions of a plugin",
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
            let y = 54 + line as i32 * 19;
            c.fill(
                rect(320, y, w - 23, y + 19),
                if self.scroll + line == self.selected {
                    0x00534432
                } else if line % 2 == 0 {
                    ROW
                } else {
                    ROW2
                },
            );
            let fav = self.favorites.contains(&path_key(&row.path));
            let filename = row.path.file_name().unwrap_or_default().to_string_lossy();
            let values = [
                if fav { "★" } else { "☆" },
                row.name.as_str(),
                row.status,
                row.format,
                row.bits,
                row.kind,
                row.vendor,
                &filename,
            ];
            for (i, value) in values.iter().enumerate() {
                c.text(
                    rect(cols[i] + 4, y, cols[i + 1] - 2, y + 19),
                    value,
                    if i == 0 && !fav { 0x00616b6f } else { LIGHT },
                    0,
                );
            }
        }
        c.fill(rect(w - 23, 35, w - 10, h - 45), HEAD);
        c.text(rect(w - 23, 35, w - 10, 52), "⌃", MUTED, 1);
        c.text(rect(w - 23, h - 63, w - 10, h - 45), "⌄", MUTED, 1);
        let track = (h - 119).max(1);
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
        c.text(rect(320, h - 39, 600, h - 12), &status, LIGHT, 0);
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
}
impl App {
    fn click(&mut self, x: i32, y: i32) -> Action {
        if y < 30 && x >= self.w - 54 {
            return match (x - (self.w - 54)) / 18 {
                0 => Action::Minimize,
                1 => Action::Maximize,
                _ => Action::Close,
            };
        }
        if inside(rect(12, 35, 302, 64), x, y) {
            self.start();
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
        } else if !self.plugin_tab && inside(rect(18, 142, 55, 174), x, y) && !self.scanning {
            return Action::FlFolder;
        } else if !self.plugin_tab && inside(rect(12, 185, 61, 208), x, y) && !self.scanning {
            return if x < 35 { Action::Add } else { Action::Remove };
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
        } else if !self.errors.is_empty() && inside(rect(320, self.h - 39, 650, self.h - 10), x, y)
        {
            return Action::Errors;
        } else if inside(self.layout().body(), x, y) {
            let i = self.scroll + ((y - 54) / 19) as usize;
            if i < self.visible.len() {
                self.selected = i;
                if x < 345 {
                    self.toggle_favorite(i);
                }
            }
        } else if inside(rect(self.w - 23, 35, self.w - 10, self.h - 45), x, y) {
            let max = self.visible.len().saturating_sub(self.layout().page());
            if y < 54 {
                self.scroll = self.scroll.saturating_sub(1);
            } else if y >= self.h - 63 {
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
        let track = (self.h - 119).max(1);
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
    fn key(&mut self, key: usize) {
        if key == 9 {
            unsafe {
                SetFocus(self.edit);
            }
            return;
        }
        if self.visible.is_empty() {
            return;
        }
        if self.selected == usize::MAX {
            self.selected = 0;
            invalidate(self.hwnd);
            return;
        }
        match key {
            0x26 => self.selected = self.selected.saturating_sub(1),
            0x28 => self.selected = (self.selected + 1).min(self.visible.len() - 1),
            0x21 => self.selected = self.selected.saturating_sub(self.layout().page()),
            0x22 => {
                self.selected = (self.selected + self.layout().page()).min(self.visible.len() - 1)
            }
            0x24 => self.selected = 0,
            0x23 => self.selected = self.visible.len() - 1,
            0x20 => self.toggle_favorite(self.selected),
            _ => return,
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        if self.selected >= self.scroll + self.layout().page() {
            self.scroll = self.selected + 1 - self.layout().page();
        }
        invalidate(self.hwnd);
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
        if let Some(data) = self.receiver.take().and_then(|r| r.try_recv().ok()) {
            self.rows = data.rows;
            self.errors = data.errors;
            self.cache = data.cache;
            save_cache(&self.cache);
        }
        self.scanning = false;
        self.filter();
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
            let mut favorites: HashSet<String> = load("favorites.txt")
                .lines()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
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
                scroll: 0,
                favorites,
                options,
                plugin_tab: false,
                query: String::new(),
                scanning: false,
                errors: Vec::new(),
                cache: load_cache(),
                sort: 1,
                descending: false,
                dragging: false,
                receiver: None,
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
            if y < 30 && x < w - 54 {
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
            APP.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    if let Some(a) = s.as_mut() {
                        a.key(wp);
                    }
                }
            });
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
        let name = wide("RustFlStyleCatalog");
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
                    bits: "64",
                    status: "export",
                },
            ),
        );
        let encoded = encode_cache(&cache);
        let decoded = decode_cache(&(encoded + "invalid\n"));
        let (size, modified, info) = decoded["c:/plugin.vst3|true|false"];
        assert_eq!(
            (size, modified, info.bits, info.status),
            (42, Some(stamp), "64", "export")
        );
        assert_eq!(decoded.len(), 1);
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
