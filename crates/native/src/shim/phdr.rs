//! `dl_iterate_phdr`, answered from this loader's own module list on every host.
//!
//! Why it is not in `posix`: everything in that module forwards to a host C library, and this does not - the answer is the
//! list of modules this loader mapped, with each module's load bias and real program headers, which this loader recorded
//! itself. It was in `posix` by where it was written rather than by what it does, and that put the one name an unwinder
//! needs to find a module's `.eh_frame` behind `cfg(unix)`: a guest's own libgcc asks this question to discover a table
//! nobody registered by hand, so on Windows the answer was nothing and the guest's own frames were invisible to its own
//! unwinder (docs/DECISIONS.md entry 469).

use core::ffi::{c_int, c_void};

use super::PHDR;

/// The struct a `dl_iterate_phdr` callback is handed, in the order and at the offsets glibc's `<link.h>` gives
/// its fields: the load bias, the object's name, its program headers and how many, then the four fields glibc
/// added for its own bookkeeping (docs/DECISIONS.md entry 404).
///
/// An unwinder reads exactly the first four: it compares the program counter with the object's load segments
/// and looks for `PT_GNU_EH_FRAME` among the program headers. A wrong bias here does not fail, it unwinds in
/// the wrong place, so the bias is the one this loader wrote into the module's relocations and nothing else.
#[repr(C)]
pub struct DlPhdrInfo {
    pub dlpi_addr: usize,
    pub dlpi_name: *const i8,
    pub dlpi_phdr: *const u8,
    pub dlpi_phnum: u16,
    pub dlpi_adds: u64,
    pub dlpi_subs: u64,
    pub dlpi_tls_modid: usize,
    pub dlpi_tls_data: *mut c_void,
}

/// Walk the objects this loader registered, calling the object's own callback once per object.
///
/// The callback is the guest's code and runs under the guest's convention, so it is declared `sysv64` rather
/// than `C`: on a Windows host `C` would be the Windows convention and the guest's argument registers would
/// not be the ones it reads. A null callback walks nothing and returns 0, as glibc does. A callback that
/// returns non-zero stops the walk and its value is this call's value; otherwise the walk returns 0.
///
/// What the walk covers: every module this loader registered, in the order it registered them, each under the
/// name it registered. There is no entry for the process's own main object, because that object is this host's
/// program and not one this loader mapped: `dlpi_name` is the empty string for a main object in the ABI, and a
/// guest here is never the main object, so no entry carries an empty name (entry 404).
///
/// # Safety
///
/// The callback is the caller's code and is called once per mapped object with a pointer to a struct that lives
/// for that one call; a callback that keeps `dlpi_name` or `dlpi_phdr` past its return reads memory this function
/// no longer owns. The pointers are the module's real load bias and program headers, so a callback that writes
/// through them writes into the loaded object.
pub unsafe extern "sysv64" fn dl_iterate_phdr(
    callback: Option<unsafe extern "sysv64" fn(*mut DlPhdrInfo, usize, usize) -> c_int>,
    data: usize,
) -> c_int {
    let Some(callback) = callback else { return 0 };
    // Only objects this loader mapped: a module registered as a stand-in for a name the process provides from
    // its own code has no load bias and no program headers, and handing an unwinder a zero bias with no program
    // headers would put an object in its walk that is not there. It is not skipped silently: entry 404 says the
    // walk covers mapped objects only.
    let modules: Vec<_> = crate::phdr_modules()
        .into_iter()
        .filter(|(_, _, _, phnum)| *phnum > 0)
        .collect();
    // The names have to outlive the walk: a callback may keep the pointer for as long as it is called, and the
    // bytes have to be NUL-terminated because that is what `dlpi_name` is.
    let names: Vec<Vec<u8>> = modules
        .iter()
        .map(|(_, name, _, _)| {
            let mut bytes = name.as_bytes().to_vec();
            bytes.push(0);
            bytes
        })
        .collect();
    for (index, (base, _, phdr, phnum)) in modules.iter().enumerate() {
        let mut info = DlPhdrInfo {
            dlpi_addr: *base,
            dlpi_name: names[index].as_ptr() as *const i8,
            dlpi_phdr: *phdr as *const u8,
            dlpi_phnum: *phnum as u16,
            dlpi_adds: modules.len() as u64,
            dlpi_subs: 0,
            dlpi_tls_modid: 0,
            dlpi_tls_data: core::ptr::null_mut(),
        };
        // Three arguments, not two: glibc's callback takes the struct, the size of the struct and the caller's own
        // pointer. Calling it with two put the caller's pointer in the size slot and left the third argument holding
        // whatever the register happened to have, which is what a guest's unwinder dereferenced (entry 406).
        let answer = unsafe { callback(&mut info, core::mem::size_of::<DlPhdrInfo>(), data) };
        if answer != 0 {
            return answer;
        }
    }
    0
}

/// The name this module puts in the shim's table, on every host.
pub fn entries() -> Vec<super::Entry> {
    vec![super::Entry {
        name: "dl_iterate_phdr",
        addr: dl_iterate_phdr as *const () as usize,
        shape: PHDR,
    }]
}
