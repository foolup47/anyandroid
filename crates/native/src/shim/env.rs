//! The guest's environment: an array this loader owns, empty by default.
//!
//! Why not the host's `getenv`: a host with a C library has one and a host without does not, so forwarding made these two
//! names unix-only, and a name answered by forwarding is a name this tree does not really provide. An environment the
//! loader owns answers the same way on every host (docs/DECISIONS.md entry 472).
//!
//! What a guest sees today: nothing. The array starts empty and nothing populates it, which is a decision rather than an
//! omission - what a guest is allowed to see of the host's environment is a question about the host's secrets, and it is
//! not answered here. A name that is not in the array answers null because it is not there, which is the standard's own
//! answer, not a placeholder. `set` exists so the tests can show both directions, and so the decision has somewhere to go
//! when it is taken.

use super::{Entry, STRINGS};

/// The most variables a guest's environment can hold.
const MAX: usize = 64;

/// One variable: a name and a value, each NUL-terminated, both owned by the loader for as long as the process lives.
#[derive(Clone, Copy)]
pub struct Variable {
    name: &'static [u8],
    value: &'static [u8],
}

/// What a guest sees, and why each name is here: the four an Android process is given to find its own directories and to
/// run without a locale surprise, and nothing else. A guest never sees the host's environment - the machine's `PATH` and
/// whatever else is in it belongs to the host, not to someone else's code (docs/DECISIONS.md entry 473).
const SEED: [Variable; 5] = [
    Variable {
        name: b"ANDROID_ROOT\0",
        value: b"/system\0",
    },
    Variable {
        name: b"ANDROID_DATA\0",
        value: b"/data\0",
    },
    Variable {
        name: b"TMPDIR\0",
        value: b"/data/local/tmp\0",
    },
    Variable {
        name: b"LANG\0",
        value: b"C\0",
    },
    Variable {
        name: b"PATH\0",
        value: b"/system/bin:/system/xbin\0",
    },
];

/// The environment itself: the seed, once, and then whatever the loader adds. A `Mutex` rather than a `static mut` so that
/// reading it is not an unsafe operation the caller has to reason about, and so a second thread asking the same question
/// is not a data race.
static ENVIRONMENT: std::sync::OnceLock<std::sync::Mutex<Vec<Variable>>> =
    std::sync::OnceLock::new();

fn environment() -> &'static std::sync::Mutex<Vec<Variable>> {
    ENVIRONMENT.get_or_init(|| std::sync::Mutex::new(SEED.to_vec()))
}

/// Put a variable in the guest's environment. The bytes must outlive the process; the caller passes NUL-terminated
/// slices.
///
/// Nothing in the loader calls this yet: it exists for the tests that show both directions, and for the decision about
/// what a guest may see.
pub fn set(name: &'static [u8], value: &'static [u8]) {
    let mut environment = environment().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = environment.iter_mut().find(|v| v.name == name) {
        slot.value = value;
        return;
    }
    if environment.len() < MAX {
        environment.push(Variable { name, value });
    }
}

/// Look one name up. The answer points into the loader's own storage, so it lives as long as the process does, which is
/// what a caller of `getenv` is entitled to assume until the next call that changes the environment.
fn lookup(name: *const i8) -> *mut i8 {
    if name.is_null() {
        return core::ptr::null_mut();
    }
    let wanted = unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes_with_nul();
    let environment = environment().lock().unwrap_or_else(|e| e.into_inner());
    match environment.iter().find(|v| v.name == wanted) {
        Some(variable) => variable.value.as_ptr() as *mut i8,
        None => core::ptr::null_mut(),
    }
}

/// `char *getenv(const char *name)`: the value this loader holds for that name, or null when it holds none.
///
/// # Safety
///
/// `name` must be a NUL-terminated string the caller owns.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn getenv(name: *const i8) -> *mut i8 {
    lookup(name)
}

/// `char *secure_getenv(const char *name)`: the same answer, because there is no privilege to drop - the environment is
/// the loader's own and a guest sees exactly what it was given (docs/DECISIONS.md entry 472).
///
/// # Safety
///
/// `name` must be a NUL-terminated string the caller owns.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn secure_getenv(name: *const i8) -> *mut i8 {
    lookup(name)
}

/// The two names, on every host.
pub fn entries() -> Vec<Entry> {
    vec![
        Entry {
            name: "getenv",
            addr: getenv as *const () as usize,
            shape: STRINGS,
        },
        Entry {
            name: "secure_getenv",
            addr: secure_getenv as *const () as usize,
            shape: STRINGS,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn a_name_that_is_not_set_answers_null() {
        let name = CString::new("ANYANDROID_NOT_SET").unwrap();
        assert!(unsafe { getenv(name.as_ptr()) }.is_null());
        assert!(unsafe { secure_getenv(name.as_ptr()) }.is_null());
    }

    #[test]
    fn the_seed_is_what_a_guest_sees() {
        for (name, expected) in [
            ("ANDROID_ROOT", "/system"),
            ("ANDROID_DATA", "/data"),
            ("TMPDIR", "/data/local/tmp"),
            ("LANG", "C"),
        ] {
            let wanted = CString::new(name).unwrap();
            let answer = unsafe { getenv(wanted.as_ptr()) };
            assert!(!answer.is_null(), "{name} is not in the seed");
            assert_eq!(
                unsafe { std::ffi::CStr::from_ptr(answer) }
                    .to_str()
                    .unwrap(),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn a_variable_that_exists_only_in_the_host_environment_does_not_come_back() {
        // The property this whole module exists for: the host's environment is the host's, and a guest asking for a name
        // that only the host has gets null rather than the host's value (docs/DECISIONS.md entry 473).
        std::env::set_var("ANYANDROID_HOST_ONLY", "leaked");
        assert_eq!(
            std::env::var("ANYANDROID_HOST_ONLY").as_deref(),
            Ok("leaked")
        );
        let name = CString::new("ANYANDROID_HOST_ONLY").unwrap();
        assert!(
            unsafe { getenv(name.as_ptr()) }.is_null(),
            "the host's variable came back through the shim"
        );
        assert!(unsafe { secure_getenv(name.as_ptr()) }.is_null());
    }

    #[test]
    fn a_name_the_loader_set_comes_back_with_its_value() {
        set(b"ANYANDROID_SET\0", b"value\0");
        let name = CString::new("ANYANDROID_SET").unwrap();
        let answer = unsafe { getenv(name.as_ptr()) };
        assert!(!answer.is_null());
        let value = unsafe { std::ffi::CStr::from_ptr(answer) };
        assert_eq!(value.to_bytes(), b"value");
        let secure = unsafe { secure_getenv(name.as_ptr()) };
        assert_eq!(secure, answer);
    }

    #[test]
    fn setting_a_name_twice_answers_the_last_value() {
        set(b"ANYANDROID_TWICE\0", b"first\0");
        set(b"ANYANDROID_TWICE\0", b"second\0");
        let name = CString::new("ANYANDROID_TWICE").unwrap();
        let answer = unsafe { getenv(name.as_ptr()) };
        assert_eq!(
            unsafe { std::ffi::CStr::from_ptr(answer) }.to_bytes(),
            b"second"
        );
    }

    #[test]
    fn a_null_name_answers_null() {
        assert!(unsafe { getenv(core::ptr::null()) }.is_null());
    }

    #[test]
    fn the_table_carries_both_names() {
        let names: Vec<&str> = entries().iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["getenv", "secure_getenv"]);
    }
}
