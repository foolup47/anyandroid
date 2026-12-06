//! Per-side padding in the inflater (paddingLeft, paddingTop, paddingRight, paddingBottom).
//!
//! The editor's custom action bar view (a TextView) carries paddingLeft and paddingRight at 16dp
//! each, and the inflater used to record both as "did not apply". The fixture `respad` is built by
//! aapt2 from `crates/apk/tests/respad/res/layout/pad.xml`; its first child has those same two
//! attributes. The expected numbers are NOT typed in here: they are read from aapt2's own dump of
//! the compiled layout (`respad.layout.expected`), the oracle for what the attributes say, and then
//! multiplied by the density. What there is no oracle for is Android's own padding arithmetic, which
//! is written from the documentation: a named side wins over `padding`, and each dp is rounded.

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_apk::layout;
use anyandroid_ui::inflate::{inflate, Context};
use anyandroid_ui::View;
use std::io::Read;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn entry(name: &str) -> Vec<u8> {
    let hex = std::fs::read_to_string(root().join("crates/apk/tests/respad.apk.hex")).unwrap();
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    let apk: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(apk)).unwrap();
    let mut v = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut v).unwrap();
    v
}

/// The inflated tree and the report lines the inflater printed.
fn inflated(density: f32) -> (View, Vec<String>) {
    let table = ResTable::parse(&entry("resources.arsc")).unwrap();
    let lay = layout::parse(&entry("res/layout/pad.xml")).unwrap();
    let device = DeviceConfig::default();
    let ctx = Context {
        theme_id: 0,
        notes: std::cell::RefCell::new(Vec::new()),
        report: std::cell::RefCell::new(Vec::new()),
        table: &table,
        device: &device,
        density,
    };
    let v = inflate(&lay, &ctx).unwrap();
    let report = ctx.report.borrow().clone();
    (v, report)
}

/// What aapt2 says each TextView's padding attributes are, in dp, as [left, top, right, bottom,
/// all-sides]. `None` where the attribute is absent.
fn aapt2_padding() -> Vec<[Option<f32>; 5]> {
    let dump =
        std::fs::read_to_string(root().join("crates/apk/tests/respad.layout.expected")).unwrap();
    let ids = [
        "0x010100d6",
        "0x010100d7",
        "0x010100d8",
        "0x010100d9",
        "0x010100d5",
    ];
    let mut out: Vec<[Option<f32>; 5]> = Vec::new();
    for line in dump.lines() {
        let t = line.trim();
        if t.starts_with("E: TextView") {
            out.push([None; 5]);
        }
        for (i, id) in ids.iter().enumerate() {
            if let Some(pos) = t.find(&format!("({id})=")) {
                let val = &t[pos + id.len() + 3..];
                let num = val
                    .strip_suffix("dp")
                    .unwrap_or_else(|| panic!("aapt2 gave a padding that is not in dp: {t}"));
                out.last_mut().unwrap()[i] = Some(num.parse().unwrap());
            }
        }
    }
    out
}

fn expected(dp: &[Option<f32>; 5], density: f32) -> [i32; 4] {
    let px = |d: f32| (d * density).round() as i32;
    let all = dp[4].map_or(0, px);
    let mut p = [all; 4];
    for i in 0..4 {
        if let Some(d) = dp[i] {
            p[i] = px(d);
        }
    }
    p
}

#[test]
fn the_oracle_dump_has_the_attributes_this_test_needs() {
    let dp = aapt2_padding();
    assert_eq!(dp.len(), 3, "the layout has three TextViews");
    // The editor's own pair: paddingLeft and paddingRight, 16dp, nothing else.
    assert_eq!(dp[0], [Some(16.0), None, Some(16.0), None, None]);
}

#[test]
fn per_side_padding_is_applied_at_three_densities() {
    let dp = aapt2_padding();
    for density in [1.0f32, 1.5, 2.0] {
        let (root, report) = inflated(density);
        assert_eq!(root.children.len(), 3);
        for (i, child) in root.children.iter().enumerate() {
            assert_eq!(
                child.padding,
                expected(&dp[i], density),
                "child {i} at density {density}"
            );
        }
        // Written out from the definition of a dp (px = dp * density), not from `expected()`, so a
        // person can check each number without reading this file's own arithmetic. Fractions round
        // half up, which is what the documented getDimensionPixelSize does ("rounded").
        let literal: [[i32; 4]; 3] = if density == 1.0 {
            [[16, 0, 16, 0], [8, 2, 8, 4], [1, 2, 3, 4]]
        } else if density == 1.5 {
            // child 2: 1dp = 1.5px -> 2 (truncating would give 1), 3dp = 4.5px -> 5 (would give 4).
            [[24, 0, 24, 0], [12, 3, 12, 6], [2, 3, 5, 6]]
        } else {
            [[32, 0, 32, 0], [16, 4, 16, 8], [2, 4, 6, 8]]
        };
        for (i, want) in literal.iter().enumerate() {
            assert_eq!(
                &root.children[i].padding, want,
                "child {i} at density {density}, written out by hand"
            );
        }
        // The inflater must no longer call any of the four attributes unapplied.
        let said: Vec<&String> = report.iter().filter(|l| l.contains("padding")).collect();
        assert!(said.is_empty(), "padding reported as unapplied: {said:?}");
    }
}
