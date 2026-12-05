//! APK loading for AnyAndroid (M1): zip access and binary AndroidManifest.xml parsing.
//! Untrusted input: every read is bounds-checked and returns an error instead of panicking.

pub mod arsc;
pub mod axml;
pub mod layout;

use serde::Serialize;
use std::io::{Read, Seek};

#[derive(Debug, thiserror::Error)]
pub enum ApkError {
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("AndroidManifest.xml missing from APK")]
    NoManifest,
    #[error("malformed binary XML: {0}")]
    Axml(String),
}

#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct Activity {
    pub name: Option<String>,
    pub exported: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct ApkInfo {
    pub package: Option<String>,
    pub version_code: Option<String>,
    pub version_name: Option<String>,
    pub min_sdk: Option<String>,
    pub target_sdk: Option<String>,
    pub permissions: Vec<String>,
    pub features: Vec<String>,
    pub activities: Vec<Activity>,
    pub main_activity: Option<String>,
    pub abis: Vec<String>,
    pub dex_files: Vec<String>,
    pub has_resources_arsc: bool,
    pub entries: usize,
}

/// Build an `ApkInfo` from a manifest (binary XML) plus the APK entry names.
pub fn info_from_manifest(manifest: &[u8], names: &[String]) -> Result<ApkInfo, ApkError> {
    let events = axml::parse(manifest)?;
    let mut info = ApkInfo::default();
    let mut cur_activity: Option<usize> = None;
    let mut in_activity = false;
    let mut alias_target: Option<String> = None;
    for ev in &events {
        match ev {
            axml::Event::End { name } => {
                if name == "activity" || name == "activity-alias" {
                    in_activity = false;
                }
            }
            axml::Event::Start { name, attrs } => {
                let a = |k: &str| attrs.get(k).cloned().flatten();
                match name.as_str() {
                    "manifest" => {
                        info.package = a("package");
                        info.version_code = a("versionCode");
                        info.version_name = a("versionName");
                    }
                    "uses-sdk" => {
                        info.min_sdk = a("minSdkVersion");
                        info.target_sdk = a("targetSdkVersion");
                    }
                    "uses-permission" => info.permissions.extend(a("name")),
                    "uses-feature" => info.features.extend(a("name")),
                    "activity" => {
                        info.activities.push(Activity {
                            name: a("name"),
                            exported: a("exported"),
                        });
                        cur_activity = Some(info.activities.len() - 1);
                        in_activity = true;
                    }
                    "activity-alias" => {
                        // launcher entries are often aliases; the alias points at the real activity
                        alias_target = a("targetActivity");
                        cur_activity = None;
                        in_activity = true;
                    }
                    "action"
                        if in_activity
                            && a("name").as_deref() == Some("android.intent.action.MAIN") =>
                    {
                        if let Some(i) = cur_activity {
                            info.main_activity = info.activities[i].name.clone();
                        } else if alias_target.is_some() {
                            info.main_activity = alias_target.clone();
                        }
                    }
                    "category"
                        if in_activity
                            && a("name").as_deref() == Some("android.intent.category.LAUNCHER") =>
                    {
                        if let Some(i) = cur_activity {
                            info.main_activity = info.activities[i].name.clone();
                        } else if alias_target.is_some() {
                            info.main_activity = alias_target.clone();
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let mut abis: Vec<String> = names
        .iter()
        .filter_map(|n| {
            let mut p = n.split('/');
            match (p.next(), p.next(), p.next()) {
                (Some("lib"), Some(abi), Some(_)) => Some(abi.to_string()),
                _ => None,
            }
        })
        .collect();
    abis.sort();
    abis.dedup();
    info.abis = abis;
    let mut dex: Vec<String> = names
        .iter()
        .filter(|n| n.ends_with(".dex") && !n.contains('/'))
        .cloned()
        .collect();
    dex.sort();
    info.dex_files = dex;
    info.has_resources_arsc = names.iter().any(|n| n == "resources.arsc");
    info.entries = names.len();
    Ok(info)
}

const MAX_MANIFEST: u64 = 64 * 1024 * 1024;

pub fn read_info<R: Read + Seek>(reader: R) -> Result<ApkInfo, ApkError> {
    let mut z = zip::ZipArchive::new(reader)?;
    let names: Vec<String> = z.file_names().map(|s| s.to_string()).collect();
    let mut buf = Vec::new();
    {
        let f = z
            .by_name("AndroidManifest.xml")
            .map_err(|_| ApkError::NoManifest)?;
        f.take(MAX_MANIFEST).read_to_end(&mut buf)?;
    }
    info_from_manifest(&buf, &names)
}

pub fn read_info_path(path: &std::path::Path) -> Result<ApkInfo, ApkError> {
    read_info(std::fs::File::open(path)?)
}

/// Read one entry (for example `classes.dex`) from an APK, refusing entries over `max_bytes`.
pub fn read_entry<R: Read + Seek>(
    reader: R,
    name: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, ApkError> {
    let mut z = zip::ZipArchive::new(reader)?;
    let f = z.by_name(name)?;
    if f.size() > max_bytes {
        return Err(ApkError::Axml(format!(
            "{name} larger than {max_bytes} bytes"
        )));
    }
    let mut buf = Vec::new();
    f.take(max_bytes).read_to_end(&mut buf)?;
    Ok(buf)
}
