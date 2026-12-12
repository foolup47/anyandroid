//! What the loader does with the relocations in one file: applies them, or refuses one by name (entry 316).
//!
//! `relocation-verdict <object>` prints one line and exits:
//!
//!   parsed <N> relocations
//!   refused kind <K> at <offset> name <name>
//!
//! Why this exists rather than a table in a script: the census needs the loader's own answer for every relocation kind
//! an object carries, and a second copy of the kind-to-application mapping in Python would be two rules over one
//! population - the defect class this tree keeps finding. The census patches one relocation's kind at a time in a copy
//! of the real file and asks this program, so the verdict is the parser's and not a script's opinion of it.

use anyandroid_loader::elf::Object;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: relocation-verdict <object>");
        std::process::exit(2)
    });
    let bytes = std::fs::read(&path).expect("the object is readable");
    match Object::parse(bytes) {
        Ok(object) => {
            println!("parsed {} relocations", object.relocations.len());
        }
        Err(anyandroid_loader::elf::Error::UnsupportedRelocation { kind, at, name }) => {
            println!("refused kind {} at {} name {}", kind, at, name);
        }
        Err(other) => {
            println!("refused other {}", other);
        }
    }
}
