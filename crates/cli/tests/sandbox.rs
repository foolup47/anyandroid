//! A run that cannot make its file sandbox must fail, not carry on with an empty filesystem
//! (docs/DECISIONS.md entry 42).

use std::process::Command;

#[test]
fn an_uncreatable_sandbox_fails_the_run() {
    let dir = std::env::temp_dir().join(format!("anyandroid-sbx-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A regular file where the sandbox directory should go: create_dir_all cannot succeed, on any OS.
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, b"x").unwrap();
    let dex_hex = include_str!("../../vm/tests/fixtures/file/classes.dex.hex").trim();
    let bytes: Vec<u8> = (0..dex_hex.len() / 2)
        .map(|i| u8::from_str_radix(&dex_hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    let dex = dir.join("classes.dex");
    std::fs::write(&dex, bytes).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_anyandroid"))
        .arg("run-dex")
        .arg(&dex)
        .arg("LFileIoTest;")
        .env("ANYANDROID_SANDBOX", blocker.join("sub"))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!out.status.success(), "the run must fail");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("cannot create the file sandbox"),
        "stderr was: {err}"
    );
}
