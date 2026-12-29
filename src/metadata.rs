//! Read VST metadata without loading code. Native probing is performed only by
//! the separate plugin-scan process.
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub kind: String,
    pub vendor: String,
}

fn clean(s: &str) -> Option<String> {
    let s = s.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)).then(|| s.to_owned())
}

// Some VST3 moduleinfo files contain trailing commas. Remove them outside
// quoted strings before handing the document to the JSON parser.
fn parse_module_info(text: &str) -> Option<Value> {
    let bytes = text.as_bytes();
    let mut normalized = Vec::with_capacity(bytes.len());
    let (mut quoted, mut escaped) = (false, false);
    for (i, &byte) in bytes.iter().enumerate() {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else if byte == b'"' {
            quoted = true;
        } else if byte == b','
            && bytes[i + 1..]
                .iter()
                .find(|b| !b.is_ascii_whitespace())
                .is_some_and(|b| matches!(b, b']' | b'}'))
        {
            continue;
        }
        normalized.push(byte);
    }
    serde_json::from_slice(&normalized).ok()
}

/// Interpret VST3 audio classes only; controller classes do not describe
/// the plug-in's processing role.
pub fn from_module_info(text: &str) -> Option<Metadata> {
    let value = parse_module_info(text)?;
    let factory = value
        .get("Factory Info")
        .and_then(|v| v.get("Vendor"))
        .and_then(Value::as_str)
        .and_then(clean);
    let mut vendor = None;
    let (mut effect, mut synth) = (false, false);
    for class in value
        .get("Classes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if class.get("Category").and_then(Value::as_str) != Some("Audio Module Class") {
            continue;
        }
        vendor = vendor.or_else(|| class.get("Vendor").and_then(Value::as_str).and_then(clean));
        if let Some(categories) = class.get("Sub Categories").and_then(Value::as_array) {
            for category in categories.iter().filter_map(Value::as_str) {
                match category.to_ascii_lowercase().as_str() {
                    "instrument" | "synth" | "sampler" => synth = true,
                    "fx" | "effect" => effect = true,
                    _ => {}
                }
            }
        }
    }
    let kind = match (effect, synth) {
        (true, true) => "Effect/Synth",
        (true, false) => "Effect",
        (false, true) => "Synth",
        _ => "",
    };
    Some(Metadata {
        kind: kind.into(),
        vendor: vendor.or(factory).unwrap_or_default(),
    })
}

pub fn module_info_paths(path: &Path) -> Vec<PathBuf> {
    if path.is_dir() {
        vec![
            path.join("Contents/Resources/moduleinfo.json"),
            path.join("Contents/moduleinfo.json"),
        ]
    } else {
        Vec::new()
    }
}

/// Locate the platform binary inside a VST3 bundle, preferring the current
/// process architecture and the bundle's own name.
pub fn binary(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_owned());
    }
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64-win"
    } else if cfg!(target_pointer_width = "64") {
        "x86_64-win"
    } else {
        "x86-win"
    };
    let mut files: Vec<_> = fs::read_dir(path.join("Contents").join(arch))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("vst3"))
        })
        .collect();
    files.sort_by_key(|p| (p.file_stem() != path.file_stem(), p.clone()));
    files.into_iter().next()
}

pub fn inspect(path: &Path) -> Metadata {
    let mut info = Metadata::default();
    for file in module_info_paths(path) {
        if !fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&file) {
            if let Some(found) = from_module_info(text.trim_start_matches('\u{feff}')) {
                info = found;
                break;
            }
        }
    }
    if info.vendor.is_empty() {
        if let Some(file) = binary(path) {
            info.vendor = company_name(&file).unwrap_or_default();
        }
    }
    info
}

#[cfg(windows)]
fn company_name(path: &Path) -> Option<String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "version")]
    extern "system" {
        fn GetFileVersionInfoSizeW(name: *const u16, handle: *mut u32) -> u32;
        fn GetFileVersionInfoW(name: *const u16, handle: u32, size: u32, data: *mut c_void) -> i32;
        fn VerQueryValueW(
            data: *const c_void,
            name: *const u16,
            value: *mut *mut c_void,
            len: *mut u32,
        ) -> i32;
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 16 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(name.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut ptr = std::ptr::null_mut();
        let mut len = 0;
        let mut translations = vec![(0x0409u16, 0x04b0u16), (0x0409, 0x04e4)];
        if VerQueryValueW(
            data.as_ptr().cast(),
            wide(r"\VarFileInfo\Translation").as_ptr(),
            &mut ptr,
            &mut len,
        ) != 0
            && !ptr.is_null()
            && len <= size
            && len >= 4
        {
            let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), len as usize);
            for c in bytes.chunks_exact(4) {
                translations.insert(
                    0,
                    (
                        u16::from_le_bytes([c[0], c[1]]),
                        u16::from_le_bytes([c[2], c[3]]),
                    ),
                );
            }
        }
        for (lang, cp) in translations {
            let query = wide(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\CompanyName"));
            if VerQueryValueW(data.as_ptr().cast(), query.as_ptr(), &mut ptr, &mut len) != 0
                && !ptr.is_null()
                && len > 0
                && len <= 257
            {
                let words = std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize);
                if let Some(s) = clean(&String::from_utf16_lossy(words)) {
                    return Some(s);
                }
            }
        }
    }
    None
}
#[cfg(not(windows))]
fn company_name(_: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_trailing_commas_and_audio_classes_only() {
        let info = from_module_info(r#"{"Factory Info":{"Vendor":"Factory"},"Classes":[
          {"Category":"Component Controller Class","Vendor":"Wrong"},
          {"Category":"Audio Module Class","Vendor":"Acme","Sub Categories":["Instrument","Synth",]},
          {"Category":"Audio Module Class","Sub Categories":["Fx",]},],}"#).unwrap();
        assert_eq!(
            info,
            Metadata {
                kind: "Effect/Synth".into(),
                vendor: "Acme".into()
            }
        );
    }
    #[test]
    fn unknown_is_not_guessed() {
        let info = from_module_info(
            r#"{"Classes":[{"Category":"Component Controller Class","Vendor":"Wrong"}]}"#,
        )
        .unwrap();
        assert_eq!(info, Metadata::default());
        assert!(from_module_info("{broken").is_none());
    }
    #[test]
    fn preserves_commas_in_strings() {
        let info = from_module_info(r#"{"Factory Info":{"Vendor":"A,]B\"C"},}"#).unwrap();
        assert_eq!(info.vendor, "A,]B\"C");
    }
}
