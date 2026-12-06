#![allow(clippy::chunks_exact_to_as_chunks)]
//! Android binary XML (AXML) reader. Spec: AOSP `ResourceTypes.h` (Apache-2.0), re-implemented here.

use crate::ApkError;
use std::collections::BTreeMap;

const RES_STRING_POOL: u16 = 0x0001;
const RES_XML: u16 = 0x0003;
const RES_XML_START_ELEMENT: u16 = 0x0102;
const RES_XML_END_ELEMENT: u16 = 0x0103;
const UTF8_FLAG: u32 = 0x100;

/// Allocation and recursion limits so a hostile manifest cannot exhaust memory.
pub const MAX_STRINGS: usize = 200_000;
pub const MAX_CHUNKS: usize = 1_000_000;
pub const MAX_DEPTH: usize = 256;
pub const MAX_ATTRS: usize = 4_096;
pub const MAX_STRING_BYTES: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Start {
        name: String,
        attrs: BTreeMap<String, Option<String>>,
    },
    End {
        name: String,
    },
}

fn err<T>(m: &str) -> Result<T, ApkError> {
    Err(ApkError::Axml(m.to_string()))
}

fn u16_at(b: &[u8], o: usize) -> Result<u16, ApkError> {
    b.get(o..o + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| ApkError::Axml("truncated u16".into()))
}
fn u32_at(b: &[u8], o: usize) -> Result<u32, ApkError> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| ApkError::Axml("truncated u32".into()))
}

/// Android string pools store UTF-8 as CESU-8 / modified UTF-8: a character outside the BMP is two
/// 3-byte surrogate sequences, which `String::from_utf8` rejects. Decode through UTF-16.
fn decode_modified_utf8(s: &[u8]) -> String {
    if let Ok(t) = std::str::from_utf8(s) {
        return t.to_string();
    }
    let mut units: Vec<u16> = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let b0 = s[i];
        let (cp, n) = if b0 < 0x80 {
            (b0 as u32, 1)
        } else if b0 & 0xe0 == 0xc0 && i + 1 < s.len() {
            ((((b0 & 0x1f) as u32) << 6) | (s[i + 1] & 0x3f) as u32, 2)
        } else if b0 & 0xf0 == 0xe0 && i + 2 < s.len() {
            (
                (((b0 & 0x0f) as u32) << 12)
                    | (((s[i + 1] & 0x3f) as u32) << 6)
                    | (s[i + 2] & 0x3f) as u32,
                3,
            )
        } else if b0 & 0xf8 == 0xf0 && i + 3 < s.len() {
            (
                (((b0 & 0x07) as u32) << 18)
                    | (((s[i + 1] & 0x3f) as u32) << 12)
                    | (((s[i + 2] & 0x3f) as u32) << 6)
                    | (s[i + 3] & 0x3f) as u32,
                4,
            )
        } else {
            (0xfffd, 1)
        };
        if cp >= 0x10000 {
            let c = cp - 0x10000;
            units.push(0xd800 | (c >> 10) as u16);
            units.push(0xdc00 | (c & 0x3ff) as u16);
        } else {
            units.push(cp as u16);
        }
        i += n;
    }
    String::from_utf16_lossy(&units)
}

#[derive(Debug, Default)]
pub(crate) struct Pool {
    pub(crate) strings: Vec<String>,
    /// Spans per string: (name, first char, last char). A styled string keeps the markup that
    /// `<b>`-style tags become; the text on its own loses it.
    pub(crate) spans: Vec<Vec<(String, u32, u32)>>,
}

/// Reads a string's span table: (name index, first char, last char) until the end marker.
fn read_spans(b: &[u8], mut p: usize) -> Vec<(u32, u32, u32)> {
    let mut out = Vec::new();
    // A malformed table stops at the first unreadable word rather than running away.
    while let (Some(name), Some(first), Some(last)) = (
        u32_at(b, p).ok(),
        u32_at(b, p + 4).ok(),
        u32_at(b, p + 8).ok(),
    ) {
        if name == 0xffff_ffff || out.len() > 64 {
            break;
        }
        out.push((name, first, last));
        p += 12;
    }
    out
}

