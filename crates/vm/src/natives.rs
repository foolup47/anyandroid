//! Built-in native methods: a small java.lang / java.io subset, looked up by full signature.
//! The VM checks the argument word count against the method's proto before calling these, so
//! indexing `a[..]` by the signature's arity is safe.

use crate::{heap::Obj, java, Vm, VmError};

type Ret = Result<Option<u64>, VmError>;

const SIOOBE: &str = "Ljava/lang/StringIndexOutOfBoundsException;";
const NFE: &str = "Ljava/lang/NumberFormatException;";

fn w64(a: &[u32], i: usize) -> u64 {
    a[i] as u64 | (a[i + 1] as u64) << 32
}

fn write_out(vm: &mut Vm, recv: u32, s: &str) -> Result<(), VmError> {
    let err = match vm.heap.get(recv)? {
        Obj::PrintStream { err } => *err,
        _ => return Err(VmError::Exception("receiver is not a PrintStream".into())),
    };
    if err {
        eprint!("{s}");
    } else {
        vm.out
            .write_all(s.as_bytes())
            .map_err(|e| VmError::Internal(e.to_string()))?;
    }
    Ok(())
}

/// UTF-16 contents of a String or StringBuilder (null -> NullPointerException).
pub(crate) fn units(vm: &Vm, h: u32) -> Result<Vec<u16>, VmError> {
    match vm.heap.get(h)? {
        Obj::Str(u) | Obj::Builder(u) => Ok(u.clone()),
        _ => Err(VmError::BadCode("expected a String".into())),
    }
}

fn units_or_null(vm: &mut Vm, h: u32) -> Result<Vec<u16>, VmError> {
    if h == 0 {
        return Ok("null".encode_utf16().collect());
    }
    Ok(vm.display(h)?.encode_utf16().collect())
}

fn ret_str(vm: &mut Vm, s: &str) -> Ret {
    Ok(Some(vm.new_string(s)? as u64))
}

fn ret_units(vm: &mut Vm, u: Vec<u16>) -> Ret {
    Ok(Some(vm.new_string_u16(u)? as u64))
}

fn ch(c: u32) -> Option<char> {
    char::from_u32(c)
}

// ----- PrintStream ---------------------------------------------------------------------------

fn println_obj(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = vm.display(a[1])?;
    write_out(vm, a[0], &format!("{s}\n"))?;
    Ok(None)
}
fn print_obj(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = vm.display(a[1])?;
    write_out(vm, a[0], &s)?;
    Ok(None)
}
fn println_int(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &format!("{}\n", a[1] as i32))?;
    Ok(None)
}
fn print_int(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &format!("{}", a[1] as i32))?;
    Ok(None)
}
fn println_long(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &format!("{}\n", w64(a, 1) as i64))?;
    Ok(None)
}
fn print_long(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &format!("{}", w64(a, 1) as i64))?;
    Ok(None)
}
fn println_bool(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &format!("{}\n", a[1] & 1 != 0))?;
    Ok(None)
}
fn print_bool(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &format!("{}", a[1] & 1 != 0))?;
    Ok(None)
}
fn println_char(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = String::from_utf16_lossy(&[a[1] as u16]);
    write_out(vm, a[0], &format!("{s}\n"))?;
    Ok(None)
}
fn print_char(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = String::from_utf16_lossy(&[a[1] as u16]);
    write_out(vm, a[0], &s)?;
    Ok(None)
}
fn println_empty(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], "\n")?;
    Ok(None)
}
fn noop(_: &mut Vm, _: &[u32]) -> Ret {
    Ok(None)
}

// ----- Object, Class -------------------------------------------------------------------------

fn obj_hash(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(a[0] as u64))
}
fn obj_equals(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((a[0] == a[1]) as u64))
}
fn obj_to_string(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = vm.display(a[0])?;
    ret_str(vm, &s)
}
fn obj_get_class(vm: &mut Vm, a: &[u32]) -> Ret {
    let n = vm.class_name(a[0])?;
    Ok(Some(vm.heap.alloc(Obj::ClassRef(n))? as u64))
}
/// `Class.getName()` text: arrays keep their descriptor with dots (`[Ljava.lang.String;`, `[I`).
fn class_name_text(desc: &str) -> String {
    if desc.starts_with('[') {
        desc.replace('/', ".")
    } else {
        crate::vm::java_name(desc)
    }
}
/// `Class.getSimpleName()`: `String`, `int[]`, `Entry[][]`.
fn class_simple_text(desc: &str) -> String {
    if let Some(e) = desc.strip_prefix('[') {
        return format!("{}[]", class_simple_text(e));
    }
    let prim = match desc {
        "I" => Some("int"),
        "J" => Some("long"),
        "Z" => Some("boolean"),
        "B" => Some("byte"),
        "S" => Some("short"),
        "C" => Some("char"),
        "F" => Some("float"),
        "D" => Some("double"),
        _ => None,
    };
    if let Some(p) = prim {
        return p.into();
    }
    let n = crate::vm::java_name(desc);
    n.rsplit(['.', '$']).next().unwrap_or(&n).to_string()
}
fn class_desc(vm: &Vm, h: u32) -> Result<String, VmError> {
    match vm.heap.get(h)? {
        Obj::ClassRef(n) => Ok(n.clone()),
        _ => Err(VmError::BadCode("not a Class".into())),
    }
}
fn class_get_name(vm: &mut Vm, a: &[u32]) -> Ret {
    let n = class_name_text(&class_desc(vm, a[0])?);
    ret_str(vm, &n)
}
fn class_get_simple_name(vm: &mut Vm, a: &[u32]) -> Ret {
    let n = class_simple_text(&class_desc(vm, a[0])?);
    ret_str(vm, &n)
}

// ----- String --------------------------------------------------------------------------------

