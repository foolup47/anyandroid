//! `theme <apk>`: what theme an app declares and what that theme actually resolves to.
//!
//! Read-only and deliberately small: it reads android:theme from the binary manifest, walks the
//! style's parent chain in resources.arsc, prints each style's attribute/value pairs, and can print
//! the same lines aapt2 prints for those resources so a script can diff them. It resolves nothing
//! and applies no priority order; that is the next item's job.
//!
//! `--diff <file>` compares our blocks with an `aapt2 dump resources` capture. It is deliberately
//! loud about what it could not establish: a style whose parent is not in the APK (a framework
//! theme), a theme id missing from the table, or a resource aapt2 did not dump all end up in the
//! output as NOT ESTABLISHED rather than as a clean result.

use anyandroid_apk::arsc::{self, DeviceConfig, Entry, ResTable};
use anyandroid_apk::axml;
use std::collections::BTreeMap;
use std::process::ExitCode;

pub fn theme_cmd(args: &[String]) -> ExitCode {
    let mut apk: Option<&String> = None;
    let mut package: Option<&String> = None;
    let mut diff: Option<&String> = None;
    let mut styles: Vec<&String> = Vec::new();
    let mut json = false;
    let mut aapt2_format = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--package" => {
                i += 1;
                package = args.get(i);
            }
            "--diff" => {
                i += 1;
                diff = args.get(i);
            }
            "--style" => {
                i += 1;
                match args.get(i) {
                    Some(v) => styles.push(v),
                    None => {
                        eprintln!("error: --style needs a value");
                        return ExitCode::from(2);
                    }
                }
            }
            "--json" => json = true,
            "--aapt2-format" => aapt2_format = true,
            other if !other.starts_with("--") => apk = Some(&args[i]),
            other => {
                eprintln!("error: unknown option {other}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(apk) = apk else {
        eprintln!("usage: anyandroid theme <app.apk> [--package NAME] [--style <style/Name|0xID>] [--json] [--aapt2-format] [--diff <aapt2-dump.txt>]");
        return ExitCode::from(2);
    };

    let (manifest, table, manifest_package) = match load(apk) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let decl = match declared_themes(&manifest) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let mut report = Report::build(package.cloned().or(manifest_package), decl, &table);
    for want in &styles {
        let id = match style_id(&table, want) {
            Ok(id) => id,
            Err(e) => {
                eprintln!("error: --style {want}: {e}");
                return ExitCode::from(2);
            }
        };
        report.push_root(&table, format!("--style {want}"), id);
    }

    if aapt2_format {
        print!("{}", report.aapt2_blocks(&table));
        return ExitCode::SUCCESS;
    }
    if json {
        println!("{}", report.to_json(&table));
        return ExitCode::SUCCESS;
    }
    print!("{}", report.to_text(&table));
    match diff {
        None => ExitCode::SUCCESS,
        Some(path) => {
            let other = match std::fs::read_to_string(path) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {path}: {e}");
                    return ExitCode::from(1);
                }
            };
            let outcome = compare(&report, &table, &other);
            print!("{}", outcome.text);
            if outcome.clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
    }
}

type Loaded = (Vec<u8>, ResTable, Option<String>);

fn load(apk: &str) -> Result<Loaded, String> {
    let f = std::fs::File::open(apk).map_err(|e| format!("{apk}: {e}"))?;
    let manifest = anyandroid_apk::read_entry(f, "AndroidManifest.xml", 16 << 20)
        .map_err(|e| format!("{apk}: AndroidManifest.xml: {e}"))?;
    let f = std::fs::File::open(apk).map_err(|e| format!("{apk}: {e}"))?;
    let arsc_bytes = anyandroid_apk::read_entry(f, "resources.arsc", 256 << 20)
        .map_err(|e| format!("{apk}: resources.arsc: {e}"))?;
    let table = ResTable::parse(&arsc_bytes).map_err(|e| format!("{apk}: resources.arsc: {e}"))?;
    let package = axml::parse(&manifest).ok().and_then(|events| {
        events.iter().find_map(|ev| match ev {
            axml::Event::Start { name, attrs } if name == "manifest" => {
                attrs.get("package").cloned().flatten()
            }
            _ => None,
        })
    });
    Ok((manifest, table, package))
}

