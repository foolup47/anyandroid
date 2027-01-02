//! The shim: the names an Android object cannot live without, answered from the host's own C runtime
//! (docs/DECISIONS.md entries 89, 90 and 92).
//!
//! Nothing here is reimplemented. A forwarded name is a `sysv64` trampoline, the convention the object
//! calls with, that calls the host's own function through the host's own convention. That split is not
//! decoration: on a Linux host the two conventions are the same one, and on a Windows host they are not,
//! so a pointer straight at the CRT's `memcpy` would hand it the first argument in a register it never
//! reads (entry 83, in the other direction).
//!
//! The table is one place, and it is a decision per name rather than a policy: every name carries the
//! shape that makes it safe to bind, and every name the loader refuses carries the measurement that makes
//! it unsafe. `entries()` is what the loader offers, `refusals()` is what it does not, and the probe
//! prints both, so a reader can audit a name instead of trusting a total.

pub mod appdep;
pub mod atexit;
pub mod bionic;
pub mod c23;
pub mod crt;
pub mod env;
pub mod hostforwards;
pub mod jni;
pub mod math;
pub mod own;
pub mod phdr;
pub mod platform;
pub mod pthread;
pub mod refuse;
pub mod stdio;
pub mod syscall;
mod trace_args;
pub mod trap;
pub mod traps;
pub mod variadic;

#[cfg(unix)]
pub mod posix;

#[cfg(unix)]
pub mod time;

#[cfg(windows)]
pub mod winclock;

pub mod winconf;
pub mod winlocale;
pub mod winrefuse;

use crate::Host;

/// The version every Bionic import carries. A reference like `memcpy@LIBC` matches only an entry at that
/// version, and a real Android object carries the version on its libc imports (311 of one object's 348,
/// entry 89), so the shim answers both forms: unversioned for an object built without versions, and
/// `@LIBC` for the objects Android actually produces.
pub const BIONIC_VERSION: &str = "LIBC";

/// What the shim promises about a name's arguments and its return, in one line.
#[derive(Clone, Copy)]
pub struct Shape {
    /// The kind of argument list, for a table that is read rather than grepped.
    pub class: &'static str,
    /// Why binding it is safe, in the terms the decision was made in.
    pub why: &'static str,
}

/// One name the loader offers.
pub struct Entry {
    pub name: &'static str,
    pub addr: usize,
    pub shape: Shape,
}

