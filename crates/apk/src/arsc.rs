//! resources.arsc reader (M4 4a). Format: AOSP `ResourceTypes.h` (Apache-2.0), re-implemented from
//! its documented layout; no AOSP code copied. Checked against Google's aapt2 as the oracle
//! (`aapt2 dump resources`, see tests/resources.rs).
//! Untrusted input: every read is bounds-checked; sizes are capped.

use crate::axml::Pool;
use crate::ApkError;
use std::collections::BTreeMap;

const RES_TABLE: u16 = 0x0002;
const RES_STRING_POOL: u16 = 0x0001;
const RES_TABLE_PACKAGE: u16 = 0x0200;
const RES_TABLE_TYPE: u16 = 0x0201;
const NO_ENTRY: u32 = 0xFFFF_FFFF;
const MAX_ENTRIES: usize = 1 << 20;
const MAX_CHUNKS: usize = 1 << 20;
const MAX_COMPLEX: usize = 1 << 16;

fn err<T>(m: &str) -> Result<T, ApkError> {
    Err(ApkError::Axml(format!("resources.arsc: {m}")))
}
fn u8_at(b: &[u8], o: usize) -> Result<u8, ApkError> {
    b.get(o)
        .copied()
        .ok_or_else(|| ApkError::Axml("resources.arsc: truncated".into()))
}
fn u16_at(b: &[u8], o: usize) -> Result<u16, ApkError> {
    b.get(o..o + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| ApkError::Axml("resources.arsc: truncated".into()))
}
fn u32_at(b: &[u8], o: usize) -> Result<u32, ApkError> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| ApkError::Axml("resources.arsc: truncated".into()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    Px,
    Dp,
    Sp,
    Pt,
    In,
    Mm,
}

/// A typed resource value (`Res_value`).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    /// `@0x7f010000`
    Reference(u32),
    /// `?0x...` (theme attribute)
    Attribute(u32),
    String(String),
    Float(f32),
    Dimension(f32, Unit),
    Fraction(f32, bool),
    Int(i32),
    Hex(u32),
    Bool(bool),
    /// ARGB
    Color(u32),
    Other(u8, u32),
}

fn complex_to_float(data: u32) -> f32 {
    const RADIX: [f32; 4] = [1.0, 1.0 / 128.0, 1.0 / 32768.0, 1.0 / 8388608.0];
    ((data & 0xffff_ff00) as i32) as f32 * (1.0 / 256.0) * RADIX[((data >> 4) & 3) as usize]
}

impl Value {
    pub fn decode(t: u8, d: u32, strings: &dyn Fn(u32) -> Option<String>) -> Value {
        match t {
            0x00 => Value::Null,
            0x01 => Value::Reference(d),
            0x02 => Value::Attribute(d),
            0x03 => Value::String(strings(d).unwrap_or_default()),
            0x04 => Value::Float(f32::from_bits(d)),
            0x05 => Value::Dimension(
                complex_to_float(d),
                match d & 0xf {
                    0 => Unit::Px,
                    1 => Unit::Dp,
                    2 => Unit::Sp,
                    3 => Unit::Pt,
                    4 => Unit::In,
                    _ => Unit::Mm,
                },
            ),
            0x06 => Value::Fraction(complex_to_float(d) * 100.0, d & 0xf == 1),
            0x10 => Value::Int(d as i32),
            0x11 => Value::Hex(d),
            0x12 => Value::Bool(d != 0),
            0x1c..=0x1f => Value::Color(d),
            _ => Value::Other(t, d),
        }
    }
}

/// The parts of a `ResTable_config` that selection uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Config {
    pub language: String,
    pub country: String,
    /// 0 any, 1 portrait, 2 landscape
    pub orientation: u8,
    /// 0 any (also 0xffff "anydpi")
    pub density: u16,
    pub sdk: u16,
    pub smallest_width_dp: u16,
    pub night: bool,
    /// Raw bytes after the size field are kept so unknown qualifiers still make configs distinct.
    pub raw: Vec<u8>,
}

