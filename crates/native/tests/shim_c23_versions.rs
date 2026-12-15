//! The C23 `strto*` names, answered at the version a glibc 2.38 guest asks for.
//!
//! Why it exists: the throw row's guest was built on Ubuntu 24.04 and imports `__isoc23_strtoul@GLIBC_2.38`. On a Linux
//! host the process's own libc answered the reference before the shim was asked, so the gap was invisible there and the
//! load failed the first time the same guest ran on a host with no libc behind it
//! (docs/DECISIONS.md entry 463).
//!
//! Unix only, and that is the finding of entry 464: `pub mod posix` is itself `cfg(unix)`, so on a Windows target these
//! six names are not in the table at all and this assertion would be false by construction. The shim's posix surface
//! exists only where there is a host libc to forward to, which is why a glibc-linked guest cannot load on Windows
//! whatever version node we answer.
#![cfg(unix)]

#[test]
fn the_c23_strto_family_is_answered_at_the_version_glibc_binds_it_to() {
    let host = anyandroid_native::shim::table();
    for name in [
        "__isoc23_strtol",
        "__isoc23_strtoul",
        "__isoc23_strtoll",
        "__isoc23_strtoull",
        "__isoc23_strtoimax",
        "__isoc23_strtoumax",
    ] {
        assert!(
            host.lookup(name, Some("GLIBC_2.38")).is_some(),
            "{name} is not answered at GLIBC_2.38, so a guest built against glibc 2.38's headers does not load"
        );
    }
    // The control: a version the shim does not answer, which must not be found. A table that answered every version
    // would pass the loop above without carrying a version node at all.
    assert!(
        host.lookup("__isoc23_strtoul", Some("GLIBC_9.99"))
            .is_none(),
        "the table answered a version node nothing states, so the loop above proves nothing"
    );
}
