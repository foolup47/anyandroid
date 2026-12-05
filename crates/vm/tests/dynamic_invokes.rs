//! `info` reports invoke-custom call sites. L.java (a lambda plus string concatenation) is compiled
//! by d8 --min-api 24 (default desugaring: no invoke-custom) and by d8 --no-desugaring --min-api 26
//! (invoke-custom kept). Finding: d8 with desugaring on removes lambdas at every min-api tried (24, 26, 30).
use anyandroid_dex::Dex;
use anyandroid_vm::stats::count_dynamic_invokes;

fn count(hex: &str) -> (u64, u64) {
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    count_dynamic_invokes(&Dex::parse(bytes).unwrap())
}

#[test]
fn d8_api24_desugars_lambdas_nodesugar_keeps_invoke_custom() {
    let (c24, _) = count(include_str!("fixtures/dynamic/lambda-api24.dex.hex"));
    let (c26, _) = count(include_str!(
        "fixtures/dynamic/lambda-nodesugar-api26.dex.hex"
    ));
    assert_eq!(c24, 0);
    assert!(c26 >= 1, "expected invoke-custom at api 26, got {c26}");
}