/// A theme declaration as it appears in the manifest: the raw attribute text and, when it can be
/// read, the resource id it points at.
#[derive(Debug, Clone, Default)]
pub struct ThemeDecl {
    /// `application`, or `activity <name>`.
    pub where_: String,
    pub raw: Option<String>,
    pub id: Option<u32>,
}

/// Everything the diagnostic prints, built once so the text, json and aapt2 forms agree.
#[derive(Debug, Default)]
pub struct Report {
    pub package: Option<String>,
    pub decls: Vec<ThemeDecl>,
    /// One chain per declaration that names a theme: where it came from, then the style ids from
    /// the declaration down to the last parent this APK holds.
    pub chains: Vec<(String, Vec<u32>)>,
    /// Things that stop the chain or the comparison from being complete.
    pub unresolved: Vec<String>,
}

fn declared_themes(manifest: &[u8]) -> Result<Vec<ThemeDecl>, String> {
    let events = axml::parse(manifest).map_err(|e| format!("AndroidManifest.xml: {e}"))?;
    let mut out = Vec::new();
    let mut activity: Option<String> = None;
    for ev in &events {
        match ev {
            axml::Event::Start { name, attrs } => {
                if name == "activity" || name == "activity-alias" {
                    activity = attrs.get("name").cloned().flatten();
                }
                if name == "application" || name == "activity" || name == "activity-alias" {
                    let raw = attrs.get("theme").cloned().flatten();
                    let where_ = if name == "application" {
                        "application".to_string()
                    } else {
                        format!(
                            "activity {}",
                            activity.clone().unwrap_or_else(|| "(unnamed)".into())
                        )
                    };
                    out.push(ThemeDecl {
                        where_,
                        raw,
                        id: None,
                    });
                }
            }
            axml::Event::End { name } => {
                if name == "activity" || name == "activity-alias" {
                    activity = None;
                }
            }
        }
    }
    Ok(out)
}

impl Report {
    fn build(package: Option<String>, decls: Vec<ThemeDecl>, table: &ResTable) -> Report {
        let mut r = Report {
            package,
            decls,
            ..Default::default()
        };
        for d in &mut r.decls {
            let Some(raw) = d.raw.clone() else { continue };
            d.id = resolve_decl(&raw, table);
            if d.id.is_none() {
                r.unresolved.push(format!(
                    "{}: theme {raw} is not a resource this APK's table can resolve",
                    d.where_
                ));
            }
        }
        // Every declared theme is followed, each as its own chain: an activity can override the
        // application's theme, and one merged chain would misrepresent both.
        for d in &r.decls {
            let Some(id) = d.id else { continue };
            let (chain, unresolved) = follow(table, id);
            r.chains.push((d.where_.clone(), chain));
            for u in unresolved {
                if !r.unresolved.contains(&u) {
                    r.unresolved.push(u);
                }
            }
        }
        r
    }

    fn name(&self, table: &ResTable, id: u32) -> String {
        table
            .name_of(id)
            .unwrap_or_else(|| format!("0x{id:08x} (not in this APK)"))
    }

    /// Adds a chain from an explicit root, for `--style`, so a style the manifest does not reach
    /// can still be compared against aapt2.
    pub fn push_root(&mut self, table: &ResTable, where_: String, id: u32) {
        let (chain, unresolved) = follow(table, id);
        // A root the manifest already reaches would only repeat itself in the report.
        if !self.chains.iter().any(|(_, c)| c.contains(&id)) {
            self.chains.push((where_, chain));
        }
        for u in unresolved {
            if !self.unresolved.contains(&u) {
                self.unresolved.push(u);
            }
        }
    }

