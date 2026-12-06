//! The attribute priority order, pinned by a fixture whose five styles all set the same attribute to
//! a different value (`crates/apk/tests/resprio`, built by `scripts/make-res-fixture.sh`).
//!
//! There is no oracle for this order: aapt2 resolves resources, not priorities, and Robolectric's
//! source stays unread (docs/DECISIONS.md entry 6). The expected output below is written by hand
//! from the Android documentation for
//! `Theme.obtainStyledAttributes(AttributeSet, int[], int defStyleAttr, int defStyleRes)`, which
//! lists the steps in this order: the set's own value, the set's style attribute, defStyleAttr,
//! defStyleRes, the theme. It was not measured against a device.

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_dex::Dex;
use anyandroid_vm::res::ResourcesBridge;
use anyandroid_vm::{on_big_stack, Vm};

fn unhex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// The fixture APK's resource table behind the shim's natives.
struct Fixture {
    table: ResTable,
    dev: DeviceConfig,
}

impl ResourcesBridge for Fixture {
    fn string(&self, id: i32) -> Option<String> {
        self.table.string(id as u32, &self.dev)
    }

    fn string_array(&self, _id: i32) -> Option<Vec<String>> {
        None
    }

    fn identifier(&self, name: &str, def_type: &str, _def_package: &str) -> i32 {
        self.table
            .id_of(def_type, name)
            .map(|v| v as i32)
            .unwrap_or(-1)
    }

    fn style_parent(&self, style: i32) -> i32 {
        self.table.style_parent(style as u32, &self.dev) as i32
    }

    fn style_value_type(&self, style: i32, attr: i32) -> i32 {
        match self
            .table
            .style_value_raw(style as u32, attr as u32, &self.dev)
        {
            Some((t, _)) => t as i32,
            None => 0,
        }
    }

    fn style_value_data(&self, style: i32, attr: i32) -> i32 {
        match self
            .table
            .style_value_raw(style as u32, attr as u32, &self.dev)
        {
            Some((_, d)) => d as i32,
            None => 0,
        }
    }

    fn style_string(&self, style: i32, attr: i32) -> Option<String> {
        self.table
            .style_string(style as u32, attr as u32, &self.dev)
    }
}

#[derive(Clone, Default)]
struct Buf(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_priority_order_picks_one_step_per_case() {
    let apk = unhex(include_str!("../../apk/tests/resprio.apk.hex"));
    let arsc = anyandroid_apk::read_entry(std::io::Cursor::new(apk), "resources.arsc", 1 << 20)
        .expect("resprio carries resources.arsc");
    let table = ResTable::parse(&arsc).expect("resprio's table parses");

    let out = on_big_stack(move || {
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(include_str!("fixtures/theme/classes.dex.hex"))).unwrap();
        let buf = Buf::default();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(buf.clone()));
        vm.use_big_stack_budget();
        vm.res = Some(Box::new(Fixture {
            table,
            dev: DeviceConfig::default(),
        }));
        vm.run_static("LThemeOrderTest;", "main", "([Ljava/lang/String;)V", &[0])
            .expect("the order fixture runs");
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        text
    });

    // One line per case, written from the documentation: the value each step gives android:textSize.
    let expected = "\
xml=51
style-attr=21
defstyle-attr=31
defstyle-res=41
theme=12
theme-parent=11
attr-indirect=61
cycle=IllegalStateException
nothing=-1
";
    assert_eq!(out, expected);
}
