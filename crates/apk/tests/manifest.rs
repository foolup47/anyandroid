use anyandroid_apk::axml::build::{document, El, Val};
use anyandroid_apk::{axml, info_from_manifest};

fn sample() -> Vec<u8> {
    document(&El {
        name: "manifest",
        attrs: vec![
            ("package", Val::Str("com.example.app")),
            ("versionCode", Val::Int(7)),
            ("versionName", Val::Str("1.2.3")),
        ],
        kids: vec![
            El {
                name: "uses-sdk",
                attrs: vec![
                    ("minSdkVersion", Val::Int(26)),
                    ("targetSdkVersion", Val::Int(34)),
                ],
                kids: vec![],
            },
            El {
                name: "uses-permission",
                attrs: vec![("name", Val::Str("android.permission.INTERNET"))],
                kids: vec![],
            },
            El {
                name: "application",
                attrs: vec![],
                kids: vec![El {
                    name: "activity",
                    attrs: vec![("name", Val::Str(".Main")), ("exported", Val::Bool(true))],
                    kids: vec![El {
                        name: "intent-filter",
                        attrs: vec![],
                        kids: vec![
                            El {
                                name: "action",
                                attrs: vec![("name", Val::Str("android.intent.action.MAIN"))],
                                kids: vec![],
                            },
                            El {
                                name: "category",
                                attrs: vec![("name", Val::Str("android.intent.category.LAUNCHER"))],
                                kids: vec![],
                            },
                        ],
                    }],
                }],
            },
        ],
    })
}

#[test]
fn parses_synthetic_manifest() {
    let names: Vec<String> = [
        "AndroidManifest.xml",
        "classes.dex",
        "classes2.dex",
        "resources.arsc",
        "lib/x86_64/liba.so",
        "lib/arm64-v8a/liba.so",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let i = info_from_manifest(&sample(), &names).unwrap();
    assert_eq!(i.package.as_deref(), Some("com.example.app"));
    assert_eq!(i.version_code.as_deref(), Some("7"));
    assert_eq!(i.version_name.as_deref(), Some("1.2.3"));
    assert_eq!(i.min_sdk.as_deref(), Some("26"));
    assert_eq!(i.target_sdk.as_deref(), Some("34"));
    assert_eq!(i.permissions, vec!["android.permission.INTERNET"]);
    assert_eq!(i.main_activity.as_deref(), Some(".Main"));
    assert_eq!(i.activities[0].exported.as_deref(), Some("true"));
    assert_eq!(i.abis, vec!["arm64-v8a", "x86_64"]);
    assert_eq!(i.dex_files, vec!["classes.dex", "classes2.dex"]);
    assert!(i.has_resources_arsc);
}

#[test]
fn rejects_garbage_without_panicking() {
    assert!(axml::parse(&[]).is_err());
    assert!(axml::parse(b"not xml at all").is_err());
    let mut d = sample();
    for cut in [10usize, 40, 100, d.len() - 3] {
        let _ = axml::parse(&d[..cut]);
    }
    // corrupt every byte position in turn: must never panic
    for i in 0..d.len() {
        let old = d[i];
        d[i] = old ^ 0xff;
        let _ = axml::parse(&d);
        d[i] = old;
    }
}
