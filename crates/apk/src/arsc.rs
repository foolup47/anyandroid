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

fn unit_code(u: &Unit) -> u32 {
    match u {
        Unit::Px => 0,
        Unit::Dp => 1,
        Unit::Sp => 2,
        Unit::Pt => 3,
        Unit::In => 4,
        Unit::Mm => 5,
    }
}

/// A complex value as the table stores it: 24-bit signed mantissa, radix, unit.
fn complex(x: f32, unit: u32, radix: u32) -> u32 {
    let mantissa = ((x * 256.0).round() as i32) as u32 & 0xffff_ff00;
    mantissa | (radix << 4) | unit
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
            // A fraction is stored as the fraction itself: 80% arrives as 0.8.
            0x06 => Value::Fraction(complex_to_float(d), d & 0xf == 1),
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
    /// BCP 47 script and variant, e.g. `Latn` in `b+sr+Latn`. Empty when the locale has neither.
    pub script: String,
    pub variant: String,
    /// 0 any, 1 ltr, 2 rtl (the screenLayout bits aapt2 prints as `ldltr` / `ldrtl`)
    pub layout_direction: u8,
    pub mcc: u16,
    pub mnc: u16,
    /// screenLayout size bits: 1 small, 2 normal, 3 large, 4 xlarge
    pub screen_size: u8,
    /// screenLayout long bits: 0x10 notlong, 0x20 long
    pub screen_long: u8,
    /// uiMode type bits: 3 car, 4 television, 5 appliance, 6 watch
    pub ui_mode_type: u8,
    /// uiMode night bits: 0x10 notnight, 0x20 night
    pub ui_mode_night: u8,
    /// screenLayout2 round bits: 1 notround, 2 round
    pub round: u8,
    pub width_dp: u16,
    pub height_dp: u16,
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
        // A language or region of three letters is packed into two bytes; two-letter codes are
        // stored as-is. See unpackLanguageOrRegion in Android's ResTable_config.
        let unpack = |i: usize, base: u8| -> String {
            let (a, b) = (at(i), at(i + 1));
            if a & 0x80 != 0 {
                // The low five bits of the second byte are the first letter; the top seven bits
                // of the first byte are the last.
                let c = [
                    base + (b & 0x1f),
                    base + (((a & 0x03) << 3) | ((b & 0xe0) >> 5)),
                    base + ((a & 0x7c) >> 2),
                ];
                c.iter().map(|c| *c as char).collect()
            } else {
                [a, b]
                    .iter()
                    .filter(|x| **x != 0)
                    .map(|x| *x as char)
                    .collect()
            }
        };
        let chars = |i: usize, n: usize| -> String {
            (i..i + n)
                .map(at)
                .take_while(|c| *c != 0)
                .map(|c| c as char)
                .collect()
        };
        Ok(Config {
            language: unpack(4, b'a'),
            country: unpack(6, b'0'),
            script: chars(32, 4),
            variant: chars(36, 8),
            layout_direction: match at(24) & 0xc0 {
                0x40 => 1,
                0x80 => 2,
                _ => 0,
            },
            mcc: at16(0),
            mnc: at16(2),
            screen_size: at(24) & 0x0f,
            screen_long: at(24) & 0x30,
            ui_mode_type: at(25) & 0x0f,
            ui_mode_night: at(25) & 0x30,
            round: at(44) & 0x03,
            width_dp: at16(28),
            height_dp: at16(30),
            orientation: at(8),
            density: at16(10),
            sdk: at16(20),
            night: at(25) & 0x30 == 0x20,
            smallest_width_dp: at16(26),
            raw,
        })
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
    /// Spans for each config's value, in step with `configs`: a styled string's markup, which the
    /// decoded text no longer carries.
    pub styled: Vec<Option<Vec<(String, u32, u32)>>>,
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
            strings: strings.unwrap_or_default(),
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

    /// `style/Name (0x7f090002)`, or the bare id when the table does not hold it.
    pub fn label(&self, id: u32) -> String {
        match self.name_of(id) {
            Some(n) => format!("{n} (0x{id:08x})"),
            None => format!("0x{id:08x}"),
        }
    }

    /// The parent style id of a style, 0 when it declares none (or is not a style at all).
    pub fn style_parent(&self, id: u32, dev: &DeviceConfig) -> u32 {
        match self.resolve(id, dev) {
            Some(Entry::Complex { parent, .. }) => *parent,
            _ => 0,
        }
    }

    /// The value this one style sets for `attr`, without following its parents or the theme. `None`
    /// means the style does not set that attribute.
    pub fn style_item(&self, id: u32, attr: u32, dev: &DeviceConfig) -> Option<&Value> {
        match self.resolve(id, dev)? {
            Entry::Complex { items, .. } => items.iter().find(|(n, _)| *n == attr).map(|(_, v)| v),
            Entry::Simple(_) => None,
        }
    }

    /// The raw `Res_value` (type byte, data word) this one style sets for `attr`.
    ///
    /// The table holds decoded values, so this re-encodes them the way aapt2 stores them: a
    /// dimension and a fraction are written with radix 1/256, which is exact for every value aapt2
    /// produces. A string carries no data word; its text comes from `style_string`.
    pub fn style_value_raw(&self, id: u32, attr: u32, dev: &DeviceConfig) -> Option<(u8, u32)> {
        Some(match self.style_item(id, attr, dev)? {
            Value::Null => (0x00, 0),
            Value::Reference(r) => (0x01, *r),
            Value::Attribute(a) => (0x02, *a),
            Value::String(_) => (0x03, 0),
            Value::Float(f) => (0x04, f.to_bits()),
            Value::Dimension(x, u) => (0x05, complex(*x, unit_code(u), 0)),
            Value::Fraction(x, pct) => (0x06, complex(*x, if *pct { 1 } else { 0 }, 0)),
            Value::Int(i) => (0x10, *i as u32),
            Value::Hex(h) => (0x11, *h),
            Value::Bool(b) => (0x12, if *b { 0xffff_ffff } else { 0 }),
            Value::Color(c) => (0x1c, *c),
            Value::Other(t, d) => (*t, *d),
        })
    }

    /// The text of a string value this one style sets for `attr`.
    pub fn style_string(&self, id: u32, attr: u32, dev: &DeviceConfig) -> Option<String> {
        match self.style_item(id, attr, dev)? {
            Value::String(s) => Some(s.clone()),
            _ => None,
        }
    }

    /// A style and its parents, nearest first, stopping at the first parent this table does not
    /// hold. The strings say why a walk stopped early, for a report that must not claim more than it
    /// resolved.
    pub fn style_chain(&self, id: u32, dev: &DeviceConfig) -> (Vec<u32>, Vec<String>) {
        let mut chain = Vec::new();
        let mut unresolved = Vec::new();
        let mut cur = id;
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..32 {
            if !seen.insert(cur) {
                unresolved.push(format!(
                    "0x{cur:08x}: parent chain loops back on itself, stopped"
                ));
                return (chain, unresolved);
            }
            match self.resolve(cur, dev) {
                Some(Entry::Complex { parent, .. }) => {
                    chain.push(cur);
                    let p = *parent;
                    if p == 0 {
                        return (chain, unresolved);
                    }
                    if self.name_of(p).is_none() {
                        unresolved.push(format!(
                            "{} has parent 0x{p:08x}, which is not in this APK (a framework style)",
                            self.label(cur)
                        ));
                        return (chain, unresolved);
                    }
                    cur = p;
                }
                Some(Entry::Simple(_)) => {
                    chain.push(cur);
                    unresolved.push(format!(
                        "{} is a simple value, not a style",
                        self.label(cur)
                    ));
                    return (chain, unresolved);
                }
                None => {
                    // The id belongs in the chain: the report shows where the walk stopped.
                    chain.push(cur);
                    unresolved.push(format!("{} is not in this APK's table", self.label(cur)));
                    return (chain, unresolved);
                }
            }
        }
        unresolved.push("parent chain is deeper than 32, stopped".into());
        (chain, unresolved)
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
        // A string value that carries spans is a styled string; keep them for the dump.
        let styled = if eflags & 0x0001 == 0 {
            let t = u8_at(b, e + esize + 3)?;
            let d = u32_at(b, e + esize + 4)?;
            if t == 0x03 {
                global
                    .map(|p| p.spans(d).to_vec())
                    .filter(|v| !v.is_empty())
            } else {
                None
            }
        } else {
            None
        };
        let info = ti.entries.entry(entry_idx).or_default();
        info.key = key;
        info.configs.push((config.clone(), entry));
        info.styled.push(styled);
    }
    Ok(())
}

