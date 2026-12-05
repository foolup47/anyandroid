#![allow(unknown_lints, clippy::manual_is_multiple_of)]
#![allow(clippy::chunks_exact_to_as_chunks)]
//! DEX file reader for AnyAndroid (M2). Format: AOSP `dex-format` docs (Apache-2.0), re-implemented.
//! Input is untrusted: all reads are bounds-checked, all counts are capped, nothing panics.
//! Strings are converted from MUTF-8 to UTF-16 at load time.

pub mod build;

pub const MAX_IDS: usize = 1_000_000;
pub const MAX_STRING_UNITS: usize = 1 << 20;
pub const MAX_INSNS: usize = 1 << 20;
pub const MAX_CLASS_MEMBERS: usize = 100_000;
pub const NO_INDEX: u32 = 0xffff_ffff;

#[derive(Debug, thiserror::Error)]
pub enum DexError {
    #[error("malformed dex: {0}")]
    Bad(&'static str),
}

type R<T> = Result<T, DexError>;

fn bad<T>(m: &'static str) -> R<T> {
    Err(DexError::Bad(m))
}

#[derive(Debug, Clone, Copy)]
pub struct ProtoId {
    pub shorty_idx: u32,
    pub return_type_idx: u32,
    pub params_off: u32,
}
#[derive(Debug, Clone, Copy)]
pub struct FieldId {
    pub class_idx: u16,
    pub type_idx: u16,
    pub name_idx: u32,
}
#[derive(Debug, Clone, Copy)]
pub struct MethodId {
    pub class_idx: u16,
    pub proto_idx: u16,
    pub name_idx: u32,
}
#[derive(Debug, Clone, Copy)]
pub struct ClassDef {
    pub class_idx: u32,
    pub access: u32,
    pub super_idx: u32,
    pub class_data_off: u32,
    pub interfaces_off: u32,
    pub static_values_off: u32,
}
#[derive(Debug, Clone, Copy)]
pub struct TryItem {
    pub start: u32,
    pub count: u16,
    pub handler_off: u32,
}
#[derive(Debug, Clone, Default)]
pub struct CatchHandler {
    pub off: u32,
    /// (type index, handler address in code units)
    pub catches: Vec<(u32, u32)>,
    pub catch_all: Option<u32>,
}
#[derive(Debug, Clone)]
pub struct CodeItem {
    pub registers: u16,
    pub ins: u16,
    pub outs: u16,
    pub insns: Vec<u16>,
    pub tries: Vec<TryItem>,
    pub handlers: Vec<CatchHandler>,
}
/// A decoded `encoded_value` (used for static field initial values).
#[derive(Debug, Clone, PartialEq)]
pub enum EncVal {
    /// byte, short, char, int, long (already sign/zero extended)
    Int(i64),
    Float(u32),
    Double(u64),
    Bool(bool),
    Null,
    String(u32),
    Type(u32),
    /// field, method, enum, array, annotation: parsed for skipping only
    Other,
}
#[derive(Debug, Clone)]
pub struct EncodedMethod {
    pub method_idx: u32,
    pub access: u32,
    pub code: Option<CodeItem>,
}
#[derive(Debug, Clone, Default)]
pub struct ClassData {
    pub static_fields: Vec<(u32, u32)>,
    pub instance_fields: Vec<(u32, u32)>,
    pub direct_methods: Vec<EncodedMethod>,
    pub virtual_methods: Vec<EncodedMethod>,
}

#[derive(Debug)]
pub struct Dex {
    data: Vec<u8>,
    pub strings: Vec<Vec<u16>>,
    pub types: Vec<u32>,
    pub protos: Vec<ProtoId>,
    pub fields: Vec<FieldId>,
    pub methods: Vec<MethodId>,
    pub class_defs: Vec<ClassDef>,
}

pub fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in d {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Decode MUTF-8 (as stored in DEX) to UTF-16 code units. Surrogates are stored as separate 3-byte units.
pub fn mutf8_to_utf16(b: &[u8], limit: usize) -> R<Vec<u16>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let unit = if c < 0x80 {
            i += 1;
            c as u16
        } else if c & 0xe0 == 0xc0 {
            let c2 = *b.get(i + 1).ok_or(DexError::Bad("truncated mutf8"))?;
            if c2 & 0xc0 != 0x80 {
                return bad("bad mutf8");
            }
            i += 2;
            (((c & 0x1f) as u16) << 6) | (c2 & 0x3f) as u16
        } else if c & 0xf0 == 0xe0 {
            let (c2, c3) = (
                *b.get(i + 1).ok_or(DexError::Bad("truncated mutf8"))?,
                *b.get(i + 2).ok_or(DexError::Bad("truncated mutf8"))?,
            );
            if c2 & 0xc0 != 0x80 || c3 & 0xc0 != 0x80 {
                return bad("bad mutf8");
            }
            i += 3;
            (((c & 0x0f) as u16) << 12) | (((c2 & 0x3f) as u16) << 6) | (c3 & 0x3f) as u16
        } else {
            return bad("bad mutf8 lead byte");
        };
        if out.len() >= limit {
            return bad("string too long");
        }
        out.push(unit);
    }
    Ok(out)
}

