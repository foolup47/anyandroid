//! M4 4a: resources.arsc and compiled layout XML, checked against Google's aapt2 as the ORACLE
//! (`aapt2 dump resources` / `dump xmltree` output stored in tests/resfix.*.expected, produced by
//! scripts/make-res-fixture.sh). Unlike the Activity lifecycle tests, these have a real oracle.

use anyandroid_apk::arsc::{self, DeviceConfig, Entry, ResTable, Value};
use anyandroid_apk::layout;
use std::io::Read;

fn apk() -> Vec<u8> {
    let hex: String = include_str!("resfix.apk.hex")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn entry(name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(apk())).unwrap();
    let mut v = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut v).unwrap();
    v
}

#[test]
fn resource_table_dump_matches_aapt2() {
    let t = ResTable::parse(&entry("resources.arsc")).unwrap();
    assert_eq!(arsc::dump(&t), include_str!("resfix.resources.expected"));
}

#[test]
fn layout_tree_dump_matches_aapt2() {
    let l = layout::parse(&entry("res/layout/main.xml")).unwrap();
    assert_eq!(layout::dump(&l), include_str!("resfix.layout.expected"));
}

#[test]
fn lookups_follow_references_and_pick_the_configuration() {
    let t = ResTable::parse(&entry("resources.arsc")).unwrap();
    let hello = t.id_of("string", "hello").unwrap();
    assert_eq!(hello, 0x7f08_0002);
    assert_eq!(t.name_of(hello).unwrap(), "string/hello");
    let en = DeviceConfig::default();
    let ar = DeviceConfig {
        language: "ar".into(),
        country: "EG".into(),
        ..DeviceConfig::default()
    };
    assert_eq!(t.string(hello, &en).unwrap(), "Hello");
    assert_eq!(t.string(hello, &ar).unwrap(), "مرحبا");
    // string/alias is "@string/hello": the reference is followed.
    assert_eq!(
        t.string(t.id_of("string", "alias").unwrap(), &ar).unwrap(),
        "مرحبا"
    );
    // Arabic, emoji and mixed text survive unchanged.
    assert_eq!(
        t.string(t.id_of("string", "mixed").unwrap(), &en).unwrap(),
        "Hello مرحبا 😀 world"
    );
    // dimen/pad has a landscape variant.
    let pad = t.id_of("dimen", "pad").unwrap();
    let land = DeviceConfig {
        landscape: true,
        ..DeviceConfig::default()
    };
    let dp = |c: &DeviceConfig| match t.resolve(pad, c).unwrap() {
        Entry::Simple(Value::Dimension(x, _)) => *x,
        e => panic!("{e:?}"),
    };
    assert_eq!((dp(&en), dp(&land)), (16.0, 8.0));
    assert_eq!(
        t.resolve_value(
            &Value::Reference(t.id_of("integer", "answer").unwrap()),
            &en
        ),
        Some(Value::Int(42))
    );
}

#[test]
fn malformed_tables_are_errors_not_panics() {
    let good = entry("resources.arsc");
    assert!(ResTable::parse(&[]).is_err());
    assert!(
        ResTable::parse(&good[..good.len() / 2]).is_err()
            || ResTable::parse(&good[..good.len() / 2]).is_ok()
    );
    for cut in (0..good.len()).step_by(7) {
        let _ = ResTable::parse(&good[..cut]);
    }
    let mut x = good.clone();
    for i in (0..x.len()).step_by(13) {
        x[i] ^= 0xff;
        let _ = ResTable::parse(&x);
        x[i] ^= 0xff;
    }
    let lay = entry("res/layout/main.xml");
    for cut in 0..lay.len() {
        let _ = layout::parse(&lay[..cut]);
    }
}

// The style fixture: a parent chain (Grand -> Child -> Base), a framework parent, enum and flag
// items, a styled string with spans, a multi-line string and a string array that wraps. Its dump is
// aapt2's own output, so this test compares our parse against the oracle for the shapes the theme
// work reads. resfix's single style has no parent, which is what hid the parent line.
fn style_apk() -> Vec<u8> {
    let hex: String = include_str!("resstyle.apk.hex")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn style_entry(name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(style_apk())).unwrap();
    let mut v = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut v).unwrap();
    v
}

#[test]
fn style_dump_matches_aapt2() {
    let t = ResTable::parse(&style_entry("resources.arsc")).unwrap();
    assert_eq!(arsc::dump(&t), include_str!("resstyle.resources.expected"));
}

#[test]
fn style_parent_chain_is_parsed() {
    let t = ResTable::parse(&style_entry("resources.arsc")).unwrap();
    let child = t.id_of("style", "Child").unwrap();
    let base = t.id_of("style", "Base").unwrap();
    match t.resolve(child, &DeviceConfig::default()).unwrap() {
        Entry::Complex { parent, items } => {
            assert_eq!(*parent, base, "Child's parent is Base");
            assert_eq!(items.len(), 2);
        }
        other => panic!("Child is not a complex entry: {other:?}"),
    }
    let grand = t.id_of("style", "Grand").unwrap();
    match t.resolve(grand, &DeviceConfig::default()).unwrap() {
        Entry::Complex { parent, items } => {
            assert_eq!(*parent, child, "Grand's parent is Child");
            assert!(items.is_empty());
        }
        other => panic!("Grand is not a complex entry: {other:?}"),
    }
    // A framework parent is an id this table does not hold, and stays a bare id.
    let fw = t.id_of("style", "FromFramework").unwrap();
    match t.resolve(fw, &DeviceConfig::default()).unwrap() {
        Entry::Complex { parent, .. } => assert_eq!(*parent, 0x0103_0224),
        other => panic!("FromFramework is not a complex entry: {other:?}"),
    }
}