impl Pool {
    pub(crate) fn parse(b: &[u8], off: usize) -> Result<Pool, ApkError> {
        let hsize = u16_at(b, off + 2)? as usize;
        let count = u32_at(b, off + 8)? as usize;
        let style_count = u32_at(b, off + 12)? as usize;
        let flags = u32_at(b, off + 16)?;
        let strings_start = u32_at(b, off + 20)? as usize;
        let styles_start = u32_at(b, off + 24)? as usize;
        if count > b.len() / 4 || count > MAX_STRINGS {
            return err("string count too large");
        }
        let utf8 = flags & UTF8_FLAG != 0;
        let base = off
            .checked_add(strings_start)
            .ok_or_else(|| ApkError::Axml("overflow".into()))?;
        let mut out = Vec::with_capacity(count);
        let mut raw_spans: Vec<Vec<(u32, u32, u32)>> = Vec::with_capacity(count);
        for i in 0..count {
            // The style offset array follows the string offset array; 0xffffffff means plain.
            let style_off = if i < style_count {
                u32_at(b, off + hsize + (count + i) * 4).unwrap_or(0xffff_ffff)
            } else {
                0xffff_ffff
            };
            raw_spans.push(if style_off == 0xffff_ffff {
                Vec::new()
            } else {
                read_spans(b, off + styles_start + style_off as usize)
            });
            let so = u32_at(b, off + hsize + i * 4)? as usize;
            let mut p = base
                .checked_add(so)
                .ok_or_else(|| ApkError::Axml("overflow".into()))?;
            if utf8 {
                let n = *b.get(p).ok_or_else(|| ApkError::Axml("trunc".into()))?;
                p += if n & 0x80 != 0 { 2 } else { 1 };
                let n = *b.get(p).ok_or_else(|| ApkError::Axml("trunc".into()))? as usize;
                let (len, adv) = if n & 0x80 != 0 {
                    let n2 = *b.get(p + 1).ok_or_else(|| ApkError::Axml("trunc".into()))? as usize;
                    (((n & 0x7f) << 8) | n2, 2)
                } else {
                    (n, 1)
                };
                p += adv;
                let s = b
                    .get(p..p + len)
                    .ok_or_else(|| ApkError::Axml("string out of range".into()))?;
                out.push(decode_modified_utf8(s));
            } else {
                let mut n = u16_at(b, p)? as usize;
                p += 2;
                if n & 0x8000 != 0 {
                    n = ((n & 0x7fff) << 16) | u16_at(b, p)? as usize;
                    p += 2;
                }
                let s = b
                    .get(p..p + n * 2)
                    .ok_or_else(|| ApkError::Axml("string out of range".into()))?;
                let units: Vec<u16> = s
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                out.push(String::from_utf16_lossy(&units));
            }
        }
        // Span names are indexes into this same pool, so they resolve in a second pass.
        let spans = raw_spans
            .into_iter()
            .map(|rs| {
                rs.into_iter()
                    .filter_map(|(n, first, last)| {
                        out.get(n as usize).map(|s| (s.clone(), first, last))
                    })
                    .collect()
            })
            .collect();
        Ok(Pool {
            strings: out,
            spans,
        })
    }
    pub(crate) fn get(&self, i: u32) -> Option<String> {
        self.strings.get(i as usize).cloned()
    }

    /// The spans of one string, empty when it is plain.
    pub(crate) fn spans(&self, i: u32) -> &[(String, u32, u32)] {
        self.spans
            .get(i as usize)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }
}

fn value(t: u8, d: u32, pool: &Pool) -> Option<String> {
    match t {
        0x03 => pool.get(d),
        0x12 => Some(if d != 0 { "true" } else { "false" }.into()),
        0x10 => Some((d as i32).to_string()),
        0x11 => Some(format!("0x{:x}", d)),
        0x01 => Some(format!("@0x{:08x}", d)),
        0x00 => None,
        _ => Some(format!("<type 0x{:02x}: {}>", t, d)),
    }
}

pub fn parse(b: &[u8]) -> Result<Vec<Event>, ApkError> {
    if u16_at(b, 0)? != RES_XML {
        return err("not a binary XML document");
    }
    let hsize = u16_at(b, 2)? as usize;
    let total = (u32_at(b, 4)? as usize).min(b.len());
    let mut off = hsize;
    let mut pool: Option<Pool> = None;
    let mut events = Vec::new();
    let mut chunks = 0usize;
    let mut depth = 0usize;
    while off + 8 <= total {
        chunks += 1;
        if chunks > MAX_CHUNKS {
            return err("too many chunks");
        }
        let ctype = u16_at(b, off)?;
        let chsize = u16_at(b, off + 2)? as usize;
        let csize = u32_at(b, off + 4)? as usize;
        if csize < 8 || off + csize > total {
            return err("bad chunk size");
        }
        match ctype {
            RES_STRING_POOL => pool = Some(Pool::parse(b, off)?),
            RES_XML_START_ELEMENT | RES_XML_END_ELEMENT => {
                let p = pool
                    .as_ref()
                    .ok_or_else(|| ApkError::Axml("element before string pool".into()))?;
                let ext = off + chsize;
                let name = p.get(u32_at(b, ext + 4)?).unwrap_or_default();
                if ctype == RES_XML_END_ELEMENT {
                    depth = depth.saturating_sub(1);
                    events.push(Event::End { name });
                } else {
                    let attr_start = u16_at(b, ext + 8)? as usize;
                    let attr_size = u16_at(b, ext + 10)? as usize;
                    let attr_count = u16_at(b, ext + 12)? as usize;
                    if attr_size < 20 {
                        return err("bad attribute size");
                    }
                    if attr_count > MAX_ATTRS {
                        return err("too many attributes");
                    }
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return err("XML nested too deeply");
                    }
                    let mut attrs = BTreeMap::new();
                    let mut a = ext + attr_start;
                    for _ in 0..attr_count {
                        let aname = u32_at(b, a + 4)?;
                        let vt = *b
                            .get(a + 15)
                            .ok_or_else(|| ApkError::Axml("trunc".into()))?;
                        let vd = u32_at(b, a + 16)?;
                        if let Some(k) = p.get(aname) {
                            attrs.insert(k, value(vt, vd, p));
                        }
                        a += attr_size;
                    }
                    events.push(Event::Start { name, attrs });
                }
            }
            _ => {}
        }
        off += csize;
    }
    Ok(events)
}

