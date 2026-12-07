//! Bionic's `struct tm` and the time calls that fill it (docs/DECISIONS.md entry 101).
//!
//! The layout is printed field by field from the shim's own declaration of it, next to the offsets
//! `bionic/libc/include/time.h` puts them at, and the fixture prints what the same header says its own
//! struct is. Then the fixture's numbers: the fields `gmtime_r` filled for the epoch, the zone string those
//! bytes point at, the fields `localtime_r` filled for the same instant, and a date that goes out through
//! `timegm` and comes back through `gmtime_r`.

fn main() {
    std::process::exit(run());
}

#[cfg(not(unix))]
fn run() -> i32 {
    println!("the time probe runs on a unix host: the shim's time entries are answered there (docs/DECISIONS.md entry 101)");
    0
}

#[cfg(unix)]
fn run() -> i32 {
    // The import lives here, not at file scope: everything that uses it is in this arm, and a file-scope
    // import is an unused-import warning in the Windows build of this example (entry 103).
    use anyandroid_native::{shim, Image};

    let args: Vec<String> = std::env::args().collect();
    let path = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: time <time-fixture.so>");
            std::process::exit(2);
        }
    };
    println!("time probe (docs/DECISIONS.md entry 101)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("object: {path}");

    println!(
        "the layout as offset_of! computes it, for the declaration transcribed from bionic/libc/include/time.h at android-14.0.0_r1:"
    );
    for (field, offset, size) in shim::time::LAYOUT {
        println!("  {field:<10} offset {offset:>3}  {size} bytes");
    }
    println!("  sizeof(struct tm) {}", shim::time::SIZE);

    let data = std::fs::read(&path).expect("read the object");
    let image = match Image::load_with(&path, data, &shim::table()) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };

    let mut checks: Vec<(String, bool)> = Vec::new();

    let fixture_size = unsafe { image.entry0("fixture_tm_size").expect("fixture_tm_size")() };
    let host_size = unsafe {
        image
            .entry0("fixture_host_tm_size")
            .expect("fixture_host_tm_size")()
    };
    println!("the fixture's own sizeof(its struct tm): {fixture_size}");
    println!("the host header's sizeof(struct tm), from the same object: {host_size}");
    checks.push((
        format!(
            "the fixture's struct and the shim's both say {} bytes",
            shim::time::SIZE
        ),
        fixture_size as usize == shim::time::SIZE,
    ));
    checks.push((
        format!(
            "the host's struct tm is the same {host_size} bytes, so the fields are copied between structs of one size"
        ),
        host_size as usize == shim::time::SIZE,
    ));

    let epoch_ok = unsafe { image.entry0("fixture_epoch").expect("fixture_epoch")() };
    println!("gmtime_r at 0: returned non-null {epoch_ok}");
    checks.push((
        "gmtime_r answers with the struct it was given".to_string(),
        epoch_ok == 1,
    ));

    let fields_addr = image
        .symbol("fixture_epoch_fields")
        .expect("fixture_epoch_fields")
        .0;
    let fields: Vec<i64> = (0..11)
        .map(|i| unsafe { *((fields_addr + i * 8) as *const i64) })
        .collect();
    println!("the fields the object read back at those offsets:");
    for (i, (field, _, _)) in shim::time::LAYOUT.iter().enumerate() {
        println!("  {field:<10} {}", fields[i]);
    }
    // 1970-01-01T00:00:00Z is a Thursday (tm_wday 4) and day 0 of the year, and Bionic's gmtime_r names the
    // zone GMT with no offset.
    let expected: [i64; 11] = [0, 0, 0, 1, 0, 70, 4, 0, 0, 0, fields[10]];
    let scalars_match = (0..10).all(|i| fields[i] == expected[i]);
    println!(
        "the nine ints and tm_gmtoff against 1970-01-01T00:00:00Z: {}",
        if scalars_match { "match" } else { "differ" }
    );
    checks.push((
        "the epoch reads 1970-01-01, a Thursday, day 0, no DST, no offset".to_string(),
        scalars_match,
    ));

    let zone = if fields[10] == 0 {
        "(null)".to_string()
    } else {
        unsafe { std::ffi::CStr::from_ptr(fields[10] as *const i8) }
            .to_string_lossy()
            .into_owned()
    };
    println!("tm_zone points at {zone:?}");
    checks.push((
        "tm_zone points at a string the object can read, and it is GMT".to_string(),
        zone == "GMT",
    ));

    let local_ok = unsafe { image.entry0("fixture_local").expect("fixture_local")() };
    let local_addr = image
        .symbol("fixture_local_fields")
        .expect("fixture_local_fields")
        .0;
    let local: Vec<i64> = (0..11)
        .map(|i| unsafe { *((local_addr + i * 8) as *const i64) })
        .collect();
    println!("localtime_r at 0: returned non-null {local_ok}, and the fields it filled:");
    for (i, (field, _, _)) in shim::time::LAYOUT.iter().enumerate() {
        println!("  {field:<10} {}", local[i]);
    }
    println!(
        "  (these are this host's answer for TZ={}, not a device's: see the limit below)",
        std::env::var("TZ").unwrap_or_else(|_| "(unset)".to_string())
    );
    checks.push((
        "localtime_r answers with the struct it was given".to_string(),
        local_ok == 1,
    ));

    let mktime_seconds = unsafe { image.entry0("fixture_mktime").expect("fixture_mktime")() };
    println!("mktime for 1970-01-01T00:00:00 local time: {mktime_seconds} seconds (this host's offset, not a device's)");

    let roundtrip = unsafe {
        image
            .entry0("fixture_roundtrip")
            .expect("fixture_roundtrip")()
    };
    println!("timegm for 2001-07-01T00:00:00Z: {roundtrip} seconds");
    let back_addr = image
        .symbol("fixture_epoch_fields")
        .expect("fixture_epoch_fields")
        .0;
    let back: Vec<i64> = (0..11)
        .map(|i| unsafe { *((back_addr + i * 8) as *const i64) })
        .collect();
    println!(
        "the same instant back through gmtime_r: {}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        back[5] + 1900,
        back[4] + 1,
        back[3],
        back[2],
        back[1],
        back[0]
    );
    checks.push((
        "2001-07-01 goes out as 993945600 and comes back as the same date".to_string(),
        roundtrip == 993_945_600
            && back[5] == 101
            && back[4] == 6
            && back[3] == 1
            && back[2] == 0
            && back[1] == 0
            && back[0] == 0,
    ));

    println!("limits: strftime and strftime_l stay refused, so no format language is claimed here; localtime");
    println!("and mktime go through this host's timezone data, which a device's answer depends on and this row");
    println!("cannot measure.");

    let mut failed = 0;
    for (what, ok) in &checks {
        println!("{} {}", if *ok { "ok  " } else { "FAIL" }, what);
        if !ok {
            failed += 1;
        }
    }
    println!("time probe: {} checks, {} failed", checks.len(), failed);
    if failed > 0 {
        return 1;
    }
    0
}