    /// Every id any chain mentions, once, in order of first appearance.
    pub fn ids(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        for (_, chain) in &self.chains {
            for id in chain {
                if !out.contains(id) {
                    out.push(*id);
                }
            }
        }
        out
    }

    pub fn aapt2_blocks(&self, table: &ResTable) -> String {
        arsc::dump_ids(table, &self.ids())
    }

    pub fn to_text(&self, table: &ResTable) -> String {
        let mut o = String::new();
        o += &format!(
            "package: {}\n",
            self.package
                .clone()
                .unwrap_or_else(|| "(no package)".into())
        );
        if self.decls.iter().all(|d| d.raw.is_none()) {
            o += "theme: none declared (no android:theme on application or any activity)\n";
        }
        for d in &self.decls {
            match (&d.raw, d.id) {
                (Some(raw), Some(id)) => {
                    o += &format!("{}: {raw} -> {}\n", d.where_, self.name(table, id))
                }
                (Some(raw), None) => o += &format!("{}: {raw} (unresolved)\n", d.where_),
                _ => {}
            }
        }
        if !self.chains.is_empty() {
            o += "\nchains:\n";
            for (where_, chain) in &self.chains {
                let names: Vec<String> = chain.iter().map(|id| self.name(table, *id)).collect();
                o += &format!("  {where_}: {}\n", names.join(" -> "));
            }
        }
        for id in self.ids() {
            let Some(name) = table.name_of(id) else {
                continue;
            };
            match table.resolve(id, &DeviceConfig::default()) {
                Some(Entry::Complex { parent, items }) => {
                    o += &format!("\n{name} (0x{id:08x}), {} attributes\n", items.len());
                    if *parent != 0 {
                        o += &format!("  parent: {}\n", self.name(table, *parent));
                    }
                    for (n, v) in items {
                        o += &format!(
                            "  {} = {}\n",
                            attr_label(table, *n),
                            arsc::value_text(table, "style", v)
                        );
                    }
                }
                Some(Entry::Simple(_)) => {
                    o += &format!("\n{name} (0x{id:08x}) is not a style\n");
                }
                None => {}
            }
        }
        if !self.unresolved.is_empty() {
            o += "\nNOT ESTABLISHED:\n";
            for u in &self.unresolved {
                o += &format!("  - {u}\n");
            }
        }
        o
    }

