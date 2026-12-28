//! Built-in native methods: a small java.lang / java.io subset, looked up by full signature.
//! The VM checks the argument word count against the method's proto before calling these, so
//! indexing `a[..]` by the signature's arity is safe.

use crate::{heap::Obj, java, java_name, Vm, VmError};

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

/// A logger's call: it answers zero and writes nothing. Every application logs, and none of them branches on the value.
fn log_noop(_vm: &mut Vm, _args: &[u32]) -> Result<Option<u64>, crate::VmError> {
    Ok(Some(0))
}

/// `isLoggable` answers false, which is the platform's own way of saying a tag is below the level being kept: it is a
/// statement about what would be written, and nothing is written here (docs/DECISIONS.md entry 839).
fn log_not_loggable(_vm: &mut Vm, _args: &[u32]) -> Result<Option<u64>, crate::VmError> {
    Ok(Some(0))
}

pub fn register(vm: &mut Vm) {
    const SB: &str = "Ljava/lang/StringBuilder;";
    crate::ui::register(vm);
    crate::files::register(vm);
    let t: &[(&str, crate::NativeFn)] = &[
        // The logging surface, which every real application calls before it does anything else. A logger's return value is
        // not something an application branches on, so answering 0 and writing nothing is a defensible answer rather than a
        // fiction: what it must not do is answer for a class nothing registered, which is why the fallback in the call path
        // refuses by name (docs/DECISIONS.md entry 839).
        ("Landroid/util/Log;->v(Ljava/lang/String;Ljava/lang/String;)I", log_noop),
        ("Landroid/util/Log;->d(Ljava/lang/String;Ljava/lang/String;)I", log_noop),
        ("Landroid/util/Log;->i(Ljava/lang/String;Ljava/lang/String;)I", log_noop),
        ("Landroid/util/Log;->w(Ljava/lang/String;Ljava/lang/String;)I", log_noop),
        ("Landroid/util/Log;->e(Ljava/lang/String;Ljava/lang/String;)I", log_noop),
        ("Landroid/util/Log;->v(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)I", log_noop),
        ("Landroid/util/Log;->d(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)I", log_noop),
        ("Landroid/util/Log;->i(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)I", log_noop),
        ("Landroid/util/Log;->w(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)I", log_noop),
        ("Landroid/util/Log;->e(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)I", log_noop),
        ("Landroid/util/Log;->println(ILjava/lang/String;Ljava/lang/String;)I", log_noop),
        ("Landroid/util/Log;->isLoggable(Ljava/lang/String;I)Z", log_not_loggable),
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
        ("Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V", sys_load_library),
        ("Ljava/lang/System;->load(Ljava/lang/String;)V", sys_load_library),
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

// ----- loaded native libraries and the `Java_*` entry points they export --------------------------

/// The JNI environment a native method is called with: the native crate's own module.
///
/// It is included by path rather than depended on because `crates/vm` may not depend on
/// `crates/native` - that crate has no dependencies on purpose (docs/DECISIONS.md entry 82) and the
/// workspace's `Cargo.toml` files are outside this change's allowed set. The file is the same file and
/// not a second implementation: `crates/native` compiles it as `anyandroid_native::jnienv`, this crate
/// compiles it here, and the reference table behind both is `crates/native/src/shim/jni.rs` either way.
/// One line of `Cargo.toml` would make this a normal `use`; the report names it.
// The whole surface of that module is exercised by its own tests and by `crates/native`; this crate
// calls a subset of it, and the subset is what the dispatch below uses.
#[allow(dead_code)]
#[path = "../../native/src/jnienv.rs"]
pub(crate) mod jnienv;

/// The class of the exception a missing library or a missing `Java_*` symbol raises. It is raised
/// through the existing Throwable path, so Java code can catch it (see `Vm::into_throwable`).
pub const UNSATISFIED_LINK: &str = "Ljava/lang/UnsatisfiedLinkError;";

/// Open one library and answer a handle to it, or the loader's own reason.
pub type OpenFn = fn(&str) -> Result<usize, String>;

/// The address of one symbol in a library opened by [`OpenFn`], or `None` when it does not export it.
pub type SymbolFn = fn(usize, &str) -> Option<usize>;

/// Why a native method has no entry point.
#[derive(Debug)]
pub enum Lookup {
    /// The libraries that are loaded export neither form of the name.
    NoSymbol { symbol: String },
}

/// One library this VM has loaded.
pub struct Loaded {
    /// The name it was loaded under, which is the file the loader opened.
    pub name: String,
    handle: usize,
}

/// The libraries this VM has loaded, and the two host calls that reach into one.
///
/// One table and one policy: a library enters it through [`Libraries::open`] - which is what
/// `System.loadLibrary` and the CLI's `--native-library` call - and a native method reaches it through
/// [`Libraries::lookup`], which mangles the class descriptor, the method name and the signature into
/// the two names the JNI specification gives and asks each loaded library in the order it was loaded.
///
/// The two host calls are function pointers rather than calls into a crate, so a different loader can
/// be installed without touching this table: the default is the host's own dynamic loader, which is
/// what loads a fixture compiled by the host's compiler, and the Android `.so` loader in
/// `crates/native` is the one a real APK needs.
pub struct Libraries {
    loaded: Vec<Loaded>,
    /// The loads that failed, one entry per distinct (requested name, reason), in the order the
    /// application first requested them. A repeated request is not recorded again and does not move an
    /// entry, so two runs of the same application produce comparable messages.
    failures: Vec<(String, String)>,
    /// Every distinct (requested name, reason) pair seen, kept or not, so a repeat is recognised even
    /// after the record above is full: a pair that is not in `failures` but is in here has been counted
    /// already, and repeating it must not change the count.
    seen: std::collections::HashSet<(String, String)>,
    open: OpenFn,
    symbol: SymbolFn,
}

/// How many failed loads a message names before it stops naming them. Whole entries are dropped, never
/// part of an entry, and the number left out is printed in their place.
///
/// The bound is a count of entries, not of characters. A name and a reason come from the loader - a path
/// and the loader's own sentence - so cutting either to fit a character budget would mangle the thing a
/// reader needs, and with a single entry already longer than any such budget there would be nothing left
/// to print. What this bound does guarantee is that the message does not grow with the number of
/// attempts: at most this many entries are rendered, whatever the application does.
const NAMED_FAILURES: usize = 4;

/// How many characters of one loader reason a message carries before it is abbreviated. A reason comes
/// from the loader and can name a whole path and a whole sentence, so one entry could otherwise be
/// arbitrarily long. The library name and the entry itself stay visible; only the reason is cut, and it
/// is marked when it is. The record and the deduplication always use the full reason, so two reasons
/// that differ only past this point stay two distinct entries.
const REASON_CHARS: usize = 120;

/// How many distinct failures are kept at all. The first ones are kept, because the first failure is
/// usually the cause and a later one is usually a consequence; the rest are counted in
/// [`Libraries::failures_left_out`].
const KEPT_FAILURES: usize = 32;

impl Default for Libraries {
    fn default() -> Self {
        Libraries::new()
    }
}

impl Libraries {
    /// A table whose loader is the host's own.
    pub fn new() -> Libraries {
        Libraries::with_loader(host_open, host_symbol)
    }

    /// A table with the loader given. A test uses this to answer a symbol with a function it wrote,
    /// so the table, the mangling and the call are proved without a compiler in the loop.
    pub fn with_loader(open: OpenFn, symbol: SymbolFn) -> Libraries {
        Libraries {
            loaded: Vec::new(),
            failures: Vec::new(),
            seen: std::collections::HashSet::new(),
            open,
            symbol,
        }
    }

    /// The libraries that loaded, oldest first.
    pub fn loaded(&self) -> &[Loaded] {
        &self.loaded
    }

    /// The names of the libraries that loaded, for a message that has to say what was there.
    pub fn names(&self) -> Vec<String> {
        self.loaded.iter().map(|l| l.name.clone()).collect()
    }

    /// The loads that failed, as (requested name, loader's reason).
    pub fn failures(&self) -> &[(String, String)] {
        &self.failures
    }

    /// Open a library. The name is tried as given, then as the platform's file name for it
    /// (`lib<name>.so`, `<name>.dll`), which is what `System.loadLibrary` means by a library name.
    /// Answers the name it loaded under.
    pub fn open(&mut self, requested: &str) -> Result<String, String> {
        let mut reason = String::new();
        for candidate in candidates(requested) {
            match (self.open)(&candidate) {
                Ok(handle) => {
                    self.loaded.push(Loaded {
                        name: candidate.clone(),
                        handle,
                    });
                    return Ok(candidate);
                }
                Err(why) => reason = why,
            }
        }
        self.record_failure(requested, &reason);
        Err(reason)
    }

    /// Record one failed load: a distinct (name, reason) pair once, in the order it was first
    /// requested. A repeat is not recorded and does not move the entry it repeats, whether or not the
    /// record still had room for it, so neither the record nor the count depends on how often the
    /// application retried.
    fn record_failure(&mut self, requested: &str, reason: &str) {
        let pair = (requested.to_string(), reason.to_string());
        if !self.seen.insert(pair.clone()) {
            return;
        }
        if self.failures.len() < KEPT_FAILURES {
            self.failures.push(pair);
        }
    }

    /// The distinct failed loads that were not kept, for a message that has to account for them. It is
    /// the number of distinct pairs, never the number of attempts.
    pub fn failures_left_out(&self) -> usize {
        self.seen.len() - self.failures.len()
    }

    /// One loader reason as a message carries it: in full when it is short, and cut at [`REASON_CHARS`]
    /// characters with the mark that says so when it is not. Only the reason is ever shortened.
    fn reason_text(reason: &str) -> String {
        let mut chars = reason.chars();
        let prefix: String = chars.by_ref().take(REASON_CHARS).collect();
        if chars.next().is_some() {
            format!("{prefix}... [abbreviated]")
        } else {
            reason.to_string()
        }
    }

    /// One entry of the failure clause: the library name in full, then its reason as
    /// [`Libraries::reason_text`] renders it.
    fn failure_entry(name: &str, reason: &str) -> String {
        format!("{name} ({})", Libraries::reason_text(reason))
    }

    /// Why a native method has no entry point, as one clause a message can carry.
    ///
    /// Two cases that used to read the same are kept apart: a load was attempted and failed, which
    /// names the library and the loader's reason, and no library was ever asked for, which says so.
    /// Failed loads are listed in the order the application first requested them - repeats do not
    /// reorder or duplicate an entry - and when there are more than [`NAMED_FAILURES`] the message
    /// names that many and says how many it left out, whole entries at a time.
    pub fn load_diagnostics(&self) -> String {
        if self.failures.is_empty() {
            return match self.loaded.len() {
                0 => "no library was ever requested".to_string(),
                1 => format!(
                    "{} is loaded and does not export the symbol",
                    self.loaded[0].name
                ),
                n => format!("{n} libraries are loaded and none exports the symbol"),
            };
        }
        let named: Vec<String> = self
            .failures
            .iter()
            .take(NAMED_FAILURES)
            .map(|(name, reason)| Libraries::failure_entry(name, reason))
            .collect();
        let left_out = (self.failures.len() - named.len()) + self.failures_left_out();
        let mut clause = if self.failures.len() == 1 && left_out == 0 {
            format!(
                "the load of {} failed ({})",
                self.failures[0].0,
                Libraries::reason_text(&self.failures[0].1)
            )
        } else {
            format!(
                "loads that failed, in the order they were first requested: {}",
                named.join(", ")
            )
        };
        if left_out > 0 {
            clause.push_str(&format!(" and {left_out} more"));
        }
        clause
    }

    /// Add a library a caller has already opened, without going through the loader.
    pub fn add(&mut self, name: &str, handle: usize) {
        self.loaded.push(Loaded {
            name: name.to_string(),
            handle,
        });
    }

    /// The address of the entry point for a DEX-declared native method.
    pub fn lookup(&self, class: &str, name: &str, proto: &str) -> Result<usize, Lookup> {
        let short = jni_symbol(class, name, proto);
        let long = jni_symbol_with_signature(class, name, proto);
        for library in &self.loaded {
            for symbol in [&short, &long] {
                if let Some(address) = (self.symbol)(library.handle, symbol) {
                    return Ok(address);
                }
            }
        }
        Err(Lookup::NoSymbol { symbol: short })
    }
}

/// The file names a library name is tried as, in order.
fn candidates(requested: &str) -> Vec<String> {
    let mut names = vec![requested.to_string()];
    let path = requested.contains('/') || requested.contains('\\');
    if !path {
        // The Android name first, on every host: an application calls System.loadLibrary("probe"), and Android's
        // System.mapLibraryName answers `lib` + nickname + `.so` - "On Android, this would turn "MyLibrary" into
        // "libMyLibrary.so"" (libcore, java/lang/System.java). A port that answered the host's own shape here would
        // not find an APK's own lib/x86_64/libprobe.so on Windows, which is the library every APK ships
        // (docs/DECISIONS.md entry 302).
        names.push(format!("lib{requested}.so"));
        // A host-shaped name after it, for a fixture this project builds for the host under test; it is a fallback
        // and never the name an Android application is asking for.
        if cfg!(windows) {
            names.push(format!("{requested}.dll"));
        }
    }
    names
}

/// `Java_<class>_<name>`: the name a native method is looked up by, from the class descriptor, the
/// method name and the signature.
///
/// The JNI specification's mangling: `/` becomes `_`, and `_`, `;` and `[` are escaped as `_1`, `_2`
/// and `_3`, because those four are the characters a class descriptor is made of. A character that is
/// neither alphanumeric nor one of those is written `_0` and four lowercase hex digits.
pub fn jni_symbol(class: &str, name: &str, _proto: &str) -> String {
    // The short name is the same whatever the signature: the specification's overloaded form adds the
    // signature, and that is `jni_symbol_with_signature`.
    format!("Java_{}_{}", mangle_class(class), mangle(name))
}

/// The overloaded form: `Java_<class>_<name>__<mangled parameter types>`. The JNI specification has a
/// VM try the short name first and this one second, because two Java methods may share a name.
pub fn jni_symbol_with_signature(class: &str, name: &str, proto: &str) -> String {
    let mut symbol = jni_symbol(class, name, proto);
    symbol.push_str("__");
    for param in params_of(proto) {
        symbol.push_str(&mangle(&param));
    }
    symbol
}

/// A class descriptor as the mangled class in a symbol: `Lanyandroid/fixture/NativeProbe;` becomes
/// `anyandroid_fixture_NativeProbe`. An array descriptor keeps its leading `[`, as the specification
/// says (`[Ljava/lang/String;` is `_3Ljava_lang_String_2`).
fn mangle_class(descriptor: &str) -> String {
    let inner = descriptor
        .strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .unwrap_or(descriptor);
    mangle(inner)
}

/// The specification's mangling, applied to a name or to a type descriptor.
fn mangle(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '/' => out.push('_'),
            '_' => out.push_str("_1"),
            ';' => out.push_str("_2"),
            '[' => out.push_str("_3"),
            c if c.is_ascii_alphanumeric() || c == '$' => out.push(c),
            c => out.push_str(&format!("_0{:04x}", c as u32)),
        }
    }
    out
}

