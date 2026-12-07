//! The application's own dependency, bound at load and refused at call (docs/DECISIONS.md entry 94).
//!
//! The four ZSTD tracing hooks are not the C runtime's and not the platform's. The application links its
//! own zstd statically, and that library is what defines them, so the loader must not answer them as if
//! they were its own. They bind as stand-ins with their own class and their own reason: the load
//! completes, and the first call says the name belongs to the application's library.
//!
//! This is not support for zstd. Nothing here compresses or decompresses anything, and in a real run the
//! application's own library provides these four names.

use super::{Entry, APPDEP};

/// What a stand-in does when the object calls it: one line saying the name is the application's own
/// dependency, then the shim's own abort. The line is the report, so it says where the name comes from.
fn unimplemented(name: &str) -> ! {
    super::own::fail(
        "application dependency call",
        &format!(
            "{name} is from the application's own statically linked zstd, which this loader does not carry: in a real run the app's own library provides it, so this stand-in exists so the load can complete and the first call reports itself"
        ),
    )
}

macro_rules! stand_ins {
    ($( $name:ident ),* $(,)?) => {
        $(
            #[allow(clippy::missing_safety_doc, non_snake_case)]
            pub unsafe extern "sysv64" fn $name() -> ! {
                unimplemented(stringify!($name))
            }
        )*

        /// Every name in this module, in the order the list names them.
        pub fn entries() -> Vec<Entry> {
            vec![
                $( Entry { name: stringify!($name), addr: $name as *const () as usize, shape: APPDEP } ),*
            ]
        }
    };
}

stand_ins![
    ZSTD_trace_compress_begin,
    ZSTD_trace_compress_end,
    ZSTD_trace_decompress_begin,
    ZSTD_trace_decompress_end,
];
