//! Compiled layout XML (binary XML as produced by aapt2) as a tree, with namespaces, attribute
//! resource ids and typed values: what `LayoutInflater` needs (M4 4a). The manifest reader in
//! `axml` stays the simple name-to-string view. Format: AOSP `ResourceTypes.h`, re-implemented.

use crate::arsc::Value;
use crate::axml::Pool;
use crate::ApkError;

const RES_XML: u16 = 0x0003;
const RES_STRING_POOL: u16 = 0x0001;
const RES_XML_START_NAMESPACE: u16 = 0x0100;
const RES_XML_START_ELEMENT: u16 = 0x0102;
const RES_XML_END_ELEMENT: u16 = 0x0103;
const RES_XML_RESOURCE_MAP: u16 = 0x0180;
const MAX_DEPTH: usize = 256;
const MAX_ATTRS: usize = 4096;
const MAX_CHUNKS: usize = 1_000_000;
const NONE: u32 = 0xFFFF_FFFF;

#[derive(Debug, Clone, PartialEq)]
pub struct Attr {
    pub ns: Option<String>,
    pub name: String,
    /// Framework/app attribute id from the XML resource map (0x0101014f = android:text).
    pub res_id: Option<u32>,
    pub raw: Option<String>,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub tag: String,
    pub line: u32,
    pub attrs: Vec<Attr>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// (prefix, uri, line) declared before the root element.
    pub namespaces: Vec<(String, String, u32)>,
    pub root: Node,
}

impl Node {
    /// The attribute with this framework resource id.
    pub fn attr_by_id(&self, id: u32) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.res_id == Some(id))
    }
    /// The attribute with this local name (any namespace).
    pub fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.name == name)
    }
}

fn bad<T>(m: &str) -> Result<T, ApkError> {
    Err(ApkError::Axml(format!("layout: {m}")))
}
fn u16_at(b: &[u8], o: usize) -> Result<u16, ApkError> {
    b.get(o..o + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| ApkError::Axml("layout: truncated".into()))
}
fn u32_at(b: &[u8], o: usize) -> Result<u32, ApkError> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| ApkError::Axml("layout: truncated".into()))
}

pub fn parse(b: &[u8]) -> Result<Layout, ApkError> {
    if u16_at(b, 0)? != RES_XML {
        return bad("not a binary XML document");
    }
    let total = (u32_at(b, 4)? as usize).min(b.len());
    let mut off = u16_at(b, 2)? as usize;
    let mut pool: Option<Pool> = None;
    let mut ids: Vec<u32> = Vec::new();
    let mut namespaces = Vec::new();
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    let mut chunks = 0;
    while off + 8 <= total {
        chunks += 1;
        if chunks > MAX_CHUNKS {
            return bad("too many chunks");
        }
        let t = u16_at(b, off)?;
        let hsize = u16_at(b, off + 2)? as usize;
        let size = u32_at(b, off + 4)? as usize;
        if size < 8 || off + size > total {
            return bad("bad chunk size");
        }
        let need_pool = || bad::<()>("element before string pool");
        match t {
            RES_STRING_POOL => pool = Some(Pool::parse(b, off)?),
            RES_XML_RESOURCE_MAP => {
                ids = (0..(size - hsize) / 4)
                    .map(|i| u32_at(b, off + hsize + i * 4))
                    .collect::<Result<_, _>>()?;
            }
            RES_XML_START_NAMESPACE => {
                let Some(p) = pool.as_ref() else {
                    return need_pool().map(|_| unreachable!());
                };
                let line = u32_at(b, off + 8)?;
                let ext = off + hsize;
                namespaces.push((
                    p.get(u32_at(b, ext)?).unwrap_or_default(),
                    p.get(u32_at(b, ext + 4)?).unwrap_or_default(),
                    line,
                ));
            }
            RES_XML_START_ELEMENT => {
                let Some(p) = pool.as_ref() else {
                    return need_pool().map(|_| unreachable!());
                };
                let line = u32_at(b, off + 8)?;
                let ext = off + hsize;
                let tag = p.get(u32_at(b, ext + 4)?).unwrap_or_default();
                let astart = u16_at(b, ext + 8)? as usize;
                let asize = u16_at(b, ext + 10)? as usize;
                let acount = u16_at(b, ext + 12)? as usize;
                if asize < 20 || acount > MAX_ATTRS {
                    return bad("bad attribute table");
                }
                if stack.len() >= MAX_DEPTH {
                    return bad("nested too deeply");
                }
                let mut attrs = Vec::with_capacity(acount);
                let mut a = ext + astart;
                for _ in 0..acount {
                    let ns = u32_at(b, a)?;
                    let name_idx = u32_at(b, a + 4)?;
                    let raw = u32_at(b, a + 8)?;
                    let vt = *b
                        .get(a + 15)
                        .ok_or_else(|| ApkError::Axml("layout: truncated".into()))?;
                    let vd = u32_at(b, a + 16)?;
                    attrs.push(Attr {
                        ns: if ns == NONE { None } else { p.get(ns) },
                        name: p.get(name_idx).unwrap_or_default(),
                        res_id: ids.get(name_idx as usize).copied().filter(|x| *x != 0),
                        raw: if raw == NONE { None } else { p.get(raw) },
                        value: Value::decode(vt, vd, &|i| p.get(i)),
                    });
                    a += asize;
                }
                stack.push(Node {
                    tag,
                    line,
                    attrs,
                    children: Vec::new(),
                });
            }
            RES_XML_END_ELEMENT => {
                let Some(n) = stack.pop() else {
                    return bad("end element without start");
                };
                match stack.last_mut() {
                    Some(parent) => parent.children.push(n),
                    None => root = Some(n),
                }
            }
            _ => {}
        }
        off += size;
    }
    match (root, stack.is_empty()) {
        (Some(root), true) => Ok(Layout { namespaces, root }),
        _ => bad("no complete root element"),
    }
}

fn attr_value_text(a: &Attr) -> String {
    match &a.value {
        Value::String(s) => format!(
            "\"{s}\" (Raw: \"{}\")",
            a.raw.clone().unwrap_or_else(|| s.clone())
        ),
        Value::Reference(id) => format!("@0x{id:08x}"),
        Value::Attribute(id) => format!("?0x{id:08x}"),
        Value::Bool(b) => format!("{b}"),
        Value::Int(i) => format!("{i}"),
        Value::Hex(h) => format!("0x{h:x}"),
        Value::Float(f) => format!("{f}"),
        Value::Color(c) => format!("#{c:08x}"),
        Value::Null => "(null)".into(),
        other => format!("{other:?}"),
    }
}

/// Dump in the layout of `aapt2 dump xmltree`, for comparing with the oracle.
pub fn dump(l: &Layout) -> String {
    fn node(n: &Node, depth: usize, o: &mut String) {
        let pad = "  ".repeat(depth);
        *o += &format!("{pad}E: {} (line={})\n", n.tag, n.line);
        for a in &n.attrs {
            let id = a.res_id.map(|i| format!("(0x{i:08x})")).unwrap_or_default();
            let name = match &a.ns {
                Some(ns) => format!("{ns}:{}", a.name),
                None => a.name.clone(),
            };
            *o += &format!("{pad}  A: {name}{id}={}\n", attr_value_text(a));
        }
        for c in &n.children {
            node(c, depth + 2, o);
        }
    }
    let mut o = String::new();
    for (p, u, line) in &l.namespaces {
        o += &format!("N: {p}={u} (line={line})\n");
    }
    node(&l.root, 1, &mut o);
    o
}