pub const BUFFERS: Shape = Shape {
    class: "buffers",
    why: "pointers to buffers the caller owns and a count of bytes; the host reads or writes exactly those bytes",
};
pub const STRINGS: Shape = Shape {
    class: "strings",
    why: "pointers to NUL-terminated strings the caller owns",
};
pub const SCALARS: Shape = Shape {
    class: "scalars",
    why: "scalars only, and each one the same width on both sides",
};
pub const DOUBLE: Shape = Shape {
    class: "double",
    why: "double in, double out: the same width and the same IEEE format on both sides",
};
pub const FLOAT: Shape = Shape {
    class: "float",
    why: "float in, float out: the same width and the same IEEE format on both sides",
};
pub const TIME: Shape = Shape {
    class: "Bionic struct tm *",
    why: "a struct the caller allocates, filled field by field in Bionic's layout from the host's own answer: the object reads the fields at the offsets its header gives them, so the bytes have to be Bionic's struct and not this host's",
};
pub const FILE: Shape = Shape {
    class: "Bionic FILE *",
    why: "a FILE this shim allocates in Bionic's layout, hands to the object and never lets the host see: the object indexes `__sF` itself, so the bytes at that address have to be the header's struct, and the host's stdio never touches them",
};
pub const PLATFORM: Shape = Shape {
    class: "platform stand-in",
    why: "a name from the platform's own window, graphics or audio stack, bound so the load can complete: the call records the name and the stack it belongs to and fails through the shim's own abort path, which is tolerance at load and refusal at call, not support",
};
/// A name the platform's own libraries define, which the image therefore cannot define, bound so a guest's import
/// resolves and refused at the call (docs/DECISIONS.md entry 300). Different from PLATFORM because the reason is not
/// "the stack is unimplemented" but "the platform owns the ABI name and its answer would be the wrong layout".
pub const REFUSED_PLATFORM: Shape = Shape {
    class: "platform-owned name, refused at call",
    why: "a name the platform's own import library defines, so the process image cannot define it: the loader binds the guest's import to a stub here, and the call records the name and fails through the shim's own abort path rather than reaching the platform's ABI with a layout that is not bionic's",
};
pub const APPDEP: Shape = Shape {
    class: "application dependency stand-in",
    why: "a name the application's own statically linked library defines, not the C runtime and not the platform, bound so the load can complete: the call records the name and fails through the shim's own abort path, and in a real run the application's own library is what provides it",
};
pub const ATEXIT: Shape = Shape {
    class: "the C++ ABI's atexit list",
    why: "the loader's own registration list: a handler, its argument and the dso it belongs to, run in the reverse of the order they were registered when that dso is finalized, and every handler when finalize is called with a null dso, because the host's list would run at the host's exit with the host's dso handle and the MSVC CRT exports neither name",
};
pub const PTHREAD: Shape = Shape {
    class: "a pthread the shim owns",
    why: "the object's own pthread call, answered here in Bionic's layout rather than forwarded: the mutex and key state is this shim's, the thread handle is one it made, and the start routine runs with the object's convention, because the host's pthread types are its own and the host's thread exit is not ours to observe",
};
pub const VARIADIC: Shape = Shape {
    class: "variadic, forwarded",
    why: "an entry whose arguments the object passes under its own convention: the stub saves the six general and eight vector registers, builds the va_list the object's convention describes, and hands it to the host's own formatted function, so the object's argument list is read once and formatted by the host rather than by a formatter of this shim's own",
};
pub const SYSCALL: Shape = Shape {
    class: "one syscall number",
    why: "a variadic dispatcher answered for one number only: 186 (gettid) returns the host's id for the calling thread and every other number prints itself and ends the process, so no number is answered by a guess",
};
pub const DATA: Shape = Shape {
    class: "data symbol",
    why: "not a function: Bionic's `__sF` array of three FILE objects, which the object takes the address of and indexes, so what this name answers with is the bytes of the layout in `shim::bionic`",
};
pub const LOCALE: Shape = Shape {
    class: "opaque locale_t",
    why: "an opaque locale handle the caller gets from this family and hands back to it",
};
pub const C23: Shape = Shape {
    class: "a C23 form of a C function",
    why: "the same call with the same arguments and the same answer as the plain name, bound to the host's own plain function: the one difference is that the C23 form accepts a `0b` binary prefix when the base is 0 or 2 and the host's plain function does not, so a guest that relies on that prefix gets a value it did not ask for, which is stated rather than hidden (docs/DECISIONS.md entry 408)",
};
pub const DLFIND: Shape = Shape {
    class: "an answered not-found",
    why: "the call asks where the object containing an address is, and this shape answers not-found on purpose: libgcc 12 and later ask it before they fall back, and the fallback is `dl_iterate_phdr`, which this shim answers with the bias it recorded. Answering found would mean filling glibc's struct dl_find_object, and a wrong one of those is a wrong unwind rather than a missing one (docs/DECISIONS.md entry 409)",
};
pub const PHDR: Shape = Shape {
    class: "a loaded-object walk",
    why: "the callback is the object's own code and this shim calls it with the object's convention, once per object this loader registered, handing it a struct in the layout glibc's header gives it: the load bias this loader wrote, the name, the program headers and their count, so an unwinder reads the same fields it reads on a Linux host; the walk stops when the callback returns non-zero and the callback's value is the return",
};
pub const HANDLE: Shape = Shape {
    class: "opaque handle",
    why: "a handle the caller only passes back, or a pointer to memory the caller owns",
};
pub const CHECKED: Shape = Shape {
    class: "checked buffers",
    why: "the fortify variant: the same buffers plus the destination's size, checked here and then copied",
};
pub const ADAPTER: Shape = Shape {
    class: "adapter",
    why: "the comparator is the object's own code: the shim sorts or searches and calls it with the object's convention",
};
pub const STAMP: Shape = Shape {
    class: "caller's struct",
    why:
        "a caller-owned struct this shim fills in the layout the object expects, two 64-bit fields",
};
pub const WIDE: Shape = Shape {
    class: "wide characters",
    why: "wchar_t is 4 bytes on this host, which is what Bionic's is, so the code units are the same width",
};

