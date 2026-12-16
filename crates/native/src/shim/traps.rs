//! The table's trap column: one address per name the shim's build traps, each saying its own name when called.

#[allow(non_snake_case)]
mod gen {
    include!("traps_gen.rs");
}

/// Every trapped name with the address of its own stopping function, in the order the generated file lists them.
pub fn entries() -> Vec<(&'static str, usize)> {
    // The names and the functions are generated together, so this list cannot disagree with itself: each pair comes from
    // one line of `traps_gen.rs`, and the name in the table is the name the function prints.
    gen::pairs()
}
