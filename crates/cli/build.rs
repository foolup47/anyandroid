//! Embeds app.manifest (per-monitor v2 DPI awareness) into the Windows exe without any external
//! resource compiler: it writes a minimal .res file (one RT_MANIFEST resource) and passes it to the
//! linker, which both link.exe and lld accept. Not tried on real Windows.
use std::io::Write;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::fs::read("app.manifest").expect("app.manifest");
    let mut res = Vec::new();
    // Empty first entry, required by the .res format (32 bytes).
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.extend_from_slice(&[0u8; 16]);
    // The RT_MANIFEST (24) resource with id 1 (CREATEPROCESS_MANIFEST_RESOURCE_ID).
    res.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF, 24, 0, 0xFF, 0xFF, 1, 0]);
    res.extend_from_slice(&0u32.to_le_bytes()); // data version
    res.extend_from_slice(&0x0030u16.to_le_bytes()); // memory flags
    res.extend_from_slice(&0x0409u16.to_le_bytes()); // language en-US
    res.extend_from_slice(&0u32.to_le_bytes()); // version
    res.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    res.extend_from_slice(&manifest);
    while res.len() % 4 != 0 {
        res.push(0);
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("manifest.res");
    std::fs::File::create(&out)
        .unwrap()
        .write_all(&res)
        .unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