pub fn utf16_to_string(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

struct Cur<'a> {
    d: &'a [u8],
    p: usize,
}
impl<'a> Cur<'a> {
    fn at(d: &'a [u8], p: usize) -> Cur<'a> {
        Cur { d, p }
    }
    fn u8(&mut self) -> R<u8> {
        let v = *self.d.get(self.p).ok_or(DexError::Bad("truncated"))?;
        self.p += 1;
        Ok(v)
    }
    fn u16(&mut self) -> R<u16> {
        let s = self
            .d
            .get(self.p..self.p + 2)
            .ok_or(DexError::Bad("truncated"))?;
        self.p += 2;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> R<u32> {
        let s = self
            .d
            .get(self.p..self.p + 4)
            .ok_or(DexError::Bad("truncated"))?;
        self.p += 4;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn sleb(&mut self) -> R<i32> {
        let mut r = 0i64;
        for i in 0..5 {
            let b = self.u8()?;
            r |= ((b & 0x7f) as i64) << (7 * i);
            if b & 0x80 == 0 {
                let shift = 7 * (i + 1);
                if shift < 64 && b & 0x40 != 0 {
                    r |= -1i64 << shift;
                }
                return Ok(r as i32);
            }
        }
        bad("bad sleb128")
    }
    fn uleb(&mut self) -> R<u32> {
        let mut r = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            r |= ((b & 0x7f) as u32) << (7 * i);
            if b & 0x80 == 0 {
                return Ok(r);
            }
        }
        bad("bad uleb128")
    }
}

fn u32_at(d: &[u8], o: usize) -> R<u32> {
    Cur::at(d, o).u32()
}

impl Dex {
    pub fn parse(data: Vec<u8>) -> R<Dex> {
        Self::parse_with(data, true)
    }

    pub fn parse_with(data: Vec<u8>, verify_checksum: bool) -> R<Dex> {
        let d = &data[..];
        if d.len() < 0x70
            || &d[0..4] != b"dex\n"
            || d[7] != 0
            || !d[4..7].iter().all(|c| c.is_ascii_digit())
        {
            return bad("not a dex file");
        }
        if u32_at(d, 0x20)? as usize != d.len() {
            return bad("file_size mismatch");
        }
        if u32_at(d, 0x24)? != 0x70 || u32_at(d, 0x28)? != 0x1234_5678 {
            return bad("bad header size or endianness");
        }
        if verify_checksum && u32_at(d, 8)? != adler32(&d[12..]) {
            return bad("checksum mismatch");
        }
        let table = |size_off: usize| -> R<(usize, usize)> {
            let n = u32_at(d, size_off)? as usize;
            let off = u32_at(d, size_off + 4)? as usize;
            if n > MAX_IDS {
                return bad("too many ids");
            }
            Ok((n, off))
        };
        let (ns, so) = table(0x38)?;
        let (nt, to) = table(0x40)?;
        let (np, po) = table(0x48)?;
        let (nf, fo) = table(0x50)?;
        let (nm, mo) = table(0x58)?;
        let (nc, co) = table(0x60)?;
        let fits = |n: usize, off: usize, sz: usize| {
            n.checked_mul(sz)
                .and_then(|b| b.checked_add(off))
                .is_some_and(|e| e <= d.len())
        };
        if !(fits(ns, so, 4)
            && fits(nt, to, 4)
            && fits(np, po, 12)
            && fits(nf, fo, 8)
            && fits(nm, mo, 8)
            && fits(nc, co, 32))
        {
            return bad("id table out of range");
        }
        let mut strings = Vec::with_capacity(ns);
        for i in 0..ns {
            let off = u32_at(d, so + i * 4)? as usize;
            let mut c = Cur::at(d, off);
            let units = c.uleb()? as usize;
            if units > MAX_STRING_UNITS {
                return bad("string too long");
            }
            let start = c.p;
            let end = d[start.min(d.len())..]
                .iter()
                .position(|&b| b == 0)
                .map(|e| start + e)
                .ok_or(DexError::Bad("unterminated string"))?;
            let s = mutf8_to_utf16(&d[start..end], MAX_STRING_UNITS)?;
            if s.len() != units {
                return bad("string length mismatch");
            }
            strings.push(s);
        }
        let mut types = Vec::with_capacity(nt);
        for i in 0..nt {
            let s = u32_at(d, to + i * 4)?;
            if s as usize >= ns {
                return bad("type string index out of range");
            }
            types.push(s);
        }
        let mut protos = Vec::with_capacity(np);
        for i in 0..np {
            let mut c = Cur::at(d, po + i * 12);
            let p = ProtoId {
                shorty_idx: c.u32()?,
                return_type_idx: c.u32()?,
                params_off: c.u32()?,
            };
            if p.shorty_idx as usize >= ns || p.return_type_idx as usize >= nt {
                return bad("proto index out of range");
            }
            protos.push(p);
        }
        let mut fields = Vec::with_capacity(nf);
        for i in 0..nf {
            let mut c = Cur::at(d, fo + i * 8);
            let f = FieldId {
                class_idx: c.u16()?,
                type_idx: c.u16()?,
                name_idx: c.u32()?,
            };
            if f.class_idx as usize >= nt || f.type_idx as usize >= nt || f.name_idx as usize >= ns
            {
                return bad("field index out of range");
            }
            fields.push(f);
        }
        let mut methods = Vec::with_capacity(nm);
        for i in 0..nm {
            let mut c = Cur::at(d, mo + i * 8);
            let m = MethodId {
                class_idx: c.u16()?,
                proto_idx: c.u16()?,
                name_idx: c.u32()?,
            };
            if m.class_idx as usize >= nt || m.proto_idx as usize >= np || m.name_idx as usize >= ns
            {
                return bad("method index out of range");
            }
            methods.push(m);
        }
        let mut class_defs = Vec::with_capacity(nc);
        for i in 0..nc {
            let mut c = Cur::at(d, co + i * 32);
            let class_idx = c.u32()?;
            let access = c.u32()?;
            let super_idx = c.u32()?;
            let interfaces_off = c.u32()?;
            let _source = c.u32()?;
            let _annotations = c.u32()?;
            let class_data_off = c.u32()?;
            let static_values_off = c.u32()?;
            if class_idx as usize >= nt || (super_idx != NO_INDEX && super_idx as usize >= nt) {
                return bad("class index out of range");
            }
            class_defs.push(ClassDef {
                class_idx,
                access,
                super_idx,
                class_data_off,
                interfaces_off,
                static_values_off,
            });
        }
        Ok(Dex {
            data,
            strings,
            types,
            protos,
            fields,
            methods,
            class_defs,
        })
    }

    pub fn string(&self, idx: u32) -> String {
        self.strings
            .get(idx as usize)
            .map(|s| utf16_to_string(s))
            .unwrap_or_default()
    }
    pub fn type_name(&self, type_idx: u32) -> String {
        self.types
            .get(type_idx as usize)
            .map(|&s| self.string(s))
            .unwrap_or_default()
    }

    fn param_types(&self, proto: &ProtoId) -> R<Vec<u32>> {
        if proto.params_off == 0 {
            return Ok(vec![]);
        }
        let mut c = Cur::at(&self.data, proto.params_off as usize);
        let n = c.u32()? as usize;
        if n > 255 {
            return bad("too many params");
        }
        (0..n)
            .map(|_| {
                let t = c.u16()? as u32;
                if t as usize >= self.types.len() {
                    return bad("param type out of range");
                }
                Ok(t)
            })
            .collect()
    }

    /// e.g. `Ljava/io/PrintStream;->println(Ljava/lang/String;)V`
    pub fn method_sig(&self, idx: u32) -> R<String> {
        let m = self
            .methods
            .get(idx as usize)
            .ok_or(DexError::Bad("method index"))?;
        Ok(format!(
            "{}->{}{}",
            self.type_name(m.class_idx as u32),
            self.string(m.name_idx),
            self.proto_sig(m.proto_idx as u32)?
        ))
    }
    /// e.g. `(Ljava/lang/String;)V`
    pub fn proto_sig(&self, proto_idx: u32) -> R<String> {
        let p = self
            .protos
            .get(proto_idx as usize)
            .ok_or(DexError::Bad("proto index"))?;
        let params: String = self
            .param_types(p)?
            .iter()
            .map(|&t| self.type_name(t))
            .collect();
        Ok(format!("({}){}", params, self.type_name(p.return_type_idx)))
    }
    /// Number of 32-bit argument registers a call to this proto takes (excluding `this`).
    pub fn proto_arg_words(&self, proto_idx: u32) -> R<usize> {
        let p = self
            .protos
            .get(proto_idx as usize)
            .ok_or(DexError::Bad("proto index"))?;
        Ok(self
            .param_types(p)?
            .iter()
            .map(|&t| {
                if matches!(self.type_name(t).as_str(), "J" | "D") {
                    2
                } else {
                    1
                }
            })
            .sum())
    }
    pub fn field_sig(&self, idx: u32) -> R<String> {
        let f = self
            .fields
            .get(idx as usize)
            .ok_or(DexError::Bad("field index"))?;
        Ok(format!(
            "{}->{}:{}",
            self.type_name(f.class_idx as u32),
            self.string(f.name_idx),
            self.type_name(f.type_idx as u32)
        ))
    }

    pub fn find_class(&self, descriptor: &str) -> Option<usize> {
        self.class_defs
            .iter()
            .position(|c| self.type_name(c.class_idx) == descriptor)
    }

    pub fn class_data(&self, def: usize) -> R<ClassData> {
        let cd = self
            .class_defs
            .get(def)
            .ok_or(DexError::Bad("class def index"))?;
        if cd.class_data_off == 0 {
            return Ok(ClassData::default());
        }
        let mut c = Cur::at(&self.data, cd.class_data_off as usize);
        let (ns, ni, nd, nv) = (
            c.uleb()? as usize,
            c.uleb()? as usize,
            c.uleb()? as usize,
            c.uleb()? as usize,
        );
        if ns.max(ni).max(nd).max(nv) > MAX_CLASS_MEMBERS {
            return bad("too many class members");
        }
        let mut out = ClassData::default();
        for (n, dst) in [(ns, 0), (ni, 1)] {
            let mut idx = 0u32;
            for _ in 0..n {
                idx = idx.wrapping_add(c.uleb()?);
                let acc = c.uleb()?;
                if idx as usize >= self.fields.len() {
                    return bad("field idx out of range");
                }
                if dst == 0 {
                    out.static_fields.push((idx, acc))
                } else {
                    out.instance_fields.push((idx, acc))
                }
            }
        }
        for (n, dst) in [(nd, 0), (nv, 1)] {
            let mut idx = 0u32;
            for _ in 0..n {
                idx = idx.wrapping_add(c.uleb()?);
                let acc = c.uleb()?;
                let code_off = c.uleb()? as usize;
                if idx as usize >= self.methods.len() {
                    return bad("method idx out of range");
                }
                let code = if code_off == 0 {
                    None
                } else {
                    Some(self.code_item(code_off)?)
                };
                let m = EncodedMethod {
                    method_idx: idx,
                    access: acc,
                    code,
                };
                if dst == 0 {
                    out.direct_methods.push(m)
                } else {
                    out.virtual_methods.push(m)
                }
            }
        }
        Ok(out)
    }

    fn code_item(&self, off: usize) -> R<CodeItem> {
        let mut c = Cur::at(&self.data, off);
        let registers = c.u16()?;
        let ins = c.u16()?;
        let outs = c.u16()?;
        let ntries = c.u16()? as usize;
        let _debug = c.u32()?;
        let n = c.u32()? as usize;
        if n > MAX_INSNS {
            return bad("too many instructions");
        }
        if ins > registers {
            return bad("ins exceeds registers");
        }
        let bytes = self
            .data
            .get(c.p..c.p + n * 2)
            .ok_or(DexError::Bad("code out of range"))?;
        let insns = bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        let mut tries = vec![];
        let mut handlers = vec![];
        if ntries > 0 {
            let mut p = c.p + n * 2;
            if n % 2 == 1 {
                p += 2;
            }
            let mut t = Cur::at(&self.data, p);
            for _ in 0..ntries {
                let start = t.u32()?;
                let count = t.u16()?;
                let handler_off = t.u16()? as u32;
                tries.push(TryItem {
                    start,
                    count,
                    handler_off,
                });
            }
            let list_start = t.p;
            let nh = t.uleb()? as usize;
            if nh > 65_536 {
                return bad("too many catch handlers");
            }
            for _ in 0..nh {
                let off = (t.p - list_start) as u32;
                let sz = t.sleb()?;
                let n_types = sz.unsigned_abs() as usize;
                if n_types > 65_536 {
                    return bad("too many catch types");
                }
                let mut h = CatchHandler {
                    off,
                    ..Default::default()
                };
                for _ in 0..n_types {
                    let ty = t.uleb()?;
                    let addr = t.uleb()?;
                    if ty as usize >= self.types.len() {
                        return bad("catch type out of range");
                    }
                    h.catches.push((ty, addr));
                }
                if sz <= 0 {
                    h.catch_all = Some(t.uleb()?);
                }
                handlers.push(h);
            }
        }
        Ok(CodeItem {
            registers,
            ins,
            outs,
            insns,
            tries,
            handlers,
        })
    }

    /// Interface type indices implemented by a class.
    pub fn interfaces(&self, def: usize) -> R<Vec<u32>> {
        let cd = self
            .class_defs
            .get(def)
            .ok_or(DexError::Bad("class def index"))?;
        if cd.interfaces_off == 0 {
            return Ok(vec![]);
        }
        let mut c = Cur::at(&self.data, cd.interfaces_off as usize);
        let n = c.u32()? as usize;
        if n > 1024 {
            return bad("too many interfaces");
        }
        (0..n)
            .map(|_| {
                let t = c.u16()? as u32;
                if t as usize >= self.types.len() {
                    return bad("interface type out of range");
                }
                Ok(t)
            })
            .collect()
    }

    /// Initial values of the first N static fields (the `static_values` encoded array).
    pub fn static_values(&self, def: usize) -> R<Vec<EncVal>> {
        let cd = self
            .class_defs
            .get(def)
            .ok_or(DexError::Bad("class def index"))?;
        if cd.static_values_off == 0 {
            return Ok(vec![]);
        }
        let mut c = Cur::at(&self.data, cd.static_values_off as usize);
        let n = c.uleb()? as usize;
        if n > MAX_CLASS_MEMBERS {
            return bad("too many static values");
        }
        (0..n).map(|_| self.enc_value(&mut c, 0)).collect()
    }

    fn enc_value(&self, c: &mut Cur, depth: usize) -> R<EncVal> {
        if depth > 8 {
            return bad("encoded value nesting too deep");
        }
        let b = c.u8()?;
        let (ty, arg) = (b & 0x1f, (b >> 5) as usize);
        let size = arg + 1;
        let mut raw = 0u64;
        let mut read = |c: &mut Cur| -> R<()> {
            for i in 0..size {
                raw |= (c.u8()? as u64) << (8 * i);
            }
            Ok(())
        };
        let sext = |raw: u64, size: usize| -> i64 {
            let sh = 64 - 8 * size as u32;
            ((raw << sh) as i64) >> sh
        };
        Ok(match ty {
            0x00 | 0x02 | 0x04 | 0x06 => {
                read(c)?;
                EncVal::Int(sext(raw, size))
            }
            0x03 => {
                read(c)?;
                EncVal::Int(raw as i64)
            }
            0x10 => {
                read(c)?;
                EncVal::Float(((raw << (32 - 8 * size.min(4) as u32)) & 0xffff_ffff) as u32)
            }
            0x11 => {
                read(c)?;
                EncVal::Double(raw << (64 - 8 * size as u32))
            }
            0x17 | 0x18 => {
                read(c)?;
                let idx = raw as u32;
                if ty == 0x17 {
                    if idx as usize >= self.strings.len() {
                        return bad("static string out of range");
                    }
                    EncVal::String(idx)
                } else {
                    EncVal::Type(idx)
                }
            }
            0x15..=0x16 | 0x19..=0x1b => {
                read(c)?;
                EncVal::Other
            }
            0x1c => {
                let n = c.uleb()? as usize;
                if n > MAX_CLASS_MEMBERS {
                    return bad("encoded array too long");
                }
                for _ in 0..n {
                    self.enc_value(c, depth + 1)?;
                }
                EncVal::Other
            }
            0x1d => {
                let _ty = c.uleb()?;
                let n = c.uleb()? as usize;
                if n > MAX_CLASS_MEMBERS {
                    return bad("annotation too long");
                }
                for _ in 0..n {
                    let _name = c.uleb()?;
                    self.enc_value(c, depth + 1)?;
                }
                EncVal::Other
            }
            0x1e => EncVal::Null,
            0x1f => EncVal::Bool(arg != 0),
            _ => return bad("unknown encoded value type"),
        })
    }
}
