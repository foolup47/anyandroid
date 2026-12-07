//! The variadic entries (docs/DECISIONS.md entry 97): the save area the stubs build, and the calls whose
//! produced bytes are compared with bytes the fixture wrote out, including one line long enough that the
//! forward has to format it twice.
//!
//! Nothing here is compared against itself: the expected strings are literals in the fixture's source, and
//! what the shim produced is read back out of the object's own buffers.

use anyandroid_native::{shim, Image};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: variadic <variadic-fixture.so>");
            std::process::exit(2);
        }
    };
    println!("variadic probe (docs/DECISIONS.md entry 97)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("object: {path}");
    println!(
        "the save area the stubs build: {} bytes, {} general registers at offsets 0..{}, {} vector registers at offsets {}..{}",
        shim::variadic::SAVE_AREA,
        shim::variadic::GENERAL_REGISTERS,
        shim::variadic::GENERAL_REGISTERS * 8 - 1,
        shim::variadic::VECTOR_REGISTERS,
        shim::variadic::FP_START,
        shim::variadic::SAVE_AREA - 1
    );
    println!(
        "the va_list sits at rbp-{}: gp_offset {}, fp_offset {}, then the overflow area and the save area",
        shim::variadic::VA_LIST_AT,
        24,
        shim::variadic::FP_START
    );
    // The shapes the fixture's three call sites declare, transcribed from its source: three named arguments
    // before the list for snprintf and __android_log_print, one for printf. Nothing in this row reads those
    // call sites, and on a host whose va_list differs the row returns before it reads the object at all, so
    // this line is a statement about the fixture and not an observation of anything (entry 103).
    println!(
        "gp_offset per entry, as the fixture's call sites declare it and not as any row here measures it: snprintf 24 (three named), printf 8 (one), __android_log_print 24 (three)"
    );

    // The stubs are the object's convention and they exist on every target; the forward behind them needs a
    // host whose va_list is the same structure, which this host's is not, so the row says that and stops
    // before it loads an object it could not call into (entry 102: this check used to sit below the load, so
    // the row loaded the object before saying it would not call it).
    if !cfg!(unix) {
        println!(
            "the forward is not implemented on this host, so none of the cases are run here: this host's va_list is a pointer into an eight-byte slot array, not the register save area the object's convention describes, and building one from what the stub saved means knowing every argument's type first"
        );
        return;
    }

    let data = std::fs::read(&path).expect("read the object");
    let image = match Image::load_with(&path, data, &shim::table()) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };

    println!(
        "printf formats into a buffer that starts at {} bytes and grows until the formatter says the text fits, and it returns the length it wrote",
        shim::variadic::FORMAT_BUFFER_START
    );
    println!(
        "the log call formats into the device's own {} bytes (liblog's LOG_BUF_SIZE), so its text is cut at {} bytes and it returns 1, as liblog's __android_log_print returns 1",
        shim::variadic::LOG_BUF_SIZE,
        shim::variadic::LOG_BUF_SIZE - 1
    );

    let mut checks: Vec<(String, bool)> = Vec::new();
    for (call, buffer, expected_symbol, what) in [
        (
            "ints_case",
            "ints_out",
            "ints_expected",
            "nine integers: six registers and three on the stack",
        ),
        (
            "floats_case",
            "floats_out",
            "floats_expected",
            "nine doubles: eight vector registers and one on the stack",
        ),
        (
            "mixed_case",
            "mixed_out",
            "mixed_expected",
            "a string, a width and a value, walked out of order",
        ),
        (
            "literal_case",
            "literal_out",
            "literal_expected",
            "the literal case",
        ),
    ] {
        let n = unsafe { image.entry0(call).expect(call)() };
        let produced = read_cstr(&image, buffer);
        let expected = read_cstr(&image, expected_symbol);
        println!("{what}: {call} returned {n}");
        println!("  produced: {produced:?}");
        println!("  expected: {expected:?}");
        checks.push((
            format!("{what}: the produced bytes are the expected bytes"),
            produced == expected,
        ));
    }

    #[cfg(unix)]
    {
        let (n, produced) =
            capture_stdout(|| unsafe { image.entry0("long_args_case").expect("long_args_case")() });
        let expected = read_cstr(&image, "long_args_expected");
        println!(
            "a line longer than the first buffer, with ints, strings and doubles: long_args_case returned {n}"
        );
        let produced_hash = sha256_hex(&produced);
        let expected_hash = sha256_hex(expected.as_bytes());
        println!(
            "  produced: {} bytes, sha256 {produced_hash}",
            produced.len()
        );
        println!(
            "  expected: {} bytes, sha256 {expected_hash}",
            expected.len()
        );
        println!(
            "  produced first 32 bytes: {:?}",
            String::from_utf8_lossy(&produced[..produced.len().min(32)])
        );
        println!(
            "  produced last 32 bytes: {:?}",
            String::from_utf8_lossy(&produced[produced.len().saturating_sub(32)..])
        );
        println!(
            "  the {} bytes between them are elided here: the two hashes above are the comparison",
            produced.len().saturating_sub(64)
        );
        checks.push((
            "the produced bytes and the fixture's literal hash the same".to_string(),
            produced_hash == expected_hash && produced.len() == expected.len(),
        ));
    }

    let log = unsafe { image.entry0("log_case").expect("log_case")() };
    println!("log_case returned {log}, which is what liblog's __android_log_print returns for a line it wrote");
    checks.push((
        "the log call returns 1, as a device returns 1".to_string(),
        log == 1,
    ));

    #[cfg(unix)]
    {
        let long = vec![b'x'; 20000];
        let (n, bytes) = shim::variadic::format_literal(&long);
        println!(
            "a 20000-byte line with no arguments: the formatter reported {n} bytes and the buffer grew from {} until they fit, and the text came back whole: {} bytes",
            shim::variadic::FORMAT_BUFFER_START,
            bytes.len()
        );
        checks.push((
            "a line longer than any fixed buffer comes back whole".to_string(),
            n == 20000 && bytes.len() == 20000,
        ));
    }

    #[cfg(unix)]
    {
        format_specs_this_host_answers_differently();
    }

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