    pub fn to_json(&self, table: &ResTable) -> String {
        let mut root = serde_json::Map::new();
        root.insert("package".into(), serde_json::json!(self.package));
        let decls: Vec<_> = self
            .decls
            .iter()
            .map(|d| {
                serde_json::json!({
                    "where": d.where_,
                    "raw": d.raw,
                    "id": d.id.map(|i| format!("0x{i:08x}")),
                    "name": d.id.and_then(|i| table.name_of(i)),
                })
            })
            .collect();
        root.insert("declared".into(), serde_json::json!(decls));
        let chain: Vec<_> = self
            .ids()
            .iter()
            .map(|id| {
                let items: Vec<_> = match table.resolve(*id, &DeviceConfig::default()) {
                    Some(Entry::Complex { parent: _, items }) => items
                        .iter()
                        .map(|(n, v)| {
                            serde_json::json!({
                                "attr": attr_label(table, *n),
                                "value": arsc::value_text(table, "style", v),
                            })
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                serde_json::json!({
                    "id": format!("0x{id:08x}"),
                    "name": table.name_of(*id),
                    "in_this_apk": table.name_of(*id).is_some(),
                    "items": items,
                })
            })
            .collect();
        root.insert("chain".into(), serde_json::json!(chain));
        let chains: Vec<_> = self
            .chains
            .iter()
            .map(|(where_, ids)| {
                serde_json::json!({
                    "where": where_,
                    "ids": ids.iter().map(|i| format!("0x{i:08x}")).collect::<Vec<_>>(),
                })
            })
            .collect();
        root.insert("chains".into(), serde_json::json!(chains));
        root.insert("unresolved".into(), serde_json::json!(self.unresolved));
        serde_json::to_string_pretty(&serde_json::Value::Object(root)).unwrap()
    }
}

/// `@0x7f0d0000` is how the binary manifest carries a reference; `@style/Name` and
/// `@android:style/Name` appear when a manifest was built by something else.
fn resolve_decl(raw: &str, table: &ResTable) -> Option<u32> {
    let t = raw.trim();
    if let Some(hex) = t.strip_prefix("@0x") {
        return u32::from_str_radix(hex, 16).ok();
    }
    if let Some(name) = t.strip_prefix("@style/") {
        return table.id_of("style", name);
    }
    None
}

/// Resolves a `--style` argument: `0x7f090003`, a decimal id, or `style/Name`.
fn style_id(table: &ResTable, want: &str) -> Result<u32, String> {
    if let Some(hex) = want.strip_prefix("0x").or_else(|| want.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).map_err(|e| format!("not a hex id: {e}"));
    }
    if want.chars().all(|c| c.is_ascii_digit()) {
        return want
            .parse::<u32>()
            .map_err(|e| format!("not a decimal id: {e}"));
    }
    let (type_name, key) = want
        .split_once('/')
        .ok_or_else(|| "expected style/Name, 0xID or a decimal id".to_string())?;
    table
        .id_of(type_name, key)
        .ok_or_else(|| format!("{want} is not in this APK's table"))
}

/// An attribute name as the app's table knows it. A `0x01…` id is the framework package, whose
/// names are not in this APK: the id is printed with that fact attached rather than as a name.
fn attr_label(table: &ResTable, id: u32) -> String {
    let label = arsc::style_item_label(table, id);
    if label.starts_with("0x01") {
        format!("{label} (framework attribute)")
    } else {
        label
    }
}

/// `style/Name (0x7f…)`, or the bare id when the table does not hold it.
fn label(table: &ResTable, id: u32) -> String {
    match table.name_of(id) {
        Some(n) => format!("{n} (0x{id:08x})"),
        None => format!("0x{id:08x}"),
    }
}

/// Follows a style's parents. Stops at a parent that is not in this table, which is the normal case
/// for a framework theme, and says so rather than pretending the chain ended.
fn follow(table: &ResTable, id: u32) -> (Vec<u32>, Vec<String>) {
    let mut chain = Vec::new();
    let mut unresolved = Vec::new();
    let mut cur = id;
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..32 {
        if !seen.insert(cur) {
            unresolved.push(format!(
                "0x{cur:08x}: parent chain loops back on itself, stopped"
            ));
            break;
        }
        match table.resolve(cur, &DeviceConfig::default()) {
            Some(Entry::Complex { parent, .. }) => {
                chain.push(cur);
                let p = *parent;
                if p == 0 {
                    return (chain, unresolved);
                }
                if table.name_of(p).is_none() {
                    unresolved.push(format!(
                        "{} has parent 0x{p:08x}, which is not in this APK (a framework style)",
                        label(table, cur)
                    ));
                    return (chain, unresolved);
                }
                cur = p;
            }
            Some(Entry::Simple(_)) => {
                chain.push(cur);
                unresolved.push(format!(
                    "{} is a simple value, not a style",
                    label(table, cur)
                ));
                return (chain, unresolved);
            }
            None => {
                // The declared id belongs in the chain: the diagnostic shows where it stopped.
                chain.push(cur);
                unresolved.push(format!("{} is not in this APK's table", label(table, cur)));
                return (chain, unresolved);
            }
        }
    }
    unresolved.push("parent chain is deeper than 32, stopped".into());
    (chain, unresolved)
}

pub struct DiffOutcome {
    pub text: String,
    pub clean: bool,
}

/// Compares our blocks with an `aapt2 dump resources` capture.
///
/// Order of config lines inside an entry is not compared: APKs built by older aapt2 builds store
/// configs in a different order, and that is noise. Everything else is compared line by line. A
/// resource aapt2 did not dump, a chain link this APK does not hold, or a missing block makes the
/// result not established, and the exit code says so.
pub fn compare(report: &Report, table: &ResTable, aapt2_dump: &str) -> DiffOutcome {
    let theirs = blocks(aapt2_dump);
    let ours = blocks(&report.aapt2_blocks(table));
    let mut text = String::new();
    let mut differing = 0;
    let mut compared = 0;
    for id in &report.ids() {
        let Some(name) = table.name_of(*id) else {
            continue;
        };
        let (Some(o), Some(t)) = (ours.get(id), theirs.get(id)) else {
            text += &format!("NOT ESTABLISHED: {name} (0x{id:08x}) is not in the aapt2 dump\n");
            continue;
        };
        compared += 1;
        // Compare the config lines of the block as a set: same lines, any order.
        let mut a: Vec<&String> = o.iter().collect();
        let mut b: Vec<&String> = t.iter().collect();
        a.sort();
        b.sort();
        if a != b {
            differing += 1;
            text += &format!("DIFFERS: {name} (0x{id:08x})\n");
            for line in a.iter().filter(|l| !b.contains(l)) {
                text += &format!("  ours only: {line}\n");
            }
            for line in b.iter().filter(|l| !a.contains(l)) {
                text += &format!("  aapt2 only: {line}\n");
            }
        }
    }
    for u in &report.unresolved {
        text += &format!("NOT ESTABLISHED: {u}\n");
    }
    if report.ids().is_empty() {
        text += "NOT ESTABLISHED: no theme chain to compare\n";
    }
    // A style we could not build a block for is unestablished too, even when the chain resolved.
    let missing_block = report.ids().iter().any(|id| {
        table.name_of(*id).is_some() && (!ours.contains_key(id) || !theirs.contains_key(id))
    });
    let blocked = !report.unresolved.is_empty() || report.ids().is_empty() || missing_block;
    // Three outcomes, never a clean result the comparison did not establish.
    let clean = differing == 0 && !blocked;
    let verdict = if differing > 0 {
        format!("differs in {differing} of {compared} style(s) compared against aapt2")
    } else if blocked {
        format!(
            "no difference in the {compared} style(s) both sides resolve, but the comparison could not cover everything (see NOT ESTABLISHED above): not a clean result"
        )
    } else {
        format!("identical in all {compared} style(s) compared against aapt2")
    };
    DiffOutcome {
        text: format!("{verdict}\n") + &text,
        clean,
    }
}

/// Splits an `aapt2 dump resources` capture into blocks keyed by resource id. A block runs from its
/// `resource 0x…` line to the next `resource` or `type` line.
fn blocks(dump: &str) -> BTreeMap<u32, Vec<String>> {
    let mut out: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut cur: Option<u32> = None;
    for line in dump.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("resource 0x") {
            let id = u32::from_str_radix(rest.split_whitespace().next().unwrap_or(""), 16).ok();
            cur = id;
            if let Some(id) = id {
                out.entry(id).or_default();
            }
            continue;
        }
        if t.starts_with("type ") {
            cur = None;
            continue;
        }
        if let Some(id) = cur {
            out.entry(id).or_default().push(line.trim_end().to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resstyle() -> ResTable {
        let hex: String = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../apk/tests/resstyle.apk.hex"
        ))
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut v = Vec::new();
        use std::io::Read;
        z.by_name("resources.arsc")
            .unwrap()
            .read_to_end(&mut v)
            .unwrap();
        ResTable::parse(&v).unwrap()
    }

    fn manifest() -> Vec<u8> {
        let hex: String = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../apk/tests/resstyle.apk.hex"
        ))
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut v = Vec::new();
        use std::io::Read;
        z.by_name("AndroidManifest.xml")
            .unwrap()
            .read_to_end(&mut v)
            .unwrap();
        v
    }

