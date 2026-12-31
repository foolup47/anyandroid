//! Build one block and print what came back, so a row can drive the host-feature refusal end to end
//! (docs/DECISIONS.md entry 901). Nothing here decides anything: the refusal comes from `build`, which asks the process's
//! feature set before it translates a word.
use anyandroid_arm64::block::build;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let blob = std::fs::read(&args[0]).expect("the blob");
    let at = u64::from_str_radix(args[1].trim_start_matches("0x"), 16).expect("the offset");
    match build(&blob, at, 64) {
        Ok(b) => println!("built {} bytes", b.bytes.len()),
        Err(e) => println!("refused: {e:?}"),
    }
}
