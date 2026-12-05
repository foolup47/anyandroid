//! Permanent regression tests from real F-Droid manifests (only the manifest, a few KB, is stored).
use anyandroid_apk::axml::{self, build::*};
use anyandroid_apk::info_from_manifest;

fn fixture(name: &str) -> Vec<u8> {
    let p = format!(
        "{}/tests/fixtures/{name}_manifest.hex",
        env!("CARGO_MANIFEST_DIR")
    );
    let t = std::fs::read_to_string(p).unwrap();
    let t: String = t.split_whitespace().collect();
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&t[i..i + 2], 16).unwrap())
        .collect()
}

/// org.fossify.notes launches through an <activity-alias>. An earlier prototype
/// picked the last <activity> instead and reported the wrong launcher. Never again.
#[test]
fn notes_launcher_is_resolved_through_activity_alias() {
    let i = info_from_manifest(&fixture("notes"), &[]).unwrap();
    assert_eq!(i.package.as_deref(), Some("org.fossify.notes"));
    assert_eq!(i.version_name.as_deref(), Some("1.7.0"));
    assert_eq!(i.min_sdk.as_deref(), Some("26"));
    assert_eq!(i.target_sdk.as_deref(), Some("36"));
    assert_eq!(
        i.main_activity.as_deref(),
        Some("org.fossify.notes.activities.SplashActivity")
    );
    assert_eq!(i.permissions.len(), 6);
}

#[test]
fn fdroid_manifest() {
    let i = info_from_manifest(&fixture("fdroid"), &[]).unwrap();
    assert_eq!(i.package.as_deref(), Some("org.fdroid.fdroid"));
    assert_eq!(i.main_activity.as_deref(), Some("org.fdroid.MainActivity"));
    assert_eq!(i.permissions.len(), 30);
}

#[test]
fn synthetic_alias_launcher() {
    let doc = document(&El {
        name: "manifest",
        attrs: vec![("package", Val::Str("p"))],
        kids: vec![El {
            name: "application",
            attrs: vec![],
            kids: vec![
                El {
                    name: "activity",
                    attrs: vec![("name", Val::Str("p.Real"))],
                    kids: vec![],
                },
                El {
                    name: "activity",
                    attrs: vec![("name", Val::Str("p.Other"))],
                    kids: vec![],
                },
                El {
                    name: "activity-alias",
                    attrs: vec![("targetActivity", Val::Str("p.Real"))],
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
                },
            ],
        }],
    });
    let i = info_from_manifest(&doc, &[]).unwrap();
    assert_eq!(i.main_activity.as_deref(), Some("p.Real"));
}

fn nested(n: usize) -> El {
    let mut e = El {
        name: "manifest",
        attrs: vec![],
        kids: vec![],
    };
    for _ in 0..n {
        e = El {
            name: "manifest",
            attrs: vec![],
            kids: vec![e],
        };
    }
    e
}

#[test]
fn depth_limit_is_enforced() {
    assert!(axml::parse(&document(&nested(10))).is_ok());
    assert!(axml::parse(&document(&nested(axml::MAX_DEPTH + 10))).is_err());
}

#[test]
fn huge_string_count_is_rejected_without_allocating() {
    let mut d = document(&nested(1));
    // string-pool chunk starts at 8; stringCount is at +8
    d[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(axml::parse(&d).is_err());
}
