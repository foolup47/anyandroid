//! The app's resource table behind `android.content.res.Resources` for the headless path.
//!
//! `--apk app.apk` parses resources.arsc with the 4a parser and installs this as the VM's
//! `ResourcesBridge`, so `Resources.getString`, `getStringArray` and `getIdentifier` answer from the
//! app's own table instead of throwing.

use anyandroid_apk::arsc::{DeviceConfig, Entry, ResTable, Value};
use anyandroid_vm::res::ResourcesBridge;

pub struct ApkResources {
    table: ResTable,
    dev: DeviceConfig,
    /// The framework's resource table, when whoever runs the tool supplies one (docs/DECISIONS.md
    /// entry 13). It never comes from this repo: a framework style or attribute id that is not in the
    /// app's own table resolves against this table when it is present, and is reported as not
    /// established when it is not. Today it is always None, and `--framework-res <path>` on top of
    /// this field is the intended shape.
    framework: Option<ResTable>,
}

/// Installs an APK's resource table on a VM. Both run paths call this, with no branch: the windowed
/// path resolves the same resources as the headless one. Installing it only when `!window` is what
/// made the editor's own `array/typefaces` fail with `Resources$NotFoundException` on the window row
/// while the APK's table held it all along.
pub fn install(vm: &mut anyandroid_vm::Vm, apk: &str) -> Result<(), String> {
    let r = ApkResources::from_apk(apk)?;
    vm.res = Some(Box::new(r));
    Ok(())
}

impl ApkResources {
    pub fn from_apk(path: &str) -> Result<ApkResources, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let arsc =
            anyandroid_apk::read_entry(std::io::Cursor::new(bytes), "resources.arsc", 256 << 20)
                .map_err(|e| format!("{path}: no usable resources.arsc: {e:?}"))?;
        let table = ResTable::parse(&arsc).map_err(|e| format!("{path}: resources.arsc: {e}"))?;
        Ok(ApkResources {
            table,
            dev: DeviceConfig::default(),
            framework: None,
        })
    }
}

impl ApkResources {
    /// The table a style id belongs to: the framework's when a framework table is present and the id
    /// is in the framework package, the app's otherwise. A chain can cross from one to the other,
    /// which is what an app theme with a framework parent does.
    fn style_table(&self, style: i32) -> &ResTable {
        match (&self.framework, (style as u32) >> 24) {
            (Some(f), 1) => f,
            _ => &self.table,
        }
    }
}

impl ResourcesBridge for ApkResources {
    fn string(&self, id: i32) -> Option<String> {
        self.table.string(id as u32, &self.dev)
    }

    fn string_array(&self, id: i32) -> Option<Vec<String>> {
        let items = match self.table.resolve(id as u32, &self.dev)? {
            Entry::Complex { items, .. } => items,
            Entry::Simple(_) => return None,
        };
        let mut out = Vec::with_capacity(items.len());
        for (_, v) in items {
            match v {
                Value::String(s) => out.push(s.clone()),
                Value::Reference(r) => out.push(self.table.string(*r, &self.dev)?),
                _ => return None,
            }
        }
        Some(out)
    }