/// Dump in the layout of `aapt2 dump resources`, for comparing with the oracle.
pub fn dump(t: &ResTable) -> String {
    let mut o = String::from("Binary APK\n");
    for p in &t.packages {
        o += &format!("Package name={} id={:02x}\n", p.name, p.id);
        for (tid, ty) in &p.types {
            // The count aapt2 prints is the number of entries the table actually holds, not the
            // type chunk's header field, which some older aapt2 builds leave stale.
            o += &format!(
                "  type {} id={:02x} entryCount={}\n",
                ty.name,
                tid,
                ty.entries.len()
            );
            for (eid, e) in &ty.entries {
                o += &dump_resource(t, p.id, *tid, *eid, ty, e);
            }
        }
    }
    o
}

/// The same lines `dump` prints for one resource, for a caller that wants a named set of them.
pub fn dump_ids(t: &ResTable, ids: &[u32]) -> String {
    let mut o = String::new();
    for id in ids {
        if let Some((p, ty, e)) = t.entry_info(*id) {
            o += &dump_resource(t, p.id, (*id >> 16) as u8, (*id & 0xffff) as u16, ty, e);
        }
    }
    o
}

fn dump_resource(t: &ResTable, pid: u8, tid: u8, eid: u16, ty: &TypeInfo, e: &EntryInfo) -> String {
    let mut o = String::new();
    o += &format!(
        "    resource 0x{:02x}{:02x}{:04x} {}/{}\n",
        pid, tid, eid, ty.name, e.key
    );
    // The table's own order, which is the order aapt2 prints: it is the order the configs were
    // written in, and sorting them any other way invents an order aapt2 does not use.
    for (ci, (c, en)) in e.configs.iter().enumerate() {
        let cname = config_name(c);
        match en {
            Entry::Simple(v) => {
                // A value that spans lines is indented to the same column as the line it starts
                // on, which is how aapt2 prints it.
                let text = indent_continuations(&value_text(t, &ty.name, v), "      ");
                match e.styled.get(ci).and_then(|s| s.as_ref()) {
                    Some(spans) => {
                        o += &format!("      ({cname}) (styled string) {text}");
                        for (name, first, last) in spans {
                            o += &format!(" {name}:{first},{last}");
                        }
                        o.push('\n');
                    }
                    None => o += &format!("      ({cname}) {text}\n"),
                }
            }
            Entry::Complex { parent, items } => {
                // Each complex type has its own shape in aapt2's dump; these are the ones an APK
                // actually carries. Anything else falls back to a map.
                match ty.name.as_str() {
                    "id" => o += &format!("      ({cname}) (id)\n"),
                    "attr" => o += &attr_dump(t, &cname, items),
                    "array" => o += &array_dump(t, &cname, &ty.name, items),
                    "style" => {
                        o += &format!("      ({cname}) (style) size={}", items.len());
                        let p = *parent;
                        if p != 0 {
                            // A framework parent is not in the app's table, so it prints as a
                            // bare id, exactly as aapt2 prints it.
                            match t.name_of(p) {
                                Some(n) => o += &format!(" parent={n} (0x{p:08x})"),
                                None => o += &format!(" parent=0x{p:08x}"),
                            }
                        }
                        o.push('\n');
                        for (n, v) in items {
                            o += &format!(
                                "        {}={}\n",
                                style_item_label(t, *n),
                                value_text(t, &ty.name, v)
                            );
                        }
                    }
                    "plurals" => {
                        o += &format!("      ({cname}) (plurals) size={}\n", items.len());
                        for (n, v) in items {
                            o += &format!(
                                "        {}={}\n",
                                quantity_label(*n),
                                value_text(t, &ty.name, v)
                            );
                        }
                    }
                    _ => {
                        o += &format!("      ({cname}) (map) size={}\n", items.len());
                        for (n, v) in items {
                            o += &format!("        0x{n:08x}={}\n", value_text(t, &ty.name, v));
                        }
                    }
                }
            }
        }
    }
    o
}