impl Config {
    fn parse(b: &[u8], o: usize) -> Result<Config, ApkError> {
        let size = u32_at(b, o)? as usize;
        if !(8..=1024).contains(&size) {
            return err("bad config size");
        }
        let raw = b
            .get(o + 4..o + size)
            .ok_or_else(|| ApkError::Axml("resources.arsc: truncated".into()))?
            .to_vec();
        let at = |i: usize| raw.get(i).copied().unwrap_or(0);
        let at16 = |i: usize| u16::from_le_bytes([at(i), at(i + 1)]);
        let code = |i: usize| -> String {
            let (a, c) = (at(i), at(i + 1));
            if a == 0 && c == 0 {
                String::new()
            } else {
                [a, c]
                    .iter()
                    .filter(|x| **x != 0)
                    .map(|x| *x as char)
                    .collect()
            }
        };
        // size field already consumed: imsi(4) locale(4) screenType(4) input(4) screenSize(4)
        // version(4) screenLayout(1) uiMode(1) smallestScreenWidthDp(2)
        Ok(Config {
            language: code(4),
            country: code(6),
            orientation: at(8),
            density: at16(10),
            sdk: at16(20),
            night: at(25) & 0x30 == 0x20,
            smallest_width_dp: at16(26),
            raw,
        })
    }
    fn is_default(&self) -> bool {
        self.raw.iter().all(|b| *b == 0)
    }
}

/// What the device looks like when a resource is selected.
#[derive(Debug, Clone)]
pub struct DeviceConfig {
    pub language: String,
    pub country: String,
    pub landscape: bool,
    pub density: u16,
    pub sdk: u16,
    pub night: bool,
    pub smallest_width_dp: u16,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        DeviceConfig {
            language: "en".into(),
            country: "US".into(),
            landscape: false,
            density: 160,
            sdk: 34,
            night: false,
            smallest_width_dp: 360,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Simple(Value),
    Complex {
        parent: u32,
        items: Vec<(u32, Value)>,
    },
}

#[derive(Debug, Default)]
pub struct EntryInfo {
    pub key: String,
    pub configs: Vec<(Config, Entry)>,
}

#[derive(Debug, Default)]
pub struct TypeInfo {
    pub name: String,
    pub entry_count: u32,
    pub entries: BTreeMap<u16, EntryInfo>,
}

#[derive(Debug)]
pub struct Package {
    pub id: u8,
    pub name: String,
    pub types: BTreeMap<u8, TypeInfo>,
}

#[derive(Debug)]
pub struct ResTable {
    pub packages: Vec<Package>,
    strings: Pool,
}

impl ResTable {
    pub fn parse(b: &[u8]) -> Result<ResTable, ApkError> {
        if u16_at(b, 0)? != RES_TABLE {
            return err("not a resource table");
        }
        let hsize = u16_at(b, 2)? as usize;
        let total = (u32_at(b, 4)? as usize).min(b.len());
        let mut off = hsize;
        let mut strings = None;
        let mut packages = Vec::new();
        let mut chunks = 0;
        while off + 8 <= total {
            chunks += 1;
            if chunks > MAX_CHUNKS {
                return err("too many chunks");
            }
            let t = u16_at(b, off)?;
            let size = u32_at(b, off + 4)? as usize;
            if size < 8 || off + size > total {
                return err("bad chunk size");
            }
            match t {
                RES_STRING_POOL if strings.is_none() => strings = Some(Pool::parse(b, off)?),
                RES_TABLE_PACKAGE => packages.push(parse_package(b, off, size, strings.as_ref())?),
                _ => {}
            }
            off += size;
        }
        Ok(ResTable {
            packages,
            strings: strings.unwrap_or(Pool(Vec::new())),
        })
    }

    pub fn global_string(&self, i: u32) -> Option<String> {
        self.strings.get(i)
    }