    #[test]
    fn reads_the_theme_from_the_manifest_and_follows_the_chain() {
        let table = resstyle();
        let decls = declared_themes(&manifest()).unwrap();
        let app = decls.iter().find(|d| d.where_ == "application").unwrap();
        assert_eq!(app.raw.as_deref(), Some("@0x7f050001"));
        let report = Report::build(Some("anyandroid.resstyle".into()), decls, &table);
        // Child -> Base, and Base has no parent.
        let names: Vec<String> = report
            .ids()
            .iter()
            .map(|id| table.name_of(*id).unwrap())
            .collect();
        assert_eq!(names, vec!["style/Child", "style/Base"]);
        let text = report.to_text(&table);
        assert!(text.contains("chains:"), "{text}");
        assert!(text.contains("parent: style/Base"), "{text}");
        assert!(!text.contains("NOT ESTABLISHED"), "{text}");
    }

    #[test]
    fn a_framework_parent_is_reported_as_not_established() {
        let table = resstyle();
        let fw = table.id_of("style", "FromFramework").unwrap();
        let report = Report::build(
            None,
            vec![ThemeDecl {
                where_: "application".into(),
                raw: Some(format!("@0x{fw:08x}")),
                id: None,
            }],
            &table,
        );
        let text = report.to_text(&table);
        assert!(text.contains("NOT ESTABLISHED"), "{text}");
        assert!(text.contains("framework style"), "{text}");
    }

