#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::{SystemTime, UNIX_EPOCH};

const CATALOG: &[u8] = include_bytes!(env!("FLRPM_CATALOG"));
const SCANNER: &[u8] = include_bytes!(env!("FLRPM_SCAN"));
const LICENSE: &[u8] = include_bytes!(env!("FLRPM_LICENSE"));
const VERSION: &str = env!("FLRPM_VERSION");
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\FLRustPluginManager";
const RUN_NAME: &str = "FLRustPluginManagerBridge";
const TITLE: &str = "FL Rust Plugin Manager";
const HKCU: isize = 0x80000001u32 as i32 as isize;
const NO_WINDOW: u32 = 0x08000000;

#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(
        key: isize,
        sub: *const u16,
        options: u32,
        access: u32,
        out: *mut isize,
    ) -> i32;
    fn RegCreateKeyExW(
        key: isize,
        sub: *const u16,
        reserved: u32,
        class: *mut u16,
        options: u32,
        access: u32,
        security: *mut c_void,
        out: *mut isize,
        disposition: *mut u32,
    ) -> i32;
    fn RegQueryValueExW(
        key: isize,
        name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: isize,
        name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        size: u32,
    ) -> i32;
    fn RegDeleteValueW(key: isize, name: *const u16) -> i32;
    fn RegDeleteKeyW(key: isize, sub: *const u16) -> i32;
    fn RegCloseKey(key: isize) -> i32;
    fn RegQueryInfoKeyW(
        key: isize,
        class: *mut u16,
        class_len: *mut u32,
        reserved: *mut u32,
        subkeys: *mut u32,
        max_sub: *mut u32,
        max_class: *mut u32,
        values: *mut u32,
        max_value: *mut u32,
        max_data: *mut u32,
        security: *mut u32,
        time: *mut c_void,
    ) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn QueryFullProcessImageNameW(
        process: isize,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn CloseHandle(handle: isize) -> i32;
    fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> isize;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> isize;
    fn SetEvent(event: isize) -> i32;
    fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
}