/// The names the loader offers, in the order the table holds them.
pub fn entries() -> Vec<Entry> {
    let mut out = Vec::new();
    out.extend(crt::entries());
    out.extend(math::entries());
    out.extend(own::entries());
    out.extend(stdio::entries());
    out.extend(platform::entries());
    // On every host: the answer is this loader's own module list, not the host's (docs/DECISIONS.md entry 469).
    out.extend(phdr::entries());
    // The C23 strto* family, parsed here so it answers the same way on a host with no C library (entry 471).
    out.extend(c23::entries());
    // The environment this loader owns, on every host (entry 472).
    out.extend(env::entries());
    out.extend(appdep::entries());
    out.extend(atexit::entries());
    out.extend(pthread::entries());
    out.extend(syscall::entries());
    out.extend(variadic::entries());
    #[cfg(windows)]
    out.extend(winrefuse::entries());
    // `sysconf`'s two measured codes, answered from Win32; every other code still refuses and says so (entry 724).
    out.extend(winconf::entries());
    out.extend(winlocale::entries());
    #[cfg(unix)]
    out.extend(posix::entries());
    #[cfg(unix)]
    out.extend(time::entries());
    out
}

/// How many names the loader offers on this host.
pub fn count() -> usize {
    entries().len()
}

/// The floor the probe's check compares the count against: the property is that the table is a real slice
/// of a C runtime rather than a token list, and that property has to hold on every host the loader runs
/// on. So the number is one, not one per host: this host offered 212 names and Windows offered 98 when the
/// floor was set (entry 91), this host offers 257 now (entry 101), and 90 is below all of them. It is a floor and not a target: nothing here counts the table as complete, and a
/// name that cannot be answered from the host is refused in `refuse` rather than added to reach a number.
pub const MIN_TABLE_NAMES: usize = 90;

/// Whether a count of names clears the floor. A predicate rather than a comparison written into the probe,
/// so both hosts' counts are exercised by a test that runs on either host (entry 91).
pub fn meets_floor(count: usize) -> bool {
    count >= MIN_TABLE_NAMES
}

/// The names the loader offers, unversioned and at `LIBC`, for a caller that compares them with an
/// object's imports.
pub fn names() -> Vec<String> {
    let mut out = Vec::new();
    for e in entries() {
        out.push(e.name.to_string());
        out.push(format!("{}@{BIONIC_VERSION}", e.name));
    }
    out
}

/// The names that bind but do not work: the application-dependency stand-ins, unversioned and at `LIBC`,
/// kept apart from the platform ones because the reason they are stand-ins is a different reason (entry 94).
pub fn appdep_names() -> Vec<String> {
    let mut out = Vec::new();
    for e in entries() {
        if e.shape.class == APPDEP.class {
            out.push(e.name.to_string());
            out.push(format!("{}@{BIONIC_VERSION}", e.name));
        }
    }
    out
}

/// The names that bind but do not work: the platform stand-ins, unversioned and at `LIBC`, so a caller
/// can count what the table offers against what it implements (entry 93).
pub fn platform_names() -> Vec<String> {
    let mut out = Vec::new();
    for e in entries() {
        if e.shape.class == PLATFORM.class {
            out.push(e.name.to_string());
            out.push(format!("{}@{BIONIC_VERSION}", e.name));
        }
    }
    out
}