    fn style_parent(&self, style: i32) -> i32 {
        self.style_table(style)
            .style_parent(style as u32, &self.dev) as i32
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

    fn identifier(&self, name: &str, def_type: &str, _def_package: &str) -> i32 {
        self.table
            .id_of(def_type, name)
            .map(|v| v as i32)
            .unwrap_or(-1)
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;

    fn empty_vm(boot: &anyandroid_dex::Dex) -> anyandroid_vm::Vm<'_> {
        anyandroid_vm::Vm::with_boot(std::slice::from_ref(boot), boot, Box::new(std::io::sink()))
    }

    fn write_fixture(name: &str, hex: &str) -> String {
        let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let path =
            std::env::temp_dir().join(format!("anyandroid-{name}-{}.apk", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn installing_an_apk_supplies_its_table_to_the_vm() {
        let boot = anyandroid_dex::Dex::parse(anyandroid_vm::builtin_boot_dex().to_vec()).unwrap();
        let mut vm = empty_vm(&boot);
        assert!(vm.res.is_none(), "a fresh VM holds no table");
        let apk = write_fixture("respath", include_str!("../../apk/tests/respath.apk.hex"));
        install(&mut vm, &apk).expect("the fixture installs");
        let res = vm.res.as_ref().expect("the table is installed");
        // array/planets, a string array in the app's own package: the shape that failed on the
        // window row as array/typefaces 0x7f010000 in the editor.
        let planets = res
            .string_array(0x7f01_0001)
            .expect("array/planets resolves");
        // The fixture's array is ["Mercury", @string/greeting, "مرحبا"]: a reference in the middle,
        // which the bridge resolves, is the part that matters here.
        assert_eq!(planets.len(), 3, "{planets:?}");
        assert_eq!(planets[0], "Mercury");
        assert_eq!(planets[2], "مرحبا");
        assert!(
            !planets[1].is_empty(),
            "the reference in the array resolves"
        );
        let _ = std::fs::remove_file(&apk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // The fixture is built by scripts/make-res-fixture.sh with aapt2 (the oracle) and checked in as
    // hex, never as a binary: one string and one string array for the resource path.
    // Each call writes its own file and removes it afterwards: cargo runs these tests in parallel,
    // and a shared path means one test truncating the file another is reading (that broke linux CI).
    fn with_fixture<R>(f: impl FnOnce(&ApkResources) -> R) -> R {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let hex: String = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../apk/tests/respath.apk.hex"
        ))
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let path = std::env::temp_dir().join(format!(
            "anyandroid-respath-{}-{}.apk",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, bytes).unwrap();
        let res = ApkResources::from_apk(path.to_str().unwrap()).unwrap();
        let out = f(&res);
        let _ = std::fs::remove_file(&path);
        out
    }

    // IDs come from aapt2's own dump, stored next to the fixture.
    const GREETING: i32 = 0x7f02_0000;
    const TITLE: i32 = 0x7f02_0002;
    const PLANETS: i32 = 0x7f01_0001;
    const NUMBERS: i32 = 0x7f01_0000;

    #[test]
    fn strings_come_from_the_apk_table() {
        with_fixture(|res| {
            assert_eq!(res.string(GREETING).as_deref(), Some("Hello"));
            assert_eq!(res.string(TITLE).as_deref(), Some("Res Path Fixture"));
            assert_eq!(res.string(0x7f02_0001).as_deref(), Some("مرحبا"));
            // A string id is not an array, and an unknown id is None rather than a panic.
            assert_eq!(res.string(PLANETS), None);
            assert_eq!(res.string(0x7f7f_7f7f), None);
        })
    }

    #[test]
    fn string_arrays_follow_references_and_keep_order() {
        with_fixture(|res| {
            // @string/greeting inside the array is followed, exactly as aapt2 dumps it.
            assert_eq!(
                res.string_array(PLANETS),
                Some(vec![
                    "Mercury".to_string(),
                    "Hello".to_string(),
                    "مرحبا".to_string()
                ])
            );
            // A plain <array> of integers is not a string array.
            assert_eq!(res.string_array(NUMBERS), None);
            assert_eq!(res.string_array(TITLE), None);
        })
    }

    #[test]
    fn identifier_resolves_type_and_name() {
        with_fixture(|res| {
            assert_eq!(
                res.identifier("planets", "array", "anyandroid.respath"),
                PLANETS
            );
            assert_eq!(
                res.identifier("greeting", "string", "anyandroid.respath"),
                GREETING
            );
            assert_eq!(res.identifier("missing", "string", ""), -1);
            // A name that exists under another type does not match.
            assert_eq!(res.identifier("planets", "string", ""), -1);
        })
    }
}