fn str_init_empty(vm: &mut Vm, a: &[u32]) -> Ret {
    *vm.heap.get_mut(a[0])? = Obj::Str(vec![]);
    Ok(None)
}
fn str_init_str(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[1])?;
    *vm.heap.get_mut(a[0])? = Obj::Str(u);
    Ok(None)
}
fn str_init_chars(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = char_array(vm, a[1])?;
    *vm.heap.get_mut(a[0])? = Obj::Str(u);
    Ok(None)
}
fn char_array(vm: &Vm, h: u32) -> Result<Vec<u16>, VmError> {
    match vm.heap.get(h)? {
        Obj::Array { data, .. } => Ok(data.iter().map(|&c| c as u16).collect()),
        _ => Err(VmError::BadCode("expected a char[]".into())),
    }
}
fn str_length(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(units(vm, a[0])?.len() as u64))
}
fn str_is_empty(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(units(vm, a[0])?.is_empty() as u64))
}
fn str_char_at(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    match u.get(a[1] as usize) {
        Some(c) => Ok(Some(*c as u64)),
        None => Err(java(
            SIOOBE,
            Some(&format!(
                "index {} out of bounds for length {}",
                a[1] as i32,
                u.len()
            )),
        )),
    }
}
fn str_equals(vm: &mut Vm, a: &[u32]) -> Ret {
    if a[1] == 0 {
        return Ok(Some(0));
    }
    let x = units(vm, a[0])?;
    Ok(Some(match vm.heap.get(a[1])? {
        Obj::Str(y) => x == *y,
        _ => false,
    } as u64))
}
fn str_equals_ignore_case(vm: &mut Vm, a: &[u32]) -> Ret {
    if a[1] == 0 {
        return Ok(Some(0));
    }
    let x = String::from_utf16_lossy(&units(vm, a[0])?).to_lowercase();
    let y = String::from_utf16_lossy(&units(vm, a[1])?).to_lowercase();
    Ok(Some((x == y) as u64))
}
fn str_hash(vm: &mut Vm, a: &[u32]) -> Ret {
    let mut h: i32 = 0;
    for c in units(vm, a[0])? {
        h = h.wrapping_mul(31).wrapping_add(c as i32);
    }
    Ok(Some(h as u32 as u64))
}
fn str_substring_from(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    let b = a[1] as i32;
    if b < 0 || b as usize > u.len() {
        return Err(java(
            SIOOBE,
            Some(&format!("begin {b}, end {}, length {}", u.len(), u.len())),
        ));
    }
    ret_units(vm, u[b as usize..].to_vec())
}
fn str_substring(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    let (b, e) = (a[1] as i32, a[2] as i32);
    if b < 0 || e < b || e as usize > u.len() {
        return Err(java(
            SIOOBE,
            Some(&format!("begin {b}, end {e}, length {}", u.len())),
        ));
    }
    ret_units(vm, u[b as usize..e as usize].to_vec())
}
fn find(hay: &[u16], needle: &[u16], from: usize) -> i32 {
    if needle.is_empty() {
        return from.min(hay.len()) as i32;
    }
    if needle.len() > hay.len() {
        return -1;
    }
    (from..=hay.len() - needle.len())
        .find(|&i| hay[i..i + needle.len()] == *needle)
        .map(|i| i as i32)
        .unwrap_or(-1)
}
fn str_index_of_char(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    let c = a[1] as u16;
    Ok(Some(
        u.iter()
            .position(|&x| x == c)
            .map(|i| i as i32)
            .unwrap_or(-1) as u32 as u64,
    ))
}
fn str_last_index_of_char(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    let c = a[1] as u16;
    Ok(Some(
        u.iter()
            .rposition(|&x| x == c)
            .map(|i| i as i32)
            .unwrap_or(-1) as u32 as u64,
    ))
}
fn str_index_of_str(vm: &mut Vm, a: &[u32]) -> Ret {
    let (h, n) = (units(vm, a[0])?, units(vm, a[1])?);
    Ok(Some(find(&h, &n, 0) as u32 as u64))
}
fn str_contains(vm: &mut Vm, a: &[u32]) -> Ret {
    let (h, n) = (units(vm, a[0])?, units(vm, a[1])?);
    Ok(Some((find(&h, &n, 0) >= 0) as u64))
}
fn str_starts_with(vm: &mut Vm, a: &[u32]) -> Ret {
    let (h, n) = (units(vm, a[0])?, units(vm, a[1])?);
    Ok(Some(h.starts_with(&n) as u64))
}
fn str_ends_with(vm: &mut Vm, a: &[u32]) -> Ret {
    let (h, n) = (units(vm, a[0])?, units(vm, a[1])?);
    Ok(Some(h.ends_with(&n) as u64))
}
fn str_compare_to(vm: &mut Vm, a: &[u32]) -> Ret {
    let (x, y) = (units(vm, a[0])?, units(vm, a[1])?);
    for (p, q) in x.iter().zip(y.iter()) {
        if p != q {
            return Ok(Some((*p as i32 - *q as i32) as u32 as u64));
        }
    }
    Ok(Some((x.len() as i32 - y.len() as i32) as u32 as u64))
}
fn str_concat(vm: &mut Vm, a: &[u32]) -> Ret {
    let mut x = units(vm, a[0])?;
    x.extend(units(vm, a[1])?);
    ret_units(vm, x)
}
fn str_to_char_array(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    let h = vm.heap.alloc(Obj::Array {
        desc: "[C".into(),
        data: u.iter().map(|&c| c as u32).collect(),
    })?;
    Ok(Some(h as u64))
}
fn str_to_string(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(a[0] as u64))
}
fn str_trim(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    let s = u.iter().position(|&c| c > 0x20).unwrap_or(u.len());
    let e = u
        .iter()
        .rposition(|&c| c > 0x20)
        .map(|i| i + 1)
        .unwrap_or(s);
    ret_units(vm, u[s..e.max(s)].to_vec())
}
fn str_upper(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = String::from_utf16_lossy(&units(vm, a[0])?).to_uppercase();
    ret_str(vm, &s)
}
fn str_lower(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = String::from_utf16_lossy(&units(vm, a[0])?).to_lowercase();
    ret_str(vm, &s)
}
fn str_value_of_obj(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = vm.display(a[0])?;
    ret_str(vm, &s)
}
fn str_value_of_int(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &(a[0] as i32).to_string())
}
fn str_value_of_long(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &(w64(a, 0) as i64).to_string())
}
fn str_value_of_bool(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &(a[0] & 1 != 0).to_string())
}
fn str_value_of_char(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_units(vm, vec![a[0] as u16])
}
fn str_value_of_chars(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = char_array(vm, a[0])?;
    ret_units(vm, u)
}

// ----- String.format -------------------------------------------------------------------------
//
// The editor's word-count text is String.format(Locale.getDefault(), "%d\n%d", words, length), so
// the two overloads the app invokes have to resolve. This implements %d, %s, %c, %% and %n with a
// width, a '-' or '0' flag, and a precision for %s, and throws for anything else rather than
// printing something the format string did not ask for (docs/DECISIONS.md entry 58). It is not
// localized: the conversions write ASCII digits whatever the Locale says, where a device in an
// Arabic locale writes Arabic-Indic digits for %d.

fn format_unsupported(what: &str) -> VmError {
    java(
        "Ljava/lang/UnsupportedOperationException;",
        Some(&format!(
            "String.format: {what} is not implemented in AnyAndroid"
        )),
    )
}

fn format_next(refs: &[u32], next: &mut usize) -> Result<u32, VmError> {
    match refs.get(*next) {
        Some(&a) => {
            *next += 1;
            Ok(a)
        }
        None => Err(format_unsupported("fewer arguments than conversions")),
    }
}