/// The table as a host table: every name unversioned and at `LIBC`.
pub fn table() -> Host {
    stdio::init();
    let mut host = Host::new();
    // The names the shim's shared object forwards to the host, so a guest that imports one resolves it through this
    // table the way it resolves through `dlopen` (docs/DECISIONS.md entry 496). Generated from the shim's own exports
    // report; a name that does not resolve on this host is skipped rather than added as a zero.
    // Three rungs, in this order: what this slice implements, then the trap column, then the host's own names. The
    // exclusion sets are what make the order hold - a name a higher rung answers is never taken from a lower one, so a
    // table cannot silently hand a guest the host's `malloc` when this slice has its own (docs/DECISIONS.md entry 497).
    let implemented: std::collections::BTreeSet<&str> = entries().iter().map(|e| e.name).collect();
    let mut trapped: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for (name, addr) in traps::entries() {
        if implemented.contains(name) {
            continue;
        }
        trapped.insert(name);
        host.add(name, addr).add_version(name, BIONIC_VERSION, addr);
    }
    for (name, addr) in hostforwards::entries() {
        if addr != 0 && !implemented.contains(name) && !trapped.contains(name) {
            host.add(name, addr).add_version(name, BIONIC_VERSION, addr);
        }
    }
    for e in entries() {
        host.add(e.name, e.addr)
            .add_version(e.name, BIONIC_VERSION, e.addr);
        // glibc 2.38's headers bind the strto* family to the __isoc23_* names, so a guest built against them imports
        // `__isoc23_strtoul@GLIBC_2.38` and the like. Answering those names unversioned only was enough on a Linux host,
        // where the process's own libc answered the reference first, and it failed the moment the same guest was loaded
        // on a host with no libc to fall back on: "symbol: __isoc23_strtoul@GLIBC_2.38 is undefined in the object and
        // neither libc.so.6, ld-linux-x86-64.so.2 nor the host's table provides it" (docs/DECISIONS.md entry 463).
        if e.name.starts_with("__isoc23_strto") {
            host.add_version(e.name, "GLIBC_2.38", e.addr);
        }
    }
    // The export-call trace, when `ANYANDROID_TRACE_CALLS` is set: one thunk per name that prints which export the guest
    // called and where it returns to, then jumps to the export (docs/DECISIONS.md entry 861). It is a diagnostic, so a
    // page it cannot reserve leaves the table exactly as it was rather than making every call fail.
    if crate::call_trace::enabled() {
        match crate::call_trace::Thunks::new(host.len()) {
            Ok(mut thunks) => {
                let mut failure: Option<String> = None;
                host.map_addresses(|name, addr| match thunks.add(name, addr) {
                    Ok(at) => at,
                    Err(e) => {
                        failure.get_or_insert(e);
                        addr
                    }
                });
                if let Some(e) = failure {
                    eprintln!("call trace: a thunk could not be made, so the names after it are untraced: {e}");
                }
            }
            Err(e) => eprintln!("call trace: no page for the thunks, so no call is traced: {e}"),
        }
    }
    host
}

/// The names this slice does not offer, and why, for a report that predates the widened table. The two
/// C++ ABI names are in `refuse` with the rest now.
pub const DEFERRED: &[(&str, &str)] = &[
    (
        "__cxa_atexit",
        "the C++ ABI's atexit machinery needs a registration list whose ordering, dso handle and thread safety are the loader's to own; glibc exports it and the MSVC CRT exports neither name, so 'from the host's own C runtime' is not available the same way on both hosts",
    ),
    (
        "__cxa_finalize",
        "the other half of the same list: it walks the registrations a destructor-time call left behind",
    ),
];

