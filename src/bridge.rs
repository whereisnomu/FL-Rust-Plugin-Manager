use crate::bridge_rules::{
    hotkey_enabled, is_fl_process, is_manager_title, is_native_manager_process,
    is_scan_close_prompt, should_replace_manager, CTRL_ALT_P,
};
use std::cell::Cell;
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Handle = isize;
type EventProc = unsafe extern "system" fn(Handle, u32, Handle, i32, i32, u32, u32);

#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Default)]
struct Message {
    hwnd: Handle,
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
        module: Handle,
        callback: Option<EventProc>,
        process: u32,
        thread: u32,
        flags: u32,
    ) -> Handle;
    fn UnhookWinEvent(hook: Handle) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn EnumWindows(
        callback: Option<unsafe extern "system" fn(Handle, isize) -> i32>,
        data: isize,
    ) -> i32;
    fn IsWindowVisible(window: Handle) -> i32;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn GetWindowTextW(window: Handle, text: *mut u16, count: i32) -> i32;
    fn GetClassNameW(window: Handle, text: *mut u16, count: i32) -> i32;
    fn GetAncestor(window: Handle, flags: u32) -> Handle;
    fn GetWindow(window: Handle, command: u32) -> Handle;
    fn IsWindow(window: Handle) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
    fn IsIconic(window: Handle) -> i32;
    fn ShowWindow(window: Handle, command: i32) -> i32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    fn RegisterHotKey(window: Handle, id: i32, modifiers: u32, key: u32) -> i32;
    fn UnregisterHotKey(window: Handle, id: i32) -> i32;
    fn SetTimer(window: Handle, id: usize, interval: u32, callback: *const c_void) -> usize;
    fn KillTimer(window: Handle, id: usize) -> i32;
    fn GetMessageW(message: *mut Message, window: Handle, min: u32, max: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attributes: *const c_void, owner: i32, name: *const u16) -> Handle;
    fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn CreateEventW(
        attributes: *const c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> Handle;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn SetEvent(event: Handle) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetLastError() -> u32;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn QueryFullProcessImageNameW(
        process: Handle,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
}

const MUTEX_NAME: &str = "Local\\PatchRadarFL.Bridge.v1";
const STOP_NAME: &str = "Local\\PatchRadarFL.Stop.v1";
const FOREGROUND: u32 = 3;
const OBJECT_SHOW: u32 = 0x8002;
const HOTKEY: u32 = 0x312;
const TIMER: u32 = 0x113;
const HOTKEY_ID: i32 = 0x5052;

thread_local! {
    static OBSERVE: Cell<bool> = const { Cell::new(false) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static PENDING_CLOSE: Cell<Option<(Handle, Instant)>> = const { Cell::new(None) };
    static RETRY_CLOSE: Cell<Option<(Handle, Instant)>> = const { Cell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn log(message: &str) {
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        let directory = Path::new(&base).join("RustPluginCatalog");
        if std::fs::create_dir_all(&directory).is_ok() {
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(directory.join("bridge.log"))
            {
                let _ = writeln!(file, "{:?} {message}", std::time::SystemTime::now());
            }
        }
    }
}

unsafe fn process_path(window: Handle) -> Option<PathBuf> {
    if window == 0 {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    if pid == 0 {
        return None;
    }
    let process = OpenProcess(0x1000, 0, pid);
    if process == 0 {
        return None;
    }
    let mut buffer = [0u16; 32768];
    let mut length = buffer.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length);
    CloseHandle(process);
    (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
}

unsafe fn is_fl_window(window: Handle) -> bool {
    process_path(window).is_some_and(|path| is_fl_process(&path))
}

unsafe extern "system" fn find_fl_window(window: Handle, found: isize) -> i32 {
    if IsWindowVisible(window) != 0 && is_fl_window(window) {
        *(found as *mut bool) = true;
        0
    } else {
        1
    }
}

unsafe fn fl_is_open() -> bool {
    let mut found = false;
    EnumWindows(Some(find_fl_window), &mut found as *mut bool as isize);
    found
}

unsafe fn window_text(window: Handle, class: bool) -> String {
    let mut buffer = [0u16; 512];
    let count = if class {
        GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32)
    } else {
        GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32)
    };
    String::from_utf16_lossy(&buffer[..count.max(0) as usize])
}

unsafe fn update_hotkey(window: Handle) {
    if OBSERVE.with(Cell::get) {
        return;
    }
    let should_register = hotkey_enabled(false, process_path(window).as_deref());
    let registered = REGISTERED.with(Cell::get);
    if should_register && !registered {
        // Ctrl+Alt+P, with repeat suppressed.
        if RegisterHotKey(0, HOTKEY_ID, CTRL_ALT_P.0, CTRL_ALT_P.1) != 0 {
            REGISTERED.with(|v| v.set(true));
        } else {
            log(&format!("Hotkey registration failed: {}", GetLastError()));
        }
    } else if !should_register && registered {
        UnregisterHotKey(0, HOTKEY_ID);
        REGISTERED.with(|v| v.set(false));
    }
}

unsafe fn open_catalog() -> bool {
    let existing = FindWindowW(wide("RustFlStyleCatalog").as_ptr(), std::ptr::null());
    if existing != 0 {
        ShowWindow(existing, if IsIconic(existing) != 0 { 9 } else { 5 });
        SetForegroundWindow(existing);
        return true;
    }
    std::env::current_exe()
        .and_then(|path| std::process::Command::new(path).spawn())
        .is_ok()
}

unsafe extern "system" fn on_event(
    _hook: Handle,
    event: u32,
    window: Handle,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == FOREGROUND {
        update_hotkey(window);
        return;
    }
    if event != OBJECT_SHOW
        || window == 0
        || object != 0
        || child != 0
        || GetAncestor(window, 2) != window
    {
        return;
    }
    let Some(path) = process_path(window) else {
        return;
    };
    let native_manager = is_native_manager_process(&path);
    if !native_manager && !is_fl_process(&path) {
        return;
    }
    let title = window_text(window, false);
    let class = window_text(window, true);
    if native_manager && !OBSERVE.with(Cell::get) {
        if let Some((owner, since)) = PENDING_CLOSE.with(Cell::get) {
            if since.elapsed() > Duration::from_secs(10) {
                PENDING_CLOSE.with(|v| v.set(None));
            } else if is_scan_close_prompt(&title, &class) {
                // Confirm only the scan prompt owned by the window we asked to close.
                if GetWindow(window, 4) == owner {
                    if PostMessageW(window, 0x111, 6, 0) != 0 {
                        PENDING_CLOSE.with(|v| v.set(None));
                        RETRY_CLOSE.with(|v| v.set(Some((owner, Instant::now()))));
                        log("Confirmed startup scan cancellation for requested close");
                    }
                } else {
                    log("Scan confirmation has a different owner; leaving it open");
                }
                return;
            }
        }
    }
    if OBSERVE.with(Cell::get) {
        log(&format!(
            "FL window shown: title={title:?}, class={class:?}"
        ));
    } else if should_replace_manager(&path, &title, || fl_is_open()) {
        // Let FL create its own window, then request its normal close.
        // Keep it open if launching the replacement fails.
        if open_catalog() {
            PENDING_CLOSE.with(|v| v.set(Some((window, Instant::now()))));
            if PostMessageW(window, 0x10, 0, 0) != 0 {
                log("Opened catalog and requested FL Plugin Manager close");
            } else {
                PENDING_CLOSE.with(|v| v.set(None));
                log("Could not request FL Plugin Manager close");
            }
        } else {
            log("Could not launch catalog; leaving FL window open");
        }
    }
}

unsafe fn run(observe: bool) {
    OBSERVE.with(|v| v.set(observe));
    let mutex = CreateMutexW(std::ptr::null(), 0, wide(MUTEX_NAME).as_ptr());
    if mutex == 0 {
        log("Cannot create bridge mutex");
        return;
    }
    if GetLastError() == 183 {
        CloseHandle(mutex);
        return;
    }
    let stop = CreateEventW(std::ptr::null(), 1, 0, wide(STOP_NAME).as_ptr());
    if stop == 0 {
        CloseHandle(mutex);
        log("Cannot create bridge stop event");
        return;
    }
    let foreground_hook = SetWinEventHook(FOREGROUND, FOREGROUND, 0, Some(on_event), 0, 0, 0);
    let show_hook = SetWinEventHook(OBJECT_SHOW, OBJECT_SHOW, 0, Some(on_event), 0, 0, 2);
    let timer = SetTimer(0, 0, 500, std::ptr::null());
    if foreground_hook != 0 && show_hook != 0 && timer != 0 {
        log(if observe {
            "Observer started"
        } else {
            "Bridge started"
        });
        update_hotkey(GetForegroundWindow());
        let mut message = Message::default();
        while GetMessageW(&mut message, 0, 0, 0) > 0 {
            if message.message == TIMER {
                if WaitForSingleObject(stop, 0) == 0 {
                    break;
                }
                if let Some((window, since)) = RETRY_CLOSE.with(Cell::get) {
                    if since.elapsed() >= Duration::from_millis(750) {
                        RETRY_CLOSE.with(|v| v.set(None));
                        if IsWindow(window) != 0
                            && process_path(window).is_some_and(|p| is_native_manager_process(&p))
                            && is_manager_title(&window_text(window, false))
                        {
                            PostMessageW(window, 0x10, 0, 0);
                            log("Retried normal close after startup scan cancellation");
                        }
                    }
                }
            }
            if message.message == HOTKEY && message.wparam == HOTKEY_ID as usize {
                if hotkey_enabled(
                    OBSERVE.with(Cell::get),
                    process_path(GetForegroundWindow()).as_deref(),
                ) && open_catalog()
                {
                    log("Opened catalog from FL hotkey");
                }
            } else {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    } else {
        log("Cannot install bridge event hooks or timer");
    }
    if REGISTERED.with(Cell::get) {
        UnregisterHotKey(0, HOTKEY_ID);
        REGISTERED.with(|v| v.set(false));
    }
    if timer != 0 {
        KillTimer(0, timer);
    }
    if foreground_hook != 0 {
        UnhookWinEvent(foreground_hook);
    }
    if show_hook != 0 {
        UnhookWinEvent(show_hook);
    }
    CloseHandle(stop);
    CloseHandle(mutex);
    log("Bridge stopped");
}

pub fn handle_args() -> bool {
    let Some(arg) = std::env::args_os().nth(1) else {
        return false;
    };
    unsafe {
        if arg == "--bridge" || arg == "--bridge-observe" {
            run(arg == "--bridge-observe");
        } else if arg == "--stop-bridge" {
            let event = OpenEventW(2, 0, wide(STOP_NAME).as_ptr());
            if event != 0 {
                SetEvent(event);
                CloseHandle(event);
            }
        } else if arg == "--bridge-status" {
            let mutex = OpenMutexW(0x100000, 0, wide(MUTEX_NAME).as_ptr());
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
