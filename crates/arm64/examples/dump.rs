//! Dump the emitted machine code for a word, for reading an instruction sequence back in a disassembler.
use anyandroid_arm64::block::build;
fn main() {
    for w in std::env::args().skip(1) {
        let word = u64::from_str_radix(w.trim_start_matches("0x"), 16).unwrap();
        let blob = word.to_le_bytes().to_vec();
        match build(&blob, 0, 1) {
            Ok(b) => {
                let hex: Vec<String> = b.bytes.iter().map(|x| format!("{x:02x}")).collect();
                println!("{w}: {}", hex.join(""));
            }
            Err(e) => println!("{w}: {e:?}"),
        }
    }
}