/// The names the loader refuses on this host, grouped by the reason, each with the measurement that makes
/// it unsafe. A name the object imports and this list does not name is a name the loader has not decided
/// about, and the measurement row fails on one.
pub fn refusals() -> Vec<refuse::Group> {
    refuse::groups()
}

/// The names whose call ends the process rather than returning, with the reason and the host it happens on
/// (docs/DECISIONS.md entry 102). A probe row that calls one of these inline is a row that cannot report what
/// it measured, so the probe job's rows are checked against this list: each name a row's object imports has to
/// be either absent from this list or declared as observed in a child of the row.
///
/// The host field says where the refusal happens: `any` on both, `this host` on this one, `windows` on the
/// MSVC runtime. A name can be in the list for a host this process is not running on, and that is the point:
/// the rows that load these objects run on both.
pub fn call_refusals() -> Vec<(String, &'static str, &'static str)> {
    let mut out: Vec<(String, &'static str, &'static str)> = Vec::new();
    for name in platform_names() {
        out.push((
            name,
            "a platform stand-in: the call names the stack it belongs to and ends the process",
            "any",
        ));
    }
    for name in appdep_names() {
        out.push((
            name,
            "an application-dependency stand-in: the call says the name is the application's own library and ends the process",
            "any",
        ));
    }
    // The variadic forwards, on the host whose `va_list` is not the object's structure: the entry is in the
    // table on both, and only the forward behind it differs.
    let variadic_host = if cfg!(unix) { "windows" } else { "this host" };
    for name in [
        "snprintf",
        "printf",
        "__android_log_print",
        "vsnprintf",
        "vsprintf",
    ] {
        out.push((
            name.to_string(),
            "the variadic forward: the va_list the object built is not the structure this host's formatter reads",
            variadic_host,
        ));
    }
    out.push((
        "pthread_exit".to_string(),
        "this host has no pthread_exit, so a start routine that calls it ends the process",
        if cfg!(unix) { "windows" } else { "this host" },
    ));
    out.push((
        "__read_chk".to_string(),
        "the fortify check on a read: the call ends the process when the length exceeds the buffer",
        "any",
    ));
    out
}

/// The widths the refusal reasons turn on, measured on this host rather than asserted.
pub fn host_sizes() -> Vec<(&'static str, usize)> {
    vec![
        ("pointer", core::mem::size_of::<*const u8>()),
        ("size_t", core::mem::size_of::<usize>()),
        ("long", core::mem::size_of::<core::ffi::c_long>()),
        ("wchar_t", core::mem::size_of::<Wchar>()),
        ("time_t", core::mem::size_of::<i64>()),
    ]
}

/// The host's `wchar_t`, named so its width can be measured: 4 bytes on Linux and on Android, 2 in the
/// MSVC C runtime.
#[cfg(unix)]
pub type Wchar = i32;
#[cfg(windows)]
pub type Wchar = u16;

#[cfg(test)]
mod tests {
    use super::*;

    /// The floor is one number and it admits both counts the two hosts printed: 212 here and 98 on Windows
    /// (docs/DECISIONS.md entry 91, where the Windows job failed on a check whose floor was a Linux count).
    /// The test passes those counts through the predicate as numbers, so the 98 path is checked by a suite
    /// that runs on Linux, and a future edit that made the floor host-specific or that shrank the table into
    /// a stub fails here instead of in one host's CI job.
    #[test]
    fn the_floor_admits_both_hosts_counts_and_rejects_a_token_list() {
        assert!(meets_floor(212), "the Linux count, entry 91");
        assert!(meets_floor(98), "the Windows count, entry 91");
        assert!(meets_floor(MIN_TABLE_NAMES), "the floor itself");
        assert!(!meets_floor(MIN_TABLE_NAMES - 1), "one below the floor");
        assert!(!meets_floor(10), "a token list");
        assert!(!meets_floor(0), "an empty table");
        assert!(
            meets_floor(count()),
            "the table on this host: {} names against a floor of {MIN_TABLE_NAMES}",
            count()
        );
    }
}
