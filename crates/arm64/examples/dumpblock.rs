//! Dump the machine code a whole block compiles to, for reading a sequence back in a disassembler.
use anyandroid_arm64::block::build;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let blob = std::fs::read(&args[0]).unwrap();
    let at = u64::from_str_radix(args[1].trim_start_matches("0x"), 16).unwrap();
    match build(&blob, at, 64) {
        Ok(b) => {
            let hex: Vec<String> = b.bytes.iter().map(|x| format!("{x:02x}")).collect();
            println!("{}", hex.join(""));
            eprintln!("insns {} end {:#x}", b.insns, b.end_pc);
        }
        Err(e) => println!("refused: {e:?}"),
    }
}
