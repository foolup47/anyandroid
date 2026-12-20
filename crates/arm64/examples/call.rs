//! Call body functions with arguments, through the interpreter, and read what they leave behind.
//!
//! usage: call <image> <sentinel-hex> <script>
//!
//! The tree has run fixture cases and benchmarked one function; this is the first caller that sets up arguments, calls a
//! function in a loaded image, and reads its output back, and it is meant to stay: every future known-answer check and the
//! acceptance stage need exactly this (docs/DECISIONS.md entry 632).
//!
//! The script is a sequence of steps, one per line:
//!
//!   sp <hex>                    the stack pointer for the run
//!   put <addr-hex> <hex-bytes>  write bytes into the image before any call
//!   call <entry-hex> [xN=hex]   set the named registers, set x30 to the sentinel, run until pc reaches it, print x0
//!   dump <addr-hex> <len>       print len bytes of the image as hex after the calls so far
//!
//! The sentinel is a link register rather than an address in the image: a function returns through `ret`, so the run ends
//! when the pc it returns to is reached, and a function that falls into a neighbour instead of returning is a run that hits
//! the step cap and says so rather than one that quietly stops somewhere else.
use anyandroid_arm64::Machine;
use std::process::ExitCode;

fn hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: call <image> <sentinel-hex> <script>");
        return ExitCode::from(2);
    }
    let image = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("call: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let Some(sentinel) = hex(&args[2]) else {
        eprintln!("call: sentinel {} is not hex", args[2]);
        return ExitCode::from(2);
    };
    let script = match std::fs::read_to_string(&args[3]) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("call: cannot read {}: {e}", args[3]);
            return ExitCode::from(1);
        }
    };

    let len = image.len();
    let mut m = Machine::new(image);
    let mut calls = 0;
    for (number, line) in script.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let step = parts.next().unwrap_or("");
        match step {
            "sp" => {
                let Some(v) = parts.next().and_then(hex) else {
                    eprintln!("call: line {}: sp needs an address", number + 1);
                    return ExitCode::from(2);
                };
                m.sp = v;
            }
            "put" => {
                let (Some(at), Some(bytes)) = (parts.next().and_then(hex), parts.next()) else {
                    eprintln!(
                        "call: line {}: put needs an address and hex bytes",
                        number + 1
                    );
                    return ExitCode::from(2);
                };
                let raw = match decode_hex(bytes) {
                    Some(r) => r,
                    None => {
                        eprintln!("call: line {}: put has a byte that is not hex", number + 1);
                        return ExitCode::from(2);
                    }
                };
                let at = at as usize;
                if at + raw.len() > len {
                    eprintln!(
                        "call: line {}: put runs past the image at 0x{at:x} + {} bytes, image is 0x{len:x}",
                        number + 1,
                        raw.len()
                    );
                    return ExitCode::from(1);
                }
                m.mem.borrow_mut()[at..at + raw.len()].copy_from_slice(&raw);
            }
            "call" => {
                let Some(entry) = parts.next().and_then(hex) else {
                    eprintln!("call: line {}: call needs an entry address", number + 1);
                    return ExitCode::from(2);
                };
                m.pc = entry;
                m.x[30] = sentinel; // the link register: the run ends where this returns to
                for arg in parts {
                    let Some((name, value)) = arg.split_once('=') else {
                        eprintln!("call: line {}: argument {arg} is not xN=hex", number + 1);
                        return ExitCode::from(2);
                    };
                    let Some(index) = name.strip_prefix('x').and_then(|n| n.parse::<usize>().ok())
                    else {
                        eprintln!("call: line {}: argument name {name} is not xN", number + 1);
                        return ExitCode::from(2);
                    };
                    let Some(value) = hex(value) else {
                        eprintln!("call: line {}: argument {arg} is not hex", number + 1);
                        return ExitCode::from(2);
                    };
                    if index >= 31 {
                        eprintln!(
                            "call: line {}: x{index} is not a general register",
                            number + 1
                        );
                        return ExitCode::from(2);
                    }
                    m.x[index] = value;
                }
                let mut steps = 0u64;
                let mut trail: Vec<u64> = Vec::new();
                while m.pc != sentinel {
                    trail.push(m.pc);
                    if trail.len() > 12 {
                        trail.remove(0);
                    }
                    if let Err(e) = m.step() {
                        eprintln!("call: 0x{entry:x} trapped after {steps} step(s): {e:?}");
                        let t: Vec<String> = trail.iter().map(|p| format!("0x{p:x}")).collect();
                        eprintln!("call: the last pcs were {}", t.join(" "));
                        eprintln!("call: x30=0x{:x} sp=0x{:x}", m.x[30], m.sp);
                        return ExitCode::from(1);
                    }
                    steps += 1;
                    if steps > 50_000_000 {
                        eprintln!(
                            "call: 0x{entry:x} did not return to 0x{sentinel:x} within {steps} steps"
                        );
                        return ExitCode::from(1);
                    }
                }
                calls += 1;
                println!(
                    "call 0x{entry:x} returned x0=0x{:x} after {steps} step(s)",
                    m.x[0]
                );
            }
            "dump" => {
                let (Some(at), Some(count)) = (
                    parts.next().and_then(hex),
                    parts.next().and_then(|c| c.parse::<usize>().ok()),
                ) else {
                    eprintln!(
                        "call: line {}: dump needs an address and a length",
                        number + 1
                    );
                    return ExitCode::from(2);
                };
                let at = at as usize;
                if at + count > len {
                    eprintln!("call: line {}: dump runs past the image", number + 1);
                    return ExitCode::from(1);
                }
                let mem = m.mem.borrow();
                let hex: String = mem[at..at + count]
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                println!("dump 0x{at:x} {count} {hex}");
            }
            other => {
                eprintln!("call: line {}: unknown step {other}", number + 1);
                return ExitCode::from(2);
            }
        }
    }
    println!("call: {calls} call(s) returned to the sentinel");
    ExitCode::SUCCESS
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