/// Width and flags: a right-aligned field of spaces, left-aligned with '-', and zeros after the sign
/// with '0', as java.util.Formatter documents them.
fn format_pad(out: &mut String, s: &str, width: Option<usize>, zero: bool, left: bool) {
    let w = width.unwrap_or(0);
    let len = s.chars().count();
    if len >= w {
        out.push_str(s);
        return;
    }
    let fill = w - len;
    if left {
        out.push_str(s);
        for _ in 0..fill {
            out.push(' ');
        }
    } else if zero {
        let (sign, rest) = match s.chars().next() {
            Some(c) if c == '-' || c == '+' => (Some(c), &s[c.len_utf8()..]),
            _ => (None, s),
        };
        if let Some(c) = sign {
            out.push(c);
        }
        for _ in 0..fill {
            out.push('0');
        }
        out.push_str(rest);
    } else {
        for _ in 0..fill {
            out.push(' ');
        }
        out.push_str(s);
    }
}

fn str_format_impl(vm: &mut Vm, fmt: u32, args: u32) -> Result<String, VmError> {
    let u = units(vm, fmt)?;
    let refs: Vec<u32> = match vm.heap.get(args)? {
        Obj::Array { data, .. } => data.clone(),
        _ => {
            return Err(format_unsupported(
                "an argument list that is not an Object[]",
            ))
        }
    };
    let mut out = String::new();
    let mut next = 0usize;
    let mut i = 0usize;
    while i < u.len() {
        let c = u[i];
        i += 1;
        if c != b'%' as u16 {
            out.push_str(&String::from_utf16_lossy(&[c]));
            continue;
        }
        let (mut left, mut zero) = (false, false);
        while i < u.len() {
            let f = u[i] as u8 as char;
            match f {
                '-' => left = true,
                '0' => zero = true,
                '#' | '+' | ' ' | ',' | '(' => {
                    return Err(format_unsupported(&format!("the flag '{f}'")));
                }
                _ => break,
            }
            i += 1;
        }
        let mut width = 0usize;
        let mut has_width = false;
        while i < u.len() && u[i] < 128 && (u[i] as u8).is_ascii_digit() {
            width = width * 10 + (u[i] as usize - b'0' as usize);
            has_width = true;
            i += 1;
        }
        let mut precision = None;
        if i < u.len() && u[i] == b'.' as u16 {
            i += 1;
            let mut p = 0usize;
            while i < u.len() && u[i] < 128 && (u[i] as u8).is_ascii_digit() {
                p = p * 10 + (u[i] as usize - b'0' as usize);
                i += 1;
            }
            precision = Some(p);
        }
        if i >= u.len() {
            return Err(format_unsupported(
                "a format string that ends inside a conversion",
            ));
        }
        let conv = u[i] as u8 as char;
        i += 1;
        let width = if has_width { Some(width) } else { None };
        match conv {
            '%' => out.push('%'),
            'n' => out.push('\n'),
            'd' => {
                let a = format_next(&refs, &mut next)?;
                if a == 0 {
                    return Err(format_unsupported("%d on null"));
                }
                let class = vm.class_name(a)?;
                if !matches!(
                    class.as_str(),
                    "Ljava/lang/Integer;"
                        | "Ljava/lang/Short;"
                        | "Ljava/lang/Byte;"
                        | "Ljava/lang/Long;"
                ) {
                    // Java throws IllegalFormatConversionException here; its constructor takes a
                    // conversion character and a Class, and neither exists in this shim.
                    return Err(java(
                        "Ljava/lang/IllegalArgumentException;",
                        Some(&format!("String.format: %d on a {class}")),
                    ));
                }
                let s = vm.display(a)?;
                format_pad(&mut out, &s, width, zero, left);
            }
            's' => {
                let a = format_next(&refs, &mut next)?;
                let mut s = vm.display(a)?;
                if let Some(p) = precision {
                    s = s.chars().take(p).collect();
                }
                format_pad(&mut out, &s, width, zero, left);
            }
            'c' => {
                let a = format_next(&refs, &mut next)?;
                if a == 0 {
                    return Err(format_unsupported("%c on null"));
                }
                let class = vm.class_name(a)?;
                if class != "Ljava/lang/Character;" {
                    return Err(java(
                        "Ljava/lang/IllegalArgumentException;",
                        Some(&format!("String.format: %c on a {class}")),
                    ));
                }
                let v = match vm.heap.get(a)? {
                    Obj::Boxed { v, .. } => *v,
                    _ => return Err(format_unsupported("%c on a value that is not boxed")),
                };
                let s = String::from_utf16_lossy(&[v as u16]);
                format_pad(&mut out, &s, width, zero, left);
            }
            other => return Err(format_unsupported(&format!("the conversion '%{other}'"))),
        }
    }
    Ok(out)
}

fn str_format(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = str_format_impl(vm, a[0], a[1])?;
    ret_str(vm, &s)
}

fn str_format_locale(vm: &mut Vm, a: &[u32]) -> Ret {
    // a[0] is the Locale; see the note above on what it does not change.
    let s = str_format_impl(vm, a[1], a[2])?;
    ret_str(vm, &s)
}

// ----- StringBuilder -------------------------------------------------------------------------

fn sb_with(vm: &mut Vm, recv: u32, add: Vec<u16>) -> Ret {
    match vm.heap.get_mut(recv)? {
        Obj::Builder(b) => b.extend(add),
        _ => return Err(VmError::BadCode("not a StringBuilder".into())),
    }
    Ok(Some(recv as u64))
}
fn sb_init_str(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[1])?;
    *vm.heap.get_mut(a[0])? = Obj::Builder(u);
    Ok(None)
}
fn sb_append_obj(vm: &mut Vm, a: &[u32]) -> Ret {
    let add = units_or_null(vm, a[1])?;
    sb_with(vm, a[0], add)
}
fn sb_append_int(vm: &mut Vm, a: &[u32]) -> Ret {
    sb_with(vm, a[0], (a[1] as i32).to_string().encode_utf16().collect())
}
fn sb_append_long(vm: &mut Vm, a: &[u32]) -> Ret {
    sb_with(
        vm,
        a[0],
        (w64(a, 1) as i64).to_string().encode_utf16().collect(),
    )
}
fn sb_append_bool(vm: &mut Vm, a: &[u32]) -> Ret {
    sb_with(
        vm,
        a[0],
        (a[1] & 1 != 0).to_string().encode_utf16().collect(),
    )
}
fn sb_append_char(vm: &mut Vm, a: &[u32]) -> Ret {
    sb_with(vm, a[0], vec![a[1] as u16])
}
fn sb_append_chars(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = char_array(vm, a[1])?;
    sb_with(vm, a[0], u)
}
fn sb_to_string(vm: &mut Vm, a: &[u32]) -> Ret {
    let u = units(vm, a[0])?;
    ret_units(vm, u)
}
fn sb_length(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(units(vm, a[0])?.len() as u64))
}
fn sb_reverse(vm: &mut Vm, a: &[u32]) -> Ret {
    match vm.heap.get_mut(a[0])? {
        Obj::Builder(b) => {
            // Java reverses by code point, keeping surrogate pairs in order.
            let s = String::from_utf16_lossy(b);
            *b = s.chars().rev().collect::<String>().encode_utf16().collect();
        }
        _ => return Err(VmError::BadCode("not a StringBuilder".into())),
    }
    Ok(Some(a[0] as u64))
}
fn sb_set_length(vm: &mut Vm, a: &[u32]) -> Ret {
    match vm.heap.get_mut(a[0])? {
        Obj::Builder(b) => {
            if (a[1] as i32) < 0 {
                return Err(java(SIOOBE, Some(&format!("length {}", a[1] as i32))));
            }
            b.resize(a[1] as usize, 0)
        }
        _ => return Err(VmError::BadCode("not a StringBuilder".into())),
    }
    Ok(None)
}
fn sb_set_char_at(vm: &mut Vm, a: &[u32]) -> Ret {
    match vm.heap.get_mut(a[0])? {
        Obj::Builder(b) => match b.get_mut(a[1] as usize) {
            Some(c) => *c = a[2] as u16,
            None => return Err(java(SIOOBE, Some(&format!("index {}", a[1] as i32)))),
        },
        _ => return Err(VmError::BadCode("not a StringBuilder".into())),
    }
    Ok(None)
}

