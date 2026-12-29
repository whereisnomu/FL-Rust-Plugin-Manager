#![allow(non_snake_case)]
use std::ffi::c_void;

#[repr(C)]
struct Effect {
    magic: i32,
    dispatcher: unsafe extern "C" fn(*mut c_void, i32, i32, isize, *mut c_void, f32) -> isize,
}
unsafe extern "C" fn dispatch(
    _: *mut c_void,
    op: i32,
    _: i32,
    _: isize,
    ptr: *mut c_void,
    _: f32,
) -> isize {
    match op {
        35 => 2,
        47 => {
            std::ptr::copy_nonoverlapping(b"Fixture Audio\0".as_ptr(), ptr.cast(), 14);
            1
        }
        _ => 0,
    }
}
#[no_mangle]
unsafe extern "C" fn VSTPluginMain(
    host: unsafe extern "C" fn(*mut c_void, i32, i32, isize, *mut c_void, f32) -> isize,
) -> *mut Effect {
    static mut EFFECT: Effect = Effect {
        magic: 0x56737450,
        dispatcher: dispatch,
    };
    if host(std::ptr::null_mut(), 1, 0, 0, std::ptr::null_mut(), 0.0) != 2400 {
        return std::ptr::null_mut();
    }
    std::ptr::addr_of_mut!(EFFECT)
}

#[repr(C)]
struct Factory {
    vtable: *const Vtable,
}
#[repr(C)]
struct Vtable {
    query: unsafe extern "system" fn(*mut Factory, *const i8, *mut *mut c_void) -> i32,
    add: unsafe extern "system" fn(*mut Factory) -> u32,
    release: unsafe extern "system" fn(*mut Factory) -> u32,
    info: unsafe extern "system" fn(*mut Factory, *mut FactoryInfo) -> i32,
    count: unsafe extern "system" fn(*mut Factory) -> i32,
    class: unsafe extern "system" fn(*mut Factory, i32, *mut c_void) -> i32,
    create: unsafe extern "system" fn(*mut Factory, *const i8, *const i8, *mut *mut c_void) -> i32,
    class2: unsafe extern "system" fn(*mut Factory, i32, *mut ClassInfo) -> i32,
}
#[repr(C)]
struct FactoryInfo {
    vendor: [i8; 64],
    url: [i8; 256],
    email: [i8; 128],
    flags: i32,
}
#[repr(C)]
struct ClassInfo {
    cid: [i8; 16],
    cardinality: i32,
    category: [i8; 32],
    name: [i8; 64],
    flags: u32,
    subcategories: [i8; 128],
    vendor: [i8; 64],
    version: [i8; 64],
    sdk: [i8; 64],
}
fn put(dst: &mut [i8], text: &[u8]) {
    for (a, b) in dst.iter_mut().zip(text) {
        *a = *b as i8;
    }
}
unsafe extern "system" fn query(p: *mut Factory, _: *const i8, out: *mut *mut c_void) -> i32 {
    *out = p.cast();
    0
}
unsafe extern "system" fn count_ref(_: *mut Factory) -> u32 {
    1
}
unsafe extern "system" fn info(_: *mut Factory, out: *mut FactoryInfo) -> i32 {
    put(&mut (*out).vendor, b"Fixture Audio");
    0
}
unsafe extern "system" fn count(_: *mut Factory) -> i32 {
    1
}
unsafe extern "system" fn class(_: *mut Factory, _: i32, _: *mut c_void) -> i32 {
    1
}
unsafe extern "system" fn create(
    _: *mut Factory,
    _: *const i8,
    _: *const i8,
    _: *mut *mut c_void,
) -> i32 {
    1
}
unsafe extern "system" fn class2(_: *mut Factory, _: i32, out: *mut ClassInfo) -> i32 {
    put(&mut (*out).category, b"Audio Module Class");
    put(&mut (*out).subcategories, b"Instrument|Synth");
    put(&mut (*out).vendor, b"Fixture Audio");
    0
}
static VTABLE: Vtable = Vtable {
    query,
    add: count_ref,
    release: count_ref,
    info,
    count,
    class,
    create,
    class2,
};
#[no_mangle]
unsafe extern "system" fn GetPluginFactory() -> *mut Factory {
    static mut FACTORY: Factory = Factory { vtable: &VTABLE };
    std::ptr::addr_of_mut!(FACTORY)
}
