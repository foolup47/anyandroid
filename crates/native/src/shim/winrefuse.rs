//! The socket names, refused at the call on Windows (docs/DECISIONS.md entry 300).
//!
//! Why this module exists at all: `ws2_32.lib` defines these thirteen names, so the shim cannot define them in the
//! process image - the linker refuses the second definition, and it is right to. What the guest's import binds to is
//! not the image's symbol, though: the loader resolves a guest's undefined name through its own host table
//! (`Loader::resolve` in `crates/native/src/lib.rs`, filled from `shim::table()`), so the binding is ours to choose.
//! These entries are that choice: the name binds, and the call refuses with a line that says which stack it is.
//!
//! What it does NOT do: implement a socket. A socket call needs the host's handle type and its own address structs, and
//! this host's are not bionic's. A guest that reaches one of these stops with a message rather than being handed
//! Winsock's ABI, which would answer with the wrong layout and look like a working call.

use super::{Entry, REFUSED_PLATFORM};

fn unimplemented(name: &str) -> ! {
    super::own::fail(
        "socket call",
        &format!(
            "{name} is from the host's socket stack, which is not implemented on this platform: a socket call needs the host's handle type and its own address structs, and this host's are not bionic's, so the name is bound and refuses at the call rather than answering with the wrong layout"
        ),
    )
}

macro_rules! refusals {
    ($( $name:ident ),* $(,)?) => {
        $(
            #[allow(clippy::missing_safety_doc, non_snake_case)]
            pub unsafe extern "sysv64" fn $name() -> ! {
                unimplemented(stringify!($name))
            }
        )*

        /// Every name in this module. The ABI name is the table key; the Rust function's symbol is mangled, so
        /// nothing here collides with the platform's import library.
        pub fn entries() -> Vec<Entry> {
            vec![
                $( Entry { name: stringify!($name), addr: $name as *const () as usize, shape: REFUSED_PLATFORM } ),*
            ]
        }
    };
}

refusals!(
    bind,
    connect,
    freeaddrinfo,
    getaddrinfo,
    getpeername,
    getsockname,
    getsockopt,
    recv,
    recvfrom,
    select,
    send,
    sendto,
    setsockopt,
);
