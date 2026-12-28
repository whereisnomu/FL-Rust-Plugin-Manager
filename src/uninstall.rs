//! Find registered Windows uninstallers without modifying the registry.
use crate::path_key;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    pub name: String,
    pub location: Option<PathBuf>,
    pub icon: Option<PathBuf>,
    pub command: String,
    pub msi_code: Option<String>,
}

fn normalized(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn within(path: &Path, root: &Path) -> bool {
    let p = path_key(path);
    let r = path_key(root);
    let r = r.trim_end_matches('/');
    root.is_absolute()
        && root.parent().is_some()
        && !r.is_empty()
        && p.starts_with(&format!("{r}/"))
}

/// Require an exact product name and installation directory, or an exact icon path.
/// An ambiguous match must never launch an uninstaller.
pub fn match_product<'a>(
    name: &str,
    path: &Path,
    products: &'a [Product],
) -> Result<Option<&'a Product>, &'static str> {
    let name = normalized(name);
    let mut matches = products.iter().filter(|p| {
        let icon_match = p
            .icon
            .as_ref()
            .is_some_and(|i| path_key(i) == path_key(path));
        let named = !name.is_empty()
            && normalized(&p.name) == name
            && p.location.as_ref().is_some_and(|l| within(path, l));
        icon_match || named
    });
    let first = matches.next();
    if matches.next().is_some() {
        return Err("Several installed products match this plugin");
    }
    Ok(first)
}

