//! The six `ANativeWindow` names, over a registry the host fills.
//!
//! A native window belongs to the host's window system, not to an APK, so this is a second registry with a second owner
//! rather than a second meaning in the asset registry: the host creates a window and calls
//! `anyandroid_window_register(width, height, format)`, and the shim hands that token to the guest. Two registries with
//! two owners is honest; one table with two meanings is where this kind of surface rots (docs/DECISIONS.md entry 354).
//!
//! `ANativeWindow_fromSurface` takes a JNI surface, which is A3's: it answers null and says so rather than pretending a
//! window exists. Every other entry point reads or records what the host registered, and a null handle is refused with a
//! line rather than answered with zeros.

use std::ffi::{c_int, c_void};
use std::sync::Mutex;

struct Window {
    width: i32,
    height: i32,
    format: i32,
}

static WINDOWS: Mutex<Vec<(usize, Window)>> = Mutex::new(Vec::new());
static NEXT_HANDLE: Mutex<usize> = Mutex::new(1);

/// Registers a window the host created. Ours, not the NDK's: returns the handle the guest will see, or null.
#[no_mangle]
pub extern "sysv64" fn anyandroid_window_register(
    width: c_int,
    height: c_int,
    format: c_int,
) -> *mut c_void {
    if width <= 0 || height <= 0 {
        println!("shim: anyandroid_window_register: refused a window of {width}x{height}");
        return std::ptr::null_mut();
    }
    let mut next = NEXT_HANDLE
        .lock()
        .expect("the window handle counter is not poisoned");
    let handle = *next;
    *next += 1;
    drop(next);
    WINDOWS
        .lock()
        .expect("the window registry is not poisoned")
        .push((
            handle,
            Window {
                width,
                height,
                format,
            },
        ));
    handle as *mut c_void
}

fn with_window<T>(
    handle: *mut c_void,
    what: &str,
    default: T,
    body: impl FnOnce(&mut Window) -> T,
) -> T {
    if handle.is_null() {
        println!("shim: {what}: a null window was refused");
        return default;
    }
    let id = handle as usize;
    let mut windows = WINDOWS.lock().expect("the window registry is not poisoned");
    match windows.iter_mut().find(|(registered, _)| *registered == id) {
        Some((_, window)) => body(window),
        None => {
            println!("shim: {what}: no window is registered under handle {id}");
            default
        }
    }
}

#[no_mangle]
pub extern "sysv64" fn ANativeWindow_fromSurface(
    _environment: *mut c_void,
    _surface: *mut c_void,
) -> *mut c_void {
    // A JNI surface is A3's ground. Null and a line, never a fabricated window.
    println!(
        "shim: ANativeWindow_fromSurface: a surface needs the JNI layer, which is not built yet"
    );
    std::ptr::null_mut()
}

#[no_mangle]
pub extern "sysv64" fn ANativeWindow_getWidth(handle: *mut c_void) -> c_int {
    with_window(handle, "ANativeWindow_getWidth", -1, |window| window.width)
}

#[no_mangle]
pub extern "sysv64" fn ANativeWindow_getHeight(handle: *mut c_void) -> c_int {
    with_window(handle, "ANativeWindow_getHeight", -1, |window| {
        window.height
    })
}

#[no_mangle]
pub extern "sysv64" fn ANativeWindow_getFormat(handle: *mut c_void) -> c_int {
    with_window(handle, "ANativeWindow_getFormat", -1, |window| {
        window.format
    })
}

#[no_mangle]
pub extern "sysv64" fn ANativeWindow_setBuffersGeometry(
    handle: *mut c_void,
    width: c_int,
    height: c_int,
    format: c_int,
) -> c_int {
    if width <= 0 || height <= 0 {
        println!("shim: ANativeWindow_setBuffersGeometry: refused {width}x{height}");
        return -1;
    }
    with_window(handle, "ANativeWindow_setBuffersGeometry", -1, |window| {
        window.width = width;
        window.height = height;
        window.format = format;
        0
    })
}

#[no_mangle]
pub extern "sysv64" fn ANativeWindow_release(handle: *mut c_void) {
    if handle.is_null() {
        println!("shim: ANativeWindow_release: a null window was refused");
        return;
    }
    let id = handle as usize;
    let mut windows = WINDOWS.lock().expect("the window registry is not poisoned");
    let before = windows.len();
    windows.retain(|(registered, _)| *registered != id);
    if windows.len() == before {
        println!("shim: ANativeWindow_release: no window is registered under handle {id}");
    }
}