/// The parameter descriptors of a method proto: `(ILjava/lang/String;)V` gives `I` and
/// `Ljava/lang/String;`.
pub fn params_of(proto: &str) -> Vec<String> {
    let inside = proto
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(params, _)| params)
        .unwrap_or("");
    let b = inside.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        while i < b.len() && b[i] == b'[' {
            i += 1;
        }
        if i < b.len() && b[i] == b'L' {
            while i < b.len() && b[i] != b';' {
                i += 1;
            }
        }
        i += 1;
        if i <= b.len() {
            out.push(inside[start..i.min(b.len())].to_string());
        }
    }
    out
}

/// The return descriptor of a method proto.
fn return_of(proto: &str) -> &str {
    proto.split_once(')').map(|(_, ret)| ret).unwrap_or("V")
}

/// `probeAdd(int, int)`: the method as a reader of the exception message needs it.
fn method_tail(name: &str, proto: &str) -> String {
    let types: Vec<String> = params_of(proto).iter().map(|p| java_type(p)).collect();
    format!("{name}({})", types.join(", "))
}

/// A descriptor as Java writes the type: `I` is `int`, `Ljava/lang/String;` is `java.lang.String`.
fn java_type(desc: &str) -> String {
    if let Some(rest) = desc.strip_prefix('[') {
        return format!("{}[]", java_type(rest));
    }
    match desc {
        "I" => "int".into(),
        "J" => "long".into(),
        "Z" => "boolean".into(),
        "B" => "byte".into(),
        "C" => "char".into(),
        "S" => "short".into(),
        "F" => "float".into(),
        "D" => "double".into(),
        "V" => "void".into(),
        other => java_name(other),
    }
}