pub fn valid_msi_code(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 38
        && b[0] == b'{'
        && b[37] == b'}'
        && (1..37).all(|i| {
            if [9, 14, 19, 24].contains(&i) {
                b[i] == b'-'
            } else {
                b[i].is_ascii_hexdigit()
            }
        })
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    type H = isize;
    const HKLM: H = 0x80000002u32 as i32 as isize;
    const HKCU: H = 0x80000001u32 as i32 as isize;
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(key: H, sub: *const u16, options: u32, access: u32, out: *mut H) -> i32;
        fn RegEnumKeyExW(
            key: H,
            index: u32,
            name: *mut u16,
            len: *mut u32,
            reserved: *mut u32,
            class: *mut u16,
            class_len: *mut u32,
            time: *mut c_void,
        ) -> i32;
        fn RegQueryValueExW(
            key: H,
            name: *const u16,
            reserved: *mut u32,
            ty: *mut u32,
            data: *mut u8,
            len: *mut u32,
        ) -> i32;
        fn RegCloseKey(key: H) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn CommandLineToArgvW(cmd: *const u16, argc: *mut i32) -> *mut *mut u16;
        fn ShellExecuteExW(info: *mut ShellExecuteInfo) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(p: H) -> H;
        fn WaitForSingleObject(handle: H, ms: u32) -> u32;
        fn GetExitCodeProcess(handle: H, code: *mut u32) -> i32;
        fn CloseHandle(handle: H) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *const c_void, flags: u32) -> i32;
        fn CoUninitialize();
    }
    #[repr(C)]
    struct ShellExecuteInfo {
        size: u32,
        mask: u32,
        hwnd: H,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
        instance: H,
        id_list: *mut c_void,
        class: *const u16,
        class_key: H,
        hotkey: u32,
        icon: H,
        process: H,
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn open(parent: H, name: &str, view: u32) -> Option<H> {
        let mut key = 0;
        (unsafe { RegOpenKeyExW(parent, wide(name).as_ptr(), 0, 0x20019 | view, &mut key) } == 0)
            .then_some(key)
    }
    fn value(key: H, name: &str) -> Option<String> {
        let name = wide(name);
        let (mut ty, mut len) = (0, 0);
        if unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                std::ptr::null_mut(),
                &mut len,
            )
        } != 0
            || ty != 1
            || len == 0
            || len > 65536
            || len % 2 != 0
        {
            return None;
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        if unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        } != 0
            || ty != 1
        {
            return None;
        }
        let end = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
    fn dword(key: H, name: &str) -> Option<u32> {
        let mut data = 0u32;
        let mut len = 4;
        let mut ty = 0;
        let status = unsafe {
            RegQueryValueExW(
                key,
                wide(name).as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                (&mut data as *mut u32).cast(),
                &mut len,
            )
        };
        (status == 0 && ty == 4 && len == 4).then_some(data)
    }
    pub fn products() -> Vec<Product> {
        let mut result = Vec::new();
        for hive in [HKLM, HKCU] {
            for view in [0x100, 0x200] {
                let Some(parent) = open(hive, UNINSTALL, view) else {
                    continue;
                };
                for index in 0..100_000 {
                    let mut buf = vec![0u16; 256];
                    let mut len = buf.len() as u32;
                    let status = unsafe {
                        RegEnumKeyExW(
                            parent,
                            index,
                            buf.as_mut_ptr(),
                            &mut len,
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                        )
                    };
                    if status == 259 {
                        break;
                    }
                    if status != 0 {
                        continue;
                    }
                    let sub = String::from_utf16_lossy(&buf[..len as usize]);
                    let Some(key) = open(parent, &sub, view) else {
                        continue;
                    };
                    let name = value(key, "DisplayName");
                    let command = value(key, "UninstallString");
                    if let Some(name) = name.filter(|s| !s.trim().is_empty()) {
                        let msi = dword(key, "WindowsInstaller") == Some(1);
                        let msi_code = (msi && valid_msi_code(&sub)).then_some(sub);
                        if command.is_some() || msi_code.is_some() {
                            let icon = value(key, "DisplayIcon").and_then(|s| {
                                let s = s.trim();
                                let s = s
                                    .rsplit_once(',')
                                    .filter(|(_, n)| n.trim().parse::<i32>().is_ok())
                                    .map_or(s, |(p, _)| p);
                                let p = PathBuf::from(s.trim().trim_matches('"'));
                                p.is_absolute().then_some(p)
                            });
                            let product = Product {
                                name,
                                location: value(key, "InstallLocation").map(PathBuf::from),
                                icon,
                                command: command.unwrap_or_default(),
                                msi_code,
                            };
                            if !result.contains(&product) {
                                result.push(product);
                            }
                        }
                    }
                    unsafe {
                        RegCloseKey(key);
                    }
                }
                unsafe {
                    RegCloseKey(parent);
                }
            }
        }
        result
    }
    pub fn command_parts(command: &str) -> Result<(PathBuf, Vec<String>), String> {
        let mut count = 0;
        let ptr = unsafe { CommandLineToArgvW(wide(command).as_ptr(), &mut count) };
        if ptr.is_null() || count < 1 {
            return Err("Invalid uninstall command".into());
        }
        let mut args = Vec::new();
        for i in 0..count {
            let p = unsafe { *ptr.add(i as usize) };
            let mut len = 0;
            unsafe {
                while *p.add(len) != 0 {
                    len += 1;
                }
            }
            let s = unsafe { OsString::from_wide(std::slice::from_raw_parts(p, len)) };
            args.push(s.to_string_lossy().into_owned());
        }
        unsafe {
            LocalFree(ptr as H);
        }
        let exe = PathBuf::from(args.remove(0));
        let stem = exe
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if !exe.is_absolute()
            || !exe
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            || !crate::plugin_database::plain_path(&exe)
            || !exe.is_file()
            || [
                "cmd",
                "powershell",
                "pwsh",
                "wscript",
                "cscript",
                "rundll32",
                "msiexec",
            ]
            .contains(&stem.as_str())
        {
            return Err(
                "Uninstaller is not a supported absolute executable. Use Windows Installed apps."
                    .into(),
            );
        }
        Ok((exe, args))
    }
    fn quote_arg(s: &str) -> String {
        let mut out = String::from("\"");
        let mut slashes = 0;
        for c in s.chars() {
            if c == '\\' {
                slashes += 1;
                continue;
            }
            if c == '"' {
                out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
            } else {
                out.extend(std::iter::repeat_n('\\', slashes));
            }
            slashes = 0;
            out.push(c);
        }
        out.extend(std::iter::repeat_n('\\', slashes * 2));
        out.push('"');
        out
    }
    pub fn launch(product: &Product) -> Result<u32, String> {
        struct ComGuard(bool);
        impl Drop for ComGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        let initialized = unsafe { CoInitializeEx(std::ptr::null(), 2) };
        if initialized < 0 {
            return Err("Could not initialize Windows Shell".into());
        }
        let _com = ComGuard(true);
        let (exe, args) =
            if let Some(code) = product.msi_code.as_ref().filter(|s| valid_msi_code(s)) {
                let root = std::env::var_os("SystemRoot").ok_or("SystemRoot is missing")?;
                (
                    PathBuf::from(root).join("System32/msiexec.exe"),
                    vec!["/x".into(), code.clone()],
                )
            } else {
                command_parts(&product.command)?
            };
        let file: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
        let params = wide(
            &args
                .iter()
                .map(|a| quote_arg(a))
                .collect::<Vec<_>>()
                .join(" "),
        );
        let verb = wide("open");
        let mut info: ShellExecuteInfo = unsafe { std::mem::zeroed() };
        info.size = std::mem::size_of::<ShellExecuteInfo>() as u32;
        info.mask = 0x40 | 0x100; // NOCLOSEPROCESS | NOASYNC
        info.verb = verb.as_ptr();
        info.file = file.as_ptr();
        info.parameters = params.as_ptr();
        info.show = 1;
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if info.process == 0 {
            return Err("Windows did not return an uninstaller process handle".into());
        }
        let mut code = 0;
        let waited = unsafe { WaitForSingleObject(info.process, u32::MAX) };
        let read = unsafe { GetExitCodeProcess(info.process, &mut code) };
        unsafe {
            CloseHandle(info.process);
        }
        if waited != 0 || read == 0 {
            return Err("Could not read uninstaller result".into());
        }
        Ok(code)
    }
}
#[cfg(windows)]
pub use windows::{command_parts, launch, products};

