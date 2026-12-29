//! Runs only in the disposable plugin-scan process.
#[cfg(windows)]
pub fn probe(path: &std::path::Path, vst3: bool) -> Option<(String, String)> {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetErrorMode(mode: u32) -> u32;
    }
    // Suppress Windows loader/crash dialogs in this disposable process.
    unsafe {
        SetErrorMode(0x0001 | 0x0002 | 0x8000);
    }
    if vst3 {
        unsafe { vst3_info(path) }
    } else {
        unsafe { vst2_info(path) }
    }
}
#[cfg(not(windows))]
pub fn probe(_: &std::path::Path, _: bool) -> Option<(String, String)> {
    None
}

#[cfg(windows)]
fn chars(data: &[i8]) -> String {
    let bytes: Vec<u8> = data
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes)
        .trim()
        .chars()
        .take(256)
        .collect()
}

#[cfg(windows)]
unsafe fn vst3_info(path: &std::path::Path) -> Option<(String, String)> {
    use vst3::{ComPtr, Steinberg::*};
    let binary = fl_plugin_manager_rust::metadata::binary(path)?;
    let lib = libloading::Library::new(binary).ok()?;
    let init = lib
        .get::<unsafe extern "system" fn() -> bool>(b"InitDll\0")
        .ok();
    let exit = lib
        .get::<unsafe extern "system" fn() -> bool>(b"ExitDll\0")
        .ok();
    if init.as_ref().is_some_and(|f| !f()) {
        return None;
    }
    let result = (|| {
        let factory = lib
            .get::<unsafe extern "system" fn() -> *mut IPluginFactory>(b"GetPluginFactory\0")
            .ok()?;
        let factory = ComPtr::from_raw(factory())?;
        let raw = factory.as_ptr();
        let mut info: PFactoryInfo = std::mem::zeroed();
        let vendor = if ((*(*raw).vtbl).getFactoryInfo)(raw, &mut info) == 0 {
            chars(&info.vendor)
        } else {
            String::new()
        };
        let mut vendor = vendor;
        let (mut effect, mut synth) = (false, false);
        if let Some(factory2) = factory.cast::<IPluginFactory2>() {
            let raw = factory2.as_ptr();
            let count = ((*(*raw).vtbl).base.countClasses)(raw.cast()).clamp(0, 4096);
            for i in 0..count {
                let mut class: PClassInfo2 = std::mem::zeroed();
                if ((*(*raw).vtbl).getClassInfo2)(raw, i, &mut class) != 0
                    || chars(&class.category) != "Audio Module Class"
                {
                    continue;
                }
                if vendor.is_empty() {
                    vendor = chars(&class.vendor);
                }
                for category in chars(&class.subCategories).split('|') {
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
        Some((kind.to_owned(), vendor))
    })();
    if let Some(exit) = exit {
        exit();
    }
    result
}

#[cfg(windows)]
unsafe fn vst2_info(path: &std::path::Path) -> Option<(String, String)> {
    use std::ffi::c_void;
    type Callback = unsafe extern "C" fn(*mut c_void, i32, i32, isize, *mut c_void, f32) -> isize;
    #[repr(C)]
    struct Effect {
        magic: i32,
        dispatcher: Option<Callback>,
    }
    unsafe extern "C" fn host(
        _: *mut c_void,
        opcode: i32,
        _: i32,
        _: isize,
        _: *mut c_void,
        _: f32,
    ) -> isize {
        if opcode == 1 {
            2400
        } else {
            0
        }
    }
    let lib = libloading::Library::new(path).ok()?;
    let entry = lib
        .get::<unsafe extern "C" fn(Callback) -> *mut Effect>(b"VSTPluginMain\0")
        .or_else(|_| lib.get::<unsafe extern "C" fn(Callback) -> *mut Effect>(b"main\0"))
        .ok()?;
    let effect = entry(host);
    if effect.is_null() || (*effect).magic != 0x56737450 {
        return None;
    }
    let dispatch = (*effect).dispatcher?;
    dispatch(effect.cast(), 0, 0, 0, std::ptr::null_mut(), 0.0);
    let category = dispatch(effect.cast(), 35, 0, 0, std::ptr::null_mut(), 0.0);
    let mut vendor = [0u8; 256];
    dispatch(effect.cast(), 47, 0, 0, vendor.as_mut_ptr().cast(), 0.0);
    dispatch(effect.cast(), 1, 0, 0, std::ptr::null_mut(), 0.0);
    let end = vendor.iter().position(|&b| b == 0).unwrap_or(vendor.len());
    let vendor = String::from_utf8_lossy(&vendor[..end]).trim().to_owned();
    let kind = match category {
        2 => "Synth",
        1 | 3..=9 => "Effect",
        _ => "",
    };
    Some((kind.into(), vendor))
}