/// The exception a missing library or a missing symbol raises: a catchable `UnsatisfiedLinkError`
/// with the message the caller wrote, never a fallback value and never a panic.
fn unsatisfied(msg: String) -> VmError {
    VmError::Java {
        class: UNSATISFIED_LINK.to_string(),
        msg: Some(msg),
    }
}

impl Vm<'_> {
    /// The `jclass` a static native method is called with: one `java.lang.Class` object per class.
    ///
    /// It is made once and kept, not allocated per call. A `Class` object is one per class on a real
    /// VM, so keeping it is the faithful thing as well as the cheap one; the alternative this tree
    /// cannot do is allocate one per call and release it, because `Heap` has no release
    /// (`crates/vm/src/heap.rs` offers `alloc`, `collect` and nothing in between, and that file is
    /// outside this change's allowed set), and collecting per call would sweep the application's own
    /// garbage in the middle of a native call. The cache is a GC root for exactly that reason: see
    /// `Vm::gc`.
    pub(crate) fn class_object(&mut self, class: &str) -> Result<u32, VmError> {
        if let Some(handle) = self.class_objects.get(class) {
            return Ok(*handle);
        }
        let handle = self.heap.alloc(Obj::ClassRef(class.to_string()))?;
        self.class_objects.insert(class.to_string(), handle);
        Ok(handle)
    }

    /// Load a library by the name `System.loadLibrary` is given. A failure is the library half of this
    /// bridge's error behaviour: a catchable `UnsatisfiedLinkError` whose message names the library.
    pub fn load_library(&mut self, requested: &str) -> Result<String, VmError> {
        match self.libs.open(requested) {
            Ok(name) => Ok(name),
            Err(why) => {
                // The name in the message is the Android one - what the application asked for - and the reason is
                // ours: a classification, with the host's own text as a suffix after a separator no assertion reads,
                // because the host's wording is not a contract (docs/DECISIONS.md entry 302).
                let named = if requested.contains('/') || requested.contains('\\') {
                    requested.to_string()
                } else {
                    format!("lib{requested}.so")
                };
                Err(unsatisfied(format!(
                    "no {named} in java.library.path: the host could not open it (host: {why})"
                )))
            }
        }
    }

    /// Load one library by path, which is what `--native-library` does: the file named is the file
    /// opened, with no `lib<name>.so` substitution.
    pub fn load_library_file(&mut self, path: &str) -> Result<(), VmError> {
        match self.libs.open(path) {
            Ok(_) => Ok(()),
            Err(why) => Err(unsatisfied(format!("{path}: {why}"))),
        }
    }

    /// Call the `Java_*` entry point a loaded library exports for a DEX-declared native method.
    ///
    /// The callee is host code - a fixture the host's compiler built, loaded by the host's loader - so
    /// the call uses the host's own C convention. When the Android loader in `crates/native` provides
    /// the library instead, this is the crossing A4 describes and the call needs the System V thunk;
    /// nothing here pretends that is done.
    pub(crate) fn call_java_native(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
        is_static: bool,
        args: &[u32],
    ) -> Ret {
        let entry = match self.libs.lookup(class, name, proto) {
            Ok(entry) => entry,
            Err(Lookup::NoSymbol { symbol }) => {
                return Err(unsatisfied(format!(
                    "no {symbol} in any loaded library: {}.{}; {}",
                    java_name(class),
                    method_tail(name, proto),
                    self.libs.load_diagnostics()
                )))
            }
        };
        // The environment answers through this VM rather than through nothing: a native that resolves a class, makes a
        // string or throws gets the VM's own objects, and an entry that cannot answer raises the exception the
        // specification names instead of ending the process.
        let mut env = jnienv::Env::with_objects(Box::new(crate::jniadapter::VmObjects::new(
            self as *mut Vm<'_>,
        )));
        let mut abi: Vec<u64> = Vec::new();
        let receiver = if is_static {
            self.class_object(class)?
        } else {
            args.first().copied().unwrap_or(0)
        };
        abi.push(env.reference(receiver).unwrap_or(0));
        let mut word = usize::from(!is_static);
        for param in params_of(proto) {
            let Some(&first) = args.get(word) else {
                return Err(VmError::BadCode(format!(
                    "native {class}->{name}{proto}: the call passes fewer argument words than the signature takes"
                )));
            };
            match param.as_str() {
                "I" | "Z" | "B" | "C" | "S" => {
                    abi.push(first as u64);
                    word += 1;
                }
                "J" => {
                    let second = args.get(word + 1).copied().unwrap_or(0);
                    abi.push(first as u64 | (second as u64) << 32);
                    word += 2;
                }
                "F" | "D" => {
                    return Err(VmError::Internal(format!(
                        "native {class}->{name}{proto}: a {param} parameter is not marshalled, because it has to travel in a vector register and this bridge passes integer registers only"
                    )))
                }
                other if other.starts_with('L') || other.starts_with('[') => {
                    abi.push(env.reference(first).unwrap_or(0));
                    word += 1;
                }
                other => {
                    return Err(VmError::Internal(format!(
                        "native {class}->{name}{proto}: parameter type {other} is not marshalled"
                    )))
                }
            }
        }
        let env_ptr = env.as_jni_env();
        let address = entry as *const ();
        // The callee's return type is part of the convention: a floating point answer comes back in a
        // vector register and an integer one in RAX, so the call is made with the type the signature
        // names rather than with one type and a cast afterwards.
        macro_rules! call {
            ($ret:ty) => {
                match abi.len() {
                    0 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr)
                    },
                    1 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void, u64) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr, abi[0])
                    },
                    2 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void, u64, u64) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr, abi[0], abi[1])
                    },
                    3 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void, u64, u64, u64) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr, abi[0], abi[1], abi[2])
                    },
                    4 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void, u64, u64, u64, u64) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr, abi[0], abi[1], abi[2], abi[3])
                    },
                    5 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void, u64, u64, u64, u64, u64) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr, abi[0], abi[1], abi[2], abi[3], abi[4])
                    },
                    6 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void, u64, u64, u64, u64, u64, u64) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr, abi[0], abi[1], abi[2], abi[3], abi[4], abi[5])
                    },
                    7 => unsafe {
                        let callee: unsafe extern "C" fn(*mut std::ffi::c_void, u64, u64, u64, u64, u64, u64, u64) -> $ret =
                            std::mem::transmute(address);
                        callee(env_ptr, abi[0], abi[1], abi[2], abi[3], abi[4], abi[5], abi[6])
                    },
                    n => {
                        return Err(VmError::Internal(format!(
                            "native {class}->{name}{proto}: {n} argument values is more than this bridge marshals (7, the receiver included)"
                        )))
                    }
                }
            };
        }
        let result = match return_of(proto) {
            "V" => {
                call!(());
                None
            }
            "J" => Some(call!(u64)),
            "D" => Some(call!(f64).to_bits()),
            "F" => Some(call!(f32).to_bits() as u64),
            "I" | "Z" | "B" | "C" | "S" => Some(call!(u64) & 0xffff_ffff),
            other if other.starts_with('L') || other.starts_with('[') => {
                let reference = call!(u64);
                let object = env.object(reference).map_err(|why| {
                    VmError::Internal(format!(
                        "native {class}->{name}{proto} returned a reference this environment cannot resolve: {why}"
                    ))
                })?;
                Some(object as u64)
            }
            other => {
                return Err(VmError::Internal(format!(
                    "native {class}->{name}{proto}: return type {other} is not marshalled"
                )))
            }
        };
        // What the native raised, read once and here: `env.pending()` is the only source of truth about it. A guest that
        // raised and then cleared it leaves nothing pending and nothing is delivered; a guest that raised and returned
        // leaves it pending, and it is delivered as the throwable it made, at the invoke's pc, where the frame's own try
        // table decides whether Java catches it or it leaves the frame uncaught. The value the native answered is dropped
        // when an exception is pending, which is what a VM does with it.
        if let Some(reference) = env.pending() {
            let throwable = env.object(reference).map_err(|why| {
                VmError::Internal(format!(
                    "native {class}->{name}{proto} left exception reference {reference:#x} pending and this environment cannot resolve it: {why}"
                ))
            })?;
            return Err(VmError::Thrown(throwable));
        }
        Ok(result)
    }
}

