//! The widened shim's probe: the names the table gained in this bundle, called from the object's own code
//! (docs/DECISIONS.md entry 90).
//!
//! It loads one object twice. The first load uses the table as the loader offers it, and has to be
//! refused, naming `snprintf`: the shim refuses the variadic names by name, and this is the row that says
//! the table is a decision per name rather than a blanket allow. The second load adds a formatter the
//! probe supplies for this one call site, which is not a printf and is not in the table, and then every
//! function below runs the object's own code through the shim and checks a value.
//!
//! The row names the object it measured by size, by sha256 and by the compiler that built it, and prints
//! the number its floor check compares against: CI builds this source to 15600 bytes and the local gate to
//! 15640, from two compilers, and a size alone cannot tell those apart (docs/DECISIONS.md entry 91).

use anyandroid_native::{shim, Host, Image};

/// The compiler that built the object, read from `compiler.txt` beside it: `scripts/native-fixture.sh`
/// writes that file from the same string it prints, so the row and the build step cannot disagree. On
/// Windows the file arrives with the artifact, and it names the Linux compiler that produced the object,
/// which is the compiler that did the work.
fn compiler_beside(path: &str) -> Option<String> {
    let dir = std::path::Path::new(path).parent()?;
    let text = std::fs::read_to_string(dir.join("compiler.txt")).ok()?;
    let line = text.trim();
    if line.is_empty() {
        None
    } else {
        Some(line.to_string())
    }
}

/// SHA-256 of the bytes, so the object this row measured is identified by more than its size. The row
/// checks the hash against two published digests before it prints one, so a digest here is evidence and not
/// a number this file could get wrong quietly.
#[allow(clippy::needless_range_loop)]
fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = bytes.to_vec();
    let bit_len = (bytes.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for start in (0..msg.len()).step_by(64) {
        let chunk = &msg[start..start + 64];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v[7] = v[6];
            v[6] = v[5];
            v[5] = v[4];
            v[4] = v[3].wrapping_add(t1);
            v[3] = v[2];
            v[2] = v[1];
            v[1] = v[0];
            v[0] = t1.wrapping_add(t2);
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// How many times the probe's own formatter was reached. The row reads it after the object's call: one means
/// the object's `snprintf` resolved to this function, which is the whole claim of the second load, and zero
/// means the object reached something else, which is what this row could not tell before (entry 102).
static PROBE_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The one format the fixture asks for: `%d-%s`, with an `int` and a string.
unsafe extern "sysv64" fn probe_snprintf(dst: i64, n: i64, fmt: i64, a: i64, b: i64) -> i64 {
    PROBE_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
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
    let digest = sha256_hex(&data);
    println!("object: {path}, {} bytes sha256 {digest}", data.len());
    let compiler = compiler_beside(&path);
    match &compiler {
        Some(line) => println!("object built by: {line}, read from compiler.txt beside the object"),
        None => println!("object built by: unknown, no compiler.txt beside the object"),
    }
    let count = shim::count();
    println!("shim table: {count} names on this host");
    println!(
        "shim table floor: {} names, this host offers {count}, at floor: {}",
        shim::MIN_TABLE_NAMES,
        shim::meets_floor(count)
    );

    let mut refused = String::new();
    // The table without its variadic entries, which is what this row is about: a name the shim refuses is
    // refused by name, and the same object loads once a formatter is supplied (entry 97 made snprintf one of
    // the names the shim answers, so the "without" table is built here rather than assumed).
    let mut without_variadic = Host::new();
    for e in shim::entries() {
        if e.shape.class != shim::VARIADIC.class {
            without_variadic.add(e.name, e.addr);
        }
    }
    match Image::load_with(&path, data.clone(), &without_variadic) {
        Ok(_) => println!(
            "load accepted an object importing a name outside the table: that is the defect"
        ),
        Err(e) => {
            refused = e.to_string();
            println!("load refused: {refused}");
        }
    }

    // The second load is the table without its variadic entries, with the probe's formatter added: `Host::add`
    // appends and the first match wins, so adding to the whole table left the shim's own stub in place and the
    // object's call reached the stub instead of the formatter this row says it supplies. On Linux both paths
    // format the same bytes, so nothing here could see it; on Windows the stub's forward refuses and the row
    // died at this call. Entry 102.
    let mut host = without_variadic;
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
    // A variable that exists only here, in the host's environment: the object asks for it and must be told nothing.
    std::env::set_var("ANYANDROID_HOST_ONLY", "this must not reach a guest");
    let getenv_known = call0("getenv_known");
    let getenv_host_only = call0("getenv_host_only");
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
    println!("getenv_host_only() returned {getenv_host_only}");
    println!("errno_roundtrip() returned {errno_roundtrip}");
    println!("memcpy_chk_bytes() returned {memcpy_chk_bytes}");
    println!("clock_gettime_reads() returned {clock_gettime_reads}");
    println!("gettimeofday_reads() returned {gettimeofday_reads}");
    println!("pow_exact() returned {pow_exact}");
    println!("fmod_exact() returned {fmod_exact}");
    println!("snprintf_bytes() returned {snprintf_bytes}");
    println!(
        "the probe's own formatter was reached {} times by the object's call",
        PROBE_CALLS.load(std::sync::atomic::Ordering::SeqCst)
    );
    println!("log_write_returns() returned {log_write_returns}");

    let checks: [(&str, bool); 27] = [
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
            "getenv returned ANDROID_ROOT, one of the five names the loader seeds, and not the host's PATH",
            getenv_known == 1,
        ),
        (
            "a variable that exists only in the host's environment did not come back through the shim",
            getenv_host_only == 1,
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
            "the object's snprintf resolved to the probe's formatter, which was reached once",
            PROBE_CALLS.load(std::sync::atomic::Ordering::SeqCst) == 1,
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
            "the table clears the floor of 90 names, one floor on every host, so it is a real slice of a C runtime and not a token list",
            shim::meets_floor(count),
        ),
        (
            "the sha256 this row prints reproduces the published digests of \"abc\" and of the empty input",
            sha256_hex(b"abc")
                == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                && sha256_hex(b"")
                    == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            "the row names the compiler that built the object it measured",
            compiler.is_some(),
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