/// `ResTable_map::ATTR_TYPE`: inside an `<attr>` entry this item holds the format bitmask.
const ATTR_TYPE: u32 = 0x0100_0000;

/// `one`, `other`, … for a plurals item. Unknown names keep their id.
fn quantity_label(n: u32) -> String {
    match n {
        0x0100_0004 => "other".to_string(),
        0x0100_0005 => "zero".to_string(),
        0x0100_0006 => "one".to_string(),
        0x0100_0007 => "two".to_string(),
        0x0100_0008 => "few".to_string(),
        0x0100_0009 => "many".to_string(),
        x => format!("0x{x:08x}"),
    }
}

/// A style item's attr: `textSize(0x01010095)` when the attr is in this table, else its id.
pub fn style_item_label(t: &ResTable, n: u32) -> String {
    match t.name_of(n) {
        Some(name) => format!("{}(0x{n:08x})", name.rsplit('/').next().unwrap_or(&name)),
        None => format!("0x{n:08x}"),
    }
}

/// The `type=` of an `<attr>`: its format bitmask spelled the way aapt2 spells it.
fn attr_type_text(mask: u32) -> String {
    // 0 is an attr declared without a format; 0xffff is `format="any"`.
    if mask == 0 || mask == 0xffff {
        return "any".to_string();
    }
    const BITS: [(u32, &str); 10] = [
        (0x0001, "reference"),
        (0x0002, "string"),
        (0x0004, "integer"),
        (0x0008, "boolean"),
        (0x0010, "color"),
        (0x0020, "float"),
        (0x0040, "dimension"),
        (0x0080, "fraction"),
        (0x0001_0000, "enum"),
        (0x0002_0000, "flags"),
    ];
    let parts: Vec<&str> = BITS
        .iter()
        .filter(|(b, _)| mask & b != 0)
        .map(|(_, n)| *n)
        .collect();
    if parts.is_empty() {
        format!("0x{mask:08x}")
    } else {
        parts.join("|")
    }
}