// ----- arrays and classes used by the Java library --------------------------------------------

fn array_copy_range(vm: &mut Vm, src: u32, from: i32, to: i32) -> Ret {
    if src == 0 {
        return Err(VmError::NullPointer);
    }
    if from > to {
        return Err(java(
            "Ljava/lang/IllegalArgumentException;",
            Some(&format!("{from} > {to}")),
        ));
    }
    let (desc, data) = match vm.heap.get(src)? {
        Obj::Array { desc, data } => (desc.clone(), data.clone()),
        _ => return Err(VmError::BadCode("not an object array".into())),
    };
    if from < 0 || from as usize > data.len() {
        return Err(java("Ljava/lang/ArrayIndexOutOfBoundsException;", None));
    }
    let n = (to - from) as usize;
    let mut out = vec![0u32; n];
    for (i, o) in out.iter_mut().enumerate() {
        if let Some(x) = data.get(from as usize + i) {
            *o = *x;
        }
    }
    Ok(Some(vm.heap.alloc(Obj::Array { desc, data: out })? as u64))
}
fn arrays_copy_of(vm: &mut Vm, a: &[u32]) -> Ret {
    if (a[1] as i32) < 0 {
        return Err(java(
            "Ljava/lang/NegativeArraySizeException;",
            Some(&(a[1] as i32).to_string()),
        ));
    }
    array_copy_range(vm, a[0], 0, a[1] as i32)
}
fn arrays_copy_of_range(vm: &mut Vm, a: &[u32]) -> Ret {
    array_copy_range(vm, a[0], a[1] as i32, a[2] as i32)
}
/// `Class.getEnumConstants()`: calls the compiler-generated `values()` of an enum class.
fn class_enum_constants(vm: &mut Vm, a: &[u32]) -> Ret {
    let cls = match vm.heap.get(a[0])? {
        Obj::ClassRef(n) => n.clone(),
        _ => return Err(VmError::BadCode("not a Class".into())),
    };
    if !vm.instance_of(&cls, "Ljava/lang/Enum;") {
        return Ok(Some(0));
    }
    let proto = format!("()[{cls}");
    vm.call_static(&cls, "values", &proto, &[])
}
fn res_string(vm: &mut Vm, a: &[u32]) -> Ret {
    let id = a[0] as i32;
    let s = match vm.res.as_ref().and_then(|r| r.string(id)) {
        Some(s) => s,
        None => return Ok(Some(0)),
    };
    ret_str(vm, &s)
}

fn res_style_parent(vm: &mut Vm, a: &[u32]) -> Ret {
    let style = a[0] as i32;
    let p = vm.res.as_ref().map(|r| r.style_parent(style)).unwrap_or(0);
    Ok(Some(p as i64 as u64))
}

fn res_style_type(vm: &mut Vm, a: &[u32]) -> Ret {
    let (style, attr) = (a[0] as i32, a[1] as i32);
    let t = vm
        .res
        .as_ref()
        .map(|r| r.style_value_type(style, attr))
        .unwrap_or(0);
    Ok(Some(t as i64 as u64))
}

fn res_style_data(vm: &mut Vm, a: &[u32]) -> Ret {
    let (style, attr) = (a[0] as i32, a[1] as i32);
    let d = vm
        .res
        .as_ref()
        .map(|r| r.style_value_data(style, attr))
        .unwrap_or(0);
    Ok(Some(d as i64 as u64))
}

fn res_style_string(vm: &mut Vm, a: &[u32]) -> Ret {
    let (style, attr) = (a[0] as i32, a[1] as i32);
    let s = match vm.res.as_ref().and_then(|r| r.style_string(style, attr)) {
        Some(s) => s,
        None => return Ok(Some(0)),
    };
    ret_str(vm, &s)
}

fn res_string_array(vm: &mut Vm, a: &[u32]) -> Ret {
    let id = a[0] as i32;
    let items = match vm.res.as_ref().and_then(|r| r.string_array(id)) {
        Some(v) => v,
        None => return Ok(Some(0)),
    };
    Ok(Some(vm.new_string_array(&items)? as u64))
}

fn res_identifier(vm: &mut Vm, a: &[u32]) -> Ret {
    let name = String::from_utf16_lossy(&units(vm, a[0])?);
    let def_type = String::from_utf16_lossy(&units(vm, a[1])?);
    let def_package = String::from_utf16_lossy(&units(vm, a[2])?);
    let id = vm
        .res
        .as_ref()
        .map(|r| r.identifier(&name, &def_type, &def_package))
        .unwrap_or(-1);
    Ok(Some(id as i64 as u64))
}

fn system_uptime(vm: &mut Vm, _: &[u32]) -> Ret {
    Ok(Some(vm.uptime_ms))
}
fn class_canonical_name(vm: &mut Vm, a: &[u32]) -> Ret {
    let n = match vm.heap.get(a[0])? {
        Obj::ClassRef(n) => crate::vm::java_name(n).replace('$', "."),
        _ => return Err(VmError::BadCode("not a Class".into())),
    };
    ret_str(vm, &n)
}

// ----- boxes ---------------------------------------------------------------------------------