/// `System.loadLibrary(String)`: the library half of the bridge, raised as the Java exception rather
/// than a VM error, so Java code catches it.
fn sys_load_library(vm: &mut Vm, a: &[u32]) -> Ret {
    if a[0] == 0 {
        return Err(java(
            "Ljava/lang/NullPointerException;",
            Some("library name is null"),
        ));
    }
    let name = vm.display(a[0])?;
    vm.load_library(&name)?;
    Ok(None)
}

// ----- the host's own dynamic loader --------------------------------------------------------------

#[cfg(unix)]
fn host_open(name: &str) -> Result<usize, String> {
    use std::ffi::{c_char, c_void, CString};
    extern "C" {
        fn dlopen(file: *const c_char, mode: i32) -> *mut c_void;
        fn dlerror() -> *mut c_char;
    }
    let path = CString::new(name).map_err(|_| format!("{name}: the name holds a NUL"))?;
    // RTLD_NOW | RTLD_LOCAL: every undefined symbol has to resolve at load time, and nothing this
    // library defines is offered to a later one.
    let handle = unsafe { dlopen(path.as_ptr(), 2) };
    if handle.is_null() {
        let why = unsafe { dlerror() };
        return Err(if why.is_null() {
            "dlopen failed with no reason".to_string()
        } else {
            unsafe { std::ffi::CStr::from_ptr(why) }
                .to_string_lossy()
                .into_owned()
        });
    }
    Ok(handle as usize)
}

