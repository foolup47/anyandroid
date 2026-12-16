//! Print the names the shim's Rust table answers, one per line, so a row can compare it with the names the shim's shared
//! object exports (docs/DECISIONS.md entry 495).
//!
//! The two are the same question asked twice: `dlopen` resolves a guest's imports against the shared object, and this
//! loader resolves them against the table. A Linux measurement made through `dlopen` transfers to the loader only if the
//! two answer the same names, and this is the half of that comparison the table can print for itself.

use anyandroid_native::shim;

fn main() {
    let table = shim::table();
    for name in table.names() {
        println!("{name}");
    }
}