fn boxed(vm: &mut Vm, class: &'static str, v: u64) -> Ret {
    Ok(Some(vm.box_value(class, v)? as u64))
}
fn unbox(vm: &Vm, h: u32) -> Result<u64, VmError> {
    match vm.heap.get(h)? {
        Obj::Boxed { v, .. } => Ok(*v),
        _ => Err(VmError::BadCode("not a boxed value".into())),
    }
}
fn int_value_of(vm: &mut Vm, a: &[u32]) -> Ret {
    boxed(vm, "Ljava/lang/Integer;", a[0] as i32 as i64 as u64)
}
fn short_value_of(vm: &mut Vm, a: &[u32]) -> Ret {
    boxed(vm, "Ljava/lang/Short;", a[0] as i16 as i64 as u64)
}
fn byte_value_of(vm: &mut Vm, a: &[u32]) -> Ret {
    boxed(vm, "Ljava/lang/Byte;", a[0] as i8 as i64 as u64)
}
fn unbox_short(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(unbox(vm, a[0])? as i16 as i32 as u32 as u64))
}
fn unbox_byte(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(unbox(vm, a[0])? as i8 as i32 as u32 as u64))
}
/// `compareTo` of a box against another box of the same class (Comparable.compareTo bridge too).
fn boxed_compare_to(vm: &mut Vm, a: &[u32]) -> Ret {
    if a[1] == 0 {
        return Err(VmError::NullPointer);
    }
    let (ca, cb) = (vm.class_name(a[0])?, vm.class_name(a[1])?);
    if ca != cb {
        return Err(java(
            "Ljava/lang/ClassCastException;",
            Some(&format!(
                "{} cannot be cast to {}",
                crate::vm::java_name(&cb),
                crate::vm::java_name(&ca)
            )),
        ));
    }
    let (x, y) = (unbox(vm, a[0])?, unbox(vm, a[1])?);
    let o = (x as i64).cmp(&(y as i64));
    Ok(Some(o as i32 as u32 as u64))
}
fn long_value_of(vm: &mut Vm, a: &[u32]) -> Ret {
    boxed(vm, "Ljava/lang/Long;", w64(a, 0))
}
fn bool_value_of(vm: &mut Vm, a: &[u32]) -> Ret {
    boxed(vm, "Ljava/lang/Boolean;", (a[0] & 1) as u64)
}
fn char_value_of(vm: &mut Vm, a: &[u32]) -> Ret {
    boxed(vm, "Ljava/lang/Character;", a[0] as u16 as u64)
}
fn unbox32(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(unbox(vm, a[0])? as u32 as u64))
}
fn unbox64(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(unbox(vm, a[0])?))
}
fn boxed_equals(vm: &mut Vm, a: &[u32]) -> Ret {
    if a[1] == 0 {
        return Ok(Some(0));
    }
    let same_class = vm.class_name(a[0])? == vm.class_name(a[1])?;
    Ok(Some(
        (same_class && unbox(vm, a[0])? == unbox(vm, a[1])?) as u64,
    ))
}
fn boxed_hash(vm: &mut Vm, a: &[u32]) -> Ret {
    let v = unbox(vm, a[0])?;
    let c = vm.class_name(a[0])?;
    Ok(Some(match c.as_str() {
        "Ljava/lang/Long;" => (v ^ (v >> 32)) as u32 as u64,
        "Ljava/lang/Boolean;" => {
            if v != 0 {
                1231
            } else {
                1237
            }
        }
        _ => v as u32 as u64,
    }))
}
fn int_to_string_static(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &(a[0] as i32).to_string())
}
fn long_to_string_static(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &(w64(a, 0) as i64).to_string())
}
fn int_to_hex(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &format!("{:x}", a[0]))
}
fn int_to_binary(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &format!("{:b}", a[0]))
}
fn int_compare(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((a[0] as i32).cmp(&(a[1] as i32)) as i32 as u32 as u64))
}
fn long_compare(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(
        (w64(a, 0) as i64).cmp(&(w64(a, 2) as i64)) as i32 as u32 as u64,
    ))
}
fn int_bit_count(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(a[0].count_ones() as u64))
}
fn parse_text(vm: &Vm, h: u32) -> Result<String, VmError> {
    if h == 0 {
        return Err(java(NFE, Some("Cannot parse null string: null")));
    }
    Ok(String::from_utf16_lossy(&units(vm, h)?))
}
fn parse_int(vm: &mut Vm, a: &[u32]) -> Ret {
    let t = parse_text(vm, a[0])?;
    let body = t.strip_prefix(['+', '-']).unwrap_or(&t);
    match t.parse::<i32>() {
        Ok(v) if !body.is_empty() && body.chars().all(|c| c.is_ascii_digit()) => {
            Ok(Some(v as u32 as u64))
        }
        _ => Err(java(NFE, Some(&format!("For input string: \"{t}\"")))),
    }
}
fn parse_long(vm: &mut Vm, a: &[u32]) -> Ret {
    let t = parse_text(vm, a[0])?;
    let body = t.strip_prefix(['+', '-']).unwrap_or(&t);
    match t.parse::<i64>() {
        Ok(v) if !body.is_empty() && body.chars().all(|c| c.is_ascii_digit()) => Ok(Some(v as u64)),
        _ => Err(java(NFE, Some(&format!("For input string: \"{t}\"")))),
    }
}

// ----- float / double text, getBytes, clone --------------------------------------------------

/// Java's `Double.toString` layout applied to the shortest round-trip digits.
fn java_float_text(digits_exp: &str, neg: bool) -> String {
    // digits_exp is Rust `{:e}` output without sign: "d.ddde-5" or "de3"
    let (mant, exp) = digits_exp.split_once('e').unwrap_or((digits_exp, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let sign = if neg { "-" } else { "" };
    if (-3..7).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            let mut d = digits.clone();
            while d.len() < int_len {
                d.push('0');
            }
            let (i, f) = d.split_at(int_len);
            format!("{sign}{i}.{}", if f.is_empty() { "0" } else { f })
        } else {
            format!("{sign}0.{}{digits}", "0".repeat((-exp - 1) as usize))
        }
    } else {
        let (first, rest) = digits.split_at(1);
        format!(
            "{sign}{first}.{}E{exp}",
            if rest.is_empty() { "0" } else { rest }
        )
    }
}
pub fn double_text(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0" } else { "0.0" }.into();
    }
    java_float_text(&format!("{:e}", x.abs()), x < 0.0)
}
pub fn float_text(x: f32) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0" } else { "0.0" }.into();
    }
    java_float_text(&format!("{:e}", x.abs()), x < 0.0)
}
fn println_double(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(
        vm,
        a[0],
        &format!("{}\n", double_text(f64::from_bits(w64(a, 1)))),
    )?;
    Ok(None)
}
fn print_double(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &double_text(f64::from_bits(w64(a, 1))))?;
    Ok(None)
}
fn println_float(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &format!("{}\n", float_text(f32::from_bits(a[1]))))?;
    Ok(None)
}
fn print_float(vm: &mut Vm, a: &[u32]) -> Ret {
    write_out(vm, a[0], &float_text(f32::from_bits(a[1])))?;
    Ok(None)
}
fn sb_append_double(vm: &mut Vm, a: &[u32]) -> Ret {
    sb_with(
        vm,
        a[0],
        double_text(f64::from_bits(w64(a, 1)))
            .encode_utf16()
            .collect(),
    )
}
fn sb_append_float(vm: &mut Vm, a: &[u32]) -> Ret {
    sb_with(
        vm,
        a[0],
        float_text(f32::from_bits(a[1])).encode_utf16().collect(),
    )
}
fn str_value_of_double(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &double_text(f64::from_bits(w64(a, 0))))
}
fn str_value_of_float(vm: &mut Vm, a: &[u32]) -> Ret {
    ret_str(vm, &float_text(f32::from_bits(a[0])))
}
fn str_get_bytes(vm: &mut Vm, a: &[u32]) -> Ret {
    let s = String::from_utf16_lossy(&units(vm, a[0])?);
    let data: Vec<u32> = s.bytes().map(|b| b as i8 as i32 as u32 & 0xff).collect();
    Ok(Some(vm.heap.alloc(Obj::Array {
        desc: "[B".into(),
        data,
    })? as u64))
}
fn obj_clone(vm: &mut Vm, a: &[u32]) -> Ret {
    let o = match vm.heap.get(a[0])? {
        o @ (Obj::Array { .. } | Obj::WideArray { .. }) => o.clone(),
        _ => return Err(java("Ljava/lang/CloneNotSupportedException;", None)),
    };
    Ok(Some(vm.heap.alloc(o)? as u64))
}