/// Read a NUL-terminated string out of the object's own memory, one byte at a time through the loader.
fn read_cstr(image: &Image, symbol: &str) -> String {
    let (at, _) = image.symbol(symbol).expect(symbol);
    let mut bytes = Vec::new();
    for i in 0..4096 {
        let word = image.read_u64(at + (i / 8) * 8);
        let byte = ((word >> ((i % 8) * 8)) & 0xff) as u8;
        if byte == 0 {
            break;
        }
        bytes.push(byte);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Format specs Bionic's `vfprintf` accepts and this host's does not, printed as what this host does with each
/// (`libc/stdio/vfprintf.cpp`, android-14.0.0_r1, read against the glibc this host runs).
#[cfg(unix)]
fn format_specs_this_host_answers_differently() {
    println!(
        "format specs where Bionic and this host disagree, and what this host does with each:"
    );
    unsafe {
        extern "C" {
            // `snprintf` is the variadic one: `vsnprintf` takes a `va_list`, which is what the shim's own
            // forward hands it.
            fn snprintf(buf: *mut u8, n: usize, fmt: *const u8, ...) -> i32;
        }
        let mut buf = [0u8; 64];
        let n = snprintf(
            buf.as_mut_ptr(),
            buf.len(),
            c"%b".as_ptr() as *const u8,
            42u32,
        );
        println!(
            "  \"%b\" with 42: this host returned {n}{}; Bionic prints the value in binary",
            shown(&buf, n)
        );
        let n = snprintf(
            buf.as_mut_ptr(),
            buf.len(),
            c"%w8d".as_ptr() as *const u8,
            42i32,
        );
        println!(
            "  \"%w8d\" with 42: this host returned {n}{}; Bionic reads it as an eight-bit integer",
            shown(&buf, n)
        );
        let n = snprintf(
            buf.as_mut_ptr(),
            buf.len(),
            c"%'d".as_ptr() as *const u8,
            1234567i32,
        );
        println!(
            "  \"%'d\" with 1234567: this host returned {n}{}; Bionic ignores the flag, and this host groups only under a locale that has grouping, which this process does not set",
            shown(&buf, n)
        );
        let n = snprintf(
            buf.as_mut_ptr(),
            buf.len(),
            c"%D".as_ptr() as *const u8,
            42i64,
        );
        println!(
            "  \"%D\" with 42: this host returned {n}{}; Bionic reads it as a long decimal",
            shown(&buf, n)
        );
        let n = snprintf(buf.as_mut_ptr(), buf.len(), c"%m".as_ptr() as *const u8);
        println!(
            "  \"%m\": this host returned {n}{}; Bionic answers it too, so the two agree here",
            shown(&buf, n)
        );
        let mut written: i32 = -1;
        let n = snprintf(
            buf.as_mut_ptr(),
            buf.len(),
            c"abc%n".as_ptr() as *const u8,
            &mut written as *mut i32,
        );
        println!(
            "  \"abc%n\" with a pointer: this host returned {n} and wrote {written} through the pointer; Bionic aborts with \"%%n not allowed on Android\""
        );
    }
}

/// What a formatter left in the buffer, when it returned a length rather than an error.
#[cfg(unix)]
fn shown(buf: &[u8], n: i32) -> String {
    if n < 0 {
        return String::new();
    }
    let len = (n as usize).min(buf.len());
    format!(" and printed {:?}", String::from_utf8_lossy(&buf[..len]))
}

/// Run `call` with this process's standard output sent to a file, and return what the call returned together
/// with the bytes that reached standard output. The shim writes through the host's stream and flushes it, so
/// the bytes are in the file when the call returns.
#[cfg(unix)]
fn capture_stdout(call: impl FnOnce() -> i64) -> (i64, Vec<u8>) {
    use std::io::Write;
    use std::os::unix::io::AsRawFd;
    extern "C" {
        fn dup(fd: i32) -> i32;
        fn dup2(from: i32, to: i32) -> i32;
        fn close(fd: i32) -> i32;
    }
    let _ = std::io::stdout().flush();
    let path = std::env::temp_dir().join(format!("variadic-stdout-{}", std::process::id()));
    let file = std::fs::File::create(&path).expect("create the capture file");
    let saved = unsafe { dup(1) };
    assert!(saved >= 0, "dup(1) failed");
    unsafe { dup2(file.as_raw_fd(), 1) };
    let n = call();
    let _ = std::io::stdout().flush();
    unsafe { dup2(saved, 1) };
    unsafe { close(saved) };
    drop(file);
    let bytes = std::fs::read(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    (n, bytes)
}

/// SHA-256 of a byte slice, lowercase hex. Written out here because this crate has no dependencies, and
/// because the durable claim about a long line is its fingerprint rather than a paste of the line.
#[cfg(unix)]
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
    let bits = (bytes.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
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
        let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
        let (mut e, mut f, mut g, mut hh) = (h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}
