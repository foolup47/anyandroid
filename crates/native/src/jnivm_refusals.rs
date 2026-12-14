// Generated from fixtures/jni/jni.h by `python3 scripts/jni-table.py --emit-vm`; do not edit by hand.
//
// The JavaVM interface table's entries, one refusal per index, so a native that calls an entry this tree does
// not answer is told which one it called (docs/DECISIONS.md entry 371).

use core::ffi::c_void;

/// The number of entries in the JavaVM interface table: indices 0 to 7.
pub const ENTRIES: usize = 8;

/// Print the entry a native called and end the process.
pub(crate) fn refuse_named(index: usize, name: &str) -> ! {
    eprintln!(
        "jni: a native called JavaVM entry {index} ({name}), which this tree does not answer; nothing here \
attaches a thread or answers an environment through the JavaVM table yet, and a guessed answer would be a \
plausible wrong one"
    );
    std::process::abort()
}

unsafe extern "C" fn refuse_0(_vm: *mut c_void) -> ! {
    refuse_named(0, "reserved0")
}

unsafe extern "C" fn refuse_1(_vm: *mut c_void) -> ! {
    refuse_named(1, "reserved1")
}

unsafe extern "C" fn refuse_2(_vm: *mut c_void) -> ! {
    refuse_named(2, "reserved2")
}

unsafe extern "C" fn refuse_3(_vm: *mut c_void) -> ! {
    refuse_named(3, "DestroyJavaVM")
}

unsafe extern "C" fn refuse_4(_vm: *mut c_void) -> ! {
    refuse_named(4, "AttachCurrentThread")
}

unsafe extern "C" fn refuse_5(_vm: *mut c_void) -> ! {
    refuse_named(5, "DetachCurrentThread")
}

unsafe extern "C" fn refuse_6(_vm: *mut c_void) -> ! {
    refuse_named(6, "GetEnv")
}

unsafe extern "C" fn refuse_7(_vm: *mut c_void) -> ! {
    refuse_named(7, "AttachCurrentThreadAsDaemon")
}

/// The refusal for every index, in the header's order.
pub(crate) static REFUSALS: [unsafe extern "C" fn(*mut c_void) -> !; 8] = [
    refuse_0, refuse_1, refuse_2, refuse_3, refuse_4, refuse_5, refuse_6, refuse_7,
];
