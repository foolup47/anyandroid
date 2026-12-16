//! `dl_iterate_phdr`, answered from this loader's own module list on every host.
//!
//! Why it is not in `posix`: everything in that module forwards to a host C library, and this does not - the answer is the
//! list of modules this loader mapped, with each module's load bias and real program headers, which this loader recorded
//! itself. It was in `posix` by where it was written rather than by what it does, and that put the one name an unwinder
//! needs to find a module's `.eh_frame` behind `cfg(unix)`: a guest's own libgcc asks this question to discover a table
//! nobody registered by hand, so on Windows the answer was nothing and the guest's own frames were invisible to its own
//! unwinder (docs/DECISIONS.md entry 469).

use core::ffi::{c_int, c_void};

use super::{DLFIND, PHDR};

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

/// `struct dl_find_object` as `/usr/include/dlfcn.h` declares it on this host, at the offsets it gives its fields
/// (lines 200 to 218 of that header, read when this was written): flags, map start, map end, link map, the exception
/// handling data, then seven reserved words. The header guards two more fields, `dlfo_eh_dbase` and `dlfo_eh_count`, on
/// macros that come from `bits/dl_find_object.h`, which this host does not install; they are inside the reserved words
/// here and are zeroed with them, and entry 416 says so rather than pretending the layout is the same everywhere.
#[repr(C)]
pub struct DlFindObject {
    pub dlfo_flags: u64,
    pub dlfo_map_start: usize,
    pub dlfo_map_end: usize,
    pub dlfo_link_map: usize,
    pub dlfo_eh_frame: usize,
    pub dlfo_reserved: [u64; 7],
}

/// `int _dl_find_object(void *address, struct dl_find_object *result)`: found for an address inside an object this
/// loader mapped, and not-found for anything else (docs/DECISIONS.md entry 416).
///
/// Why it is found now and was not-found in entry 409: libgcc 12 and later ask this before they look for a frame's
/// unwind information, and on a host whose libgcc is built around that call a not-found answer can mean no frame table
/// is found at all rather than a fallback. The answer is scoped to this loader's own objects: an address outside them
/// still gets -1, so nothing about the host's own program changes.
///
/// What is filled: `dlfo_flags` 0, `dlfo_map_start` and `dlfo_map_end` from the object's load segments, `dlfo_link_map`
/// 0 because this loader has no link map to hand over, and `dlfo_eh_frame` from the object's `PT_GNU_EH_FRAME`, which is
/// the pointer a reader of this struct wants. Everything else is zero.
///
/// # Safety
///
/// `result` must point at a `struct dl_find_object` the caller owns; this writes it when the address is found.
pub unsafe extern "sysv64" fn _dl_find_object(
    address: *mut c_void,
    result: *mut DlFindObject,
) -> c_int {
    let at = address as usize;
    for (base, _, phdr, phnum) in crate::phdr_modules() {
        if phnum == 0 || result.is_null() {
            continue;
        }
        let mut low = usize::MAX;
        let mut high = 0usize;
        let mut eh_frame = 0usize;
        for index in 0..phnum {
            let entry = (phdr + index * 56) as *const u8;
            let kind = unsafe { std::ptr::read_unaligned(entry as *const u32) };
            let vaddr = unsafe { std::ptr::read_unaligned(entry.add(16) as *const u64) } as usize;
            let memsz = unsafe { std::ptr::read_unaligned(entry.add(40) as *const u64) } as usize;
            if kind == 1 {
                low = low.min(base + vaddr);
                high = high.max(base + vaddr + memsz);
            }
            if kind == 0x6474_e550 {
                eh_frame = base + vaddr;
            }
        }
        if low == usize::MAX || at < low || at >= high {
            continue;
        }
        unsafe {
            (*result).dlfo_flags = 0;
            (*result).dlfo_map_start = low;
            (*result).dlfo_map_end = high;
            (*result).dlfo_link_map = 0;
            (*result).dlfo_eh_frame = eh_frame;
            (*result).dlfo_reserved = [0; 7];
        }
        return 0;
    }
    -1
}

/// The names this module puts in the shim's table, on every host: the walk an unwinder uses to discover modules, and the
/// single-address lookup modern libgcc asks before it falls back to that walk. Both answer from the same list
/// (docs/DECISIONS.md entry 471).
pub fn entries() -> Vec<super::Entry> {
    vec![
        super::Entry {
            name: "dl_iterate_phdr",
            addr: dl_iterate_phdr as *const () as usize,
            shape: PHDR,
        },
        super::Entry {
            name: "_dl_find_object",
            addr: _dl_find_object as *const () as usize,
            shape: DLFIND,
        },
    ]
}