    fn entry_info(&self, id: u32) -> Option<(&Package, &TypeInfo, &EntryInfo)> {
        let (p, t, e) = ((id >> 24) as u8, (id >> 16) as u8, (id & 0xffff) as u16);
        let pkg = self.packages.iter().find(|x| x.id == p)?;
        let ty = pkg.types.get(&t)?;
        Some((pkg, ty, ty.entries.get(&e)?))
    }

    /// `string/hello` for 0x7f080002.
    pub fn name_of(&self, id: u32) -> Option<String> {
        let (_, ty, e) = self.entry_info(id)?;
        Some(format!("{}/{}", ty.name, e.key))
    }

    pub fn id_of(&self, type_name: &str, key: &str) -> Option<u32> {
        for p in &self.packages {
            for (tid, t) in &p.types {
                if t.name == type_name {
                    for (eid, e) in &t.entries {
                        if e.key == key {
                            return Some((p.id as u32) << 24 | (*tid as u32) << 16 | *eid as u32);
                        }
                    }
                }
            }
        }
        None
    }

    /// The best entry for this device. Simplified selection (Android's real order is MCC, MNC, locale,
    /// layout direction, smallest width, ..., orientation, ..., density, ..., version): here a config
    /// must be compatible, then more specific wins in the order locale, orientation, night, density
    /// (closest), sdk (highest not above the device).
    pub fn resolve(&self, id: u32, dev: &DeviceConfig) -> Option<&Entry> {
        let (_, _, info) = self.entry_info(id)?;
        type Score = (u8, u8, u8, i32, u16);
        let mut best: Option<(&Config, &Entry, Score)> = None;
        for (c, e) in &info.configs {
            if !c.language.is_empty() && c.language != dev.language {
                continue;
            }
            if !c.country.is_empty() && c.country != dev.country {
                continue;
            }
            if c.orientation == 1 && dev.landscape || c.orientation == 2 && !dev.landscape {
                continue;
            }
            if c.night && !dev.night {
                continue;
            }
            if c.sdk > dev.sdk || c.smallest_width_dp > dev.smallest_width_dp {
                continue;
            }
            let dens = if c.density == 0 || c.density == 0xffff {
                0
            } else {
                -((c.density as i32 - dev.density as i32).abs())
            };
            let score = (
                (!c.language.is_empty()) as u8 * 2 + (!c.country.is_empty()) as u8,
                (c.orientation != 0) as u8,
                c.night as u8,
                dens,
                c.sdk,
            );
            if best.as_ref().is_none_or(|(_, _, s)| score > *s) {
                best = Some((c, e, score));
            }
        }
        best.map(|(_, e, _)| e)
    }

    /// Follows references until a concrete value (depth-limited against cycles).
    pub fn resolve_value(&self, v: &Value, dev: &DeviceConfig) -> Option<Value> {
        let mut cur = v.clone();
        for _ in 0..16 {
            match cur {
                Value::Reference(id) => match self.resolve(id, dev)? {
                    Entry::Simple(v) => cur = v.clone(),
                    Entry::Complex { .. } => return None,
                },
                other => return Some(other),
            }
        }
        None
    }

