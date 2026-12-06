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
        })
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

    fn identifier(&self, name: &str, def_type: &str, _def_package: &str) -> i32 {
        self.table
            .id_of(def_type, name)
            .map(|v| v as i32)
            .unwrap_or(-1)
    }
}