fn attr_dump(t: &ResTable, cname: &str, items: &[(u32, Value)]) -> String {
    let mask = items
        .iter()
        .find(|(n, _)| *n == ATTR_TYPE)
        .map(|(_, v)| match v {
            Value::Int(i) => *i as u32,
            _ => 0,
        })
        .unwrap_or(0);
    let syms: Vec<&(u32, Value)> = items.iter().filter(|(n, _)| *n != ATTR_TYPE).collect();
    let mut o = format!("      ({cname}) (attr) type={}", attr_type_text(mask));
    if syms.is_empty() {
        o.push('\n');
        return o;
    }
    o += &format!(" size={}\n", syms.len());
    for (n, v) in syms {
        let label = match t.name_of(*n) {
            Some(name) => format!("{}(0x{n:08x})", name.rsplit('/').next().unwrap_or(&name)),
            None => format!("0x{n:08x}"),
        };
        let val = match v {
            Value::Int(i) => format!("0x{:08x}", *i as u32),
            Value::Hex(h) => format!("0x{h:08x}"),
            other => value_text(t, "attr", other),
        };
        o += &format!("        {label}={val}\n");
    }
    o
}

/// Arrays print as one bracketed list, four items per line, continuation indented one space past
/// the opening bracket. That is aapt2's shape, not a wrap at a column width.
fn array_dump(t: &ResTable, cname: &str, type_name: &str, items: &[(u32, Value)]) -> String {
    let mut o = format!("      ({cname}) (array) size={}\n        [", items.len());
    for (i, (_, v)) in items.iter().enumerate() {
        if i > 0 {
            o.push_str(", ");
            if i % 4 == 0 {
                o.push_str("\n         ");
            }
        }
        o.push_str(&indent_continuations(
            &value_text(t, type_name, v),
            "         ",
        ));
    }
    o.push_str("]\n");
    o
}

/// C's `%g` with the default precision of 6, which is how aapt2 prints a float. Rust's `{}` gives
/// the shortest round-tripping form instead, so 0.017857144 would print digits aapt2 drops.
fn fmt_g(x: f32) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    let exp = x.abs().log10().floor() as i32;
    if !(-4..6).contains(&exp) {
        return format!("{x:e}");
    }
    let decimals = (5 - exp).max(0) as usize;
    let s = format!("{x:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// Indents every continuation line of a value by `indent`. A blank line stays blank: aapt2 does
/// not leave trailing spaces behind.
fn indent_continuations(s: &str, indent: &str) -> String {
    let mut out = String::with_capacity(s.len() + indent.len());
    for (i, line) in s.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
            if !line.is_empty() {
                out.push_str(indent);
            }
        }
        out.push_str(line);
    }
    out
}