type Result<T> = std::result::Result<T, String>;
fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(Some(0))
        .collect()
}
fn message(text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(0, wide(text).as_ptr(), wide(TITLE).as_ptr(), flags) }
}
fn ioerr(e: io::Error) -> String {
    e.to_string()
}
fn winerr(code: i32) -> String {
    format!("Windows error {code}")
}
fn same_path(a: &Path, b: &Path) -> bool {
    let a: Vec<_> = a
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    let b: Vec<_> = b
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    a == b
}
fn destination() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is missing")?;
    let base = PathBuf::from(base);
    if !base.is_absolute() || !base.is_dir() {
        return Err("Invalid LOCALAPPDATA".into());
    }
    Ok(base.join("Programs").join(TITLE))
}
// Refuse junctions and symlinks in every existing component, including the target.
fn no_links(path: &Path) -> Result<()> {
    for p in path.ancestors() {
        match fs::symlink_metadata(p) {
            Ok(m) if m.file_attributes() & 0x400 != 0 => {
                return Err(format!("Reparse point: {}", p.display()))
            }
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(ioerr(e)),
        }
    }
    Ok(())
}
fn matches_file(path: &Path, bytes: &[u8]) -> Result<bool> {
    no_links(path)?;
    match fs::read(path) {
        Ok(existing) => Ok(existing == bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(ioerr(e)),
    }
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    no_links(path)?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(ioerr)?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(path);
        return Err(ioerr(e));
    }
    Ok(())
}
#[cfg(not(test))]
struct Key(isize);
#[cfg(not(test))]
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
#[cfg(not(test))]
impl Key {
    fn open(path: &str, create: bool) -> Result<Option<Self>> {
        let mut h = 0;
        let code = unsafe {
            if create {
                RegCreateKeyExW(
                    HKCU,
                    wide(path).as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    0x2001f,
                    std::ptr::null_mut(),
                    &mut h,
                    std::ptr::null_mut(),
                )
            } else {
                RegOpenKeyExW(HKCU, wide(path).as_ptr(), 0, 0x20019, &mut h)
            }
        };
        match code {
            0 => Ok(Some(Self(h))),
            2 => Ok(None),
            _ => Err(winerr(code)),
        }
    }
    fn get(&self, name: &str) -> Result<Option<String>> {
        let mut size = 0;
        let mut kind = 0;
        let code = unsafe {
            RegQueryValueExW(
                self.0,
                wide(name).as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if code == 2 {
            return Ok(None);
        }
        if code != 0 || kind != 1 || size > 65536 || size % 2 != 0 {
            return Err("Unexpected registry value".into());
        }
        let mut buf = vec![0u16; size as usize / 2];
        let code = unsafe {
            RegQueryValueExW(
                self.0,
                wide(name).as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if code != 0 || kind != 1 {
            return Err(winerr(code));
        }
        while buf.last() == Some(&0) {
            buf.pop();
        }
        String::from_utf16(&buf)
            .map(Some)
            .map_err(|e| e.to_string())
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        let v = wide(value);
        let code = unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                1,
                v.as_ptr().cast(),
                (v.len() * 2) as u32,
            )
        };
        if code == 0 {
            Ok(())
        } else {
            Err(winerr(code))
        }
    }
    fn delete(&self, name: &str) -> Result<()> {
        let code = unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) };
        if code == 0 || code == 2 {
            Ok(())
        } else {
            Err(winerr(code))
        }
    }
    fn empty(&self) -> Result<bool> {
        let mut sub = 0;
        let mut values = 0;
        let code = unsafe {
            RegQueryInfoKeyW(
                self.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut sub,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut values,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if code == 0 {
            Ok(sub == 0 && values == 0)
        } else {
            Err(winerr(code))
        }
    }
}
#[cfg(test)]
thread_local! {
    static REGISTRY: std::cell::RefCell<std::collections::HashMap<String, std::collections::HashMap<String, String>>> = Default::default();
    static FAIL_SET: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
struct Key(String);
#[cfg(test)]
impl Key {
    fn open(path: &str, create: bool) -> Result<Option<Self>> {
        Ok(REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            if create {
                r.entry(path.into()).or_default();
            }
            r.contains_key(path).then(|| Self(path.into()))
        }))
    }
    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(REGISTRY.with(|r| r.borrow().get(&self.0).and_then(|k| k.get(name)).cloned()))
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        if FAIL_SET.with(|f| f.borrow().as_deref() == Some(name)) {
            return Err("Injected registry failure".into());
        }
        REGISTRY.with(|r| {
            r.borrow_mut()
                .get_mut(&self.0)
                .unwrap()
                .insert(name.into(), value.into());
        });
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<()> {
        REGISTRY.with(|r| {
            r.borrow_mut().get_mut(&self.0).unwrap().remove(name);
        });
        Ok(())
    }
    fn empty(&self) -> Result<bool> {
        Ok(REGISTRY.with(|r| r.borrow().get(&self.0).is_none_or(|k| k.is_empty())))
    }
}
fn value(path: &str, name: &str) -> Result<Option<String>> {
    match Key::open(path, false)? {
        Some(k) => k.get(name),
        None => Ok(None),
    }
}
fn quote(path: &Path, args: &str) -> String {
    format!("\"{}\" {args}", path.display())
}
fn registrations(dir: &Path) -> Vec<(&'static str, &'static str, String)> {
    vec![
        (
            RUN,
            RUN_NAME,
            quote(&dir.join("fl-rust-plugin-manager.exe"), "--bridge"),
        ),
        (UNINSTALL, "DisplayName", TITLE.into()),
        (UNINSTALL, "DisplayVersion", VERSION.into()),
        (UNINSTALL, "InstallLocation", dir.display().to_string()),
        (
            UNINSTALL,
            "UninstallString",
            quote(&dir.join("Setup.exe"), "--uninstall"),
        ),
    ]
}
fn check_reg(dir: &Path, uninstall: bool) -> Result<()> {
    let regs = registrations(dir);
    for (path, name, expected) in &regs {
        let actual = value(path, name)?;
        if actual.as_deref() != Some(expected) && (uninstall || actual.is_some()) {
            return Err(format!(
                "Registry value belongs to another installation: {name}"
            ));
        }
    }
    Ok(())
}
fn bridge_running() -> bool {
    unsafe {
        let h = OpenMutexW(0x100000, 0, wide(r"Local\PatchRadarFL.Bridge.v1").as_ptr());
        if h != 0 {
            CloseHandle(h);
            true
        } else {
            false
        }
    }
}
#[cfg(not(test))]
fn check_bridge_owner(dir: &Path) -> Result<()> {
    if !bridge_running() {
        return Ok(());
    }
    let expected = dir.join("fl-rust-plugin-manager.exe");
    unsafe {
        let snap = CreateToolhelp32Snapshot(2, 0);
        if snap == -1 {
            return Err("Cannot inspect bridge processes".into());
        }
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut more = Process32FirstW(snap, &mut entry);
        let mut found = false;
        while more != 0 {
            let end = entry.name.iter().position(|&x| x == 0).unwrap_or(260);
            let name = String::from_utf16_lossy(&entry.name[..end]);
            if name.eq_ignore_ascii_case("fl-rust-plugin-manager.exe")
                || name.eq_ignore_ascii_case("plugin-catalog.exe") {
                let p = OpenProcess(0x1000, 0, entry.pid);
                let mut buf = vec![0u16; 32768];
                let mut len = buf.len() as u32;
                let ok =
                    p != 0 && QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut len) != 0;
                if p != 0 {
                    CloseHandle(p);
                }
                if !ok
                    || !same_path(
                        Path::new(&String::from_utf16_lossy(&buf[..len as usize])),
                        &expected,
                    )
                {
                    CloseHandle(snap);
                    return Err(
                        "A bridge from another location may be running. Stop it first.".into(),
                    );
                }
                found = true;
            }
            more = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
        if !found {
            return Err("Cannot identify the running bridge".into());
        }
    }
    Ok(())
}
#[cfg(test)]
fn check_bridge_owner(_: &Path) -> Result<()> {
    Ok(())
}
#[cfg(not(test))]
fn stop_bridge(dir: &Path) -> Result<()> {
    check_bridge_owner(dir)?;
    if !bridge_running() {
        return Ok(());
    }
    unsafe {
        let h = OpenEventW(2, 0, wide(r"Local\PatchRadarFL.Stop.v1").as_ptr());
        if h == 0 {
            return Err("Cannot open bridge stop event".into());
        }
        let ok = SetEvent(h);
        CloseHandle(h);
        if ok == 0 {
            return Err("Cannot stop bridge".into());
        }
    }
    for _ in 0..100 {
        if !bridge_running() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("Bridge did not stop. Close it and retry.".into())
}
#[cfg(test)]
fn stop_bridge(_: &Path) -> Result<()> {
    Ok(())
}
fn payloads(setup: &[u8]) -> Vec<(&'static str, &[u8])> {
    vec![
        ("fl-rust-plugin-manager.exe", CATALOG),
        ("plugin-scan.exe", SCANNER),
        ("LICENSE", LICENSE),
        ("Setup.exe", setup),
    ]
}
fn install_files(dir: &Path, setup: &[u8]) -> Result<()> {
    no_links(dir)?;
    check_reg(dir, false)?;
    check_bridge_owner(dir)?;
    let files = payloads(setup);
    for (name, bytes) in &files {
        let path = dir.join(name);
        if path.exists() && !matches_file(&path, bytes)? {
            return Err(format!(
                "Refusing to overwrite a different file: {}",
                path.display()
            ));
        }
    }
    fs::create_dir_all(dir).map_err(ioerr)?;
    let mut created = Vec::new();
    let mut registered: Vec<(&str, &str)> = Vec::new();
    let result: Result<()> = (|| {
        for (name, bytes) in &files {
            let path = dir.join(name);
            if !path.exists() {
                write_new(&path, bytes)?;
                created.push(path);
            }
        }
        for (path, name, expected) in registrations(dir) {
            let key = Key::open(path, true)?.ok_or("Cannot create registry key")?;
            if key.get(name)?.is_none() {
                key.set(name, &expected)?;
                registered.push((path, name));
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for (path, name) in registered.into_iter().rev() {
            if let Ok(Some(key)) = Key::open(path, true) {
                let _ = key.delete(name);
            }
        }
        for path in created.into_iter().rev() {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(dir);
    }
    result
}
fn install(dir: &Path, setup: &[u8]) -> Result<()> {
    install_files(dir, setup)?;
    if !bridge_running() {
        Command::new(dir.join("fl-rust-plugin-manager.exe"))
            .arg("--bridge")
            .creation_flags(NO_WINDOW)
            .stdin(process::Stdio::null())
            .stdout(process::Stdio::null())
            .stderr(process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Installed, but bridge could not start: {e}"))?;
    }
    Ok(())
}
fn finish_uninstall(dir: &Path, setup: &[u8]) -> Result<()> {
    no_links(dir)?;
    check_reg(dir, true)?;
    for (name, bytes) in payloads(setup) {
        if !matches_file(&dir.join(name), bytes)? {
            return Err(format!("Installed file is missing or changed: {name}"));
        }
    }
    stop_bridge(dir)?;
    // Move the verified files first, so a locked catalog cannot leave a partial uninstall.
    let staging = dir.join(format!(".uninstall-{}", process::id()));
    no_links(&staging)?;
    fs::create_dir(&staging).map_err(ioerr)?;
    let mut moved = Vec::new();
    let mut removed = Vec::new();
    let result: Result<()> = (|| {
        for (name, bytes) in payloads(setup) {
            let path = dir.join(name);
            if !matches_file(&path, bytes)? {
                return Err(format!("File changed: {name}"));
            }
            fs::rename(&path, staging.join(name)).map_err(ioerr)?;
            moved.push(name);
        }
        for (path, name, expected) in registrations(dir) {
            let key = Key::open(path, true)?.ok_or("Cannot open registry key")?;
            if key.get(name)?.as_deref() != Some(&expected) {
                return Err(format!("Registry value changed: {name}"));
            }
            key.delete(name)?;
            removed.push((path, name, expected));
        }
        Ok(())
    })();
    if let Err(error) = result {
        for (path, name, value) in removed.into_iter().rev() {
            if let Ok(Some(key)) = Key::open(path, true) {
                let _ = key.set(name, &value);
            }
        }
        for name in moved.into_iter().rev() {
            let _ = fs::rename(staging.join(name), dir.join(name));
        }
        let _ = fs::remove_dir(&staging);
        return Err(error);
    }
    for (name, _) in payloads(setup) {
        fs::remove_file(staging.join(name)).map_err(ioerr)?;
    }
    let _ = fs::remove_dir(&staging);
    if let Some(key) = Key::open(UNINSTALL, false)? {
        let empty = key.empty()?;
        drop(key);
        #[cfg(not(test))]
        if empty {
            unsafe {
                RegDeleteKeyW(HKCU, wide(UNINSTALL).as_ptr());
            }
        }
        #[cfg(test)]
        if empty {
            REGISTRY.with(|r| {
                r.borrow_mut().remove(UNINSTALL);
            });
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}
fn run() -> Result<()> {
    let dir = destination()?;
    let exe = std::env::current_exe().map_err(ioerr)?;
    let setup = fs::read(&exe).map_err(ioerr)?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "--install" => {
            // Explicit unattended installation uses the same validation and
            // rollback as the interactive installer.
            install(&dir, &setup)?;
        }
        [] => {
            if message(
                &format!(
                    "Install {TITLE} {VERSION} for the current user?\n\n{}",
                    dir.display()
                ),
                0x24,
            ) != 6
            {
                return Ok(());
            }
            install(&dir, &setup)?;
            message("Installation complete. Open FL Studio and choose Add → Manage plugins.", 0x40);
        }
        [arg] if arg == "--uninstall" => {
            if !same_path(&exe, &dir.join("Setup.exe")) {
                return Err("Run the installed uninstaller from Windows Settings.".into());
            }
            if message(
                "Remove FL Rust Plugin Manager? Your catalog and settings will be kept.",
                0x24,
            ) != 6
            {
                return Ok(());
            }
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos();
            let temp =
                std::env::temp_dir().join(format!("flrpm-uninstall-{}-{stamp}", process::id()));
            no_links(&temp)?;
            fs::create_dir(&temp).map_err(ioerr)?;
            let helper = temp.join("Setup.exe");
            write_new(&helper, &setup)?;
            Command::new(&helper)
                .args(["--finish-uninstall", &process::id().to_string()])
                .creation_flags(NO_WINDOW)
                .spawn()
                .map_err(ioerr)?;
        }
        [arg, pid] if arg == "--finish-uninstall" => {
            let pid: u32 = pid.parse().map_err(|_| "Invalid process ID")?;
            let installed = dir.join("Setup.exe");
            let temp_root = std::env::temp_dir();
            let helper_dir = exe.parent().ok_or("Invalid helper path")?;
            let helper_name = helper_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if !same_path(
                helper_dir.parent().ok_or("Invalid helper path")?,
                &temp_root,
            ) || !helper_name.starts_with("flrpm-uninstall-")
                || exe.file_name().and_then(|n| n.to_str()) != Some("Setup.exe")
                || same_path(&exe, &installed)
                || !matches_file(&installed, &setup)?
            {
                return Err("Invalid uninstall helper".into());
            }
            unsafe {
                let parent = OpenProcess(0x100000, 0, pid);
                if parent != 0 {
                    let result = WaitForSingleObject(parent, 15000);
                    CloseHandle(parent);
                    if result != 0 {
                        return Err("Uninstaller did not exit".into());
                    }
                }
            }
            finish_uninstall(&dir, &setup)?;
            message(
                "Uninstallation complete. Your catalog and settings were kept.",
                0x40,
            );
            // The helper cannot remove its own mapped executable. Ask cmd to remove this unique temp directory after exit.
            if let Some(temp) = exe.parent() {
                let cmd =
                    PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot is missing")?)
                        .join("System32")
                        .join("cmd.exe");
                let _ = Command::new(&cmd).current_dir(cmd.parent().unwrap()).args(["/d", "/v:off", "/c",
                    "ping -n 3 127.0.0.1 >nul & del /f /q \"%FLRPM_TEMP_EXE%\" & rd \"%FLRPM_TEMP_DIR%\""])
                    .env("FLRPM_TEMP_EXE", &exe).env("FLRPM_TEMP_DIR", temp)
                    .creation_flags(NO_WINDOW).spawn();
            }
        }
        _ => return Err("Unknown installer arguments".into()),
    }
    Ok(())
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|s| s == "--verify-payload") {
        let expected = [CATALOG, SCANNER, LICENSE];
        let valid = args.len() == 4
            && args[1..].iter().zip(expected).all(|(path, bytes)| {
                fs::read(Path::new(path)).is_ok_and(|contents| contents == bytes)
            });
        process::exit(if valid { 0 } else { 1 });
    }
    if let Err(error) = run() {
        if args.first().is_some_and(|s| s == "--install") {
            eprintln!("Installation failed: {error}");
            process::exit(1);
        }
        message(
            &format!("The operation could not be completed.\n\n{error}"),
            0x10,
        );
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir() -> PathBuf {
        REGISTRY.with(|r| r.borrow_mut().clear());
        FAIL_SET.with(|f| *f.borrow_mut() = None);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("flrpm-test-{}-{stamp}", process::id()));
        fs::create_dir(&dir).unwrap();
        dir.join(TITLE)
    }
    fn cleanup(dir: &Path) {
        if dir.exists() {
            for name in [
                "fl-rust-plugin-manager.exe",
                "plugin-scan.exe",
                "LICENSE",
                "Setup.exe",
                "unrelated.txt",
            ] {
                let _ = fs::remove_file(dir.join(name));
            }
            fs::remove_dir(dir).unwrap();
        }
        fs::remove_dir(dir.parent().unwrap()).unwrap();
    }
    #[test]
    fn repeat_install_and_uninstall_preserve_unrelated_files() {
        let dir = test_dir();
        let setup = b"test setup";
        install_files(&dir, setup).unwrap();
        install_files(&dir, setup).unwrap();
        assert_eq!(
            value(RUN, RUN_NAME).unwrap(),
            Some(quote(&dir.join("fl-rust-plugin-manager.exe"), "--bridge"))
        );
        fs::write(dir.join("unrelated.txt"), b"keep").unwrap();
        finish_uninstall(&dir, setup).unwrap();
        assert_eq!(fs::read(dir.join("unrelated.txt")).unwrap(), b"keep");
        assert_eq!(value(RUN, RUN_NAME).unwrap(), None);
        assert!(!dir.join("Setup.exe").exists());
        cleanup(&dir);
    }
    #[test]
    fn registry_failure_rolls_back_new_files_and_values() {
        let dir = test_dir();
        FAIL_SET.with(|f| *f.borrow_mut() = Some("InstallLocation".into()));
        assert!(install_files(&dir, b"setup").is_err());
        assert_eq!(value(RUN, RUN_NAME).unwrap(), None);
        assert_eq!(value(UNINSTALL, "DisplayName").unwrap(), None);
        assert!(!dir.exists());
        cleanup(&dir);
    }
    #[test]
    fn foreign_files_and_registry_are_not_overwritten() {
        let dir = test_dir();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("fl-rust-plugin-manager.exe"), b"foreign").unwrap();
        assert!(install_files(&dir, b"setup").is_err());
        assert_eq!(
            fs::read(dir.join("fl-rust-plugin-manager.exe")).unwrap(),
            b"foreign"
        );
        fs::remove_file(dir.join("fl-rust-plugin-manager.exe")).unwrap();
        Key::open(RUN, true)
            .unwrap()
            .unwrap()
            .set(RUN_NAME, "foreign")
            .unwrap();
        assert!(install_files(&dir, b"setup").is_err());
        assert_eq!(value(RUN, RUN_NAME).unwrap().as_deref(), Some("foreign"));
        cleanup(&dir);
    }
    #[test]
    fn changed_installed_file_blocks_uninstall() {
        let dir = test_dir();
        install_files(&dir, b"setup").unwrap();
        fs::write(dir.join("plugin-scan.exe"), b"changed").unwrap();
        assert!(finish_uninstall(&dir, b"setup").is_err());
        assert_eq!(fs::read(dir.join("plugin-scan.exe")).unwrap(), b"changed");
        assert!(dir.join("Setup.exe").exists());
        cleanup(&dir);
    }
}
