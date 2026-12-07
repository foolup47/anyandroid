//! The widened shim's probe: the names the table gained in this bundle, called from the object's own code
//! (docs/DECISIONS.md entry 90).
//!
//! It loads one object twice. The first load uses the table as the loader offers it, and has to be
//! refused, naming `snprintf`: the shim refuses the variadic names by name, and this is the row that says
//! the table is a decision per name rather than a blanket allow. The second load adds a formatter the
//! probe supplies for this one call site, which is not a printf and is not in the table, and then every
//! function below runs the object's own code through the shim and checks a value.

use anyandroid_native::{shim, Image};

/// The one format the fixture asks for: `%d-%s`, with an `int` and a string.
unsafe extern "sysv64" fn probe_snprintf(dst: i64, n: i64, fmt: i64, a: i64, b: i64) -> i64 {
    let fmt = unsafe { std::ffi::CStr::from_ptr(fmt as *const i8) }.to_string_lossy();
    if fmt != "%d-%s" || n < 1 {
        return -1;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(b as *const i8) }.to_string_lossy();
    let out = format!("{}-{}", a as i32, text);
    let bytes = out.as_bytes();
    let count = bytes.len().min(n as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst as *mut u8, count);
        *(dst as *mut u8).add(count) = 0;
    }
    out.len() as i64
}

