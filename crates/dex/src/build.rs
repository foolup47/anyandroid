//! Minimal DEX writer used to build test fixtures (no javac/d8 needed). Not a general assembler.

use std::collections::BTreeSet;

pub enum Op {
    ConstString(u8, &'static str),
    SgetObject(u8, &'static str),
    InvokeVirtual(Vec<u8>, &'static str),
    InvokeStatic(Vec<u8>, &'static str),
    InvokeDirect(Vec<u8>, &'static str),
    Const4(u8, i8),
    Const16(u8, i16),
    Const(u8, i32),
    NewInstance(u8, &'static str),
    MoveResult(u8),
    MoveResultObject(u8),
    ReturnVoid,
    Return(u8),
    ReturnObject(u8),
    Raw(Vec<u16>),
    /// The code item's try table, not an instruction: a half-open range of code units and the handlers it names, in the
    /// order they are tried, as `(type, address)` with `None` for the catch-all, which must be last. The builder emits no
    /// code for this, and the addresses are in code units of this method's own instruction stream, so the author places it
    /// after the instructions it covers and writes the handler addresses by hand. Nothing in this tree could emit a try
    /// block before this, which is why no fixture had a native call inside a `try`: the entry that records a try table in
    /// this builder is the one that needed it.
    Try {
        start: u32,
        end: u32,
        handlers: Vec<(Option<&'static str>, u32)>,
    },
}

pub struct Method {
    /// Full signature: `Lpkg/C;->name(Ljava/lang/String;I)V`
    pub sig: &'static str,
    pub access: u32,
    pub regs: u16,
    pub ins: u16,
    pub outs: u16,
    pub direct: bool,
    pub code: Vec<Op>,
}

pub struct Class {
    pub name: &'static str,
    pub superclass: &'static str,
    pub methods: Vec<Method>,
}

fn split_sig(sig: &str) -> (String, String, Vec<String>, String) {
    let (cls, rest) = sig.split_once("->").expect("sig");
    let (name, rest) = rest.split_once('(').expect("sig");
    let (params, ret) = rest.split_once(')').expect("sig");
    let mut ps = vec![];
    let b = params.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let st = i;
        while b[i] == b'[' {
            i += 1;
        }
        if b[i] == b'L' {
            while b[i] != b';' {
                i += 1;
            }
        }
        i += 1;
        ps.push(params[st..i].to_string());
    }
    (cls.into(), name.into(), ps, ret.into())
}

fn shorty(ret: &str, ps: &[String]) -> String {
    let c = |t: &str| {
        if t.starts_with('L') || t.starts_with('[') {
            'L'
        } else {
            t.chars().next().unwrap()
        }
    };
    std::iter::once(c(ret))
        .chain(ps.iter().map(|p| c(p)))
        .collect()
}

fn mutf8(s: &str) -> Vec<u8> {
    let mut o = vec![];
    for u in s.encode_utf16() {
        match u {
            0 => o.extend([0xc0, 0x80]),
            1..=0x7f => o.push(u as u8),
            0x80..=0x7ff => o.extend([0xc0 | (u >> 6) as u8, 0x80 | (u & 0x3f) as u8]),
            _ => o.extend([
                0xe0 | (u >> 12) as u8,
                0x80 | ((u >> 6) & 0x3f) as u8,
                0x80 | (u & 0x3f) as u8,
            ]),
        }
    }
    o
}

fn uleb(o: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            o.push(b);
            return;
        }
        o.push(b | 0x80);
    }
}

/// Signed LEB128, which the handler list's size field uses: a negative size is how the format says a catch-all is present.
fn sleb(o: &mut Vec<u8>, mut v: i32) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0);
        if done {
            o.push(b);
            return;
        }
        o.push(b | 0x80);
    }
}

/// One try item as the writer needs it: the half-open range of code units, and the handlers in the order they are tried.
type TryEntry = (u32, u32, Vec<(Option<&'static str>, u32)>);

fn op_sigs(op: &Op) -> Option<&'static str> {
    match op {
        Op::InvokeVirtual(_, s) | Op::InvokeStatic(_, s) | Op::InvokeDirect(_, s) => Some(s),
        Op::Try { .. } => None,
        _ => None,
    }
}

pub fn build(classes: &[Class]) -> Vec<u8> {
    // collect symbols
    let mut strings: BTreeSet<Vec<u16>> = BTreeSet::new();
    let mut type_names: BTreeSet<String> = BTreeSet::new();
    let mut proto_keys: BTreeSet<(String, Vec<String>)> = BTreeSet::new();
    let mut field_keys: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut method_keys: BTreeSet<(String, String, String, Vec<String>)> = BTreeSet::new();
    let u16s = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let add_method = |sig: &str,
                      strings: &mut BTreeSet<Vec<u16>>,
                      types: &mut BTreeSet<String>,
                      protos: &mut BTreeSet<(String, Vec<String>)>| {
        let (c, n, ps, r) = split_sig(sig);
        types.insert(c.clone());
        types.insert(r.clone());
        ps.iter().for_each(|p| {
            types.insert(p.clone());
        });
        strings.insert(u16s(&n));
        strings.insert(u16s(&shorty(&r, &ps)));
        protos.insert((r.clone(), ps.clone()));
        (c, n, r, ps)
    };
    for c in classes {
        type_names.insert(c.name.into());
        type_names.insert(c.superclass.into());
        for m in &c.methods {
            let k = add_method(m.sig, &mut strings, &mut type_names, &mut proto_keys);
            method_keys.insert(k);
            for op in &m.code {
                if let Some(s) = op_sigs(op) {
                    let k = add_method(s, &mut strings, &mut type_names, &mut proto_keys);
                    method_keys.insert(k);
                }
                match op {
                    Op::ConstString(_, s) => {
                        strings.insert(u16s(s));
                    }
                    Op::SgetObject(_, f) => {
                        let (c, rest) = f.split_once("->").unwrap();
                        let (n, t) = rest.split_once(':').unwrap();
                        type_names.insert(c.into());
                        type_names.insert(t.into());
                        strings.insert(u16s(n));
                        field_keys.insert((c.into(), n.into(), t.into()));
                    }
                    Op::NewInstance(_, t) => {
                        type_names.insert((*t).into());
                    }
                    Op::Try { handlers, .. } => {
                        for (t, _) in handlers {
                            if let Some(t) = t {
                                type_names.insert((*t).into());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for t in &type_names {
        strings.insert(u16s(t));
    }
    let strings: Vec<Vec<u16>> = strings.into_iter().collect();
    let sidx = |s: &str| strings.iter().position(|x| *x == u16s(s)).unwrap() as u32;
    let mut types: Vec<String> = type_names.into_iter().collect();
    types.sort_by_key(|t| sidx(t));
    let tidx = |t: &str| types.iter().position(|x| x == t).unwrap() as u32;
    let mut protos: Vec<(String, Vec<String>)> = proto_keys.into_iter().collect();
    protos.sort_by_key(|(r, ps)| (tidx(r), ps.iter().map(|p| tidx(p)).collect::<Vec<_>>()));
    let pidx =
        |r: &str, ps: &[String]| protos.iter().position(|(a, b)| a == r && b == ps).unwrap() as u32;
    let mut fields: Vec<(String, String, String)> = field_keys.into_iter().collect();
    fields.sort_by_key(|(c, n, t)| (tidx(c), sidx(n), tidx(t)));
    let fidx = |c: &str, n: &str, t: &str| {
        fields
            .iter()
            .position(|(a, b, d)| a == c && b == n && d == t)
            .unwrap() as u32
    };
    let mut methods: Vec<(String, String, String, Vec<String>)> = method_keys.into_iter().collect();
    methods.sort_by_key(|(c, n, r, ps)| (tidx(c), sidx(n), pidx(r, ps)));
    let midx = |sig: &str| {
        let (c, n, ps, r) = split_sig(sig);
        methods
            .iter()
            .position(|(a, b, d, e)| *a == c && *b == n && *d == r && *e == ps)
            .unwrap() as u32
    };

    let hdr = 0x70usize;
    let (ns, nt, np, nf, nm, nc) = (
        strings.len(),
        types.len(),
        protos.len(),
        fields.len(),
        methods.len(),
        classes.len(),
    );
    let o_str = hdr;
    let o_type = o_str + ns * 4;
    let o_proto = o_type + nt * 4;
    let o_field = o_proto + np * 12;
    let o_meth = o_field + nf * 8;
    let o_class = o_meth + nm * 8;
    let o_data = o_class + nc * 32;

    let mut data: Vec<u8> = vec![];
    let abs = |data: &Vec<u8>| (o_data + data.len()) as u32;
    let mut str_offs = vec![];
    for s in &strings {
        str_offs.push(abs(&data));
        uleb(&mut data, s.len() as u32);
        data.extend(mutf8(&String::from_utf16(s).unwrap()));
        data.push(0);
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let mut proto_params = vec![];
    for (_, ps) in &protos {
        if ps.is_empty() {
            proto_params.push(0u32);
            continue;
        }
        proto_params.push(abs(&data));
        data.extend((ps.len() as u32).to_le_bytes());
        for p in ps {
            data.extend((tidx(p) as u16).to_le_bytes());
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
    }
    // code items and class data
    let mut class_data_offs = vec![];
    let mut code_blobs: Vec<(u32, u32)> = vec![]; // placeholder unused
    let _ = &mut code_blobs;
    for c in classes {
        let mut direct: Vec<(u32, u32, u32)> = vec![];
        let mut virt: Vec<(u32, u32, u32)> = vec![];
        for m in &c.methods {
            let mut insns: Vec<u16> = vec![];
            for op in &m.code {
                match op {
                    Op::ConstString(r, s) => {
                        let i = sidx(s);
                        if i <= 0xffff {
                            insns.extend([0x1a | (*r as u16) << 8, i as u16]);
                        } else {
                            insns.extend([0x1b | (*r as u16) << 8, i as u16, (i >> 16) as u16]);
                        }
                    }
                    Op::SgetObject(r, f) => {
                        let (cc, rest) = f.split_once("->").unwrap();
                        let (n, t) = rest.split_once(':').unwrap();
                        insns.extend([0x62 | (*r as u16) << 8, fidx(cc, n, t) as u16]);
                    }
                    Op::InvokeVirtual(rs, s)
                    | Op::InvokeStatic(rs, s)
                    | Op::InvokeDirect(rs, s) => {
                        let opc = match op {
                            Op::InvokeVirtual(..) => 0x6e,
                            Op::InvokeDirect(..) => 0x70,
                            _ => 0x71,
                        };
                        let g = rs.get(4).copied().unwrap_or(0) as u16;
                        let r = |i: usize| rs.get(i).copied().unwrap_or(0) as u16;
                        insns.extend([
                            opc | g << 8 | (rs.len() as u16) << 12,
                            midx(s) as u16,
                            r(0) | r(1) << 4 | r(2) << 8 | r(3) << 12,
                        ]);
                    }
                    Op::Const4(r, v) => {
                        insns.push(0x12 | (*r as u16) << 8 | ((*v as u16) & 0xf) << 12)
                    }
                    Op::Const16(r, v) => insns.extend([0x13 | (*r as u16) << 8, *v as u16]),
                    Op::Const(r, v) => {
                        insns.extend([0x14 | (*r as u16) << 8, *v as u16, (*v >> 16) as u16])
                    }
                    Op::NewInstance(r, t) => {
                        insns.extend([0x22 | (*r as u16) << 8, tidx(t) as u16])
                    }
                    Op::MoveResult(r) => insns.push(0x0a | (*r as u16) << 8),
                    Op::MoveResultObject(r) => insns.push(0x0c | (*r as u16) << 8),
                    Op::ReturnVoid => insns.push(0x0e),
                    Op::Return(r) => insns.push(0x0f | (*r as u16) << 8),
                    Op::ReturnObject(r) => insns.push(0x11 | (*r as u16) << 8),
                    Op::Raw(v) => insns.extend(v),
                    // The try table is not an instruction: it is written after the instruction stream, from the list the
                    // code item collects below.
                    Op::Try { .. } => {}
                }
            }
            let mut tries: Vec<TryEntry> = vec![];
            for op in &m.code {
                if let Op::Try {
                    start,
                    end,
                    handlers,
                } = op
                {
                    tries.push((*start, *end, handlers.clone()));
                }
            }
            while data.len() % 4 != 0 {
                data.push(0);
            }
            let code_off = abs(&data);
            for v in [m.regs, m.ins, m.outs, tries.len() as u16] {
                data.extend(v.to_le_bytes());
            }
            data.extend(0u32.to_le_bytes());
            data.extend((insns.len() as u32).to_le_bytes());
            for w in &insns {
                data.extend(w.to_le_bytes());
            }
            if !tries.is_empty() {
                // The format pads an odd instruction count when a try table follows, then the try items, then the handler
                // list they point into.
                if insns.len() % 2 == 1 {
                    data.extend(0u16.to_le_bytes());
                }
                let mut list: Vec<u8> = vec![];
                uleb(&mut list, tries.len() as u32);
                let mut offsets: Vec<u16> = vec![];
                for (_, _, handlers) in &tries {
                    // A catch-all ends the list: anything written after it is unreachable, and the format has no way to
                    // say otherwise. Asserted here rather than left to a reader to notice in the bytes.
                    let mut seen_catch_all = false;
                    for (t, _) in handlers {
                        assert!(
                            !(t.is_some() && seen_catch_all),
                            "{}: a typed handler follows a catch-all, and only the last handler may be the catch-all",
                            m.sig
                        );
                        seen_catch_all |= t.is_none();
                    }
                    offsets.push(list.len() as u16);
                    let typed = handlers.iter().filter(|(t, _)| t.is_some()).count() as i32;
                    let catch_all = handlers.iter().find(|(t, _)| t.is_none()).map(|(_, a)| *a);
                    sleb(&mut list, if catch_all.is_some() { -typed } else { typed });
                    for (t, addr) in handlers {
                        if let Some(t) = t {
                            uleb(&mut list, tidx(t));
                            uleb(&mut list, *addr);
                        }
                    }
                    if let Some(addr) = catch_all {
                        uleb(&mut list, addr);
                    }
                }
                for (i, (start, end, _)) in tries.iter().enumerate() {
                    data.extend(start.to_le_bytes());
                    data.extend(((end - start) as u16).to_le_bytes());
                    data.extend(offsets[i].to_le_bytes());
                }
                data.extend(list);
            }
            let e = (midx(m.sig), m.access, code_off);
            if m.direct {
                direct.push(e)
            } else {
                virt.push(e)
            }
        }
        direct.sort();
        virt.sort();
        class_data_offs.push(abs(&data));
        for n in [0, 0, direct.len() as u32, virt.len() as u32] {
            uleb(&mut data, n);
        }
        for group in [&direct, &virt] {
            let mut prev = 0;
            for (i, acc, off) in group.iter() {
                uleb(&mut data, i - prev);
                uleb(&mut data, *acc);
                uleb(&mut data, *off);
                prev = *i;
            }
        }
    }

    let mut f: Vec<u8> = vec![0; hdr];
    for o in &str_offs {
        f.extend(o.to_le_bytes());
    }
    for t in &types {
        f.extend(sidx(t).to_le_bytes());
    }
    for (i, (r, ps)) in protos.iter().enumerate() {
        f.extend(sidx(&shorty(r, ps)).to_le_bytes());
        f.extend(tidx(r).to_le_bytes());
        f.extend(proto_params[i].to_le_bytes());
    }
    for (c, n, t) in &fields {
        f.extend((tidx(c) as u16).to_le_bytes());
        f.extend((tidx(t) as u16).to_le_bytes());
        f.extend(sidx(n).to_le_bytes());
    }
    for (c, n, r, ps) in &methods {
        f.extend((tidx(c) as u16).to_le_bytes());
        f.extend((pidx(r, ps) as u16).to_le_bytes());
        f.extend(sidx(n).to_le_bytes());
    }
    for (i, c) in classes.iter().enumerate() {
        for v in [
            tidx(c.name),
            1,
            tidx(c.superclass),
            0,
            0xffff_ffff,
            0,
            class_data_offs[i],
            0,
        ] {
            f.extend(v.to_le_bytes());
        }
    }
    f.extend(&data);
    let total = f.len() as u32;
    f[0..8].copy_from_slice(b"dex\n035\0");
    f[0x20..0x24].copy_from_slice(&total.to_le_bytes());
    f[0x24..0x28].copy_from_slice(&0x70u32.to_le_bytes());
    f[0x28..0x2c].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    let put = |f: &mut Vec<u8>, at: usize, n: usize, off: usize| {
        f[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
        f[at + 4..at + 8].copy_from_slice(&(off as u32).to_le_bytes());
    };
    put(&mut f, 0x38, ns, o_str);
    put(&mut f, 0x40, nt, o_type);
    put(&mut f, 0x48, np, o_proto);
    put(&mut f, 0x50, nf, o_field);
    put(&mut f, 0x58, nm, o_meth);
    put(&mut f, 0x60, nc, o_class);
    f[0x68..0x6c].copy_from_slice(&(data.len() as u32).to_le_bytes());
    f[0x6c..0x70].copy_from_slice(&(o_data as u32).to_le_bytes());
    let ck = crate::adler32(&f[12..]);
    f[8..12].copy_from_slice(&ck.to_le_bytes());
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dex;

    /// A try block the builder wrote comes back through the parser with the range and the handler it was given. Nothing in
    /// this tree could emit one before this cut, so a fixture whose native call sits inside a `try` could not exist, and
    /// the row for the clause about an exception raised natively reaching Java needs exactly that.
    #[test]
    fn a_try_block_round_trips_through_the_parser() {
        let classes = [Class {
            name: "Lfixture/T;",
            superclass: "Ljava/lang/Object;",
            methods: vec![
                Method {
                    sig: "Lfixture/T;->boom()V",
                    access: 0x109, // public static native
                    regs: 1,
                    ins: 0,
                    outs: 1,
                    direct: true,
                    code: vec![],
                },
                Method {
                    sig: "Lfixture/T;->run()V",
                    access: 0x9, // public static
                    regs: 1,
                    ins: 0,
                    outs: 1,
                    direct: true,
                    code: vec![
                        // The invoke occupies code units 0, 1 and 2, so the handler is the instruction at 3.
                        Op::InvokeStatic(vec![0], "Lfixture/T;->boom()V"),
                        Op::Try {
                            start: 0,
                            end: 3,
                            handlers: vec![(Some("Ljava/lang/RuntimeException;"), 3)],
                        },
                        Op::ReturnVoid,
                    ],
                },
            ],
        }];
        let dex = Dex::parse(build(&classes)).expect("the dex the builder wrote parses");
        let def = dex.find_class("Lfixture/T;").expect("the class");
        let data = dex.class_data(def).expect("its class data");
        let method = data
            .direct_methods
            .iter()
            .find(|m| {
                dex.method_sig(m.method_idx)
                    .map(|s| s.contains("run("))
                    .unwrap_or(false)
            })
            .expect("the method the try is in");
        let code = method.code.as_ref().expect("a code item");
        assert_eq!(code.tries.len(), 1, "one try item");
        assert_eq!(
            (code.tries[0].start, code.tries[0].count),
            (0, 3),
            "the range is the three code units the invoke occupies"
        );
        assert_eq!(code.handlers.len(), 1, "one handler");
        assert_eq!(
            code.handlers[0].catches.len(),
            1,
            "one typed catch and no catch-all"
        );
        assert_eq!(code.handlers[0].catches[0].1, 3, "the handler address");
        assert_eq!(code.handlers[0].catch_all, None, "no catch-all was written");
        assert_eq!(
            dex.type_name(code.handlers[0].catches[0].0),
            "Ljava/lang/RuntimeException;",
            "the type the handler names"
        );
    }

    /// An odd instruction count is padded before the try table, which the format requires and a reader that ignores it
    /// misreads every try item after it by one code unit. One instruction here, so the padding is two bytes.
    #[test]
    fn an_odd_instruction_count_is_padded_before_the_try_table() {
        let classes = [Class {
            name: "Lfixture/V;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lfixture/V;->run()V",
                access: 0x9,
                regs: 1,
                ins: 0,
                outs: 0,
                direct: true,
                code: vec![
                    Op::ReturnVoid,
                    Op::Try {
                        start: 0,
                        end: 1,
                        handlers: vec![(Some("Ljava/lang/Error;"), 1)],
                    },
                ],
            }],
        }];
        let dex = Dex::parse(build(&classes)).expect("the dex the builder wrote parses");
        let def = dex.find_class("Lfixture/V;").expect("the class");
        let data = dex.class_data(def).expect("its class data");
        let code = data.direct_methods[0].code.as_ref().expect("a code item");
        assert_eq!(
            code.insns,
            vec![0x000e],
            "the single instruction, with the padding unit not read as one"
        );
        assert_eq!((code.tries[0].start, code.tries[0].count), (0, 1));
        assert_eq!(code.handlers[0].catches[0].1, 1, "the handler address");
        assert_eq!(
            dex.type_name(code.handlers[0].catches[0].0),
            "Ljava/lang/Error;"
        );
    }

    /// A typed handler written after a catch-all is refused when the code item is written: the catch-all ends the list, so
    /// anything after it is unreachable and the bytes would say something the author did not mean.
    #[test]
    #[should_panic(expected = "only the last handler may be the catch-all")]
    fn a_typed_handler_after_a_catch_all_is_refused() {
        let classes = [Class {
            name: "Lfixture/W;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lfixture/W;->run()V",
                access: 0x9,
                regs: 1,
                ins: 0,
                outs: 0,
                direct: true,
                code: vec![
                    Op::ReturnVoid,
                    Op::Try {
                        start: 0,
                        end: 1,
                        handlers: vec![(None, 1), (Some("Ljava/lang/Error;"), 1)],
                    },
                ],
            }],
        }];
        let _ = build(&classes);
    }

    /// A catch-all is written as a negative handler size followed by its address, and the parser reads it back as
    /// `catch_all`, so the encoding the format documents is the one this builder emits.
    #[test]
    fn a_catch_all_round_trips_after_a_typed_handler() {
        let classes = [Class {
            name: "Lfixture/U;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lfixture/U;->run()V",
                access: 0x9,
                regs: 1,
                ins: 0,
                outs: 0,
                direct: true,
                code: vec![
                    Op::Raw(vec![0x0e]),
                    Op::Try {
                        start: 0,
                        end: 1,
                        handlers: vec![(Some("Ljava/lang/IllegalStateException;"), 1), (None, 1)],
                    },
                    Op::ReturnVoid,
                ],
            }],
        }];
        let dex = Dex::parse(build(&classes)).expect("the dex the builder wrote parses");
        let def = dex.find_class("Lfixture/U;").expect("the class");
        let data = dex.class_data(def).expect("its class data");
        let code = data.direct_methods[0].code.as_ref().expect("a code item");
        assert_eq!(code.handlers[0].catches.len(), 1, "one typed catch");
        assert_eq!(
            code.handlers[0].catch_all,
            Some(1),
            "and the catch-all the builder wrote after it"
        );
    }
}