/// aapt2's name for a configuration, in Android's qualifier order. Qualifiers the table does not
/// carry are simply absent; nothing is invented.
fn config_name(c: &Config) -> String {
    let mut parts: Vec<String> = Vec::new();
    if c.mcc != 0 {
        parts.push(format!("mcc{}", c.mcc));
    }
    if c.mnc != 0 {
        parts.push(format!("mnc{}", c.mnc));
    }
    // A locale with a script or variant prints in BCP 47 form, `b+sr+Latn`; otherwise the older
    // `sr-rRS` form. A packed three-letter region (419) uses the same field as a two-letter one.
    if !c.script.is_empty() || !c.variant.is_empty() {
        let mut s = format!("b+{}", c.language);
        if !c.script.is_empty() {
            s += &format!("+{}", c.script);
        }
        if !c.country.is_empty() {
            s += &format!("+{}", c.country);
        }
        if !c.variant.is_empty() {
            s += &format!("+{}", c.variant);
        }
        parts.push(s);
    } else if !c.language.is_empty() {
        parts.push(if c.country.is_empty() {
            c.language.clone()
        } else {
            format!("{}-r{}", c.language, c.country)
        });
    }
    if c.layout_direction == 1 {
        parts.push("ldltr".into());
    } else if c.layout_direction == 2 {
        parts.push("ldrtl".into());
    }
    if c.smallest_width_dp != 0 {
        parts.push(format!("sw{}dp", c.smallest_width_dp));
    }
    if c.width_dp != 0 {
        parts.push(format!("w{}dp", c.width_dp));
    }
    if c.height_dp != 0 {
        parts.push(format!("h{}dp", c.height_dp));
    }
    match c.screen_size {
        1 => parts.push("small".into()),
        2 => parts.push("normal".into()),
        3 => parts.push("large".into()),
        4 => parts.push("xlarge".into()),
        _ => {}
    }
    match c.screen_long {
        0x10 => parts.push("notlong".into()),
        0x20 => parts.push("long".into()),
        _ => {}
    }
    match c.round {
        1 => parts.push("notround".into()),
        2 => parts.push("round".into()),
        _ => {}
    }
    match c.ui_mode_type {
        2 => parts.push("desk".into()),
        3 => parts.push("car".into()),
        4 => parts.push("television".into()),
        5 => parts.push("appliance".into()),
        6 => parts.push("watch".into()),
        7 => parts.push("vrheadset".into()),
        _ => {}
    }
    if c.orientation == 2 {
        parts.push("land".into());
    } else if c.orientation == 1 {
        parts.push("port".into());
    }
    match c.ui_mode_night {
        0x10 => parts.push("notnight".into()),
        0x20 => parts.push("night".into()),
        _ => {}
    }
    match c.density {
        0 => {}
        0xfffe => parts.push("anydpi".into()),
        0xffff => parts.push("nodpi".into()),
        120 => parts.push("ldpi".into()),
        160 => parts.push("mdpi".into()),
        213 => parts.push("tvdpi".into()),
        240 => parts.push("hdpi".into()),
        320 => parts.push("xhdpi".into()),
        480 => parts.push("xxhdpi".into()),
        640 => parts.push("xxxhdpi".into()),
        d => parts.push(format!("{d}dpi")),
    }
    if c.sdk != 0 {
        parts.push(format!("v{}", c.sdk));
    }
    parts.join("-")
}

pub fn value_text(t: &ResTable, type_name: &str, v: &Value) -> String {
    match v {
        // An empty style item prints as @empty in aapt2, which is what a null value means there.
        Value::Null => "@empty".into(),
        Value::Reference(id) => match t.name_of(*id) {
            Some(n) => format!("@{n}"),
            None if *id == 0 => "@null".into(),
            None => format!("@0x{id:08x}"),
        },
        Value::Attribute(id) => match t.name_of(*id) {
            Some(n) => format!("?{n}"),
            None => format!("?0x{id:08x}"),
        },
        // Any value pointing at res/ is a file. aapt2 names the kind only for the extensions it
        // knows, and never for a raw resource, which is an opaque file by definition.
        Value::String(s) if s.starts_with("res/") => {
            let kind = if type_name == "raw" {
                None
            } else if s.ends_with(".png") {
                Some("PNG")
            } else if s.ends_with(".xml") {
                Some("XML")
            } else {
                None
            };
            match kind {
                Some(k) => format!("(file) {s} type={k}"),
                None => format!("(file) {s}"),
            }
        }
        Value::String(s) => format!("\"{s}\""),
        Value::Float(f) => fmt_g(*f),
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
        // aapt2 prints the stored fraction itself, not a percentage of it.
        Value::Fraction(x, p) => format!("{:.6}{}", x, if *p { "%p" } else { "%" }),
        Value::Int(i) => format!("{i}"),
        Value::Hex(h) => format!("0x{h:08x}"),
        Value::Bool(_) if type_name == "id" => "(id)".into(),
        Value::Bool(b) => format!("{b}"),
        Value::Color(c) => format!("#{c:08x}"),
        Value::Other(t, d) => format!("(type 0x{t:02x}) 0x{d:08x}"),
    }
}