#[cfg(unix)]
fn host_symbol(handle: usize, symbol: &str) -> Option<usize> {
    use std::ffi::{c_char, c_void, CString};
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    let name = CString::new(symbol).ok()?;
    let address = unsafe { dlsym(handle as *mut c_void, name.as_ptr()) };
    if address.is_null() {
        None
    } else {
        Some(address as usize)
    }
}

#[cfg(windows)]
fn host_open(name: &str) -> Result<usize, String> {
    use std::ffi::{c_void, CString};
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn GetLastError() -> u32;
    }
    let path = CString::new(name).map_err(|_| format!("{name}: the name holds a NUL"))?;
    let handle = unsafe { LoadLibraryA(path.as_ptr() as *const u8) };
    if handle.is_null() {
        return Err(format!("LoadLibraryA failed with error {}", unsafe {
            GetLastError()
        }));
    }
    Ok(handle as usize)
}

#[cfg(windows)]
fn host_symbol(handle: usize, symbol: &str) -> Option<usize> {
    use std::ffi::{c_void, CString};
    extern "system" {
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }
    let name = CString::new(symbol).ok()?;
    let address = unsafe { GetProcAddress(handle as *mut c_void, name.as_ptr() as *const u8) };
    if address.is_null() {
        None
    } else {
        Some(address as usize)
    }
}

#[cfg(not(any(unix, windows)))]
fn host_open(name: &str) -> Result<usize, String> {
    Err(format!(
        "{name}: this host has no dynamic loader wired into the VM"
    ))
}

