//! The six `AAsset` names, over a registry the runtime fills.
//!
//! A guest's assets live inside an APK, and a shared object has no view of one: the runtime parses `assets/` and hands
//! the shim a table of name to bytes through `anyandroid_asset_register`, which is ours rather than the NDK's. The shim
//! never opens a file and never learns what an APK is (docs/DECISIONS.md entry 349).
//!
//! Three behaviours are deliberate, because this is a surface where a wrong answer is silent:
//!
//! - A name nobody registered returns a null handle and prints a line naming it. It is never a handle to zero bytes: a
//!   guest reading nothing from a real asset and a guest reading nothing from a missing one are in different worlds.
//! - A read past the end returns what is there and says how much, per the NDK's contract. No padding, no silent
//!   truncation.
//! - `AAsset_seek64` reports the new offset, and a seek before the start is refused rather than wrapped.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::Mutex;

/// The manager handle `AAssetManager_fromJava` answers with. The runtime owns the assets; this is a token, not state.
static MANAGER: u8 = 0;

struct Registry {
    entries: Vec<(String, Vec<u8>)>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    entries: Vec::new(),
});

struct Asset {
    name: String,
    bytes: Vec<u8>,
    offset: usize,
}

/// Registers an asset. Ours, not the NDK's: the runtime calls it after parsing the APK's `assets/`.
///
/// Returns 0 on success, -1 on a null name or a null buffer with a non-zero length, and prints what it refused.
#[no_mangle]
pub extern "sysv64" fn anyandroid_asset_register(
    name: *const c_char,
    bytes: *const u8,
    length: usize,
) -> c_int {
    if name.is_null() {
        println!("shim: anyandroid_asset_register: a null name was refused");
        return -1;
    }
    if bytes.is_null() && length != 0 {
        println!(
            "shim: anyandroid_asset_register: a null buffer with a non-zero length was refused"
        );
        return -1;
    }
    let name = unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned();
    let data = if length == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec()
    };
    let mut registry = REGISTRY.lock().expect("the asset registry is not poisoned");
    registry
        .entries
        .retain(|(registered, _)| registered != &name);
    registry.entries.push((name, data));
    0
}

#[no_mangle]
pub extern "sysv64" fn AAssetManager_fromJava(
    _environment: *mut c_void,
    _manager: *mut c_void,
) -> *mut c_void {
    &MANAGER as *const u8 as *mut c_void
}

#[no_mangle]
pub extern "sysv64" fn AAssetManager_open(
    _manager: *mut c_void,
    filename: *const c_char,
    _mode: c_int,
) -> *mut c_void {
    if filename.is_null() {
        println!("shim: AAssetManager_open: a null name was refused");
        return std::ptr::null_mut();
    }
    let name = unsafe { CStr::from_ptr(filename) }
        .to_string_lossy()
        .into_owned();
    let registry = REGISTRY.lock().expect("the asset registry is not poisoned");
    match registry
        .entries
        .iter()
        .find(|(registered, _)| registered == &name)
    {
        Some((registered, bytes)) => Box::into_raw(Box::new(Asset {
            name: registered.clone(),
            bytes: bytes.clone(),
            offset: 0,
        })) as *mut c_void,
        None => {
            // Loud on purpose: a guest that opens an asset that is not there gets a null and a line naming it.
            println!("shim: AAssetManager_open: no asset is registered under {name}");
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "sysv64" fn AAsset_getLength64(asset: *mut c_void) -> i64 {
    match unsafe { asset.cast::<Asset>().as_ref() } {
        Some(asset) => asset.bytes.len() as i64,
        None => {
            println!("shim: AAsset_getLength64: a null asset was refused");
            -1
        }
    }
}

#[no_mangle]
pub extern "sysv64" fn AAsset_read(asset: *mut c_void, buffer: *mut c_void, count: usize) -> c_int {
    let Some(asset) = (unsafe { asset.cast::<Asset>().as_mut() }) else {
        println!("shim: AAsset_read: a null asset was refused");
        return -1;
    };
    if buffer.is_null() && count != 0 {
        println!("shim: AAsset_read: a null buffer was refused");
        return -1;
    }
    let remaining = asset.bytes.len().saturating_sub(asset.offset);
    let take = count.min(remaining);
    if take != 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(
                asset.bytes.as_ptr().add(asset.offset),
                buffer as *mut u8,
                take,
            )
        };
    }
    asset.offset += take;
    // What was read, not what was asked for: the NDK's contract, and the difference a caller can see.
    take as c_int
}

#[no_mangle]
pub extern "sysv64" fn AAsset_seek64(asset: *mut c_void, offset: i64, whence: c_int) -> i64 {
    let Some(asset) = (unsafe { asset.cast::<Asset>().as_mut() }) else {
        println!("shim: AAsset_seek64: a null asset was refused");
        return -1;
    };
    let base = match whence {
        0 => 0i64,                     // SEEK_SET
        1 => asset.offset as i64,      // SEEK_CUR
        2 => asset.bytes.len() as i64, // SEEK_END
        other => {
            println!(
                "shim: AAsset_seek64: whence {other} is not one of SEEK_SET, SEEK_CUR or SEEK_END"
            );
            return -1;
        }
    };
    let target = base.saturating_add(offset);
    if target < 0 {
        println!("shim: AAsset_seek64: a seek to {target} is before the start of the asset and was refused");
        return -1;
    }
    asset.offset = (target as usize).min(asset.bytes.len());
    asset.offset as i64
}

#[no_mangle]
pub extern "sysv64" fn AAsset_close(asset: *mut c_void) {
    if asset.is_null() {
        println!("shim: AAsset_close: a null asset was refused");
        return;
    }
    drop(unsafe { Box::from_raw(asset.cast::<Asset>()) });
}

/// The name of the asset a handle was opened from. Ours, for tests and diagnostics; the NDK has no such call.
#[no_mangle]
pub extern "sysv64" fn anyandroid_asset_name(asset: *mut c_void) -> *const c_char {
    match unsafe { asset.cast::<Asset>().as_ref() } {
        Some(asset) => asset.name.as_ptr() as *const c_char,
        None => std::ptr::null(),
    }
}
