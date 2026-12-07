//! Bionic's stdio, answered by the loader instead of forwarded (docs/DECISIONS.md entry 92).
//!
//! The row prints the FILE layout field by field, from `offset_of!` on the struct the shim exports and
//! against the size the header declares, then loads the fixture and calls every entry it exports, printing
//! the number each one returned next to the check that number has to satisfy. The fixture's own copy of the
//! layout is what reads `__sF`'s fields, so the offsets below and the numbers the object returns are two
//! independent readings of the same bytes.

use anyandroid_native::{shim, Image};

/// The compiler that built the object, from `compiler.txt` beside it, which `scripts/native-fixture.sh`
/// writes from the same string it prints (docs/DECISIONS.md entry 91).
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

fn main() {
    let path = match std::env::args().nth(1) {
        Some(p) => p,
        None => {
            eprintln!("usage: stdio <object.so>");
            std::process::exit(2);
        }
    };
    println!("bionic stdio probe (docs/DECISIONS.md entry 92)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("shim table: {} names on this host", shim::count());

    println!("bionic FILE layout, bionic/libc/stdio/local.h lines 61-109 at android-14.0.0_r1:");
    println!("  {:<10} {:>7} {:>5}", "field", "offset", "size");
    for (name, offset, size) in shim::bionic::layout() {
        println!("  {name:<10} {offset:>7} {size:>5}");
    }
    let total = core::mem::size_of::<shim::bionic::BionicFile>();
    println!("  {:<10} {:>7} {:>5}", "total", total, total);
    println!(
        "bionic FILE size the header declares: {} bytes (bits/struct_file.h line 38)",
        shim::bionic::BIONIC_FILE_SIZE
    );
    let array = core::mem::size_of::<[shim::bionic::BionicFile; 3]>();
    println!(
        "__sF: 3 objects of {total} bytes, {array} bytes in all, stride {total}, at {:#x}",
        shim::bionic::sf_address()
    );

    let data = std::fs::read(&path).expect("read the object");
    println!("object: {path}, {} bytes", data.len());
    match compiler_beside(&path) {
        Some(line) => println!("object built by: {line}, read from compiler.txt beside the object"),
        None => println!("object built by: unknown, no compiler.txt beside the object"),
    }
    let image = match Image::load_with(&path, data, &shim::table()) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "load accepted: {} bytes mapped, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );

    let call = |name: &str| -> i64 {
        let f = image.entry0(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        unsafe { f() }
    };
    let mut checks: Vec<(String, bool)> = Vec::new();
    // The printed total and the constant the code uses have to be the same number, and the array the object
    // indexes has to be three of them end to end: the row fails here rather than quoting a size the shim
    // does not use.
    checks.push((
        format!(
            "the printed total {total} is the constant the code uses, {}",
            shim::bionic::BIONIC_FILE_SIZE
        ),
        total == shim::bionic::BIONIC_FILE_SIZE,
    ));
    checks.push((
        format!("three of them end to end are {array} bytes, three times the stride"),
        array == 3 * shim::bionic::BIONIC_FILE_SIZE,
    ));
    let expect = |checks: &mut Vec<(String, bool)>, name: &str, want: i64, why: &str| {
        let got = call(name);
        println!("{name}() returned {got}");
        checks.push((format!("{why}: expected {want}"), got == want));
    };

    // The layout, as the object reads it.
    expect(
        &mut checks,
        "struct_size",
        152,
        "the object's sizeof(struct __sFILE) is 152",
    );
    expect(
        &mut checks,
        "stride",
        152,
        "the stride between two __sF objects is 152",
    );
    expect(
        &mut checks,
        "stdin_file",
        0,
        "__sF[0]._file is 0, stdin's descriptor",
    );
    expect(
        &mut checks,
        "stdout_file",
        1,
        "__sF[1]._file is 1, stdout's descriptor",
    );
    expect(
        &mut checks,
        "stderr_file",
        2,
        "__sF[2]._file is 2, stderr's descriptor",
    );
    expect(&mut checks, "stdin_flags", 4, "__sF[0]._flags is __SRD");
    expect(
        &mut checks,
        "stdout_flags",
        9,
        "__sF[1]._flags is __SWR|__SLBF, so a newline flushes",
    );
    expect(
        &mut checks,
        "stderr_flags",
        10,
        "__sF[2]._flags is __SWR|__SNBF, so stderr is unbuffered",
    );

    // The three standard streams.
    expect(
        &mut checks,
        "write_stdout",
        41,
        "fwrite to __sF[1] returned the 41 bytes it was given",
    );
    expect(
        &mut checks,
        "write_stderr",
        41,
        "fwrite to __sF[2] returned the 41 bytes it was given",
    );
    expect(
        &mut checks,
        "puts_bytes",
        21,
        "puts moved stdout's position by its 20 bytes and the newline",
    );
    expect(&mut checks, "fileno_stdout", 1, "fileno(__sF[1]) is 1");

    // A buffered write.
    expect(
        &mut checks,
        "open_write",
        1,
        "fopen(\"wb\") returned a FILE",
    );
    expect(&mut checks, "write_ten", 10, "fwrite wrote the 10 bytes");
    expect(
        &mut checks,
        "ftell_before",
        10,
        "ftell reports 10 with the bytes still in the write buffer",
    );
    expect(
        &mut checks,
        "visible_before",
        0,
        "the file on disk holds nothing until the flush",
    );
    expect(&mut checks, "flush_rc", 0, "fflush returned 0");
    expect(
        &mut checks,
        "ftell_after",
        10,
        "ftell still reports 10 after the flush",
    );
    expect(
        &mut checks,
        "visible_after",
        10,
        "the file on disk holds the 10 bytes after the flush",
    );
    expect(&mut checks, "close_rc", 0, "fclose returned 0");
    expect(
        &mut checks,
        "close_again_rc",
        -1,
        "the second fclose on the same FILE returned -1",
    );

    // A buffered read.
    expect(&mut checks, "open_read", 1, "fopen(\"rb\") returned a FILE");
    expect(
        &mut checks,
        "fread_items",
        5,
        "fread of 2-byte items returned 5 of 5",
    );
    expect(
        &mut checks,
        "fread_at_end",
        0,
        "fread at the end returned 0 items",
    );
    expect(
        &mut checks,
        "eof_flag",
        1,
        "feof is set after reading to the end",
    );
    expect(&mut checks, "fseek_rc", 0, "fseek to the start returned 0");
    expect(
        &mut checks,
        "eof_after_seek",
        0,
        "fseek cleared the EOF flag",
    );
    expect(&mut checks, "seek_end_rc", 0, "fseek to the end returned 0");
    expect(
        &mut checks,
        "fgetc_eof_value",
        -1,
        "fgetc at the end returned EOF",
    );
    expect(&mut checks, "fgetc_eof_flag", 1, "fgetc set the EOF flag");

    // A write-only handle, the descriptor, and a newline through a file.
    expect(
        &mut checks,
        "open_write_only",
        1,
        "fopen(\"wb\") returned a FILE",
    );
    expect(
        &mut checks,
        "fread_on_write_only",
        0,
        "fread on a write-only handle returned 0",
    );
    expect(
        &mut checks,
        "ferror_after_bad_read",
        1,
        "ferror is set after the read on a write-only handle",
    );
    let fd = call("fileno_file");
    let field = call("file_field");
    println!("fileno_file() returned {fd}");
    println!("file_field() returned {field}");
    checks.push((
        format!("fileno reported {fd}, a descriptor above the three standard streams"),
        fd >= 3,
    ));
    checks.push((
        format!("_file carries the same descriptor fileno reported ({fd} and {field})"),
        fd == field,
    ));
    expect(
        &mut checks,
        "puts_to_file",
        0,
        "fputs and fputc wrote through the FILE",
    );
    expect(&mut checks, "close_write_only", 0, "fclose returned 0");
    expect(
        &mut checks,
        "last_byte",
        10,
        "the fifth byte read back is the newline fputc wrote",
    );

    // setvbuf: the caller's buffer is where the bytes go.
    expect(
        &mut checks,
        "setvbuf_open",
        1,
        "fopen(\"wb\") returned a FILE",
    );
    expect(
        &mut checks,
        "setvbuf_rc",
        0,
        "setvbuf with a caller's buffer returned 0",
    );
    expect(
        &mut checks,
        "setvbuf_write",
        10,
        "fwrite wrote the 10 bytes into that buffer",
    );
    expect(
        &mut checks,
        "setvbuf_in_caller",
        1,
        "the caller's own memory holds the 10 bytes before the flush",
    );
    expect(&mut checks, "setvbuf_flush", 0, "fflush returned 0");
    expect(
        &mut checks,
        "setvbuf_visible",
        10,
        "the file on disk holds the 10 bytes after the flush",
    );
    expect(&mut checks, "setvbuf_close", 0, "fclose returned 0");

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
