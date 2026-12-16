//! The names the shim's shared object forwards to the host, carried by the table too (docs/DECISIONS.md entry 496).
//!
//! The same question is asked twice in this tree: `dlopen` resolves a guest's imports against the shim's shared object,
//! and this loader resolves them against `shim::table()`. Entry 495 measured the difference over the luanti census - 256
//! names the shared object answered and the table did not - and almost all of them are the column
//! `crates/shim/build.rs` calls `host`: names the guest imports, that neither this shim nor the guest's own objects
//! define, and that the host's libraries do.
//!
//! The list is generated, not written here. `scripts/shim-forwards.py` reads the shim's own `exports-report.txt` and
//! writes `hostforwards_gen.rs` from its `host` lines, so a name is in this table because the build put it in that column.
//! Each one is resolved with `dlsym(RTLD_DEFAULT, ...)` when the table is built, which is the host's own definition - the
//! same one the shared object's forwarder reaches with `RTLD_NEXT` from inside the shared object.
//!
//! Linux only for now, and the reason is a measurement rather than a preference: on this host the names resolve, and the
//! value row can be held by the gate. On Windows the C runtime's names are not these and the resolution is a different
//! question, which is entry 496's next step rather than something to assume here.

#[cfg(unix)]
include!("hostforwards_gen.rs");

#[cfg(unix)]
mod resolve {
    use std::ffi::{c_char, c_void};

    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    /// `RTLD_DEFAULT`: the process's global scope, which is where the host's own C library is.
    const RTLD_DEFAULT: *mut c_void = std::ptr::null_mut();

    /// Every generated name with the host's address for it, and zero for a name this host does not have.
    ///
    /// A zero is kept rather than dropped so the caller can say which names were generated and did not resolve: a name
    /// the build classified `host` on a host that does not export it is a fact about the host, not a name to hide.
    pub fn entries() -> impl Iterator<Item = (&'static str, usize)> {
        super::HOST_FORWARDS.iter().map(|name| {
            let c = std::ffi::CString::new(*name).expect("a symbol name with no interior nul");
            let p = unsafe { dlsym(RTLD_DEFAULT, c.as_ptr()) };
            (*name, p as usize)
        })
    }
}

/// The generated names and the host's addresses, empty on a target this has not been measured on.
pub fn entries() -> Vec<(&'static str, usize)> {
    #[cfg(unix)]
    {
        resolve::entries().collect()
    }
    #[cfg(not(unix))]
    {
        Vec::new()
    }
}