#[cfg(test)]
mod tests {
    use super::*;
    fn product(name: &str, location: Option<&str>, icon: Option<&str>) -> Product {
        Product {
            name: name.into(),
            location: location.map(PathBuf::from),
            icon: icon.map(PathBuf::from),
            command: "uninstall".into(),
            msi_code: None,
        }
    }
    #[test]
    fn validates_only_complete_msi_codes() {
        assert!(valid_msi_code("{12345678-1234-ABCD-9876-123456789ABC}"));
        assert!(!valid_msi_code("{12345678-1234-ABCD-9876-123456789ABZ}"));
        assert!(!valid_msi_code(
            "{12345678-1234-ABCD-9876-123456789ABC} /quiet"
        ));
    }
    #[test]
    fn requires_identity_and_rejects_ambiguous_products() {
        let root = std::env::temp_dir().join("Audio");
        let path = root.join("Synth.vst3");
        let p = product("Synth", root.to_str(), None);
        assert!(match_product("Synth", &path, std::slice::from_ref(&p))
            .unwrap()
            .is_some());
        assert!(match_product("Other", &path, std::slice::from_ref(&p))
            .unwrap()
            .is_none());
        assert!(match_product(
            "Synth",
            &root.with_file_name("AudioExtra").join("Synth.vst3"),
            std::slice::from_ref(&p)
        )
        .unwrap()
        .is_none());
        assert!(match_product("Synth", &path, &[p.clone(), p]).is_err());
    }
    #[test]
    fn exact_icon_can_identify_a_product() {
        let path = std::env::temp_dir().join("Synth.vst3");
        let p = product("Suite", None, path.to_str());
        assert!(match_product("Synth", &path, &[p]).unwrap().is_some());
    }
}
