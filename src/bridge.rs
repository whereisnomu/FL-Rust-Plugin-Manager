use crate::bridge_rules::{
    is_fl_process, is_idle_layout, is_manager_title, is_native_manager_process,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = isize;
type EventProc = unsafe extern "system" fn(H, u32, H, i32, i32, u32, u32);
#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Default)]
struct Message {
    hwnd: H,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: Point,
    private: u32,
}

#[link(name = "user32")]
extern "system" {
    fn SetWinEventHook(
        min: u32,
        max: u32,
        module: H,
        callback: Option<EventProc>,
        process: u32,
        thread: u32,
        flags: u32,
    ) -> H;
    fn UnhookWinEvent(hook: H) -> i32;
    fn EnumWindows(
        callback: Option<unsafe extern "system" fn(H, isize) -> i32>,
        data: isize,
    ) -> i32;
    fn EnumChildWindows(
        window: H,
        callback: Option<unsafe extern "system" fn(H, isize) -> i32>,
        data: isize,
    ) -> i32;
    fn IsWindow(window: H) -> i32;
    fn IsWindowVisible(window: H) -> i32;
    fn IsWindowEnabled(window: H) -> i32;
    fn GetWindowThreadProcessId(window: H, process: *mut u32) -> u32;
    fn GetWindowTextW(window: H, text: *mut u16, count: i32) -> i32;
    fn GetClassNameW(window: H, text: *mut u16, count: i32) -> i32;
    fn GetAncestor(window: H, flags: u32) -> H;
    fn GetLastActivePopup(window: H) -> H;
    fn FindWindowW(class: *const u16, title: *const u16) -> H;
    fn PostMessageW(window: H, message: u32, wparam: usize, lparam: isize) -> i32;
    fn SetTimer(window: H, id: usize, interval: u32, callback: *const c_void) -> usize;
    fn KillTimer(window: H, id: usize) -> i32;
    fn GetMessageW(message: *mut Message, window: H, min: u32, max: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attributes: *const c_void, owner: i32, name: *const u16) -> H;
    fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> H;
    fn CreateEventW(attributes: *const c_void, manual: i32, initial: i32, name: *const u16) -> H;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> H;
    fn SetEvent(event: H) -> i32;
    fn ResetEvent(event: H) -> i32;
    fn WaitForSingleObject(handle: H, milliseconds: u32) -> u32;
    fn CloseHandle(handle: H) -> i32;
    fn GetLastError() -> u32;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> H;
    fn QueryFullProcessImageNameW(process: H, flags: u32, name: *mut u16, size: *mut u32) -> i32;
}
const BRIDGE: &str = "Local\\PatchRadarFL.Bridge.v1";
const STOP: &str = "Local\\PatchRadarFL.Stop.v1";
const CATALOG: &str = "Local\\FlRustPluginManager.Catalog.v1";
const READY: &str = "Local\\FlRustPluginManager.Ready.v1";
const CLASS: &str = "RustFlStyleCatalog";
const ACTIVATE_CATALOG: u32 = 0x8003;
const SHOW: u32 = 0x8002;
const TIMER: u32 = 0x113;

thread_local! {
    static OBSERVE: RefCell<bool> = const { RefCell::new(false) };
    static PENDING: RefCell<Vec<Pending>> = const { RefCell::new(Vec::new()) };
}
struct Pending {
    window: H,
    path: PathBuf,
    start: Instant,
    launched: bool,
    closing: bool,
    idle_since: Option<Instant>,
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub(crate) fn log(s: &str) {
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        let dir = Path::new(&base).join("RustPluginCatalog");
        if std::fs::create_dir_all(&dir).is_ok() {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("bridge.log"))
            {
                let _ = writeln!(f, "{:?} {s}", std::time::SystemTime::now());
            }
        }
    }
}
unsafe fn process_path(window: H) -> Option<PathBuf> {
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    if pid == 0 {
        return None;
    }
    let process = OpenProcess(0x1000, 0, pid);
    if process == 0 {
        return None;
    }
    let mut buf = [0u16; 32768];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(process);
    (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}
unsafe fn title(window: H, class: bool) -> String {
    let mut buf = [0u16; 512];
    let n = if class {
        GetClassNameW(window, buf.as_mut_ptr(), 512)
    } else {
        GetWindowTextW(window, buf.as_mut_ptr(), 512)
    };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
fn same_path(a: &Path, b: &Path) -> bool {
    fl_plugin_manager_rust::plugin_database::plain_path(a)
        && fl_plugin_manager_rust::plugin_database::plain_path(b)
        && fl_plugin_manager_rust::path_key(a) == fl_plugin_manager_rust::path_key(b)
}
pub struct CatalogGuard {
    mutex: H,
    ready: H,
}
impl Drop for CatalogGuard {
    fn drop(&mut self) {
        unsafe {
            ResetEvent(self.ready);
            CloseHandle(self.ready);
            CloseHandle(self.mutex);
        }
    }
}
pub fn catalog_guard() -> Option<CatalogGuard> {
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, wide(CATALOG).as_ptr());
        if mutex == 0 {
            return None;
        }
        if GetLastError() == 183 {
            CloseHandle(mutex);
            activate_catalog();
            return None;
        }
        let ready = CreateEventW(std::ptr::null(), 1, 0, wide(READY).as_ptr());
        if ready == 0 {
            CloseHandle(mutex);
            return None;
        }
        ResetEvent(ready);
        Some(CatalogGuard { mutex, ready })
    }
}
pub fn set_ready(ready: bool) {
    if crate::skin::demo_mode() {
        return;
    }
    unsafe {
        let event = OpenEventW(2, 0, wide(READY).as_ptr());
        if event != 0 {
            if ready {
                SetEvent(event);
            } else {
                ResetEvent(event);
            }
            CloseHandle(event);
        }
    }
}
unsafe fn catalog_window() -> H {
    let window = FindWindowW(wide(CLASS).as_ptr(), std::ptr::null());
    if window != 0
        && process_path(window)
            .zip(std::env::current_exe().ok())
            .is_some_and(|(a, b)| same_path(&a, &b))
    {
        window
    } else {
        0
    }
}
unsafe fn activate_catalog() -> bool {
    let window = catalog_window();
    if window == 0 {
        return false;
    }
    PostMessageW(window, ACTIVATE_CATALOG, 0, 0) != 0
}
unsafe fn open_catalog() -> bool {
    activate_catalog()
        || std::env::current_exe()
            .and_then(|path| std::process::Command::new(path).spawn())
            .is_ok()
}
unsafe extern "system" fn fl_for_install(window: H, data: isize) -> i32 {
    let (root, found) = &mut *(data as *mut (PathBuf, bool));
    if IsWindowVisible(window) != 0
        && process_path(window)
            .is_some_and(|p| is_fl_process(&p) && p.parent().is_some_and(|d| same_path(d, root)))
    {
        *found = true;
        return 0;
    }
    1
}
unsafe fn fl_open_for(manager: &Path) -> bool {
    let Some(root) = manager.ancestors().nth(4) else {
        return false;
    };
    let mut result = (root.to_owned(), false);
    EnumWindows(Some(fl_for_install), &mut result as *mut _ as isize);
    result.1
}
#[derive(Default)]
struct IdleControls {
    find: bool,
    options: bool,
    grid: bool,
    busy: bool,
}
unsafe extern "system" fn idle_button(window: H, data: isize) -> i32 {
    let state = &mut *(data as *mut IdleControls);
    if IsWindowVisible(window) == 0 {
        return 1;
    }
    let class = title(window, true).to_ascii_lowercase();
    let caption = title(window, false).trim().to_ascii_lowercase();
    if matches!(class.as_str(), "msctls_progress32" | "tprogressbar")
        || caption.contains("scanning")
        || caption.contains("stop scan")
        || caption.contains("cancel scan")
    {
        state.busy = true;
    }
    if IsWindowEnabled(window) != 0
        && caption == "find installed plugins"
        && matches!(class.as_str(), "button" | "tbutton" | "tbitbtn")
    {
        state.find = true;
    }
    if IsWindowEnabled(window) != 0 {
        state.options |= class == "tvectorpanel" && caption == "scan options";
        state.grid |= class == "tquickstringgrid";
    }
    1
}
unsafe fn safe_to_close(window: H, expected: &Path) -> bool {
    if IsWindow(window) == 0
        || IsWindowVisible(window) == 0
        || IsWindowEnabled(window) == 0
        || GetAncestor(window, 2) != window
        || GetLastActivePopup(window) != window
        || !process_path(window)
            .is_some_and(|p| same_path(&p, expected) && is_native_manager_process(&p))
        || !is_manager_title(&title(window, false))
        || !fl_open_for(expected)
    {
        return false;
    }
    let mut state = IdleControls::default();
    EnumChildWindows(window, Some(idle_button), &mut state as *mut _ as isize);
    is_idle_layout(
        &title(window, true),
        state.find,
        state.options,
        state.grid,
        state.busy,
    )
}
unsafe extern "system" fn on_event(
    _: H,
    event: u32,
    window: H,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if event != SHOW || window == 0 || object != 0 || child != 0 || GetAncestor(window, 2) != window
    {
        return;
    }
    let Some(path) = process_path(window) else {
        return;
    };
    if !is_native_manager_process(&path) || !is_manager_title(&title(window, false)) {
        return;
    }
    if OBSERVE.with(|v| *v.borrow()) {
        log(&format!("Manager observed: {}", path.display()));
        return;
    }
    if !fl_open_for(&path) {
        return;
    }
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        if !p.iter().any(|entry| entry.window == window) {
            p.push(Pending {
                window,
                path,
                start: Instant::now(),
                launched: false,
                closing: false,
                idle_since: None,
            });
        }
    });
}
unsafe fn process_pending() {
    let event = OpenEventW(0x100000, 0, wide(READY).as_ptr());
    let ready = event != 0 && WaitForSingleObject(event, 0) == 0 && catalog_window() != 0;
    if event != 0 {
        CloseHandle(event);
    }
    PENDING.with(|p| {
        p.borrow_mut().retain_mut(|entry| {
            if entry.start.elapsed() > Duration::from_secs(8) {
                log("Replacement timed out; native window left open");
                return false;
            }
            if entry.closing {
                if IsWindow(entry.window) == 0 || IsWindowVisible(entry.window) == 0 {
                    let catalog = catalog_window();
                    if catalog != 0 {
                        PostMessageW(catalog, ACTIVATE_CATALOG, 0, 0);
                    }
                    return false;
                }
                return true;
            }
            if !entry.launched {
                entry.launched = open_catalog();
                if !entry.launched {
                    log("Could not launch catalog");
                    return false;
                }
                return true;
            }
            if !ready || !safe_to_close(entry.window, &entry.path) {
                entry.idle_since = None;
                return true;
            }
            let idle_since = entry.idle_since.get_or_insert_with(Instant::now);
            if idle_since.elapsed() < Duration::from_millis(500) {
                return true;
            }
            if safe_to_close(entry.window, &entry.path)
                && PostMessageW(entry.window, 0x10, 0, 0) != 0
            {
                log("Requested normal close after catalog became ready");
                entry.closing = true;
                return true;
            } else {
                log("Native window changed; left open");
            }
            false
        })
    });
}
unsafe fn run(observe: bool) {
    OBSERVE.with(|v| *v.borrow_mut() = observe);
    let mutex = CreateMutexW(std::ptr::null(), 0, wide(BRIDGE).as_ptr());
    if mutex == 0 {
        return;
    }
    if GetLastError() == 183 {
        CloseHandle(mutex);
        return;
    }
    let stop = CreateEventW(std::ptr::null(), 1, 0, wide(STOP).as_ptr());
    if stop == 0 {
        CloseHandle(mutex);
        return;
    }
    let hook = SetWinEventHook(SHOW, SHOW, 0, Some(on_event), 0, 0, 2);
    let timer = SetTimer(0, 0, 250, std::ptr::null());
    if hook != 0 && timer != 0 {
        log(if observe {
            "Observer started"
        } else {
            "Bridge started"
        });
        let mut msg = Message::default();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if msg.message == TIMER {
                if WaitForSingleObject(stop, 0) == 0 {
                    break;
                }
                process_pending();
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    } else {
        log("Cannot install bridge hook or timer");
    }
    if timer != 0 {
        KillTimer(0, timer);
    }
    if hook != 0 {
        UnhookWinEvent(hook);
    }
    CloseHandle(stop);
    CloseHandle(mutex);
    PENDING.with(|p| p.borrow_mut().clear());
}
pub fn handle_args() -> bool {
    let Some(arg) = std::env::args_os().nth(1) else {
        return false;
    };
    unsafe {
        if arg == "--bridge" || arg == "--bridge-observe" {
            run(arg == "--bridge-observe");
        } else if arg == "--stop-bridge" {
            let event = OpenEventW(2, 0, wide(STOP).as_ptr());
            if event != 0 {
                SetEvent(event);
                CloseHandle(event);
            }
        } else if arg == "--bridge-status" {
            let mutex = OpenMutexW(0x100000, 0, wide(BRIDGE).as_ptr());
            if mutex != 0 {
                CloseHandle(mutex);
            }
            std::process::exit(if mutex != 0 { 0 } else { 1 });
        } else {
            return false;
        }
    }
    true
}