#[cfg(not(any(unix, windows)))]
fn host_symbol(_handle: usize, _symbol: &str) -> Option<usize> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyandroid_dex::build::{build, Class, Method, Op};
    use anyandroid_dex::Dex;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::io::Write;
    use std::rc::Rc;

    /// The fixture class the project author pinned: `anyandroid.fixture.NativeProbe.probeAdd(int, int)`.
    const PROBE: &str = "Lanyandroid/fixture/NativeProbe;";
    const PROBE_SYMBOL: &str = "Java_anyandroid_fixture_NativeProbe_probeAdd";
    const OUT: &str = "Ljava/lang/System;->out:Ljava/io/PrintStream;";

    #[derive(Clone, Default)]
    struct Buf(Rc<RefCell<Vec<u8>>>);
    impl Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl Buf {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.borrow()).into_owned()
        }
    }

    /// The DEX a Java side would compile to: a class that declares the native method and a `main` that
    /// calls it and prints what came back. `build` always writes a code item, so the method carries
    /// `ACC_NATIVE` and no instructions: the flag is what makes it native.
    fn probe_dex(a: i16, b: i16) -> Vec<u8> {
        let native = Method {
            sig: "Lanyandroid/fixture/NativeProbe;->probeAdd(II)I",
            access: 0x109, // public static native
            regs: 2,
            ins: 2,
            outs: 0,
            direct: true,
            code: vec![],
        };
        let main = Method {
            sig: "Lanyandroid/fixture/NativeProbe;->main([Ljava/lang/String;)V",
            access: 9, // public static
            regs: 4,
            ins: 1,
            outs: 2,
            direct: true,
            code: vec![
                // `const/4` holds a signed four-bit literal, so anything above 7 needs `const/16`.
                Op::Const16(0, a),
                Op::Const16(1, b),
                Op::InvokeStatic(
                    vec![0, 1],
                    "Lanyandroid/fixture/NativeProbe;->probeAdd(II)I",
                ),
                Op::MoveResult(2),
                Op::SgetObject(3, OUT),
                Op::InvokeVirtual(vec![3, 2], "Ljava/io/PrintStream;->println(I)V"),
                Op::ReturnVoid,
            ],
        };
        build(&[Class {
            name: PROBE,
            superclass: "Ljava/lang/Object;",
            methods: vec![native, main],
        }])
    }

    /// A DEX whose `main` asks for a library by name, which is where a missing library is reported.
    fn load_library_dex(name: &'static str) -> Vec<u8> {
        build(&[Class {
            name: "Lload/Loader;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lload/Loader;->main([Ljava/lang/String;)V",
                access: 9,
                regs: 2,
                ins: 1,
                outs: 1,
                direct: true,
                code: vec![
                    Op::ConstString(0, name),
                    Op::InvokeStatic(
                        vec![0],
                        "Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V",
                    ),
                    Op::ReturnVoid,
                ],
            }],
        }])
    }

    fn run(dex_bytes: Vec<u8>, entry: &str, libs: Libraries) -> (Result<(), VmError>, String) {
        let dex = Dex::parse(dex_bytes).expect("the fixture parses");
        let out = Buf::default();
        let mut vm = Vm::with_output(&dex, Box::new(out.clone()));
        vm.libs = libs;
        let result = vm.run_main(entry);
        (result, out.text())
    }

    // ----- the loader the tests install ---------------------------------------------------------

    fn open_nothing(_name: &str) -> Result<usize, String> {
        Err("no such file or directory".to_string())
    }

    fn open_always(_name: &str) -> Result<usize, String> {
        Ok(0x1000)
    }

    /// Opens only the platform's file name for a library, so the order the candidates are tried in is
    /// the thing under test.
    fn open_prefixed(name: &str) -> Result<usize, String> {
        if name.starts_with("lib") || name.contains('/') {
            Ok(0x1000)
        } else {
            Err(format!("{name}: not a file name this loader opens"))
        }
    }

    fn no_symbols(_handle: usize, _symbol: &str) -> Option<usize> {
        None
    }

    /// An entry point written in Rust that does what a C one does: read the table through the
    /// `JNIEnv *` it was handed, use it, and compute the answer from both arguments.
    unsafe extern "C" fn probe_entry(env: *mut c_void, clazz: u64, a: i32, b: i32) -> i32 {
        if env.is_null() || clazz == 0 {
            return -1;
        }
        let table = unsafe { *(env as *const *const usize) };
        let get_version: unsafe extern "C" fn(*mut c_void) -> i32 =
            unsafe { std::mem::transmute(*table.add(4)) };
        if unsafe { get_version(env) } != jnienv::JNI_VERSION_1_6 {
            return -2;
        }
        let new_local_ref: unsafe extern "C" fn(*mut c_void, u64) -> u64 =
            unsafe { std::mem::transmute(*table.add(25)) };
        let is_same_object: unsafe extern "C" fn(*mut c_void, u64, u64) -> u8 =
            unsafe { std::mem::transmute(*table.add(24)) };
        let delete_local_ref: unsafe extern "C" fn(*mut c_void, u64) =
            unsafe { std::mem::transmute(*table.add(23)) };
        let second = unsafe { new_local_ref(env, clazz) };
        if second == 0 || unsafe { is_same_object(env, second, clazz) } != 1 {
            return -3;
        }
        unsafe { delete_local_ref(env, second) };
        a * 31 + b * 17 + 1
    }

    fn short_symbol(_handle: usize, symbol: &str) -> Option<usize> {
        (symbol == PROBE_SYMBOL).then_some(probe_entry as *const () as usize)
    }

    /// Answers only the overloaded form, which is the name the JNI specification says a VM tries second.
    fn overloaded_symbol(_handle: usize, symbol: &str) -> Option<usize> {
        (symbol == "Java_anyandroid_fixture_NativeProbe_probeAdd__II")
            .then_some(probe_entry as *const () as usize)
    }

    fn library(symbol: SymbolFn) -> Libraries {
        let mut libs = Libraries::with_loader(open_always, symbol);
        libs.open("probe")
            .expect("the loader in this test always opens");
        libs
    }

    // ----- the symbol ---------------------------------------------------------------------------

    #[test]
    fn the_symbol_is_mangled_from_the_class_the_name_and_the_signature() {
        assert_eq!(
            jni_symbol(PROBE, "probeAdd", "(II)I"),
            PROBE_SYMBOL,
            "the pinned fixture's one correct spelling"
        );
        assert_eq!(
            jni_symbol_with_signature(PROBE, "probeAdd", "(II)I"),
            "Java_anyandroid_fixture_NativeProbe_probeAdd__II",
            "the overloaded form appends the mangled parameter types"
        );
        assert_eq!(
            jni_symbol("La_b/C$D;", "a_b", "()V"),
            "Java_a_1b_C$D_a_1b",
            "an underscore in a name is escaped, because it is the separator"
        );
        assert_eq!(
            jni_symbol_with_signature("Lx/Y;", "m", "([ILjava/lang/String;)V"),
            "Java_x_Y_m___3ILjava_lang_String_2",
            "an array keeps its bracket escaped and a class keeps its semicolon escaped"
        );
    }

    // ----- the table ----------------------------------------------------------------------------

    #[test]
    fn the_table_keeps_the_libraries_it_loaded_and_the_ones_that_failed() {
        let mut libs = Libraries::with_loader(open_prefixed, no_symbols);
        assert_eq!(libs.names(), Vec::<String>::new());
        assert_eq!(
            libs.open("probe").unwrap(),
            "libprobe.so",
            "the platform file name is tried"
        );
        assert_eq!(
            libs.open("/tmp/libother.so").unwrap(),
            "/tmp/libother.so",
            "a path is used as given"
        );
        assert_eq!(libs.names(), vec!["libprobe.so", "/tmp/libother.so"]);
        assert_eq!(libs.failures().len(), 0);

        let mut failing = Libraries::with_loader(open_nothing, no_symbols);
        assert!(failing.open("probe").is_err());
        assert_eq!(failing.names().len(), 0, "a failed load registers nothing");
        assert_eq!(failing.failures().len(), 1);
        assert_eq!(failing.failures()[0].0, "probe");
        assert!(
            failing.failures()[0].1.contains("no such file")
                || failing.failures()[0].1.contains("cannot find"),
            "the failure carries the host's own text, which is where it belongs: {}",
            failing.failures()[0].1
        );
    }

    #[test]
    fn the_entry_point_is_looked_up_in_every_loaded_library_in_order() {
        let mut libs = Libraries::with_loader(open_always, no_symbols);
        libs.open("first").unwrap();
        libs.open("second").unwrap();
        assert!(matches!(
            libs.lookup(PROBE, "probeAdd", "(II)I"),
            Err(Lookup::NoSymbol { .. })
        ));
        let mut with_symbol = Libraries::with_loader(open_always, short_symbol);
        with_symbol.open("first").unwrap();
        assert_eq!(
            with_symbol.lookup(PROBE, "probeAdd", "(II)I").unwrap(),
            probe_entry as *const () as usize
        );
    }

    // ----- the library half of the error behaviour ----------------------------------------------

    #[test]
    fn a_library_that_cannot_be_opened_raises_unsatisfied_link_naming_the_library() {
        let dex = Dex::parse(load_library_dex("probe")).expect("the fixture parses");
        let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
        vm.libs = Libraries::with_loader(open_nothing, no_symbols);
        match vm.run_main("Lload/Loader;") {
            Err(VmError::Uncaught { class, message }) => {
                assert_eq!(class, "java.lang.UnsatisfiedLinkError");
                assert!(
                    message.contains("libprobe.so"),
                    "the message names the library: {message}"
                );
                assert!(!message.is_empty());
            }
            other => panic!("expected an uncaught UnsatisfiedLinkError, got {other:?}"),
        }
    }

    #[test]
    fn a_library_that_fails_to_load_raises_unsatisfied_link_naming_the_library() {
        let dex = Dex::parse(load_library_dex("probe")).expect("the fixture parses");
        let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
        vm.libs = Libraries::with_loader(open_nothing, no_symbols);
        match vm.load_library("probe") {
            Err(VmError::Java { class, msg }) => {
                assert_eq!(class, UNSATISFIED_LINK);
                let msg = msg.expect("a message");
                assert!(
                    msg.contains("libprobe.so") && msg.contains("the host could not open it"),
                    "{msg}"
                );
            }
            other => panic!("expected a Java UnsatisfiedLinkError, got {other:?}"),
        }
    }

    // ----- the symbol half of the error behaviour ----------------------------------------------

    #[test]
    fn a_native_method_with_no_matching_symbol_raises_unsatisfied_link_naming_the_method() {
        let (result, printed) = run(
            probe_dex(3, 4),
            PROBE,
            Libraries::with_loader(open_always, no_symbols),
        );
        match result {
            Err(VmError::Uncaught { class, message }) => {
                assert_eq!(
                    class, "java.lang.UnsatisfiedLinkError",
                    "the runtime class name"
                );
                assert!(
                    message.contains(PROBE_SYMBOL),
                    "the message names the symbol: {message}"
                );
                assert!(
                    message.contains("probeAdd(int, int)"),
                    "and the method as Java writes it: {message}"
                );
                assert!(
                    message.contains("no library was ever requested"),
                    "and that nothing was ever asked for, which is not the same case as a load that failed: {message}"
                );
            }
            other => panic!("expected an uncaught UnsatisfiedLinkError, got {other:?}"),
        }
        assert_eq!(
            printed, "",
            "nothing was printed: no fallback value was returned"
        );
    }

    #[test]
    fn the_library_message_and_the_symbol_message_are_different_and_each_names_its_own_thing() {
        let dex = Dex::parse(load_library_dex("probe")).expect("the fixture parses");
        let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
        vm.libs = Libraries::with_loader(open_nothing, no_symbols);
        let library = match vm.load_library("probe") {
            Err(VmError::Java { msg, .. }) => msg.expect("a message"),
            other => panic!("expected a Java UnsatisfiedLinkError, got {other:?}"),
        };
        let (result, _) = run(
            probe_dex(1, 2),
            PROBE,
            Libraries::with_loader(open_always, no_symbols),
        );
        let symbol = match result {
            Err(VmError::Uncaught { message, .. }) => message,
            other => panic!("expected an uncaught UnsatisfiedLinkError, got {other:?}"),
        };
        assert_ne!(library, symbol);
        assert!(!library.is_empty() && !symbol.is_empty());
        assert!(library.contains("libprobe.so") && !library.contains("probeAdd"));
        assert!(symbol.contains("probeAdd") && !symbol.contains("libprobe.so"));
    }

    // ----- the call -----------------------------------------------------------------------------

    #[test]
    fn a_native_method_reaches_the_entry_point_a_library_exports() {
        let (result, printed) = run(probe_dex(3, 4), PROBE, library(short_symbol));
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            printed, "162\n",
            "3 * 31 + 4 * 17 + 1, computed inside the entry point"
        );
        let (result, printed) = run(probe_dex(10, 20), PROBE, library(short_symbol));
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            printed, "651\n",
            "a different pair, so the value is not a constant"
        );
    }

    #[test]
    fn the_overloaded_symbol_name_answers_when_the_short_one_is_absent() {
        let (result, printed) = run(probe_dex(3, 4), PROBE, library(overloaded_symbol));
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(printed, "162\n");
    }

    #[test]
    fn a_missing_symbol_after_a_failed_load_names_the_library_and_the_reason() {
        let mut libs = Libraries::with_loader(open_nothing, no_symbols);
        assert!(libs.open("probe").is_err());
        let (result, _) = run(probe_dex(3, 4), PROBE, libs);
        let message = match result {
            Err(VmError::Uncaught { class, message }) => {
                assert_eq!(class, "java.lang.UnsatisfiedLinkError");
                message
            }
            other => panic!("expected an uncaught UnsatisfiedLinkError, got {other:?}"),
        };
        assert!(message.contains(PROBE_SYMBOL), "{message}");
        assert!(
            message.contains("the load of probe failed"),
            "the library whose load failed is named: {message}"
        );
        assert!(
            message.contains("no such file or directory"),
            "and the loader's reason with it: {message}"
        );
        assert!(
            !message.contains("no library was ever requested"),
            "this is not the nothing-was-asked-for case: {message}"
        );
    }

    #[test]
    fn the_failures_are_listed_in_the_order_they_were_first_requested_and_a_repeat_changes_nothing()
    {
        let mut libs = Libraries::with_loader(open_nothing, no_symbols);
        for name in ["one", "two", "three"] {
            assert!(libs.open(name).is_err());
        }
        let first = libs.load_diagnostics();
        // The same three again, in a different order: nothing may move.
        for name in ["three", "one", "two", "one"] {
            assert!(libs.open(name).is_err());
        }
        assert_eq!(
            libs.load_diagnostics(),
            first,
            "two runs that request the same libraries in the same order print the same message"
        );
        assert_eq!(libs.failures().len(), 3, "a repeat is not recorded again");
        let one = first.find("one (").expect("one");
        let two = first.find("two (").expect("two");
        let three = first.find("three (").expect("three");
        assert!(one < two && two < three, "first-request order: {first}");
    }

    #[test]
    fn an_identical_load_failure_is_recorded_once() {
        let mut libs = Libraries::with_loader(open_nothing, no_symbols);
        for _ in 0..50 {
            assert!(libs.open("probe").is_err());
        }
        assert_eq!(
            libs.failures().len(),
            1,
            "fifty attempts at the same library with the same reason are one record"
        );
        assert_eq!(libs.failures_left_out(), 0);
        assert_eq!(
            libs.load_diagnostics(),
            "the load of probe failed (no such file or directory)",
            "one failure reads as one failure, not as a list"
        );
    }

    #[test]
    fn the_omitted_count_names_whole_cases_and_counts_the_rest() {
        // Exactly the bound: every case is named, nothing is left out.
        let mut libs = Libraries::with_loader(open_nothing, no_symbols);
        for i in 0..NAMED_FAILURES {
            assert!(libs.open(&format!("lib{i}")).is_err());
        }
        let clause = libs.load_diagnostics();
        assert!(
            !clause.contains("more"),
            "nothing left out at the bound: {clause}"
        );
        assert_eq!(clause.matches(" (").count(), NAMED_FAILURES, "{clause}");

        // One past the bound: four named, one counted.
        assert!(libs.open("libmore").is_err());
        let clause = libs.load_diagnostics();
        assert!(clause.ends_with("and 1 more"), "{clause}");
        assert_eq!(clause.matches(" (").count(), NAMED_FAILURES, "{clause}");
        assert!(
            !clause.contains("libmore"),
            "the case left out is not half-printed: {clause}"
        );

        // Past the record's own bound: the kept ones are named, the rest are counted.
        let mut libs = Libraries::with_loader(open_nothing, no_symbols);
        for i in 0..(KEPT_FAILURES + 8) {
            assert!(libs.open(&format!("lib{i}")).is_err());
        }
        assert_eq!(libs.failures().len(), KEPT_FAILURES);
        assert_eq!(libs.failures_left_out(), 8);
        let clause = libs.load_diagnostics();
        assert_eq!(clause.matches(" (").count(), NAMED_FAILURES, "{clause}");
        assert!(
            clause.ends_with(&format!("and {} more", KEPT_FAILURES - NAMED_FAILURES + 8)),
            "{clause}"
        );
    }

    #[test]
    fn repeating_an_omitted_pair_does_not_change_the_count_or_the_message() {
        let mut libs = Libraries::with_loader(open_nothing, no_symbols);
        for i in 0..(KEPT_FAILURES + 2) {
            assert!(libs.open(&format!("lib{i}")).is_err());
        }
        let message = libs.load_diagnostics();
        let kept = libs.failures().len();
        assert_eq!(kept, KEPT_FAILURES);
        assert_eq!(
            libs.failures_left_out(),
            2,
            "two distinct pairs did not fit"
        );
        // The last two pairs were never kept; repeat one of them fifty times.
        for _ in 0..50 {
            assert!(libs.open(&format!("lib{}", KEPT_FAILURES + 1)).is_err());
        }
        assert_eq!(
            libs.failures_left_out(),
            2,
            "a repeat of an omitted pair is not a new distinct failure"
        );
        assert_eq!(
            libs.failures().len(),
            kept,
            "and it does not enter the record"
        );
        assert_eq!(
            libs.load_diagnostics(),
            message,
            "the message does not depend on how many times the application retried"
        );
    }

    #[test]
    fn a_long_reason_is_shortened_and_marked_but_still_keys_the_record_in_full() {
        let mut libs = Libraries::with_loader(open_nothing, no_symbols);
        let long = "y".repeat(400);
        let first = format!("{long}a");
        let second = format!("{long}b");
        libs.record_failure("probe", &first);
        libs.record_failure("probe", &second); // differs from the first only past the cut
        libs.record_failure("probe", &first); // a repeat of the first, in full
        assert_eq!(
            libs.failures().len(),
            2,
            "the pair is keyed on the full reason, so two reasons that differ past the cut stay two"
        );
        let clause = libs.load_diagnostics();
        assert!(clause.contains("[abbreviated]"), "{clause}");
        assert!(
            clause.contains("probe ("),
            "the library name and the entry stay visible: {clause}"
        );
        assert_eq!(
            clause.matches("probe (").count(),
            2,
            "both entries are rendered"
        );
        assert!(
            clause.len() < 400,
            "two 400-character reasons do not make an 800-character message: {} characters",
            clause.len()
        );
    }

    #[test]
    fn a_static_native_call_in_a_loop_does_not_grow_the_heap() {
        let dex = Dex::parse(probe_dex(3, 4)).expect("the fixture parses");
        let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
        vm.libs = library(short_symbol);
        vm.run_main(PROBE).expect("the first call");
        let after_one = vm.heap.live_count();
        for _ in 0..200 {
            vm.run_main(PROBE).expect("a call in the loop");
        }
        assert_eq!(
            vm.heap.live_count(),
            after_one,
            "two hundred calls leave the heap where one call left it"
        );
    }

    #[test]
    fn the_class_object_a_static_native_is_called_with_survives_a_collection() {
        let dex = Dex::parse(probe_dex(3, 4)).expect("the fixture parses");
        let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
        vm.libs = library(short_symbol);
        vm.run_main(PROBE).expect("the first call");
        let handle = *vm
            .class_objects
            .get(PROBE)
            .expect("the class object the call was made with");
        assert!(vm.heap.is_live(handle));
        vm.gc();
        assert!(
            vm.heap.is_live(handle),
            "the cached class object is a root, so a collection does not free the jclass a later call uses"
        );
        vm.run_main(PROBE).expect("a call after the collection");
        assert_eq!(*vm.class_objects.get(PROBE).expect("still cached"), handle);
    }

    #[test]
    fn the_environment_a_native_sees_answers_through_the_c_layout() {
        // Read the table the way C reads it: the JNIEnv * points at the word that points at it.
        let mut env = jnienv::Env::new();
        let pointer = env.as_jni_env();
        let table = unsafe { *(pointer as *const *const usize) };
        assert_eq!(env.functions().as_ptr(), table, "the word is the table");
        let get_version: unsafe extern "C" fn(*mut c_void) -> i32 =
            unsafe { std::mem::transmute(*table.add(4)) };
        assert_eq!(unsafe { get_version(pointer) }, jnienv::JNI_VERSION_1_6);
        let new_local_ref: unsafe extern "C" fn(*mut c_void, u64) -> u64 =
            unsafe { std::mem::transmute(*table.add(25)) };
        let delete_local_ref: unsafe extern "C" fn(*mut c_void, u64) =
            unsafe { std::mem::transmute(*table.add(23)) };
        let push_local_frame: unsafe extern "C" fn(*mut c_void, i32) -> i32 =
            unsafe { std::mem::transmute(*table.add(19)) };
        let pop_local_frame: unsafe extern "C" fn(*mut c_void, u64) -> u64 =
            unsafe { std::mem::transmute(*table.add(20)) };
        let issued = env.reference(7).expect("a reference the VM issued");
        assert_eq!(unsafe { push_local_frame(pointer, 4) }, 0);
        let first = unsafe { new_local_ref(pointer, issued) };
        assert_ne!(
            first, 0,
            "the reference the VM passed is a reference this environment knows"
        );
        assert_eq!(unsafe { new_local_ref(pointer, 0) }, 0, "NULL answers NULL");
        unsafe { delete_local_ref(pointer, first) };
        assert_eq!(unsafe { pop_local_frame(pointer, 0) }, 0);
        assert_eq!(
            env.live(),
            1,
            "the reference the VM issued is the only one left"
        );
        assert_eq!(env.frames(), 1);
    }
}