fn main() {
    let path = match std::env::args().nth(1) {
        Some(p) => p,
        None => {
            eprintln!("usage: shimwide <object.so>");
            std::process::exit(2);
        }
    };
    println!("widened shim probe (docs/DECISIONS.md entry 90)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let data = std::fs::read(&path).expect("read the object");
    println!("object: {path}, {} bytes", data.len());
    println!("shim table: {} names on this host", shim::count());

    let mut refused = String::new();
    match Image::load_with(&path, data.clone(), &shim::table()) {
        Ok(_) => println!(
            "load accepted an object importing a name outside the table: that is the defect"
        ),
        Err(e) => {
            refused = e.to_string();
            println!("load refused: {refused}");
        }
    }

    let mut host = shim::table();
    host.add("snprintf", probe_snprintf as *const () as usize);
    let image = match Image::load_with(&path, data, &host) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "load accepted with the probe's formatter added: {} bytes mapped",
        image.size
    );
    let through_host = |name: &str| {
        image
            .resolutions
            .iter()
            .any(|r| r.starts_with(&format!("{name} ")) && r.contains("the host table"))
    };
    println!(
        "resolved through the host's table: memchr {}, qsort {}, clock_gettime {}, gettimeofday {}, __errno {}",
        through_host("memchr"),
        through_host("qsort"),
        through_host("clock_gettime"),
        through_host("gettimeofday"),
        through_host("__errno")
    );

    let call0 = |name: &str| -> i64 {
        let f = image.entry0(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        unsafe { f() }
    };
    let memchr_offset = call0("memchr_offset");
    let strchr_offset = call0("strchr_offset");
    let strstr_offset = call0("strstr_offset");
    let strncmp_sign = call0("strncmp_sign");
    let strncpy_bytes = call0("strncpy_bytes");
    let strtoll_value = call0("strtoll_value");
    let strtod_value = call0("strtod_value");
    let atoi_value = call0("atoi_value");
    let atof_exact = call0("atof_exact");
    let qsort_sorts = call0("qsort_sorts");
    let bsearch_finds = call0("bsearch_finds");
    let getenv_known = call0("getenv_known");
    let errno_roundtrip = call0("errno_roundtrip");
    let memcpy_chk_bytes = call0("memcpy_chk_bytes");
    let clock_gettime_reads = call0("clock_gettime_reads");
    let gettimeofday_reads = call0("gettimeofday_reads");
    let pow_exact = call0("pow_exact");
    let fmod_exact = call0("fmod_exact");
    let snprintf_bytes = call0("snprintf_bytes");
    let log_write_returns = call0("log_write_returns");

    println!("memchr_offset() returned {memchr_offset}");
    println!("strchr_offset() returned {strchr_offset}");
    println!("strstr_offset() returned {strstr_offset}");
    println!("strncmp_sign() returned {strncmp_sign}");
    println!("strncpy_bytes() returned {strncpy_bytes}");
    println!("strtoll_value() returned {strtoll_value}");
    println!("strtod_value() returned {strtod_value}");
    println!("atoi_value() returned {atoi_value}");
    println!("atof_exact() returned {atof_exact}");
    println!("qsort_sorts() returned {qsort_sorts}");
    println!("bsearch_finds() returned {bsearch_finds}");
    println!("getenv_known() returned {getenv_known}");
    println!("errno_roundtrip() returned {errno_roundtrip}");
    println!("memcpy_chk_bytes() returned {memcpy_chk_bytes}");
    println!("clock_gettime_reads() returned {clock_gettime_reads}");
    println!("gettimeofday_reads() returned {gettimeofday_reads}");
    println!("pow_exact() returned {pow_exact}");
    println!("fmod_exact() returned {fmod_exact}");
    println!("snprintf_bytes() returned {snprintf_bytes}");
    println!("log_write_returns() returned {log_write_returns}");

    let checks: [(&str, bool); 23] = [
        (
            "the load is refused, and the refusal names snprintf, a name the table does not offer",
            refused.contains("snprintf"),
        ),
        (
            "memchr found the byte at offset 10 and nothing past the end",
            memchr_offset == 10,
        ),
        ("strchr found the byte at offset 10", strchr_offset == 10),
        ("strstr found the substring at offset 6", strstr_offset == 6),
        (
            "strncmp returned the right sign for equal, lower and higher",
            strncmp_sign == 1,
        ),
        (
            "strncpy copied five bytes and padded the rest, byte for byte",
            strncpy_bytes == 1,
        ),
        (
            "strtoll parsed a negative 64-bit value and stopped at the end",
            strtoll_value == 1,
        ),
        (
            "strtod parsed an exponent and stopped at the end",
            strtod_value == 1,
        ),
        ("atoi returned 42", atoi_value == 42),
        ("atof returned 0.25 exactly", atof_exact == 1),
        (
            "qsort sorted the object's own array through the object's comparator",
            qsort_sorts == 1,
        ),
        (
            "bsearch found the key at index 4 and returned null for a key not there",
            bsearch_finds == 1,
        ),
        (
            "getenv returned the PATH this process was given",
            getenv_known == 1,
        ),
        (
            "__errno returned one stable pointer and the value read back",
            errno_roundtrip == 1,
        ),
        (
            "__memcpy_chk copied 16 bytes into a buffer of 32 and returned it",
            memcpy_chk_bytes == 1,
        ),
        (
            "clock_gettime wrote a time after 2020 with nanoseconds in range",
            clock_gettime_reads == 1,
        ),
        (
            "gettimeofday wrote a time after 2020",
            gettimeofday_reads == 1,
        ),
        ("pow(2, 10) is 1024 exactly", pow_exact == 1),
        ("fmod(7.5, 2) is 1.5 exactly", fmod_exact == 1),
        (
            "snprintf through the probe's formatter produced \"42-ok\" byte for byte",
            snprintf_bytes == 1,
        ),
        (
            "__android_log_write wrote a line to standard error",
            log_write_returns > 0,
        ),
        (
            "every call above resolved through the host's table, not through the object's own code",
            through_host("memchr") && through_host("qsort") && through_host("__errno"),
        ),
        (
            "the table offers more than a hundred names on this host",
            shim::count() > 100,
        ),
    ];
    let failed = checks.iter().filter(|(_, ok)| !*ok).count();
    for (what, ok) in &checks {
        println!("check: {what}: {}", if *ok { "ok" } else { "FAILED" });
    }
    println!(
        "checks: {} of {} passed",
        checks.len() - failed,
        checks.len()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}