fn require_non_null(_: &mut Vm, a: &[u32]) -> Ret {
    if a[0] == 0 {
        return Err(VmError::NullPointer);
    }
    Ok(Some(a[0] as u64))
}
fn require_non_null_msg(vm: &mut Vm, a: &[u32]) -> Ret {
    if a[0] == 0 {
        let m = if a[1] == 0 {
            None
        } else {
            Some(vm.display(a[1])?)
        };
        return Err(java("Ljava/lang/NullPointerException;", m.as_deref()));
    }
    Ok(Some(a[0] as u64))
}

// ----- Character -----------------------------------------------------------------------------

fn c_is_digit(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(ch(a[0]).is_some_and(|c| c.is_ascii_digit()) as u64))
}
fn c_is_letter(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(ch(a[0]).is_some_and(char::is_alphabetic) as u64))
}
fn c_is_letter_or_digit(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(ch(a[0]).is_some_and(char::is_alphanumeric) as u64))
}
fn c_is_upper(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(ch(a[0]).is_some_and(char::is_uppercase) as u64))
}
fn c_is_lower(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(ch(a[0]).is_some_and(char::is_lowercase) as u64))
}
fn c_is_space(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(ch(a[0]).is_some_and(char::is_whitespace) as u64))
}
fn c_to_upper(_: &mut Vm, a: &[u32]) -> Ret {
    let c = ch(a[0])
        .map(|c| c.to_uppercase().collect::<Vec<_>>())
        .unwrap_or_default();
    Ok(Some(if c.len() == 1 {
        c[0] as u32 as u64
    } else {
        a[0] as u64
    }))
}
fn c_to_lower(_: &mut Vm, a: &[u32]) -> Ret {
    let c = ch(a[0])
        .map(|c| c.to_lowercase().collect::<Vec<_>>())
        .unwrap_or_default();
    Ok(Some(if c.len() == 1 {
        c[0] as u32 as u64
    } else {
        a[0] as u64
    }))
}

// ----- Math, System --------------------------------------------------------------------------

fn math_abs_int(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((a[0] as i32).wrapping_abs() as u32 as u64))
}
fn math_abs_long(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((w64(a, 0) as i64).wrapping_abs() as u64))
}
fn math_max_int(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((a[0] as i32).max(a[1] as i32) as u32 as u64))
}
fn math_min_int(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((a[0] as i32).min(a[1] as i32) as u32 as u64))
}
fn math_max_long(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((w64(a, 0) as i64).max(w64(a, 2) as i64) as u64))
}
fn math_min_long(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some((w64(a, 0) as i64).min(w64(a, 2) as i64) as u64))
}
fn math_sqrt(_: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(f64::from_bits(w64(a, 0)).sqrt().to_bits()))
}
fn math_floor_mod(_: &mut Vm, a: &[u32]) -> Ret {
    let (x, y) = (a[0] as i32, a[1] as i32);
    if y == 0 {
        return Err(VmError::DivideByZero);
    }
    Ok(Some(
        x.wrapping_rem(y).wrapping_add(y).wrapping_rem(y) as u32 as u64,
    ))
}
fn math_floor_div(_: &mut Vm, a: &[u32]) -> Ret {
    let (x, y) = (a[0] as i32, a[1] as i32);
    if y == 0 {
        return Err(VmError::DivideByZero);
    }
    let q = x.wrapping_div(y);
    Ok(Some(if (x % y != 0) && ((x < 0) != (y < 0)) {
        q - 1
    } else {
        q
    } as u32 as u64))
}
fn sys_arraycopy(vm: &mut Vm, a: &[u32]) -> Ret {
    let (src, sp, dst, dp, n) = (a[0], a[1] as i32, a[2], a[3] as i32, a[4] as i32);
    let oob = |what: &str| {
        java(
            "Ljava/lang/ArrayIndexOutOfBoundsException;",
            Some(&format!("arraycopy: {what}")),
        )
    };
    if sp < 0 || dp < 0 || n < 0 {
        return Err(oob("negative position or length"));
    }
    let (sp, dp, n) = (sp as usize, dp as usize, n as usize);
    let narrow: Option<Vec<u32>> = match vm.heap.get(src)? {
        Obj::Array { data, .. } => {
            if sp + n > data.len() {
                return Err(oob("last source index out of bounds"));
            }
            Some(data[sp..sp + n].to_vec())
        }
        _ => None,
    };
    if let Some(chunk) = narrow {
        match vm.heap.get_mut(dst)? {
            Obj::Array { data, .. } => {
                if dp + n > data.len() {
                    return Err(oob("last destination index out of bounds"));
                }
                data[dp..dp + n].copy_from_slice(&chunk);
                return Ok(None);
            }
            _ => {
                return Err(java(
                    "Ljava/lang/ArrayStoreException;",
                    Some("arraycopy: type mismatch"),
                ))
            }
        }
    }
    let wide: Vec<u64> = match vm.heap.get(src)? {
        Obj::WideArray { data, .. } => {
            if sp + n > data.len() {
                return Err(oob("last source index out of bounds"));
            }
            data[sp..sp + n].to_vec()
        }
        _ => {
            return Err(java(
                "Ljava/lang/ArrayStoreException;",
                Some("source is not an array"),
            ))
        }
    };
    match vm.heap.get_mut(dst)? {
        Obj::WideArray { data, .. } => {
            if dp + n > data.len() {
                return Err(oob("last destination index out of bounds"));
            }
            data[dp..dp + n].copy_from_slice(&wide);
            Ok(None)
        }
        _ => Err(java(
            "Ljava/lang/ArrayStoreException;",
            Some("arraycopy: type mismatch"),
        )),
    }
}
fn sys_millis(_: &mut Vm, _: &[u32]) -> Ret {
    Ok(Some(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    ))
}
fn sys_nanos(_: &mut Vm, _: &[u32]) -> Ret {
    Ok(Some(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0),
    ))
}