    #[test]
    fn diff_ignores_config_order_but_not_content() {
        let table = resstyle();
        let decls = declared_themes(&manifest()).unwrap();
        let report = Report::build(None, decls, &table);
        let ours = report.aapt2_blocks(&table);
        // Same lines, reordered inside each block: still clean.
        let mut shuffled = String::from("Binary APK\n");
        for block in ours.split("    resource ").skip(1) {
            let mut lines: Vec<&str> = block.lines().collect();
            let head = lines.remove(0);
            lines.reverse();
            shuffled += &format!("    resource {head}\n");
            for l in lines {
                shuffled += &format!("{l}\n");
            }
        }
        assert!(compare(&report, &table, &shuffled).clean);
        // A changed value is a difference.
        let changed = ours.replace("18.000000sp", "19.000000sp");
        let outcome = compare(&report, &table, &changed);
        assert!(!outcome.clean);
        assert!(outcome.text.contains("aapt2 only"), "{}", outcome.text);
    }

    #[test]
    fn an_explicit_style_root_is_followed_once() {
        let table = resstyle();
        let report = Report::build(None, Vec::new(), &table);
        let child = table.id_of("style", "Child").unwrap();
        let mut report = report;
        report.push_root(&table, "--style style/Child".into(), child);
        report.push_root(&table, "--style style/Child".into(), child);
        assert_eq!(report.chains.len(), 1, "{:?}", report.chains);
        let names: Vec<String> = report
            .ids()
            .iter()
            .map(|id| table.name_of(*id).unwrap())
            .collect();
        assert_eq!(names, vec!["style/Child", "style/Base"]);
    }

    #[test]
    fn a_framework_attribute_id_is_labelled_and_an_app_attribute_is_named() {
        let table = resstyle();
        assert_eq!(
            attr_label(&table, 0x0101_069a),
            "0x0101069a (framework attribute)"
        );
        let app_attr = table.id_of("attr", "label").unwrap_or(0x7f02_0000);
        let label = attr_label(&table, app_attr);
        assert!(!label.contains("framework attribute"), "{label}");
    }

    #[test]
    fn a_missing_aapt2_block_is_not_a_clean_result() {
        let table = resstyle();
        let decls = declared_themes(&manifest()).unwrap();
        let report = Report::build(None, decls, &table);
        let outcome = compare(&report, &table, "Binary APK\n");
        assert!(!outcome.clean);
        assert!(outcome.text.contains("NOT ESTABLISHED"), "{}", outcome.text);
        assert!(
            outcome.text.contains("not a clean result"),
            "{}",
            outcome.text
        );
        assert!(!outcome.text.contains("identical"), "{}", outcome.text);
    }
}
