//! Runs against a real APK when ANYANDROID_TEST_APK is set (CI downloads one from F-Droid).
use anyandroid_apk::read_info_path;

#[test]
fn real_apk_smoke() {
    let Ok(p) = std::env::var("ANYANDROID_TEST_APK") else {
        eprintln!("skipped");
        return;
    };
    let i = read_info_path(std::path::Path::new(&p)).unwrap();
    assert!(i.package.is_some());
    assert!(!i.dex_files.is_empty());
    if let Ok(want) = std::env::var("ANYANDROID_TEST_PACKAGE") {
        assert_eq!(i.package.as_deref(), Some(want.as_str()));
    }
}