pub fn register(vm: &mut Vm) {
    const SB: &str = "Ljava/lang/StringBuilder;";
    crate::ui::register(vm);
    crate::files::register(vm);
    let t: &[(&str, crate::NativeFn)] = &[
        ("Ljava/lang/Object;-><init>()V", noop),
        ("Ljava/lang/Object;->hashCode()I", obj_hash),
        ("Ljava/lang/Object;->equals(Ljava/lang/Object;)Z", obj_equals),
        ("Ljava/lang/Object;->toString()Ljava/lang/String;", obj_to_string),
        ("Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;", require_non_null),
        ("Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;", require_non_null_msg),
        ("Ljava/lang/Object;->clone()Ljava/lang/Object;", obj_clone),
        ("Ljava/lang/String;->getBytes()[B", str_get_bytes),
        ("Ljava/io/PrintStream;->println(D)V", println_double),
        ("Ljava/io/PrintStream;->print(D)V", print_double),
        ("Ljava/io/PrintStream;->println(F)V", println_float),
        ("Ljava/io/PrintStream;->print(F)V", print_float),
        ("Ljava/lang/String;->valueOf(D)Ljava/lang/String;", str_value_of_double),
        ("Ljava/lang/String;->valueOf(F)Ljava/lang/String;", str_value_of_float),
        ("Ljava/lang/Object;->getClass()Ljava/lang/Class;", obj_get_class),
        ("Ljava/lang/System;->identityHashCode(Ljava/lang/Object;)I", obj_hash),
        ("Ljava/lang/Class;->getName()Ljava/lang/String;", class_get_name),
        ("Ljava/lang/Class;->getSimpleName()Ljava/lang/String;", class_get_simple_name),
        ("Landroid/os/SystemClock;->uptimeMillis()J", system_uptime),
        ("Landroid/content/res/Resources;->hostString(I)Ljava/lang/String;", res_string),
        (
            "Landroid/content/res/Resources;->hostStyleParent(I)I",
            res_style_parent,
        ),
        (
            "Landroid/content/res/Resources;->hostStyleType(II)I",
            res_style_type,
        ),
        (
            "Landroid/content/res/Resources;->hostStyleData(II)I",
            res_style_data,
        ),
        (
            "Landroid/content/res/Resources;->hostStyleString(II)Ljava/lang/String;",
            res_style_string,
        ),
        (
            "Landroid/content/res/Resources;->hostStringArray(I)[Ljava/lang/String;",
            res_string_array,
        ),
        (
            "Landroid/content/res/Resources;->hostIdentifier(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
            res_identifier,
        ),
        ("Ljava/lang/Class;->getCanonicalName()Ljava/lang/String;", class_canonical_name),
        ("Ljava/lang/Class;->getEnumConstants()[Ljava/lang/Object;", class_enum_constants),
        ("Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;", arrays_copy_of),
        ("Ljava/util/Arrays;->copyOfRange([Ljava/lang/Object;II)[Ljava/lang/Object;", arrays_copy_of_range),
        ("Ljava/io/PrintStream;->println(Ljava/lang/String;)V", println_obj),
        ("Ljava/io/PrintStream;->println(Ljava/lang/Object;)V", println_obj),
        ("Ljava/io/PrintStream;->println(I)V", println_int),
        ("Ljava/io/PrintStream;->println(J)V", println_long),
        ("Ljava/io/PrintStream;->println(Z)V", println_bool),
        ("Ljava/io/PrintStream;->println(C)V", println_char),
        ("Ljava/io/PrintStream;->println()V", println_empty),
        ("Ljava/io/PrintStream;->print(Ljava/lang/String;)V", print_obj),
        ("Ljava/io/PrintStream;->print(Ljava/lang/Object;)V", print_obj),
        ("Ljava/io/PrintStream;->print(I)V", print_int),
        ("Ljava/io/PrintStream;->print(J)V", print_long),
        ("Ljava/io/PrintStream;->print(Z)V", print_bool),
        ("Ljava/io/PrintStream;->print(C)V", print_char),
        ("Ljava/io/PrintStream;->flush()V", noop),
        ("Ljava/lang/String;-><init>()V", str_init_empty),
        ("Ljava/lang/String;-><init>(Ljava/lang/String;)V", str_init_str),
        ("Ljava/lang/String;-><init>([C)V", str_init_chars),
        ("Ljava/lang/String;->length()I", str_length),
        ("Ljava/lang/String;->isEmpty()Z", str_is_empty),
        ("Ljava/lang/String;->charAt(I)C", str_char_at),
        ("Ljava/lang/String;->equals(Ljava/lang/Object;)Z", str_equals),
        ("Ljava/lang/String;->equalsIgnoreCase(Ljava/lang/String;)Z", str_equals_ignore_case),
        ("Ljava/lang/String;->hashCode()I", str_hash),
        ("Ljava/lang/String;->substring(I)Ljava/lang/String;", str_substring_from),
        ("Ljava/lang/String;->substring(II)Ljava/lang/String;", str_substring),
        ("Ljava/lang/String;->indexOf(I)I", str_index_of_char),
        ("Ljava/lang/String;->lastIndexOf(I)I", str_last_index_of_char),
        ("Ljava/lang/String;->indexOf(Ljava/lang/String;)I", str_index_of_str),
        ("Ljava/lang/String;->contains(Ljava/lang/CharSequence;)Z", str_contains),
        ("Ljava/lang/String;->startsWith(Ljava/lang/String;)Z", str_starts_with),
        ("Ljava/lang/String;->endsWith(Ljava/lang/String;)Z", str_ends_with),
        ("Ljava/lang/String;->compareTo(Ljava/lang/String;)I", str_compare_to),
        ("Ljava/lang/String;->compareTo(Ljava/lang/Object;)I", str_compare_to),
        ("Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;", str_concat),
        ("Ljava/lang/String;->toCharArray()[C", str_to_char_array),
        ("Ljava/lang/String;->toString()Ljava/lang/String;", str_to_string),
        ("Ljava/lang/String;->trim()Ljava/lang/String;", str_trim),
        ("Ljava/lang/String;->toUpperCase()Ljava/lang/String;", str_upper),
        ("Ljava/lang/String;->toLowerCase()Ljava/lang/String;", str_lower),
        ("Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;", str_value_of_obj),
        ("Ljava/lang/String;->valueOf(I)Ljava/lang/String;", str_value_of_int),
        ("Ljava/lang/String;->valueOf(J)Ljava/lang/String;", str_value_of_long),
        ("Ljava/lang/String;->valueOf(Z)Ljava/lang/String;", str_value_of_bool),
        ("Ljava/lang/String;->valueOf(C)Ljava/lang/String;", str_value_of_char),
        ("Ljava/lang/String;->valueOf([C)Ljava/lang/String;", str_value_of_chars),
        ("Ljava/lang/String;->format(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;", str_format),
        ("Ljava/lang/String;->format(Ljava/util/Locale;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;", str_format_locale),
        ("Ljava/lang/StringBuilder;-><init>()V", noop),
        ("Ljava/lang/StringBuilder;-><init>(I)V", noop),
        ("Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V", sb_init_str),
        ("Ljava/lang/StringBuilder;->toString()Ljava/lang/String;", sb_to_string),
        ("Ljava/lang/StringBuilder;->length()I", sb_length),
        ("Ljava/lang/StringBuilder;->charAt(I)C", str_char_at),
        ("Ljava/lang/StringBuilder;->reverse()Ljava/lang/StringBuilder;", sb_reverse),
        ("Ljava/lang/StringBuilder;->setLength(I)V", sb_set_length),
        ("Ljava/lang/StringBuilder;->setCharAt(IC)V", sb_set_char_at),
        ("Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;", int_value_of),
        ("Ljava/lang/Integer;->intValue()I", unbox32),
        ("Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I", parse_int),
        ("Ljava/lang/Integer;->toString(I)Ljava/lang/String;", int_to_string_static),
        ("Ljava/lang/Integer;->toHexString(I)Ljava/lang/String;", int_to_hex),
        ("Ljava/lang/Integer;->toBinaryString(I)Ljava/lang/String;", int_to_binary),
        ("Ljava/lang/Integer;->compare(II)I", int_compare),
        ("Ljava/lang/Integer;->bitCount(I)I", int_bit_count),
        ("Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;", long_value_of),
        ("Ljava/lang/Long;->longValue()J", unbox64),
        ("Ljava/lang/Long;->parseLong(Ljava/lang/String;)J", parse_long),
        ("Ljava/lang/Long;->toString(J)Ljava/lang/String;", long_to_string_static),
        ("Ljava/lang/Long;->compare(JJ)I", long_compare),
        ("Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;", bool_value_of),
        ("Ljava/lang/Boolean;->booleanValue()Z", unbox32),
        ("Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;", char_value_of),
        ("Ljava/lang/Character;->charValue()C", unbox32),
        ("Ljava/lang/Short;->valueOf(S)Ljava/lang/Short;", short_value_of),
        ("Ljava/lang/Short;->shortValue()S", unbox_short),
        ("Ljava/lang/Short;->intValue()I", unbox_short),
        ("Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;", byte_value_of),
        ("Ljava/lang/Byte;->byteValue()B", unbox_byte),
        ("Ljava/lang/Byte;->intValue()I", unbox_byte),
        ("Ljava/lang/Integer;->compareTo(Ljava/lang/Object;)I", boxed_compare_to),
        ("Ljava/lang/Integer;->compareTo(Ljava/lang/Integer;)I", boxed_compare_to),
        ("Ljava/lang/Long;->compareTo(Ljava/lang/Object;)I", boxed_compare_to),
        ("Ljava/lang/Long;->compareTo(Ljava/lang/Long;)I", boxed_compare_to),
        ("Ljava/lang/Short;->compareTo(Ljava/lang/Object;)I", boxed_compare_to),
        ("Ljava/lang/Byte;->compareTo(Ljava/lang/Object;)I", boxed_compare_to),
        ("Ljava/lang/Character;->compareTo(Ljava/lang/Object;)I", boxed_compare_to),
        ("Ljava/lang/Character;->compareTo(Ljava/lang/Character;)I", boxed_compare_to),
        ("Ljava/lang/Short;->equals(Ljava/lang/Object;)Z", boxed_equals),
        ("Ljava/lang/Byte;->equals(Ljava/lang/Object;)Z", boxed_equals),
        ("Ljava/lang/Short;->hashCode()I", boxed_hash),
        ("Ljava/lang/Byte;->hashCode()I", boxed_hash),
        ("Ljava/lang/Integer;->equals(Ljava/lang/Object;)Z", boxed_equals),
        ("Ljava/lang/Long;->equals(Ljava/lang/Object;)Z", boxed_equals),
        ("Ljava/lang/Boolean;->equals(Ljava/lang/Object;)Z", boxed_equals),
        ("Ljava/lang/Character;->equals(Ljava/lang/Object;)Z", boxed_equals),
        ("Ljava/lang/Integer;->hashCode()I", boxed_hash),
        ("Ljava/lang/Long;->hashCode()I", boxed_hash),
        ("Ljava/lang/Boolean;->hashCode()I", boxed_hash),
        ("Ljava/lang/Character;->hashCode()I", boxed_hash),
        ("Ljava/lang/Character;->isDigit(C)Z", c_is_digit),
        ("Ljava/lang/Character;->isLetter(C)Z", c_is_letter),
        ("Ljava/lang/Character;->isLetterOrDigit(C)Z", c_is_letter_or_digit),
        ("Ljava/lang/Character;->isUpperCase(C)Z", c_is_upper),
        ("Ljava/lang/Character;->isLowerCase(C)Z", c_is_lower),
        ("Ljava/lang/Character;->isWhitespace(C)Z", c_is_space),
        ("Ljava/lang/Character;->toUpperCase(C)C", c_to_upper),
        ("Ljava/lang/Character;->toLowerCase(C)C", c_to_lower),
        ("Ljava/lang/Math;->abs(I)I", math_abs_int),
        ("Ljava/lang/Math;->abs(J)J", math_abs_long),
        ("Ljava/lang/Math;->max(II)I", math_max_int),
        ("Ljava/lang/Math;->min(II)I", math_min_int),
        ("Ljava/lang/Math;->max(JJ)J", math_max_long),
        ("Ljava/lang/Math;->min(JJ)J", math_min_long),
        ("Ljava/lang/Math;->sqrt(D)D", math_sqrt),
        ("Ljava/lang/Math;->floorMod(II)I", math_floor_mod),
        ("Ljava/lang/Math;->floorDiv(II)I", math_floor_div),
        (
            "Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V",
            sys_arraycopy,
        ),
        ("Ljava/lang/System;->currentTimeMillis()J", sys_millis),
        ("Ljava/lang/System;->nanoTime()J", sys_nanos),
    ];
    for (k, f) in t {
        vm.register_native(k, *f);
    }
    // StringBuilder.append overloads share one implementation per argument kind.
    let appends: &[(&str, crate::NativeFn)] = &[
        ("Ljava/lang/String;", sb_append_obj),
        ("Ljava/lang/Object;", sb_append_obj),
        ("Ljava/lang/CharSequence;", sb_append_obj),
        ("I", sb_append_int),
        ("J", sb_append_long),
        ("Z", sb_append_bool),
        ("C", sb_append_char),
        ("D", sb_append_double),
        ("F", sb_append_float),
        ("[C", sb_append_chars),
    ];
    for (arg, f) in appends {
        vm.register_native(&format!("{SB}->append({arg}){SB}"), *f);
    }
}