/// Test helper: build a minimal UTF-8 binary XML document from nested elements.
#[doc(hidden)]
pub mod build {
    pub struct El {
        pub name: &'static str,
        pub attrs: Vec<(&'static str, Val)>,
        pub kids: Vec<El>,
    }
    #[derive(Clone)]
    pub enum Val {
        Str(&'static str),
        Int(i32),
        Bool(bool),
    }

    fn collect(e: &El, pool: &mut Vec<&'static str>) {
        let mut add = |s: &'static str| {
            if !pool.contains(&s) {
                pool.push(s)
            }
        };
        add(e.name);
        for (k, v) in &e.attrs {
            add(k);
            if let Val::Str(s) = v {
                add(s);
            }
        }
        for c in &e.kids {
            collect(c, pool);
        }
    }

    fn emit(e: &El, pool: &[&'static str], out: &mut Vec<u8>) {
        let idx = |s: &str| pool.iter().position(|p| *p == s).unwrap() as u32;
        let mut c = Vec::new();
        c.extend(0x0102u16.to_le_bytes());
        c.extend(16u16.to_le_bytes());
        c.extend((36 + 20 * e.attrs.len() as u32).to_le_bytes());
        c.extend(1u32.to_le_bytes());
        c.extend(0xffff_ffffu32.to_le_bytes());
        c.extend(0xffff_ffffu32.to_le_bytes());
        c.extend(idx(e.name).to_le_bytes());
        c.extend(20u16.to_le_bytes());
        c.extend(20u16.to_le_bytes());
        c.extend((e.attrs.len() as u16).to_le_bytes());
        c.extend([0u8; 6]);
        for (k, v) in &e.attrs {
            c.extend(0xffff_ffffu32.to_le_bytes());
            c.extend(idx(k).to_le_bytes());
            let (raw, t, d) = match v {
                Val::Str(s) => (idx(s), 0x03u8, idx(s)),
                Val::Int(i) => (0xffff_ffff, 0x10, *i as u32),
                Val::Bool(b) => (0xffff_ffff, 0x12, if *b { 0xffff_ffff } else { 0 }),
            };
            c.extend(raw.to_le_bytes());
            c.extend(8u16.to_le_bytes());
            c.push(0);
            c.push(t);
            c.extend(d.to_le_bytes());
        }
        out.extend(c);
        for k in &e.kids {
            emit(k, pool, out);
        }
        out.extend(0x0103u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(24u32.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend(0xffff_ffffu32.to_le_bytes());
        out.extend(0xffff_ffffu32.to_le_bytes());
        out.extend(idx(e.name).to_le_bytes());
    }

    pub fn document(root: &El) -> Vec<u8> {
        let mut pool = Vec::new();
        collect(root, &mut pool);
        let mut sdata = Vec::new();
        let mut offs = Vec::new();
        for s in &pool {
            offs.push(sdata.len() as u32);
            sdata.push(s.chars().count() as u8);
            sdata.push(s.len() as u8);
            sdata.extend(s.as_bytes());
            sdata.push(0);
        }
        while sdata.len() % 4 != 0 {
            sdata.push(0);
        }
        let pool_hdr = 28 + 4 * pool.len();
        let mut p = Vec::new();
        p.extend(1u16.to_le_bytes());
        p.extend(28u16.to_le_bytes());
        p.extend(((pool_hdr + sdata.len()) as u32).to_le_bytes());
        p.extend((pool.len() as u32).to_le_bytes());
        p.extend(0u32.to_le_bytes());
        p.extend(0x100u32.to_le_bytes());
        p.extend((pool_hdr as u32).to_le_bytes());
        p.extend(0u32.to_le_bytes());
        for o in offs {
            p.extend(o.to_le_bytes());
        }
        p.extend(sdata);
        let mut body = Vec::new();
        emit(root, &pool, &mut body);
        let total = 8 + p.len() + body.len();
        let mut d = Vec::new();
        d.extend(3u16.to_le_bytes());
        d.extend(8u16.to_le_bytes());
        d.extend((total as u32).to_le_bytes());
        d.extend(p);
        d.extend(body);
        d
    }
}