    /// Convenience: the string a `string/..` id resolves to.
    pub fn string(&self, id: u32, dev: &DeviceConfig) -> Option<String> {
        match self.resolve_value(&Value::Reference(id), dev)? {
            Value::String(s) => Some(s),
            _ => None,
        }
    }
}

fn parse_package(
    b: &[u8],
    off: usize,
    size: usize,
    global: Option<&Pool>,
) -> Result<Package, ApkError> {
    let hsize = u16_at(b, off + 2)? as usize;
    let id = u32_at(b, off + 8)? as u8;
    let mut name_units = Vec::new();
    for i in 0..128 {
        let u = u16_at(b, off + 12 + i * 2)?;
        if u == 0 {
            break;
        }
        name_units.push(u);
    }
    let name = String::from_utf16_lossy(&name_units);
    let type_strings = u32_at(b, off + 268)? as usize;
    let key_strings = u32_at(b, off + 276)? as usize;
    let type_pool = Pool::parse(b, off + type_strings)?;
    let key_pool = Pool::parse(b, off + key_strings)?;
    let end = off + size;
    let mut pos = off + hsize;
    let mut types: BTreeMap<u8, TypeInfo> = BTreeMap::new();
    let mut chunks = 0;
    while pos + 8 <= end {
        chunks += 1;
        if chunks > MAX_CHUNKS {
            return err("too many chunks");
        }
        let t = u16_at(b, pos)?;
        let csize = u32_at(b, pos + 4)? as usize;
        if csize < 8 || pos + csize > end {
            return err("bad chunk size");
        }
        if t == RES_TABLE_TYPE {
            parse_type(b, pos, csize, &type_pool, &key_pool, global, &mut types)?;
        }
        pos += csize;
    }
    Ok(Package { id, name, types })
}

fn parse_type(
    b: &[u8],
    off: usize,
    size: usize,
    type_pool: &Pool,
    keys: &Pool,
    global: Option<&Pool>,
    types: &mut BTreeMap<u8, TypeInfo>,
) -> Result<(), ApkError> {
    let hsize = u16_at(b, off + 2)? as usize;
    let tid = u8_at(b, off + 8)?;
    let flags = u8_at(b, off + 9)?;
    let count = u32_at(b, off + 12)? as usize;
    let start = u32_at(b, off + 16)? as usize;
    if count > MAX_ENTRIES {
        return err("too many entries");
    }
    let config = Config::parse(b, off + 20)?;
    let ti = types.entry(tid).or_default();
    if ti.name.is_empty() {
        ti.name = type_pool
            .get(tid.wrapping_sub(1) as u32)
            .unwrap_or_default();
    }
    ti.entry_count = ti.entry_count.max(count as u32);
    let strings = |i: u32| global.and_then(|p| p.get(i));
    let sparse = flags & 0x01 != 0;
    let offset16 = flags & 0x02 != 0;
    for i in 0..count {
        let (entry_idx, eoff) = if sparse {
            let v = u32_at(b, off + hsize + i * 4)?;
            ((v & 0xffff) as u16, ((v >> 16) as usize) * 4)
        } else if offset16 {
            let v = u16_at(b, off + hsize + i * 2)?;
            if v == 0xffff {
                continue;
            }
            (i as u16, v as usize * 4)
        } else {
            let v = u32_at(b, off + hsize + i * 4)?;
            if v == NO_ENTRY {
                continue;
            }
            (i as u16, v as usize)
        };
        let e = off + start + eoff;
        if e + 8 > off + size {
            return err("entry out of range");
        }
        let esize = u16_at(b, e)? as usize;
        let eflags = u16_at(b, e + 2)?;
        let key = keys.get(u32_at(b, e + 4)?).unwrap_or_default();
        let entry = if eflags & 0x0001 != 0 {
            let parent = u32_at(b, e + 8)?;
            let n = u32_at(b, e + 12)? as usize;
            if n > MAX_COMPLEX {
                return err("too many map items");
            }
            let mut items = Vec::with_capacity(n);
            let mut p = e + esize.max(16);
            for _ in 0..n {
                let name = u32_at(b, p)?;
                let t = u8_at(b, p + 7)?;
                let d = u32_at(b, p + 8)?;
                items.push((name, Value::decode(t, d, &strings)));
                p += 12;
            }
            Entry::Complex { parent, items }
        } else {
            let t = u8_at(b, e + esize + 3)?;
            let d = u32_at(b, e + esize + 4)?;
            Entry::Simple(Value::decode(t, d, &strings))
        };
        let info = ti.entries.entry(entry_idx).or_default();
        info.key = key;
        info.configs.push((config.clone(), entry));
    }
    Ok(())
}

/// Dump in the layout of `aapt2 dump resources`, for comparing with the oracle.
pub fn dump(t: &ResTable) -> String {
    let mut o = String::from("Binary APK\n");
    for p in &t.packages {
        o += &format!("Package name={} id={:02x}\n", p.name, p.id);
        for (tid, ty) in &p.types {
            o += &format!(
                "  type {} id={:02x} entryCount={}\n",
                ty.name, tid, ty.entry_count
            );
            for (eid, e) in &ty.entries {
                o += &format!(
                    "    resource 0x{:02x}{:02x}{:04x} {}/{}\n",
                    p.id, tid, eid, ty.name, e.key
                );
                let mut cfgs: Vec<_> = e.configs.iter().collect();
                cfgs.sort_by(|a, b| {
                    a.0.is_default()
                        .cmp(&b.0.is_default())
                        .reverse()
                        .then(a.0.cmp(&b.0))
                });
                for (c, en) in cfgs {
                    let cname = config_name(c);
                    match en {
                        Entry::Simple(v) => {
                            o += &format!("      ({}) {}\n", cname, value_text(t, &ty.name, v));
                        }
                        Entry::Complex { items, .. } => {
                            let kind = match ty.name.as_str() {
                                "plurals" => "plurals",
                                "style" => "style",
                                "attr" => "attr",
                                "array" => "array",
                                _ => "map",
                            };
                            o += &format!("      ({}) ({}) size={}\n", cname, kind, items.len());
                            for (n, v) in items {
                                let label = if kind == "plurals" {
                                    match *n {
                                        0x0100_0004 => "other".to_string(),
                                        0x0100_0005 => "zero".to_string(),
                                        0x0100_0006 => "one".to_string(),
                                        0x0100_0007 => "two".to_string(),
                                        0x0100_0008 => "few".to_string(),
                                        0x0100_0009 => "many".to_string(),
                                        x => format!("0x{x:08x}"),
                                    }
                                } else {
                                    format!("0x{n:08x}")
                                };
                                o += &format!("        {}={}\n", label, value_text(t, &ty.name, v));
                            }
                        }
                    }
                }
            }
        }
    }
    o
}

fn config_name(c: &Config) -> String {
    let mut parts = Vec::new();
    if !c.language.is_empty() {
        parts.push(if c.country.is_empty() {
            c.language.clone()
        } else {
            format!("{}-r{}", c.language, c.country)
        });
    }
    if c.orientation == 2 {
        parts.push("land".into());
    } else if c.orientation == 1 {
        parts.push("port".into());
    }
    parts.join("-")
}

pub fn value_text(t: &ResTable, type_name: &str, v: &Value) -> String {
    match v {
        Value::Null => "(null)".into(),
        Value::Reference(id) => match t.name_of(*id) {
            Some(n) => format!("@{n}"),
            None if *id == 0 => "@null".into(),
            None => format!("@0x{id:08x}"),
        },
        Value::Attribute(id) => format!("?0x{id:08x}"),
        Value::String(s)
            if matches!(
                type_name,
                "layout" | "drawable" | "xml" | "raw" | "mipmap" | "anim" | "color" | "menu"
            ) && s.starts_with("res/") =>
        {
            let ft = if s.ends_with(".xml") {
                "XML"
            } else if s.ends_with(".png") {
                "PNG"
            } else {
                "FILE"
            };
            format!("(file) {s} type={ft}")
        }
        Value::String(s) => format!("\"{s}\""),
        Value::Float(f) => format!("{f}"),
        Value::Dimension(x, u) => format!(
            "{:.6}{}",
            x,
            match u {
                Unit::Px => "px",
                Unit::Dp => "dp",
                Unit::Sp => "sp",
                Unit::Pt => "pt",
                Unit::In => "in",
                Unit::Mm => "mm",
            }
        ),
        Value::Fraction(x, p) => format!("{:.6}{}", x, if *p { "%p" } else { "%" }),
        Value::Int(i) => format!("{i}"),
        Value::Hex(h) => format!("0x{h:x}"),
        Value::Bool(_) if type_name == "id" => "(id)".into(),
        Value::Bool(b) => format!("{b}"),
        Value::Color(c) => format!("#{c:08x}"),
        Value::Other(t, d) => format!("(type 0x{t:02x}) 0x{d:08x}"),
    }
}
