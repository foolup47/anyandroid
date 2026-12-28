use crate::heap::{Heap, Obj};
use anyandroid_dex::{ClassData, CodeItem, Dex, EncVal, EncodedMethod, NO_INDEX};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;

pub const MAX_DEPTH: usize = 1000;
pub const MAX_STACK_WORDS: usize = 1 << 20;
pub const MAX_ARRAY_LEN: usize = 1 << 24;
pub const DEFAULT_MAX_STEPS: u64 = 50_000_000;
/// Native (Rust) stack the interpreter may use. Keep below the thread stack size.
pub const DEFAULT_NATIVE_STACK: usize = 1 << 20;

/// The access flag that makes a DEX method native: its body is a `Java_*` entry point in a loaded
/// library, not code in the file. A native method has no code item, and this VM decides by the flag
/// first so a fixture built by `anyandroid_dex::build` (which always writes a code item) declares one too.
pub const ACC_NATIVE: u32 = 0x100;

#[derive(Debug, thiserror::Error)]
pub enum VmError {
    #[error("unimplemented opcode 0x{opcode:02x} at pc {pc} in {method}")]
    Unimplemented {
        opcode: u8,
        pc: usize,
        method: String,
    },
    #[error("unresolved method {0}")]
    UnresolvedMethod(String),
    #[error("unresolved field {0}")]
    UnresolvedField(String),
    #[error("unresolved class {0}")]
    UnresolvedClass(String),
    #[error("java.lang.NullPointerException")]
    NullPointer,
    #[error("invalid object handle {0}")]
    BadHandle(u32),
    #[error("out of memory (heap limit)")]
    OutOfMemory,
    #[error("step limit exceeded (possible infinite loop)")]
    StepLimit,
    #[error("stack overflow (call depth or register stack limit)")]
    StackOverflow,
    #[error("java.lang.ArithmeticException: divide by zero")]
    DivideByZero,
    #[error("unsupported Java exception: {0}")]
    Exception(String),
    /// A Java exception raised by the VM or a native; becomes a catchable Throwable object.
    #[error("{class}{}", .msg.as_ref().map(|m| format!(": {m}")).unwrap_or_default())]
    Java { class: String, msg: Option<String> },
    /// A Java exception object (heap handle) propagating up the call stack.
    #[error("java exception in flight (handle {0})")]
    Thrown(u32),
    /// A Java exception that nothing caught, reported by the public entry points.
    #[error("uncaught {class}{}", if .message.is_empty() { String::new() } else { format!(": {}", .message) })]
    Uncaught { class: String, message: String },
    #[error("bad bytecode: {0}")]
    BadCode(String),
    #[error("dex error: {0}")]
    Dex(String),
    #[error("internal error: {0}")]
    Internal(String),
}

pub type NativeFn = fn(&mut Vm, &[u32]) -> Result<Option<u64>, VmError>;

/// Thread stack size for deep recursion. Use [`on_big_stack`] and [`Vm::use_big_stack_budget`] together.
pub const BIG_STACK: usize = 512 << 20;

/// Run `f` on a thread with a [`BIG_STACK`] stack and return its result.
pub fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(BIG_STACK)
        .spawn(f)
        .expect("cannot spawn the interpreter thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

/// Build a catchable Java exception error: `java("Ljava/lang/IllegalStateException;", Some("x"))`.
pub fn java(class: &str, msg: Option<&str>) -> VmError {
    VmError::Java {
        class: class.to_string(),
        msg: msg.map(str::to_string),
    }
}

/// `Ljava/lang/Foo;` -> `java.lang.Foo`
pub fn java_name(desc: &str) -> String {
    let d = desc.strip_prefix('L').unwrap_or(desc);
    d.strip_suffix(';').unwrap_or(d).replace('/', ".")
}

/// Every opcode the interpreter handles. A test proves all others return `Unimplemented`.
pub const IMPLEMENTED: &[u8] = &[
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
    0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f,
    0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x44, 0x45,
    0x46, 0x47, 0x48, 0x49, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55,
    0x56, 0x57, 0x58, 0x59, 0x5a, 0x5b, 0x5c, 0x5d, 0x5e, 0x5f, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65,
    0x66, 0x67, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71, 0x72, 0x74, 0x75, 0x76,
    0x77, 0x78, 0x7b, 0x7c, 0x7d, 0x7e, 0x7f, 0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88,
    0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e, 0x8f, 0x90, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98,
    0x99, 0x9a, 0x9b, 0x9c, 0x9d, 0x9e, 0x9f, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8,
    0xa9, 0xaa, 0xab, 0xac, 0xad, 0xae, 0xaf, 0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8,
    0xb9, 0xba, 0xbb, 0xbc, 0xbd, 0xbe, 0xbf, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8,
    0xc9, 0xca, 0xcb, 0xcc, 0xcd, 0xce, 0xcf, 0xd0, 0xd1, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8,
    0xd9, 0xda, 0xdb, 0xdc, 0xdd, 0xde, 0xdf, 0xe0, 0xe1, 0xe2,
];

/// Opcodes defined by the base Dalvik format (0x00..=0xe2 minus the unused gaps): 218.
pub fn is_base_opcode(op: u8) -> bool {
    op <= 0xe2 && !matches!(op, 0x3e..=0x43 | 0x73 | 0x79 | 0x7a)
}

/// Direct supertypes of the built-in (non-DEX) classes the VM knows about.
fn builtin_supers(name: &str) -> &'static [&'static str] {
    const OBJ: &str = "Ljava/lang/Object;";
    match name {
        "Ljava/lang/Throwable;" => &[OBJ, "Ljava/io/Serializable;"],
        "Ljava/lang/Exception;" | "Ljava/lang/Error;" => &["Ljava/lang/Throwable;"],
        "Ljava/lang/RuntimeException;"
        | "Ljava/io/IOException;"
        | "Ljava/lang/InterruptedException;"
        | "Ljava/lang/CloneNotSupportedException;" => &["Ljava/lang/Exception;"],
        "Ljava/lang/NullPointerException;"
        | "Ljava/lang/ArithmeticException;"
        | "Ljava/lang/ClassCastException;"
        | "Ljava/lang/IllegalArgumentException;"
        | "Ljava/lang/IllegalStateException;"
        | "Ljava/lang/IndexOutOfBoundsException;"
        | "Ljava/lang/UnsupportedOperationException;"
        | "Ljava/lang/NegativeArraySizeException;"
        | "Ljava/lang/ArrayStoreException;"
        | "Ljava/util/NoSuchElementException;"
        | "Ljava/util/ConcurrentModificationException;" => &["Ljava/lang/RuntimeException;"],
        "Ljava/lang/ArrayIndexOutOfBoundsException;"
        | "Ljava/lang/StringIndexOutOfBoundsException;" => {
            &["Ljava/lang/IndexOutOfBoundsException;"]
        }
        "Ljava/lang/NumberFormatException;" => &["Ljava/lang/IllegalArgumentException;"],
        "Ljava/lang/VirtualMachineError;" | "Ljava/lang/AssertionError;" => &["Ljava/lang/Error;"],
        // Raised by the native-library bridge when a library or a `Java_*` symbol is missing, so Java
        // code can catch it as the class it is (an Error, not a RuntimeException).
        "Ljava/lang/LinkageError;" => &["Ljava/lang/Error;"],
        "Ljava/lang/UnsatisfiedLinkError;" => &["Ljava/lang/LinkageError;"],
        "Ljava/lang/StackOverflowError;" | "Ljava/lang/OutOfMemoryError;" => {
            &["Ljava/lang/VirtualMachineError;"]
        }
        "Ljava/lang/String;" => &[
            OBJ,
            "Ljava/lang/CharSequence;",
            "Ljava/lang/Comparable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/lang/StringBuilder;" => &[OBJ, "Ljava/lang/CharSequence;"],
        "Ljava/lang/Integer;"
        | "Ljava/lang/Long;"
        | "Ljava/lang/Short;"
        | "Ljava/lang/Byte;"
        | "Ljava/lang/Double;"
        | "Ljava/lang/Float;" => &["Ljava/lang/Number;", "Ljava/lang/Comparable;"],
        "Ljava/lang/Number;" => &[OBJ, "Ljava/io/Serializable;"],
        "Ljava/lang/Boolean;" | "Ljava/lang/Character;" => {
            &[OBJ, "Ljava/lang/Comparable;", "Ljava/io/Serializable;"]
        }
        _ => &[OBJ],
    }
}

struct Frame {
    base: usize,
    regs: usize,
}

type StaticKey = (usize, u32, u16);
type DexIx = u8;
type ClassId = usize;

/// A class the app DEX may not define: the platform namespaces belong to the boot DEX.
///
/// `android.support.*` is the exception. That is the old support library, which apps bundle inside
/// their own dex: library code that happens to sit in the `android.*` namespace, not platform code.
/// A real app ships it (org.billthefarmer.editor has three such classes), so it must resolve.
fn is_platform_ns(name: &str) -> bool {
    if name.starts_with("Landroid/support/") {
        return false;
    }
    name.starts_with("Ljava/") || name.starts_with("Ljavax/") || name.starts_with("Landroid/")
}

/// The throwable classes this VM constructs by name when it raises. A class here is one the VM can answer for with a
/// `Class` object even when no DEX defines it, because it can make instances of it.
pub(crate) const THROWABLE_CLASSES: &[&str] = &[
    "Ljava/lang/ArithmeticException;",
    "Ljava/lang/ArrayIndexOutOfBoundsException;",
    "Ljava/lang/ArrayStoreException;",
    "Ljava/lang/AssertionError;",
    "Ljava/lang/ClassCastException;",
    "Ljava/lang/CloneNotSupportedException;",
    "Ljava/lang/Error;",
    "Ljava/lang/Exception;",
    "Ljava/lang/IllegalArgumentException;",
    "Ljava/lang/IllegalStateException;",
    "Ljava/lang/IndexOutOfBoundsException;",
    "Ljava/lang/InterruptedException;",
    "Ljava/lang/LinkageError;",
    "Ljava/lang/NegativeArraySizeException;",
    "Ljava/lang/NoClassDefFoundError;",
    "Ljava/lang/NoSuchFieldError;",
    "Ljava/lang/NoSuchMethodError;",
    "Ljava/lang/NullPointerException;",
    "Ljava/lang/NumberFormatException;",
    "Ljava/lang/OutOfMemoryError;",
    "Ljava/lang/RuntimeException;",
    "Ljava/lang/StackOverflowError;",
    "Ljava/lang/StringIndexOutOfBoundsException;",
    "Ljava/lang/Throwable;",
    "Ljava/lang/UnsatisfiedLinkError;",
    "Ljava/lang/UnsupportedOperationException;",
    "Ljava/lang/VirtualMachineError;",
];

pub struct Vm<'d> {
    /// Boot DEXes first, the app DEX last. Class lookup walks this order.
    dexes: Vec<&'d Dex>,
    app_dex: DexIx,
    /// DEX whose indices the executing code belongs to.
    cur: DexIx,
    class_table: Vec<(DexIx, usize)>,
    class_ids: HashMap<(DexIx, usize), ClassId>,
    by_name: HashMap<String, Option<ClassId>>,
    pub heap: Heap,
    pub out: Box<dyn Write>,
    /// Print every call the interpreter makes, with the value it returned, up to `trace_budget`
    /// lines (`--trace`). Off by default: a normal run prints nothing.
    pub trace: bool,
    /// How many more calls the trace may print before it goes quiet. The bound is announced once.
    pub trace_budget: u64,
    pub max_steps: u64,
    /// Every executed instruction word counted by its exact 16 bits, when the `wordcount` feature is on and the run asked for
    /// it. Off is `None` and costs nothing: the dispatch arm is behind the same feature, so the shipped interpreter has no
    /// branch for this (docs/DECISIONS.md entry 796). The array is 65536 counters, so one run gives both the dynamic weight
    /// (the sum) and the distinct count (the nonzero entries) for the same word space the translator sees.
    #[cfg(feature = "wordcount")]
    pub words: Option<Vec<u64>>,
    pub max_depth: usize,
    pub native_stack_budget: usize,
    stack_anchor: usize,
    stack: Vec<u32>,
    natives: HashMap<String, NativeFn>,
    native_statics: HashMap<String, u64>,
    /// The native libraries this VM has loaded, and the `Java_*` entry points they export.
    pub libs: crate::natives::Libraries,
    /// One `java.lang.Class` object per class name, made the first time a static native method of that
    /// class is called and kept: `jclass` is one object per class, not one per call. Its size is bounded
    /// by the number of distinct classes a static native is called on, not by the number of calls, and
    /// it is a GC root (see `Vm::gc`), so a collection never frees the object a later call hands out.
    pub(crate) class_objects: HashMap<String, u32>,
    /// Shared boxes: the -128..127 cache of Integer/Long/Short/Byte, 0..127 of Character, both Booleans.
    box_cache: HashMap<(&'static str, i64), u32>,
    /// Handles the host holds across calls (the running Activity): extra GC roots.
    pub host_roots: Vec<u32>,
    /// What `SystemClock.uptimeMillis()` returns. The host sets it, so tests run on virtual time.
    pub uptime_ms: u64,
    /// The directory `java.io.File` sees as `/storage/emulated/0`: the only host directory the app
    /// can read or change. `None` means no sandbox, and every file operation answers "nothing there".
    pub file_root: Option<std::path::PathBuf>,
    /// The window's view tree, when the host has one (M4 4c). `android.view.ViewHost` natives use it.
    pub ui: Option<Box<dyn crate::ui::UiBridge>>,
    /// The app's resource table, when the host has one (M5). `android.content.res.Resources`
    /// natives use it.
    pub res: Option<Box<dyn crate::res::ResourcesBridge>>,
    statics: HashMap<StaticKey, u64>,
    strings: HashMap<(DexIx, u32), u32>,
    initialized: HashSet<usize>,
    class_cache: HashMap<usize, Rc<ClassData>>,
    def_by_type: HashMap<(DexIx, u32), ClassId>,
    sig_cache: HashMap<(DexIx, u32), Rc<str>>,
    super_cache: HashMap<String, Rc<Vec<String>>>,
    field_slots: HashMap<(DexIx, u32), usize>,
    inst_slots: HashMap<usize, usize>,
    static_keys: HashMap<(DexIx, u32), Option<StaticKey>>,
    caught: u32,
    /// The frames an exception in flight has left, innermost first, as `(Throwable handle, frames)`.
    /// Each frame is the method signature and the code-unit address in it where the exception was
    /// raised or passed through a call. Cleared when a frame catches the exception.
    unwind: (u32, Vec<String>),
    /// The frames of the last exception that came out of the VM uncaught, innermost first
    /// (docs/DECISIONS.md entry 43). Read it with [`Vm::uncaught_frames`].
    last_uncaught: Vec<String>,
    result: u64,
    steps: u64,
    depth: usize,
}

/// `Lcls;`, `name`, `(I[Ljava/lang/String;)V` as `void cls.name(int, java.lang.String[])`, the form of
/// Android's null-receiver message.
fn readable_method(class: &str, name: &str, proto: &str) -> String {
    fn ty(d: &str) -> (String, usize) {
        let mut dims = 0;
        let b = d.as_bytes();
        while dims < b.len() && b[dims] == b'[' {
            dims += 1;
        }
        let (base, len) = match b.get(dims) {
            Some(b'L') => match d[dims..].find(';') {
                Some(e) => (java_name(&d[dims..dims + e + 1]), dims + e + 1),
                None => (d[dims..].to_string(), d.len()),
            },
            Some(c) => (
                match c {
                    b'V' => "void",
                    b'Z' => "boolean",
                    b'B' => "byte",
                    b'S' => "short",
                    b'C' => "char",
                    b'I' => "int",
                    b'J' => "long",
                    b'F' => "float",
                    b'D' => "double",
                    _ => "?",
                }
                .to_string(),
                dims + 1,
            ),
            None => ("?".to_string(), dims),
        };
        (format!("{base}{}", "[]".repeat(dims)), len)
    }
    let (params, ret) = match proto.strip_prefix('(').and_then(|p| p.split_once(')')) {
        Some((p, r)) => (p, r),
        None => ("", "V"),
    };
    let mut list = Vec::new();
    let mut rest = params;
    while !rest.is_empty() {
        let (t, n) = ty(rest);
        if n == 0 {
            break;
        }
        list.push(t);
        rest = &rest[n..];
    }
    format!(
        "{} {}.{}({})",
        ty(ret).0,
        java_name(class),
        name,
        list.join(", ")
    )
}

fn arith(kind: u8, a: i32, b: i32) -> Result<i32, VmError> {
    Ok(match kind {
        0 => a.wrapping_add(b),
        1 => a.wrapping_sub(b),
        2 => a.wrapping_mul(b),
        3 | 4 if b == 0 => return Err(VmError::DivideByZero),
        3 => a.wrapping_div(b),
        4 => a.wrapping_rem(b),
        5 => a & b,
        6 => a | b,
        7 => a ^ b,
        8 => a.wrapping_shl(b as u32 & 31),
        9 => a.wrapping_shr(b as u32 & 31),
        10 => ((a as u32) >> (b as u32 & 31)) as i32,
        11 => b.wrapping_sub(a), // rsub: literal - register
        _ => return Err(VmError::Internal("bad arith kind".into())),
    })
}

fn arith64(kind: u8, a: i64, b: i64) -> Result<i64, VmError> {
    Ok(match kind {
        0 => a.wrapping_add(b),
        1 => a.wrapping_sub(b),
        2 => a.wrapping_mul(b),
        3 | 4 if b == 0 => return Err(VmError::DivideByZero),
        3 => a.wrapping_div(b),
        4 => a.wrapping_rem(b),
        5 => a & b,
        6 => a | b,
        7 => a ^ b,
        8 => a.wrapping_shl(b as u32 & 63),
        9 => a.wrapping_shr(b as u32 & 63),
        10 => ((a as u64) >> (b as u32 & 63)) as i64,
        _ => return Err(VmError::Internal("bad arith kind".into())),
    })
}

fn arith_f(kind: u8, a: f32, b: f32) -> f32 {
    match kind {
        0 => a + b,
        1 => a - b,
        2 => a * b,
        3 => a / b,
        _ => a % b,
    }
}

fn arith_d(kind: u8, a: f64, b: f64) -> f64 {
    match kind {
        0 => a + b,
        1 => a - b,
        2 => a * b,
        3 => a / b,
        _ => a % b,
    }
}

fn is_ref_desc(d: &str) -> bool {
    d.starts_with('L') || d.starts_with('[')
}

impl<'d> Vm<'d> {
    pub fn new(dex: &'d Dex) -> Vm<'d> {
        Self::with_output(dex, Box::new(std::io::stdout()))
    }

    pub fn with_output(dex: &'d Dex, out: Box<dyn Write>) -> Vm<'d> {
        Self::with_dexes(&[], dex, out)
    }

    /// A VM with boot DEXes. Boot classes win over app classes, and the app may not define a class
    /// in `java.*`, `javax.*` or `android.*` (see `forbidden_app_classes`).
    pub fn with_boot(boot: &'d [Dex], app: &'d Dex, out: Box<dyn Write>) -> Vm<'d> {
        Self::with_dexes(boot, app, out)
    }

    fn with_dexes(boot: &'d [Dex], app: &'d Dex, out: Box<dyn Write>) -> Vm<'d> {
        let mut dexes: Vec<&'d Dex> = boot.iter().collect();
        let app_dex = dexes.len() as DexIx;
        dexes.push(app);
        let mut vm = Vm {
            dexes,
            app_dex,
            cur: app_dex,
            class_table: Vec::new(),
            class_ids: HashMap::new(),
            by_name: HashMap::new(),
            heap: Heap::new(),
            out,
            trace: false,
            trace_budget: 0,
            max_steps: DEFAULT_MAX_STEPS,
            #[cfg(feature = "wordcount")]
            words: None,
            max_depth: MAX_DEPTH,
            native_stack_budget: DEFAULT_NATIVE_STACK,
            stack_anchor: 0,
            stack: vec![],
            natives: HashMap::new(),
            native_statics: HashMap::new(),
            libs: crate::natives::Libraries::new(),
            class_objects: HashMap::new(),
            box_cache: HashMap::new(),
            host_roots: Vec::new(),
            uptime_ms: 0,
            file_root: None,
            ui: None,
            res: None,
            statics: HashMap::new(),
            strings: HashMap::new(),
            initialized: HashSet::new(),
            class_cache: HashMap::new(),
            def_by_type: HashMap::new(),
            sig_cache: HashMap::new(),
            super_cache: HashMap::new(),
            field_slots: HashMap::new(),
            inst_slots: HashMap::new(),
            static_keys: HashMap::new(),
            caught: 0,
            unwind: (0, Vec::new()),
            last_uncaught: Vec::new(),
            result: 0,
            steps: 0,
            depth: 0,
        };
        crate::natives::register(&mut vm);
        vm
    }

    /// Descriptors the app DEX defines in a platform namespace. Empty is the only acceptable answer.
    pub fn forbidden_app_classes(app: &Dex) -> Vec<String> {
        app.class_defs
            .iter()
            .map(|c| app.type_name(c.class_idx))
            .filter(|n| is_platform_ns(n))
            .collect()
    }

    /// DEX whose indices the executing code uses.
    fn dex(&self) -> &'d Dex {
        self.dexes[self.cur as usize]
    }

    fn dex_at(&self, ix: DexIx) -> &'d Dex {
        self.dexes[ix as usize]
    }

    /// DEX that defines a class.
    fn cdex(&self, id: ClassId) -> &'d Dex {
        self.dexes[self.class_table[id].0 as usize]
    }

    fn cdef(&self, id: ClassId) -> &'d anyandroid_dex::ClassDef {
        &self.cdex(id).class_defs[self.class_table[id].1]
    }

    fn intern_class(&mut self, dex: DexIx, def: usize) -> ClassId {
        if let Some(id) = self.class_ids.get(&(dex, def)) {
            return *id;
        }
        let id = self.class_table.len();
        self.class_table.push((dex, def));
        self.class_ids.insert((dex, def), id);
        id
    }

    /// Native method registry: key is the full signature, e.g. `Ljava/lang/String;->length()I`.
    pub fn register_native(&mut self, sig: &str, f: NativeFn) {
        self.natives.insert(sig.to_string(), f);
    }

    /// Allow deep recursion. Only call this when running inside [`on_big_stack`].
    pub fn use_big_stack_budget(&mut self) {
        self.native_stack_budget = BIG_STACK - (64 << 20);
        self.max_depth = 4000;
    }

    pub fn new_string(&mut self, s: &str) -> Result<u32, VmError> {
        self.heap.alloc(Obj::Str(s.encode_utf16().collect()))
    }

    /// `X.valueOf(v)` for the built-in boxes. Like the JVM, values in the cache range come back as the
    /// same object every time (so `==` on them is true); everything else is a fresh box.
    /// `v` is the value sign-extended to 64 bits (zero-extended for `Character`).
    pub fn box_value(&mut self, class: &'static str, v: u64) -> Result<u32, VmError> {
        let sv = v as i64;
        let cached = match class {
            "Ljava/lang/Boolean;" => v <= 1,
            "Ljava/lang/Character;" => v <= 127,
            _ => (-128..=127).contains(&sv),
        };
        if cached {
            if let Some(h) = self.box_cache.get(&(class, sv)) {
                return Ok(*h);
            }
        }
        let h = self.heap.alloc(Obj::Boxed {
            class: class.into(),
            v,
        })?;
        if cached {
            self.box_cache.insert((class, sv), h);
        }
        Ok(h)
    }

    pub fn new_string_u16(&mut self, u: Vec<u16>) -> Result<u32, VmError> {
        self.heap.alloc(Obj::Str(u))
    }

    /// Conservative collection: roots are the whole register stack plus interned strings, statics and
    /// native statics. Safe only between instructions or calls (not from inside a native).
    pub fn gc(&mut self) -> usize {
        let mut roots: Vec<u32> = self.stack.clone();
        for v in self.statics.values().chain(self.native_statics.values()) {
            roots.push(*v as u32);
            roots.push((*v >> 32) as u32);
        }
        roots.extend(self.strings.values());
        roots.extend(self.box_cache.values());
        // The class objects a static native was called with: kept, so they are roots.
        roots.extend(self.class_objects.values());
        roots.extend(self.host_roots.iter());
        roots.push(self.result as u32);
        roots.push(self.caught);
        self.heap.collect(&roots)
    }

    fn class_data(&mut self, id: ClassId) -> Result<Rc<ClassData>, VmError> {
        if let Some(c) = self.class_cache.get(&id) {
            return Ok(c.clone());
        }
        let (dex, def) = self.class_table[id];
        let cd = Rc::new(
            self.dexes[dex as usize]
                .class_data(def)
                .map_err(|e| VmError::Dex(e.to_string()))?,
        );
        self.class_cache.insert(id, cd.clone());
        Ok(cd)
    }

    fn def_of_type(&mut self, type_idx: u32) -> Option<ClassId> {
        if let Some(id) = self.def_by_type.get(&(self.cur, type_idx)) {
            return Some(*id);
        }
        let name = self.dex().type_name(type_idx);
        let id = self.def_of_name(&name)?;
        self.def_by_type.insert((self.cur, type_idx), id);
        Some(id)
    }

    fn def_of_type_in(&mut self, dex: DexIx, type_idx: u32) -> Option<ClassId> {
        if let Some(id) = self.def_by_type.get(&(dex, type_idx)) {
            return Some(*id);
        }
        let name = self.dex_at(dex).type_name(type_idx);
        let id = self.def_of_name(&name)?;
        self.def_by_type.insert((dex, type_idx), id);
        Some(id)
    }

    /// Class lookup: boot DEXes first, then the app DEX. A platform class the app tries to define is
    /// ignored, so the boot copy always wins.
    fn def_of_name(&mut self, name: &str) -> Option<ClassId> {
        if let Some(hit) = self.by_name.get(name) {
            return *hit;
        }
        let found = self.lookup_class(name);
        self.by_name.insert(name.to_string(), found);
        found
    }

    fn lookup_class(&mut self, name: &str) -> Option<ClassId> {
        for ix in 0..self.dexes.len() {
            if let Some(def) = self.dexes[ix].find_class(name) {
                if ix as DexIx == self.app_dex && is_platform_ns(name) {
                    return None;
                }
                return Some(self.intern_class(ix as DexIx, def));
            }
        }
        None
    }

    // ----- type hierarchy -----------------------------------------------------------------

    /// All supertypes of `name` (including itself and `Ljava/lang/Object;`).
    fn supers_of(&mut self, name: &str) -> Rc<Vec<String>> {
        if let Some(v) = self.super_cache.get(name) {
            return v.clone();
        }
        let mut out: Vec<String> = vec![];
        if name.starts_with('[') {
            out.push(name.to_string());
            out.push("Ljava/lang/Object;".into());
            out.push("Ljava/lang/Cloneable;".into());
            out.push("Ljava/io/Serializable;".into());
        } else {
            let mut queue = vec![name.to_string()];
            while let Some(n) = queue.pop() {
                if out.contains(&n) {
                    continue;
                }
                out.push(n.clone());
                if let Some(id) = self.def_of_name(&n) {
                    let (dex, local) = self.class_table[id];
                    let d = self.dexes[dex as usize];
                    let sup = d.class_defs[local].super_idx;
                    if sup != NO_INDEX {
                        queue.push(d.type_name(sup));
                    }
                    for i in d.interfaces(local).unwrap_or_default() {
                        queue.push(d.type_name(i));
                    }
                } else {
                    for s in builtin_supers(&n) {
                        queue.push((*s).to_string());
                    }
                }
            }
            if !out.iter().any(|s| s == "Ljava/lang/Object;") {
                out.push("Ljava/lang/Object;".into());
            }
        }
        let rc = Rc::new(out);
        self.super_cache.insert(name.to_string(), rc.clone());
        rc
    }

    pub fn instance_of(&mut self, name: &str, target: &str) -> bool {
        if name == target || target == "Ljava/lang/Object;" {
            return true;
        }
        if let Some(en) = name.strip_prefix('[') {
            if let Some(et) = target.strip_prefix('[') {
                return is_ref_desc(en) && is_ref_desc(et) && self.instance_of(en, et);
            }
            return matches!(target, "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;");
        }
        self.supers_of(name).iter().any(|s| s == target)
    }

    pub fn class_name(&self, h: u32) -> Result<String, VmError> {
        Ok(match self.heap.get(h)? {
            Obj::Str(_) => "Ljava/lang/String;".into(),
            Obj::Builder(_) => "Ljava/lang/StringBuilder;".into(),
            Obj::Instance { class, .. } => class.clone(),
            Obj::PrintStream { .. } => "Ljava/io/PrintStream;".into(),
            Obj::Array { desc, .. } | Obj::WideArray { desc, .. } => desc.clone(),
            Obj::Throwable { class, .. } | Obj::Boxed { class, .. } => class.clone(),
            Obj::ClassRef(_) => "Ljava/lang/Class;".into(),
        })
    }

    fn is_throwable_name(&mut self, name: &str) -> bool {
        self.instance_of(name, "Ljava/lang/Throwable;")
    }

    // ----- exceptions -----------------------------------------------------------------------

    pub fn new_throwable(&mut self, class: &str, msg: Option<&str>) -> Result<u32, VmError> {
        let m = match msg {
            Some(s) => self.new_string(s)?,
            None => 0,
        };
        self.heap.alloc(Obj::Throwable {
            class: class.to_string(),
            msg: m,
            cause: 0,
        })
    }

    /// Turn a catchable VM error into a Throwable object handle. Non-catchable errors are returned as is.
    #[allow(clippy::wrong_self_convention)]
    fn into_throwable(&mut self, e: VmError) -> Result<u32, VmError> {
        match e {
            VmError::Thrown(h) => Ok(h),
            VmError::NullPointer => self.new_throwable("Ljava/lang/NullPointerException;", None),
            VmError::DivideByZero => {
                self.new_throwable("Ljava/lang/ArithmeticException;", Some("divide by zero"))
            }
            VmError::Java { class, msg } => self.new_throwable(&class, msg.as_deref()),
            other => Err(other),
        }
    }

    fn throwable_slots(&self, h: u32) -> Result<(u32, u32), VmError> {
        match self.heap.get(h)? {
            Obj::Throwable { msg, cause, .. } => Ok((*msg, *cause)),
            Obj::Instance { fields, .. } if fields.len() >= 2 => Ok((fields[0], fields[1])),
            _ => Err(VmError::Internal("not a Throwable".into())),
        }
    }

    fn set_throwable_slot(&mut self, h: u32, which: usize, v: u32) -> Result<(), VmError> {
        match self.heap.get_mut(h)? {
            Obj::Throwable { msg, cause, .. } => {
                if which == 0 {
                    *msg = v
                } else {
                    *cause = v
                }
                Ok(())
            }
            Obj::Instance { fields, .. } if fields.len() >= 2 => {
                fields[which] = v;
                Ok(())
            }
            _ => Err(VmError::Internal("not a Throwable".into())),
        }
    }

    /// Message and class of a Throwable, for error reports.
    pub fn describe_throwable(&mut self, h: u32) -> (String, String) {
        let class = self
            .class_name(h)
            .map(|c| java_name(&c))
            .unwrap_or_else(|_| "?".into());
        let msg = match self.throwable_slots(h) {
            Ok((m, _)) if m != 0 => self.display(m).unwrap_or_default(),
            _ => String::new(),
        };
        (class, msg)
    }

    fn find_handler(
        &mut self,
        code: &CodeItem,
        pc: usize,
        exc: u32,
    ) -> Result<Option<usize>, VmError> {
        let cname = self.class_name(exc)?;
        for t in &code.tries {
            if (pc as u64) < t.start as u64 || (pc as u64) >= t.start as u64 + t.count as u64 {
                continue;
            }
            let Some(h) = code.handlers.iter().find(|h| h.off == t.handler_off) else {
                continue;
            };
            for (ty, addr) in &h.catches {
                let tn = self.dex().type_name(*ty);
                if self.instance_of(&cname, &tn) {
                    return Ok(Some(*addr as usize));
                }
            }
            if let Some(a) = h.catch_all {
                return Ok(Some(a as usize));
            }
        }
        Ok(None)
    }

    // ----- text conversion ------------------------------------------------------------------

    /// `String.valueOf(Object)`: text of any object, calling a DEX `toString()` when there is one.
    pub fn display(&mut self, h: u32) -> Result<String, VmError> {
        if h == 0 {
            return Ok("null".into());
        }
        let obj = self.heap.get(h)?.clone();
        Ok(match obj {
            Obj::Str(u) | Obj::Builder(u) => String::from_utf16_lossy(&u),
            Obj::Boxed { class, v } => match class.as_str() {
                "Ljava/lang/Integer;" | "Ljava/lang/Short;" | "Ljava/lang/Byte;" => {
                    (v as i32).to_string()
                }
                "Ljava/lang/Long;" => (v as i64).to_string(),
                "Ljava/lang/Boolean;" => (v != 0).to_string(),
                "Ljava/lang/Character;" => String::from_utf16_lossy(&[v as u16]),
                _ => format!("{}@{h:x}", java_name(&class)),
            },
            Obj::Throwable { class, msg, .. } => {
                let n = java_name(&class);
                if msg == 0 {
                    n
                } else {
                    format!("{n}: {}", self.display(msg)?)
                }
            }
            Obj::ClassRef(c) => format!("class {}", java_name(&c)),
            Obj::Instance { class, .. } => {
                if let Some((def, m)) =
                    self.find_by_name(&class, "toString", "()Ljava/lang/String;")?
                {
                    if let Some(code) = &m.code {
                        let (dix, _) = self.class_table[def];
                        let sig = self.sig_in(dix, m.method_idx);
                        let r = self.execute(dix, code, &[h], &sig)?;
                        return self.display(r.unwrap_or(0) as u32);
                    }
                }
                let cname = class.clone();
                if self.is_throwable_name(&cname) {
                    let (m, _) = self.throwable_slots(h)?;
                    let n = java_name(&cname);
                    if m == 0 {
                        n
                    } else {
                        format!("{n}: {}", self.display(m)?)
                    }
                } else {
                    format!("{}@{h:x}", java_name(&cname))
                }
            }
            other => format!("{}@{h:x}", java_name(&self.class_name_of_obj(&other))),
        })
    }

    fn class_name_of_obj(&self, o: &Obj) -> String {
        match o {
            Obj::Array { desc, .. } | Obj::WideArray { desc, .. } => desc.clone(),
            Obj::PrintStream { .. } => "Ljava/io/PrintStream;".into(),
            _ => "Ljava/lang/Object;".into(),
        }
    }

    /// Find a method by name and proto string, walking the class chain of a DEX class.
    /// Resolve `name` + `proto` starting at a class descriptor, walking superclasses and interfaces.
    pub(crate) fn find_by_name(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
    ) -> Result<Option<(ClassId, EncodedMethod)>, VmError> {
        self.resolve_named(class, name, proto)
    }

    /// Whether this VM can name a class, which is what a native's `FindClass` asks before it is handed a `Class` object.
    ///
    /// Three ways to be known, and each is a way this VM can answer for the name: the class is defined in a DEX this VM
    /// has, a native is registered on it, or it is one of the throwable classes this VM constructs by name when it raises.
    /// A name that is none of those is a name this VM cannot answer for, and a `Class` object for it would be a plausible
    /// wrong value.
    pub(crate) fn knows_class(&mut self, descriptor: &str) -> bool {
        if self.def_of_name(descriptor).is_some() {
            return true;
        }
        if THROWABLE_CLASSES.contains(&descriptor) {
            return true;
        }
        self.natives.keys().any(|key| {
            key.strip_prefix(descriptor)
                .map(|rest| rest.starts_with("->"))
                .unwrap_or(false)
        })
    }

    /// Whether a class has a method of this name under any signature, which is the difference between a native being
    /// told `NoSuchMethodError` because the name is absent and being told it because the signature is.
    pub(crate) fn has_method_named(&mut self, descriptor: &str, name: &str) -> bool {
        if self.natives.keys().any(|key| {
            match key
                .strip_prefix(descriptor)
                .and_then(|r| r.strip_prefix("->"))
            {
                Some(rest) => rest.split('(').next() == Some(name),
                None => false,
            }
        }) {
            return true;
        }
        let Some(id) = self.def_of_name(descriptor) else {
            return false;
        };
        let Ok(cd) = self.class_data(id) else {
            return false;
        };
        let (dex, _) = self.class_table[id];
        let d = self.dexes[dex as usize];
        cd.direct_methods
            .iter()
            .chain(cd.virtual_methods.iter())
            .any(|m| d.string(d.methods[m.method_idx as usize].name_idx) == name)
    }

    /// Call a static DEX method by class descriptor, name and proto (for natives that need app code).
    pub fn call_static(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
        args: &[u32],
    ) -> Result<Option<u64>, VmError> {
        let Some((def, m)) = self.find_by_name(class, name, proto)? else {
            // A framework class the loaded DEX does not define: a real application calls these, and the tree registers the
            // ones it answers itself. Consulted here rather than only after a definition is found, because a class with no
            // definition never reaches the native table at all, and a registered native that is never reached is a table
            // entry that changes nothing (docs/DECISIONS.md entry 839). Nothing registered still refuses, by name.
            if let Some(f) = self.builtin_native(class, name, proto) {
                return f(self, args);
            }
            return Err(VmError::UnresolvedMethod(format!("{class}->{name}{proto}")));
        };
        self.ensure_init(def)?;
        if m.access & ACC_NATIVE != 0 {
            let declaring = self.declaring_class(def);
            if let Some(f) = self.builtin_native(&declaring, name, proto) {
                return f(self, args);
            }
            return self.call_java_native(&declaring, name, proto, true, args);
        }
        let (dix, _) = self.class_table[def];
        let sig = self.sig_in(dix, m.method_idx);
        let code = m
            .code
            .as_ref()
            .ok_or_else(|| VmError::UnresolvedMethod(format!("{sig} (abstract or native)")))?;
        self.execute(dix, code, args, &sig)
    }

    /// The built-in native registered for a method, if this VM implements it itself. Consulted before
    /// a loaded library, so a library cannot shadow a native this tree provides.
    fn builtin_native(&self, class: &str, name: &str, proto: &str) -> Option<NativeFn> {
        self.natives
            .get(&format!("{class}->{name}{proto}"))
            .copied()
    }

    /// The descriptor of the class that declares a method: the class a `Java_*` symbol is named after,
    /// which is not the receiver's class when a subclass inherits a native method.
    fn declaring_class(&self, id: ClassId) -> String {
        let dex = self.cdex(id);
        dex.type_name(self.cdef(id).class_idx)
    }

    /// Keep the frames of an exception that left the VM uncaught, for [`Vm::uncaught_frames`].
    fn note_uncaught(&mut self, h: u32) {
        self.last_uncaught = if self.unwind.0 == h {
            std::mem::take(&mut self.unwind.1)
        } else {
            Vec::new()
        };
        self.unwind = (0, Vec::new());
    }

    /// The frames of the last uncaught exception, innermost first, each `Lcls;->name(proto)ret +0xPC`
    /// (the method and the code-unit address in it). Empty when it was not raised by Java code.
    pub fn uncaught_frames(&self) -> &[String] {
        &self.last_uncaught
    }

    /// Turn an exception that left the interpreter into `VmError::Uncaught` (what `run_static` does).
    pub fn uncaught<T>(&mut self, r: Result<T, VmError>) -> Result<T, VmError> {
        match r {
            Err(VmError::Thrown(h)) => {
                let (class, message) = self.describe_throwable(h);
                self.note_uncaught(h);
                Err(VmError::Uncaught { class, message })
            }
            Err(e @ (VmError::NullPointer | VmError::DivideByZero | VmError::Java { .. })) => {
                match self.into_throwable(e) {
                    Ok(h) => {
                        let (class, message) = self.describe_throwable(h);
                        self.note_uncaught(h);
                        Err(VmError::Uncaught { class, message })
                    }
                    Err(e) => Err(e),
                }
            }
            other => other,
        }
    }

    /// Create an object of a DEX class and run its no-argument constructor (host side of `new`).
    pub fn new_object(&mut self, class_desc: &str) -> Result<u32, VmError> {
        let r = self.new_object_inner(class_desc);
        self.uncaught(r)
    }

    fn new_object_inner(&mut self, class_desc: &str) -> Result<u32, VmError> {
        let def = self
            .def_of_name(class_desc)
            .ok_or_else(|| VmError::UnresolvedClass(class_desc.into()))?;
        self.ensure_init(def)?;
        let n = self.instance_slots(def)?;
        let h = self.heap.alloc(Obj::Instance {
            class: class_desc.to_string(),
            fields: vec![0; n],
        })?;
        self.host_roots.push(h);
        let r = self.call_virtual_inner(h, "<init>", "()V", &[]);
        self.host_roots.pop();
        r?;
        Ok(h)
    }

    /// Call a method on an object by name and proto, dispatching on the object's own class
    /// (the host side of `invoke-virtual`). Uncaught Java exceptions become `VmError::Uncaught`.
    pub fn call_virtual(
        &mut self,
        recv: u32,
        name: &str,
        proto: &str,
        args: &[u32],
    ) -> Result<Option<u64>, VmError> {
        let r = self.call_virtual_inner(recv, name, proto, args);
        self.uncaught(r)
    }

    fn call_virtual_inner(
        &mut self,
        recv: u32,
        name: &str,
        proto: &str,
        args: &[u32],
    ) -> Result<Option<u64>, VmError> {
        let class = self.class_name(recv)?;
        let Some((def, m)) = self.find_by_name(&class, name, proto)? else {
            // The same fallback as the static path, for a framework class with no definition in the loaded DEX: the
            // receiver goes first, as it does for every other native call (docs/DECISIONS.md entry 839).
            if let Some(f) = self.builtin_native(&class, name, proto) {
                let mut all = vec![recv];
                all.extend_from_slice(args);
                return f(self, &all);
            }
            return Err(VmError::UnresolvedMethod(format!("{class}->{name}{proto}")));
        };
        if m.access & ACC_NATIVE != 0 {
            let declaring = self.declaring_class(def);
            let mut all = vec![recv];
            all.extend_from_slice(args);
            if let Some(f) = self.builtin_native(&declaring, name, proto) {
                return f(self, &all);
            }
            return self.call_java_native(&declaring, name, proto, false, &all);
        }
        let (dix, _) = self.class_table[def];
        let sig = self.sig_in(dix, m.method_idx);
        let code = m
            .code
            .as_ref()
            .ok_or_else(|| VmError::UnresolvedMethod(format!("{sig} (abstract or native)")))?;
        let mut all = vec![recv];
        all.extend_from_slice(args);
        self.execute(dix, code, &all, &sig)
    }

    // ----- method resolution ----------------------------------------------------------------

    fn find_in_class(
        &mut self,
        id: ClassId,
        name: &str,
        proto: &str,
    ) -> Result<Option<EncodedMethod>, VmError> {
        let (dex, _) = self.class_table[id];
        let d = self.dexes[dex as usize];
        let cd = self.class_data(id)?;
        for m in cd.direct_methods.iter().chain(cd.virtual_methods.iter()) {
            let mid = &d.methods[m.method_idx as usize];
            if d.string(mid.name_idx) == name
                && d.proto_sig(mid.proto_idx as u32).ok().as_deref() == Some(proto)
                && (m.code.is_some() || m.access & ACC_NATIVE != 0)
            {
                return Ok(Some(m.clone()));
            }
        }
        Ok(None)
    }

    /// Resolve a method in a class, its superclasses, then (for default methods) their interfaces.
    /// Resolve a method by name from a class descriptor: the class, its superclasses, then interface
    /// default methods. Names and protos are compared as strings, so this works across DEX files.
    fn resolve_named(
        &mut self,
        start: &str,
        name: &str,
        proto: &str,
    ) -> Result<Option<(ClassId, EncodedMethod)>, VmError> {
        let mut cur = start.to_string();
        let mut chain: Vec<ClassId> = vec![];
        for _ in 0..64 {
            let Some(id) = self.def_of_name(&cur) else {
                break;
            };
            chain.push(id);
            if let Some(m) = self.find_in_class(id, name, proto)? {
                return Ok(Some((id, m)));
            }
            let sup = self.cdef(id).super_idx;
            if sup == NO_INDEX {
                break;
            }
            cur = self.cdex(id).type_name(sup);
        }
        let mut queue: Vec<ClassId> = chain;
        let mut seen: HashSet<ClassId> = HashSet::new();
        while let Some(id) = queue.pop() {
            let (dex, local) = self.class_table[id];
            let d = self.dexes[dex as usize];
            for it in d.interfaces(local).unwrap_or_default() {
                if let Some(idef) = self.def_of_type_in(dex, it) {
                    if seen.insert(idef) {
                        if let Some(m) = self.find_in_class(idef, name, proto)? {
                            return Ok(Some((idef, m)));
                        }
                        queue.push(idef);
                    }
                }
            }
        }
        Ok(None)
    }

    // ----- class initialisation, fields ---------------------------------------------------

    fn ensure_init(&mut self, id: ClassId) -> Result<(), VmError> {
        if !self.initialized.insert(id) {
            return Ok(());
        }
        let (dex, local) = self.class_table[id];
        let d = self.dexes[dex as usize];
        let sup = d.class_defs[local].super_idx;
        if sup != NO_INDEX {
            if let Some(sd) = self.def_of_type_in(dex, sup) {
                self.ensure_init(sd)?;
            }
        }
        let cd = self.class_data(id)?;
        let vals = d
            .static_values(local)
            .map_err(|e| VmError::Dex(e.to_string()))?;
        for (i, v) in vals.iter().enumerate() {
            let Some((fi, _)) = cd.static_fields.get(i) else {
                break;
            };
            let fid = d.fields[*fi as usize];
            let raw: u64 = match v {
                EncVal::Int(n) => *n as u64,
                EncVal::Float(b) => *b as u64,
                EncVal::Double(b) => *b,
                EncVal::Bool(b) => *b as u64,
                EncVal::String(idx) => self.string_handle_in(dex, *idx)? as u64,
                EncVal::Null | EncVal::Type(_) | EncVal::Other => 0,
            };
            self.statics.insert((id, fid.name_idx, fid.type_idx), raw);
        }
        for m in &cd.direct_methods {
            let mid = &d.methods[m.method_idx as usize];
            if d.string(mid.name_idx) == "<clinit>" {
                if let Some(code) = &m.code {
                    let sig = self.sig_in(dex, m.method_idx);
                    self.execute(dex, code, &[], &sig)?;
                }
            }
        }
        Ok(())
    }

    fn type_words_in(&self, dex: DexIx, type_idx: u16) -> usize {
        let n = self.dex_at(dex).type_name(type_idx as u32);
        if n == "J" || n == "D" {
            2
        } else {
            1
        }
    }

    fn instance_slots(&mut self, id: ClassId) -> Result<usize, VmError> {
        if let Some(n) = self.inst_slots.get(&id) {
            return Ok(*n);
        }
        let (dex, local) = self.class_table[id];
        let d = self.dexes[dex as usize];
        let sup = d.class_defs[local].super_idx;
        let mut n = 0;
        if sup != NO_INDEX {
            n = match self.def_of_type_in(dex, sup) {
                Some(sd) => self.instance_slots(sd)?,
                None => {
                    let nm = d.type_name(sup);
                    if self.is_throwable_name(&nm) {
                        2
                    } else {
                        0
                    }
                }
            };
        }
        let cd = self.class_data(id)?;
        for (fi, _) in &cd.instance_fields {
            n += self.type_words_in(dex, d.fields[*fi as usize].type_idx);
        }
        self.inst_slots.insert(id, n);
        Ok(n)
    }

    /// Slot index of an instance field in `Obj::Instance::fields`.
    fn field_slot(&mut self, fi: u32) -> Result<usize, VmError> {
        let key = (self.cur, fi);
        if let Some(s) = self.field_slots.get(&key) {
            return Ok(*s);
        }
        let fid = *self
            .dex()
            .fields
            .get(fi as usize)
            .ok_or_else(|| VmError::BadCode("field index".into()))?;
        let fname = self.dex().string(fid.name_idx);
        let ftype = self.dex().type_name(fid.type_idx as u32);
        let mut type_idx = fid.class_idx as u32;
        for _ in 0..64 {
            let Some(id) = self.def_of_type(type_idx) else {
                break;
            };
            let (dex, local) = self.class_table[id];
            let d = self.dexes[dex as usize];
            let sup = d.class_defs[local].super_idx;
            let mut slot = if sup == NO_INDEX {
                0
            } else {
                match self.def_of_type_in(dex, sup) {
                    Some(sd) => self.instance_slots(sd)?,
                    None => {
                        let nm = d.type_name(sup);
                        if self.is_throwable_name(&nm) {
                            2
                        } else {
                            0
                        }
                    }
                }
            };
            let cd = self.class_data(id)?;
            for (ofi, _) in &cd.instance_fields {
                let of = d.fields[*ofi as usize];
                if d.string(of.name_idx) == fname && d.type_name(of.type_idx as u32) == ftype {
                    self.field_slots.insert(key, slot);
                    return Ok(slot);
                }
                slot += self.type_words_in(dex, of.type_idx);
            }
            if sup == NO_INDEX {
                break;
            }
            type_idx = sup;
        }
        Err(VmError::UnresolvedField(
            self.dex().field_sig(fi).unwrap_or_default(),
        ))
    }

    /// The (declaring class, name, type) key of a static field, or None if it is not defined in this DEX.
    fn static_key(&mut self, fi: u32) -> Result<Option<StaticKey>, VmError> {
        let key = (self.cur, fi);
        if let Some(k) = self.static_keys.get(&key) {
            return Ok(*k);
        }
        let fid = *self
            .dex()
            .fields
            .get(fi as usize)
            .ok_or_else(|| VmError::BadCode("field index".into()))?;
        let fname = self.dex().string(fid.name_idx);
        let ftype = self.dex().type_name(fid.type_idx as u32);
        let mut queue: Vec<ClassId> = self.def_of_type(fid.class_idx as u32).into_iter().collect();
        let mut seen: HashSet<ClassId> = HashSet::new();
        let mut found = None;
        while let Some(id) = queue.pop() {
            if !seen.insert(id) {
                continue;
            }
            let (dex, local) = self.class_table[id];
            let d = self.dexes[dex as usize];
            let cd = self.class_data(id)?;
            let mut hit = None;
            for (f, _) in &cd.static_fields {
                let o = d.fields[*f as usize];
                if d.string(o.name_idx) == fname && d.type_name(o.type_idx as u32) == ftype {
                    hit = Some((id, o.name_idx, o.type_idx));
                    break;
                }
            }
            if let Some(k) = hit {
                found = Some(k);
                break;
            }
            let sup = d.class_defs[local].super_idx;
            if sup != NO_INDEX {
                if let Some(sd) = self.def_of_type_in(dex, sup) {
                    queue.push(sd);
                }
            }
            for it in d.interfaces(local).unwrap_or_default() {
                if let Some(idef) = self.def_of_type_in(dex, it) {
                    queue.push(idef);
                }
            }
        }
        self.static_keys.insert(key, found);
        Ok(found)
    }

    fn sig(&mut self, midx: u32) -> Rc<str> {
        self.sig_in(self.cur, midx)
    }

    fn sig_in(&mut self, dex: DexIx, midx: u32) -> Rc<str> {
        if let Some(s) = self.sig_cache.get(&(dex, midx)) {
            return s.clone();
        }
        let s: Rc<str> = self
            .dex_at(dex)
            .method_sig(midx)
            .unwrap_or_else(|_| format!("method#{midx}"))
            .into();
        self.sig_cache.insert((dex, midx), s.clone());
        s
    }

    // ----- entry points -----------------------------------------------------------------------

    /// Start counting executed instruction words (`--words`). Nothing is counted until this is called, and the feature
    /// must be compiled in: without it there is no counter and no branch (docs/DECISIONS.md entry 796).
    #[cfg(feature = "wordcount")]
    pub fn start_word_count(&mut self) {
        self.words = Some(vec![0u64; 65536]);
    }

    /// The counters, when a run asked for them: index is the 16-bit instruction word.
    #[cfg(feature = "wordcount")]
    pub fn word_counts(&self) -> Option<&[u64]> {
        self.words.as_deref()
    }

    /// Run `public static void main(String[])` of the class with this descriptor (`Lpkg/Main;`).
    pub fn run_main(&mut self, class_desc: &str) -> Result<(), VmError> {
        self.run_static(class_desc, "main", "([Ljava/lang/String;)V", &[0])?;
        Ok(())
    }

    /// Run a static method by class descriptor, name and proto (for example `()I`).
    /// A Java exception that nothing catches comes back as `VmError::Uncaught`.
    pub fn run_static(
        &mut self,
        class_desc: &str,
        name: &str,
        proto: &str,
        args: &[u32],
    ) -> Result<Option<u64>, VmError> {
        let r = self.run_static_inner(class_desc, name, proto, args);
        match r {
            Err(VmError::Thrown(h)) => {
                let (class, message) = self.describe_throwable(h);
                self.note_uncaught(h);
                Err(VmError::Uncaught { class, message })
            }
            Err(e @ (VmError::NullPointer | VmError::DivideByZero | VmError::Java { .. })) => {
                match self.into_throwable(e) {
                    Ok(h) => {
                        let (class, message) = self.describe_throwable(h);
                        self.note_uncaught(h);
                        Err(VmError::Uncaught { class, message })
                    }
                    Err(e) => Err(e),
                }
            }
            other => other,
        }
    }

    fn run_static_inner(
        &mut self,
        class_desc: &str,
        name: &str,
        proto: &str,
        args: &[u32],
    ) -> Result<Option<u64>, VmError> {
        let id = self
            .def_of_name(class_desc)
            .ok_or_else(|| VmError::UnresolvedClass(class_desc.into()))?;
        let (dex, _) = self.class_table[id];
        let d = self.dexes[dex as usize];
        let cd = self.class_data(id)?;
        for m in &cd.direct_methods {
            let mid = &d.methods[m.method_idx as usize];
            let ok = d.string(mid.name_idx) == name
                && d.proto_sig(mid.proto_idx as u32)
                    .map_err(|e| VmError::Dex(e.to_string()))?
                    == proto;
            if ok {
                let code = m
                    .code
                    .as_ref()
                    .ok_or_else(|| VmError::BadCode("method has no code".into()))?;
                self.ensure_init(id)?;
                let sig = self.sig_in(dex, m.method_idx);
                return self.execute(dex, code, args, &sig);
            }
        }
        Err(VmError::UnresolvedMethod(format!(
            "{class_desc}->{name}{proto}"
        )))
    }

    // ----- calls ------------------------------------------------------------------------------

    /// Print one line per call, then call the real thing. A development instrument
    /// (docs/DECISIONS.md entry 55): it says which calls the run actually made and what we returned,
    /// which a static read of the bytecode cannot say. Bounded, and the bound announces itself.
    fn invoke(&mut self, op: u8, midx: u32, args: Vec<u32>) -> Result<Option<u64>, VmError> {
        // Only calls the app itself makes: a call executed while the boot dex is running is the
        // framework's own work (regex compilation, string handling), not something the app asked us
        // for, and tracing it would spend the whole budget before onCreate.
        if !self.trace || self.trace_budget == 0 || self.cur != self.app_dex {
            return self.invoke_inner(op, midx, args);
        }
        self.trace_budget -= 1;
        let last = self.trace_budget == 0;
        let sig = self.sig(midx);
        let r = self.invoke_inner(op, midx, args);
        match &r {
            Ok(Some(v)) => eprintln!("trace: {sig} -> {v}"),
            Ok(None) => eprintln!("trace: {sig} -> void"),
            Err(e) => eprintln!("trace: {sig} -> error {e}"),
        }
        if last {
            eprintln!("trace: bound reached; every later call is silent");
        }
        r
    }

    fn invoke_inner(&mut self, op: u8, midx: u32, args: Vec<u32>) -> Result<Option<u64>, VmError> {
        let d = self.dex();
        let id = *d
            .methods
            .get(midx as usize)
            .ok_or_else(|| VmError::BadCode("method index".into()))?;
        let is_virtual = matches!(op, 0x6e | 0x72 | 0x74 | 0x78);
        let is_static = matches!(op, 0x71 | 0x77);
        let need = d
            .proto_arg_words(id.proto_idx as u32)
            .map_err(|e| VmError::Dex(e.to_string()))?
            + usize::from(!is_static);
        if args.len() != need {
            return Err(VmError::BadCode(format!(
                "call passes {} argument words, method takes {need}",
                args.len()
            )));
        }
        let name = d.string(id.name_idx);
        let proto = d
            .proto_sig(id.proto_idx as u32)
            .map_err(|e| VmError::Dex(e.to_string()))?;
        let mut start = d.type_name(id.class_idx as u32);
        let mut recv_class: Option<String> = None;
        // The declaring class of a DEX-declared native method, when the resolution found one: the
        // built-in natives are consulted first and the loaded libraries after them.
        let mut native_class: Option<String> = None;
        if !is_static {
            let recv = args[0];
            if recv == 0 {
                // Android's own message for this case, so a log names the call that had no receiver.
                let kind = if matches!(op, 0x72 | 0x78) {
                    "interface"
                } else {
                    "virtual"
                };
                return Err(java(
                    "Ljava/lang/NullPointerException;",
                    Some(&format!(
                        "Attempt to invoke {kind} method '{}' on a null object reference",
                        readable_method(&start, &name, &proto)
                    )),
                ));
            }
            if is_virtual {
                match self.heap.get(recv)? {
                    Obj::Instance { class, .. } => start = class.clone(),
                    _ => recv_class = Some(self.class_name(recv)?),
                }
            }
        }
        if recv_class.is_none() {
            if let Some((def, m)) = self.resolve_named(&start, &name, &proto)? {
                self.ensure_init(def)?;
                if m.access & ACC_NATIVE == 0 {
                    let (dex, _) = self.class_table[def];
                    let sig = self.sig_in(dex, m.method_idx);
                    let code = m.code.as_ref().ok_or_else(|| {
                        VmError::UnresolvedMethod(format!("{sig} (abstract or native)"))
                    })?;
                    return self.execute(dex, code, &args, &sig);
                }
                // A native method: the VM's own registry answers first, so a library cannot shadow a
                // method this tree implements itself, and the library table answers after it.
                native_class = Some(self.declaring_class(def));
            }
        }
        if is_static {
            if let Some(def) = self.def_of_name(&start) {
                self.ensure_init(def)?;
            }
        }
        let sig = self.sig(midx);
        let rest = sig.split_once("->").map(|x| x.1).unwrap_or("").to_string();
        // Receiver's own class first (a String receiver of Object.hashCode must hit String.hashCode).
        let mut candidates = vec![];
        if let Some(rc) = &recv_class {
            candidates.push(format!("{rc}->{rest}"));
        }
        candidates.push(sig.to_string());
        candidates.push(format!("Ljava/lang/Object;->{rest}"));
        for c in &candidates {
            if let Some(f) = self.natives.get(c).copied() {
                return f(self, &args);
            }
        }
        // Throwable family: any class that extends java.lang.Throwable.
        if !is_static && args[0] != 0 {
            let cn = self.class_name(args[0])?;
            if self.is_throwable_name(&cn) {
                return self.throwable_method(&name, &rest, &args);
            }
        }
        if let Some(class) = native_class {
            return self.call_java_native(&class, &name, &proto, is_static, &args);
        }
        Err(VmError::UnresolvedMethod(sig.to_string()))
    }

    fn throwable_method(
        &mut self,
        name: &str,
        rest: &str,
        args: &[u32],
    ) -> Result<Option<u64>, VmError> {
        let recv = args[0];
        match name {
            "<init>" => {
                let proto = rest.split_once('(').map(|x| x.1).unwrap_or("");
                match proto {
                    ")V" => {}
                    "Ljava/lang/String;)V" => self.set_throwable_slot(recv, 0, args[1])?,
                    "Ljava/lang/Throwable;)V" => {
                        self.set_throwable_slot(recv, 1, args[1])?;
                        if args[1] != 0 {
                            let t = self.display(args[1])?;
                            let m = self.new_string(&t)?;
                            self.set_throwable_slot(recv, 0, m)?;
                        }
                    }
                    "Ljava/lang/String;Ljava/lang/Throwable;)V" => {
                        self.set_throwable_slot(recv, 0, args[1])?;
                        self.set_throwable_slot(recv, 1, args[2])?;
                    }
                    _ => {
                        return Err(VmError::UnresolvedMethod(format!(
                            "Throwable.<init>({proto}"
                        )))
                    }
                }
                Ok(None)
            }
            "getMessage" | "getLocalizedMessage" => Ok(Some(self.throwable_slots(recv)?.0 as u64)),
            "getCause" => Ok(Some(self.throwable_slots(recv)?.1 as u64)),
            "initCause" => {
                self.set_throwable_slot(recv, 1, args[1])?;
                Ok(Some(recv as u64))
            }
            "fillInStackTrace" => Ok(Some(recv as u64)),
            "addSuppressed" => Ok(None),
            "toString" => {
                let s = self.display(recv)?;
                Ok(Some(self.new_string(&s)? as u64))
            }
            "printStackTrace" => {
                let s = self.display(recv)?;
                eprintln!("{s}");
                Ok(None)
            }
            _ => Err(VmError::UnresolvedMethod(format!(
                "java.lang.Throwable.{name}{rest}"
            ))),
        }
    }

    fn execute(
        &mut self,
        dex: DexIx,
        code: &CodeItem,
        args: &[u32],
        sig: &str,
    ) -> Result<Option<u64>, VmError> {
        let prev = self.cur;
        self.cur = dex;
        let r = self.execute_inner(code, args, sig);
        self.cur = prev;
        r
    }

    fn execute_inner(
        &mut self,
        code: &CodeItem,
        args: &[u32],
        sig: &str,
    ) -> Result<Option<u64>, VmError> {
        let marker = 0u8;
        let here = &marker as *const u8 as usize;
        if self.depth == 0 {
            self.stack_anchor = here;
        }
        if self.depth >= self.max_depth
            || self.stack_anchor.abs_diff(here) > self.native_stack_budget
        {
            return Err(VmError::StackOverflow);
        }
        let regs = code.registers as usize;
        let base = self.stack.len();
        if base + regs > MAX_STACK_WORDS {
            return Err(VmError::StackOverflow);
        }
        self.stack.resize(base + regs, 0);
        let first_arg = regs.saturating_sub(code.ins as usize);
        for (i, a) in args.iter().enumerate() {
            if first_arg + i >= regs {
                self.stack.truncate(base);
                return Err(VmError::BadCode(format!(
                    "{sig}: more arguments than ins registers"
                )));
            }
            self.stack[base + first_arg + i] = *a;
        }
        self.depth += 1;
        let r = self.run(&Frame { base, regs }, code, sig);
        self.depth -= 1;
        self.stack.truncate(base);
        r
    }

    fn rd(&self, f: &Frame, r: usize) -> Result<u32, VmError> {
        if r >= f.regs {
            return Err(VmError::BadCode(format!("register v{r} out of range")));
        }
        Ok(self.stack[f.base + r])
    }
    fn wr(&mut self, f: &Frame, r: usize, v: u32) -> Result<(), VmError> {
        if r >= f.regs {
            return Err(VmError::BadCode(format!("register v{r} out of range")));
        }
        self.stack[f.base + r] = v;
        Ok(())
    }
    fn rdw(&self, f: &Frame, r: usize) -> Result<u64, VmError> {
        Ok(self.rd(f, r)? as u64 | (self.rd(f, r + 1)? as u64) << 32)
    }
    fn wrw(&mut self, f: &Frame, r: usize, v: u64) -> Result<(), VmError> {
        self.wr(f, r, v as u32)?;
        self.wr(f, r + 1, (v >> 32) as u32)
    }

    fn string_handle(&mut self, idx: u32) -> Result<u32, VmError> {
        self.string_handle_in(self.cur, idx)
    }

    fn string_handle_in(&mut self, dex: DexIx, idx: u32) -> Result<u32, VmError> {
        if let Some(h) = self.strings.get(&(dex, idx)) {
            return Ok(*h);
        }
        let s = self
            .dex_at(dex)
            .strings
            .get(idx as usize)
            .ok_or_else(|| VmError::BadCode("string index".into()))?
            .clone();
        let h = self.heap.alloc(Obj::Str(s))?;
        self.strings.insert((dex, idx), h);
        Ok(h)
    }

    /// A framework static field that answers a string. The value is ours, fixed, and the same on every host, which is what
    /// makes it a stated fiction rather than a measurement (docs/DECISIONS.md entry 838).
    fn static_string(&mut self, value: &str) -> Result<u64, VmError> {
        Ok(self.heap.alloc(Obj::Str(value.encode_utf16().collect()))? as u64)
    }

    fn native_static(&mut self, sig: &str) -> Result<u64, VmError> {
        if let Some(h) = self.native_statics.get(sig) {
            return Ok(*h);
        }
        let v: u64 = match sig {
            "Ljava/lang/System;->out:Ljava/io/PrintStream;" => {
                self.heap.alloc(Obj::PrintStream { err: false })? as u64
            }
            "Ljava/lang/System;->err:Ljava/io/PrintStream;" => {
                self.heap.alloc(Obj::PrintStream { err: true })? as u64
            }
            "Ljava/lang/Integer;->MAX_VALUE:I" => i32::MAX as u32 as u64,
            "Ljava/lang/Integer;->MIN_VALUE:I" => i32::MIN as u32 as u64,
            "Ljava/lang/Long;->MAX_VALUE:J" => i64::MAX as u64,
            "Ljava/lang/Long;->MIN_VALUE:J" => i64::MIN as u64,
            "Ljava/lang/Boolean;->TRUE:Ljava/lang/Boolean;" => {
                self.box_value("Ljava/lang/Boolean;", 1)? as u64
            }
            "Ljava/lang/Boolean;->FALSE:Ljava/lang/Boolean;" => {
                self.box_value("Ljava/lang/Boolean;", 0)? as u64
            }
            // The platform's own description of the device, answered with fixed values we choose rather than the host's.
            // These are fictions, and they are stated as fictions: an application that branches on them branches on what
            // this table says, not on what machine it is running on (docs/DECISIONS.md entry 838). They exist because a
            // real application reads them in its first screen of setup code and stops at the refusal without them.
            "Landroid/os/Build;->DEVICE:Ljava/lang/String;" => self.static_string("anyandroid")?,
            "Landroid/os/Build;->MODEL:Ljava/lang/String;" => self.static_string("anyandroid")?,
            "Landroid/os/Build;->MANUFACTURER:Ljava/lang/String;" => {
                self.static_string("Instinct")?
            }
            "Landroid/os/Build;->BRAND:Ljava/lang/String;" => self.static_string("anyandroid")?,
            "Landroid/os/Build;->PRODUCT:Ljava/lang/String;" => self.static_string("anyandroid")?,
            "Landroid/os/Build;->HARDWARE:Ljava/lang/String;" => {
                self.static_string("anyandroid")?
            }
            "Landroid/os/Build;->BOARD:Ljava/lang/String;" => self.static_string("anyandroid")?,
            "Landroid/os/Build;->DISPLAY:Ljava/lang/String;" => {
                self.static_string("anyandroid-1")?
            }
            "Landroid/os/Build;->ID:Ljava/lang/String;" => self.static_string("AOS1")?,
            "Landroid/os/Build;->FINGERPRINT:Ljava/lang/String;" => {
                self.static_string("anyandroid/anyandroid/anyandroid:1/AOS1/1:userdebug/test-keys")?
            }
            "Landroid/os/Build$VERSION;->SDK_INT:I" => 34,
            _ => return Err(VmError::UnresolvedField(sig.into())),
        };
        self.native_statics.insert(sig.into(), v);
        Ok(v)
    }

    // ----- arrays -----------------------------------------------------------------------------

    /// A `String[]` holding fresh copies of `items` (used by the Resources natives).
    pub fn new_string_array(&mut self, items: &[String]) -> Result<u32, VmError> {
        let mut data = Vec::with_capacity(items.len());
        for s in items {
            data.push(self.new_string(s)?);
        }
        self.heap.alloc(Obj::Array {
            desc: "[Ljava/lang/String;".to_string(),
            data,
        })
    }

    fn new_array(&mut self, desc: &str, len: i32) -> Result<u32, VmError> {
        if len < 0 {
            return Err(java(
                "Ljava/lang/NegativeArraySizeException;",
                Some(&len.to_string()),
            ));
        }
        if len as usize > MAX_ARRAY_LEN {
            return Err(java(
                "Ljava/lang/OutOfMemoryError;",
                Some("array too large"),
            ));
        }
        let wide = matches!(desc.as_bytes().get(1), Some(b'J') | Some(b'D'));
        let o = if wide {
            Obj::WideArray {
                desc: desc.to_string(),
                data: vec![0; len as usize],
            }
        } else {
            Obj::Array {
                desc: desc.to_string(),
                data: vec![0; len as usize],
            }
        };
        self.heap.alloc(o)
    }

    fn aioobe(index: i32, len: usize) -> VmError {
        java(
            "Ljava/lang/ArrayIndexOutOfBoundsException;",
            Some(&format!("length={len}; index={index}")),
        )
    }

    fn aget(&self, arr: u32, idx: i32, wide: bool) -> Result<u64, VmError> {
        match self.heap.get(arr)? {
            Obj::Array { data, .. } if !wide => data
                .get(idx as usize)
                .filter(|_| idx >= 0)
                .map(|v| *v as u64)
                .ok_or_else(|| Self::aioobe(idx, data.len())),
            Obj::WideArray { data, .. } if wide => data
                .get(idx as usize)
                .filter(|_| idx >= 0)
                .copied()
                .ok_or_else(|| Self::aioobe(idx, data.len())),
            _ => Err(VmError::BadCode("array access on a non-array".into())),
        }
    }

    fn aput(&mut self, arr: u32, idx: i32, v: u64, wide: bool) -> Result<(), VmError> {
        match self.heap.get_mut(arr)? {
            Obj::Array { data, .. } if !wide => {
                let n = data.len();
                match data.get_mut(idx as usize).filter(|_| idx >= 0) {
                    Some(s) => *s = v as u32,
                    None => return Err(Self::aioobe(idx, n)),
                }
                Ok(())
            }
            Obj::WideArray { data, .. } if wide => {
                let n = data.len();
                match data.get_mut(idx as usize).filter(|_| idx >= 0) {
                    Some(s) => *s = v,
                    None => return Err(Self::aioobe(idx, n)),
                }
                Ok(())
            }
            _ => Err(VmError::BadCode("array access on a non-array".into())),
        }
    }

    fn fill_array_data(&mut self, arr: u32, payload: &[u16]) -> Result<(), VmError> {
        if payload.len() < 4 || payload[0] != 0x0300 {
            return Err(VmError::BadCode("bad fill-array-data payload".into()));
        }
        let width = payload[1] as usize;
        let size = payload[2] as usize | (payload[3] as usize) << 16;
        let bytes: Vec<u8> = payload[4..].iter().flat_map(|u| u.to_le_bytes()).collect();
        if !matches!(width, 1 | 2 | 4 | 8) || size.saturating_mul(width) > bytes.len() {
            return Err(VmError::BadCode("bad fill-array-data payload".into()));
        }
        let elem = |i: usize| -> u64 {
            let mut v = 0u64;
            for k in 0..width {
                v |= (bytes[i * width + k] as u64) << (8 * k);
            }
            v
        };
        match self.heap.get_mut(arr)? {
            Obj::Array { data, .. } => {
                if size > data.len() {
                    return Err(Self::aioobe(size as i32, data.len()));
                }
                for (i, slot) in data.iter_mut().enumerate().take(size) {
                    *slot = elem(i) as u32;
                }
            }
            Obj::WideArray { data, .. } => {
                if size > data.len() {
                    return Err(Self::aioobe(size as i32, data.len()));
                }
                for (i, slot) in data.iter_mut().enumerate().take(size) {
                    *slot = elem(i);
                }
            }
            _ => return Err(VmError::BadCode("fill-array-data on a non-array".into())),
        }
        Ok(())
    }

    // ----- the interpreter ------------------------------------------------------------------

    /// Runs a frame. A Java exception thrown inside is delivered to this frame's try/catch table;
    /// if nothing in the frame handles it, it propagates to the caller.
    fn run(&mut self, f: &Frame, code: &CodeItem, sig: &str) -> Result<Option<u64>, VmError> {
        let mut start = 0usize;
        loop {
            let mut cur = start;
            match self.run_inner(f, code, sig, start, &mut cur) {
                Err(e) => {
                    let exc = self.into_throwable(e)?;
                    match self.find_handler(code, cur, exc)? {
                        Some(addr) => {
                            self.caught = exc;
                            self.unwind = (0, Vec::new());
                            start = addr;
                        }
                        None => {
                            if self.unwind.0 != exc {
                                self.unwind = (exc, Vec::new());
                            }
                            self.unwind.1.push(format!("{sig} +0x{cur:x}"));
                            return Err(VmError::Thrown(exc));
                        }
                    }
                }
                ok => return ok,
            }
        }
    }

    fn run_inner(
        &mut self,
        f: &Frame,
        code: &CodeItem,
        sig: &str,
        start: usize,
        cur: &mut usize,
    ) -> Result<Option<u64>, VmError> {
        let insns = &code.insns;
        let mut pc: usize = start;
        macro_rules! w {
            ($i:expr) => {
                *insns.get(pc + $i).ok_or_else(|| {
                    VmError::BadCode(format!("{sig}: pc {} out of range", pc + $i))
                })? as usize
            };
        }
        macro_rules! branch {
            ($off:expr) => {{
                let np = pc as isize + $off as isize;
                if np < 0 || np as usize >= insns.len() {
                    return Err(VmError::BadCode(format!(
                        "{sig}: branch target out of range"
                    )));
                }
                pc = np as usize;
            }};
        }
        macro_rules! payload {
            ($off:expr) => {{
                let np = pc as isize + $off as isize;
                if np < 0 || np as usize >= insns.len() {
                    return Err(VmError::BadCode(format!(
                        "{sig}: payload offset out of range"
                    )));
                }
                &insns[np as usize..]
            }};
        }
        loop {
            *cur = pc;
            self.steps += 1;
            if self.steps > self.max_steps {
                return Err(VmError::StepLimit);
            }
            let w0 = w!(0);
            #[cfg(feature = "wordcount")]
            if let Some(t) = self.words.as_mut() {
                t[w0] += 1;
            }
            let op = (w0 & 0xff) as u8;
            let a8 = (w0 >> 8) & 0xff;
            let a4 = (w0 >> 8) & 0xf;
            let b4 = (w0 >> 12) & 0xf;
            match op {
                0x00 => pc += 1,
                0x01 | 0x07 => {
                    let v = self.rd(f, b4)?;
                    self.wr(f, a4, v)?;
                    pc += 1;
                }
                0x02 | 0x08 => {
                    let v = self.rd(f, w!(1))?;
                    self.wr(f, a8, v)?;
                    pc += 2;
                }
                0x03 | 0x09 => {
                    let v = self.rd(f, w!(2))?;
                    self.wr(f, w!(1), v)?;
                    pc += 3;
                }
                0x04 => {
                    let v = self.rdw(f, b4)?;
                    self.wrw(f, a4, v)?;
                    pc += 1;
                }
                0x05 => {
                    let v = self.rdw(f, w!(1))?;
                    self.wrw(f, a8, v)?;
                    pc += 2;
                }
                0x06 => {
                    let v = self.rdw(f, w!(2))?;
                    self.wrw(f, w!(1), v)?;
                    pc += 3;
                }
                0x0a | 0x0c => {
                    self.wr(f, a8, self.result as u32)?;
                    pc += 1;
                }
                0x0b => {
                    self.wrw(f, a8, self.result)?;
                    pc += 1;
                }
                0x0d => {
                    self.wr(f, a8, self.caught)?;
                    pc += 1;
                }
                0x0e => return Ok(None),
                0x0f | 0x11 => return Ok(Some(self.rd(f, a8)? as u64)),
                0x10 => return Ok(Some(self.rdw(f, a8)?)),
                0x12 => {
                    let v = if b4 >= 8 { b4 as i32 - 16 } else { b4 as i32 };
                    self.wr(f, a4, v as u32)?;
                    pc += 1;
                }
                0x13 => {
                    self.wr(f, a8, w!(1) as u16 as i16 as i32 as u32)?;
                    pc += 2;
                }
                0x14 => {
                    self.wr(f, a8, (w!(1) | w!(2) << 16) as u32)?;
                    pc += 3;
                }
                0x15 => {
                    self.wr(f, a8, (w!(1) as u32) << 16)?;
                    pc += 2;
                }
                0x16..=0x19 => {
                    let (v, n) = match op {
                        0x16 => (w!(1) as u16 as i16 as i64, 2),
                        0x17 => ((w!(1) | w!(2) << 16) as u32 as i32 as i64, 3),
                        0x18 => (
                            (w!(1) as u64
                                | (w!(2) as u64) << 16
                                | (w!(3) as u64) << 32
                                | (w!(4) as u64) << 48) as i64,
                            5,
                        ),
                        _ => (((w!(1) as u64) << 48) as i64, 2),
                    };
                    self.wrw(f, a8, v as u64)?;
                    pc += n;
                }
                0x1a | 0x1b => {
                    let (idx, n) = if op == 0x1a {
                        (w!(1) as u32, 2)
                    } else {
                        ((w!(1) | w!(2) << 16) as u32, 3)
                    };
                    let h = self.string_handle(idx)?;
                    self.wr(f, a8, h)?;
                    pc += n;
                }
                0x1c => {
                    let name = self.dex().type_name(w!(1) as u32);
                    let h = self.heap.alloc(Obj::ClassRef(name))?;
                    self.wr(f, a8, h)?;
                    pc += 2;
                }
                0x1d | 0x1e => {
                    if self.rd(f, a8)? == 0 {
                        return Err(VmError::NullPointer);
                    }
                    pc += 1;
                }
                0x1f => {
                    let o = self.rd(f, a8)?;
                    if o != 0 {
                        let from = self.class_name(o)?;
                        let to = self.dex().type_name(w!(1) as u32);
                        if !self.instance_of(&from, &to) {
                            return Err(java(
                                "Ljava/lang/ClassCastException;",
                                Some(&format!(
                                    "{} cannot be cast to {}",
                                    java_name(&from),
                                    java_name(&to)
                                )),
                            ));
                        }
                    }
                    pc += 2;
                }
                0x20 => {
                    let o = self.rd(f, b4)?;
                    let r = if o == 0 {
                        false
                    } else {
                        let from = self.class_name(o)?;
                        let to = self.dex().type_name(w!(1) as u32);
                        self.instance_of(&from, &to)
                    };
                    self.wr(f, a4, r as u32)?;
                    pc += 2;
                }
                0x21 => {
                    let o = self.rd(f, b4)?;
                    let n = match self.heap.get(o)? {
                        Obj::Array { data, .. } => data.len(),
                        Obj::WideArray { data, .. } => data.len(),
                        _ => return Err(VmError::BadCode("array-length of a non-array".into())),
                    };
                    self.wr(f, a4, n as u32)?;
                    pc += 1;
                }
                0x22 => {
                    let t = w!(1) as u32;
                    let name = self.dex().type_name(t);
                    let obj = if let Some(def) = self.def_of_type(t) {
                        self.ensure_init(def)?;
                        let n = self.instance_slots(def)?;
                        Obj::Instance {
                            class: name.clone(),
                            fields: vec![0; n],
                        }
                    } else {
                        match name.as_str() {
                            "Ljava/lang/StringBuilder;" => Obj::Builder(vec![]),
                            "Ljava/lang/Object;" => Obj::Instance {
                                class: name.clone(),
                                fields: vec![],
                            },
                            "Ljava/lang/String;" => Obj::Str(vec![]),
                            _ if self.is_throwable_name(&name) => Obj::Throwable {
                                class: name,
                                msg: 0,
                                cause: 0,
                            },
                            _ => return Err(VmError::UnresolvedClass(name)),
                        }
                    };
                    let h = self.heap.alloc(obj)?;
                    self.wr(f, a8, h)?;
                    pc += 2;
                }
                0x23 => {
                    let n = self.rd(f, b4)? as i32;
                    let desc = self.dex().type_name(w!(1) as u32);
                    if !desc.starts_with('[') {
                        return Err(VmError::BadCode("new-array of a non-array type".into()));
                    }
                    let h = self.new_array(&desc, n)?;
                    self.wr(f, a4, h)?;
                    pc += 2;
                }
                0x24 | 0x25 => {
                    let desc = self.dex().type_name(w!(1) as u32);
                    let (count, regs): (usize, Vec<usize>) = if op == 0x24 {
                        let count = (w0 >> 12) & 0xf;
                        let g = (w0 >> 8) & 0xf;
                        let w2 = w!(2);
                        let l = [
                            w2 & 0xf,
                            (w2 >> 4) & 0xf,
                            (w2 >> 8) & 0xf,
                            (w2 >> 12) & 0xf,
                            g,
                        ];
                        if count > 5 {
                            return Err(VmError::BadCode(
                                "filled-new-array with more than 5 registers".into(),
                            ));
                        }
                        (count, l[..count].to_vec())
                    } else {
                        let first = w!(2);
                        (a8, (0..a8).map(|i| first + i).collect())
                    };
                    if !desc.starts_with('[') {
                        return Err(VmError::BadCode(
                            "filled-new-array of a non-array type".into(),
                        ));
                    }
                    let h = self.new_array(&desc, count as i32)?;
                    for (i, r) in regs.iter().enumerate() {
                        let v = self.rd(f, *r)?;
                        self.aput(h, i as i32, v as u64, false)?;
                    }
                    self.result = h as u64;
                    pc += 3;
                }
                0x26 => {
                    let arr = self.rd(f, a8)?;
                    let off = (w!(1) | w!(2) << 16) as u32 as i32;
                    let p = payload!(off);
                    self.fill_array_data(arr, p)?;
                    pc += 3;
                }
                0x27 => {
                    let o = self.rd(f, a8)?;
                    if o == 0 {
                        return Err(VmError::NullPointer);
                    }
                    return Err(VmError::Thrown(o));
                }
                0x28 => branch!(a8 as u8 as i8),
                0x29 => branch!(w!(1) as u16 as i16),
                0x2a => branch!((w!(1) | w!(2) << 16) as u32 as i32),
                0x2b | 0x2c => {
                    let v = self.rd(f, a8)? as i32;
                    let off = (w!(1) | w!(2) << 16) as u32 as i32;
                    let p = payload!(off);
                    let bad = || VmError::BadCode(format!("{sig}: bad switch payload"));
                    let word = |i: usize| -> Result<i32, VmError> {
                        let lo = *p.get(i).ok_or_else(bad)? as u32;
                        let hi = *p.get(i + 1).ok_or_else(bad)? as u32;
                        Ok((lo | hi << 16) as i32)
                    };
                    let size = *p.get(1).ok_or_else(bad)? as usize;
                    let mut target: Option<i32> = None;
                    if op == 0x2b {
                        if p[0] != 0x0100 {
                            return Err(bad());
                        }
                        let first = word(2)?;
                        let idx = (v as i64) - (first as i64);
                        if idx >= 0 && (idx as usize) < size {
                            target = Some(word(4 + 2 * idx as usize)?);
                        }
                    } else {
                        if p[0] != 0x0200 {
                            return Err(bad());
                        }
                        for i in 0..size {
                            if word(2 + 2 * i)? == v {
                                target = Some(word(2 + 2 * size + 2 * i)?);
                                break;
                            }
                        }
                    }
                    match target {
                        Some(t) => branch!(t),
                        None => pc += 3,
                    }
                }
                0x2d..=0x30 => {
                    let (b, c) = (w!(1) & 0xff, w!(1) >> 8);
                    let gt_bias = op == 0x2e || op == 0x30;
                    let r: i32 = if op <= 0x2e {
                        let (x, y) = (
                            f32::from_bits(self.rd(f, b)?),
                            f32::from_bits(self.rd(f, c)?),
                        );
                        cmp_f(x.partial_cmp(&y), gt_bias)
                    } else {
                        let (x, y) = (
                            f64::from_bits(self.rdw(f, b)?),
                            f64::from_bits(self.rdw(f, c)?),
                        );
                        cmp_f(x.partial_cmp(&y), gt_bias)
                    };
                    self.wr(f, a8, r as u32)?;
                    pc += 2;
                }
                0x31 => {
                    let (b, c) = (w!(1) & 0xff, w!(1) >> 8);
                    let (x, y) = (self.rdw(f, b)? as i64, self.rdw(f, c)? as i64);
                    self.wr(f, a8, x.cmp(&y) as i32 as u32)?;
                    pc += 2;
                }
                0x32..=0x37 => {
                    let (x, y) = (self.rd(f, a4)? as i32, self.rd(f, b4)? as i32);
                    let t = match op {
                        0x32 => x == y,
                        0x33 => x != y,
                        0x34 => x < y,
                        0x35 => x >= y,
                        0x36 => x > y,
                        _ => x <= y,
                    };
                    if t {
                        branch!(w!(1) as u16 as i16)
                    } else {
                        pc += 2
                    }
                }
                0x38..=0x3d => {
                    let x = self.rd(f, a8)? as i32;
                    let t = match op {
                        0x38 => x == 0,
                        0x39 => x != 0,
                        0x3a => x < 0,
                        0x3b => x >= 0,
                        0x3c => x > 0,
                        _ => x <= 0,
                    };
                    if t {
                        branch!(w!(1) as u16 as i16)
                    } else {
                        pc += 2
                    }
                }
                0x44..=0x4a => {
                    let (b, c) = (w!(1) & 0xff, w!(1) >> 8);
                    let arr = self.rd(f, b)?;
                    let idx = self.rd(f, c)? as i32;
                    let v = self.aget(arr, idx, op == 0x45)?;
                    match op {
                        0x45 => self.wrw(f, a8, v)?,
                        0x47 | 0x49 => {
                            self.wr(f, a8, v as u32 & if op == 0x47 { 0xff } else { 0xffff })?
                        }
                        0x48 => self.wr(f, a8, v as u8 as i8 as i32 as u32)?,
                        0x4a => self.wr(f, a8, v as u16 as i16 as i32 as u32)?,
                        _ => self.wr(f, a8, v as u32)?,
                    }
                    pc += 2;
                }
                0x4b..=0x51 => {
                    let (b, c) = (w!(1) & 0xff, w!(1) >> 8);
                    let arr = self.rd(f, b)?;
                    let idx = self.rd(f, c)? as i32;
                    let v = if op == 0x4c {
                        self.rdw(f, a8)?
                    } else {
                        self.rd(f, a8)? as u64
                    };
                    let v = match op {
                        0x4e => v & 1,
                        0x4f => v as u8 as u64,
                        0x50 => v as u16 as u64,
                        0x51 => v as u16 as u64,
                        _ => v,
                    };
                    self.aput(arr, idx, v, op == 0x4c)?;
                    pc += 2;
                }
                0x52..=0x58 => {
                    let obj = self.rd(f, b4)?;
                    let slot = self.field_slot(w!(1) as u32)?;
                    let wide = op == 0x53;
                    let (lo, hi) = match self.heap.get(obj)? {
                        Obj::Instance { fields, .. } => (
                            *fields
                                .get(slot)
                                .ok_or_else(|| VmError::BadCode("field slot".into()))?,
                            if wide {
                                *fields
                                    .get(slot + 1)
                                    .ok_or_else(|| VmError::BadCode("field slot".into()))?
                            } else {
                                0
                            },
                        ),
                        _ => return Err(VmError::BadCode("iget on a non-instance".into())),
                    };
                    self.wr(f, a4, lo)?;
                    if wide {
                        self.wr(f, a4 + 1, hi)?;
                    }
                    pc += 2;
                }
                0x59..=0x5f => {
                    let obj = self.rd(f, b4)?;
                    let slot = self.field_slot(w!(1) as u32)?;
                    let wide = op == 0x5a;
                    let raw = self.rd(f, a4)?;
                    let hi = if wide { self.rd(f, a4 + 1)? } else { 0 };
                    let lo = match op {
                        0x5c => raw & 1,
                        0x5d => raw as u8 as i8 as i32 as u32,
                        0x5e => raw as u16 as u32,
                        0x5f => raw as u16 as i16 as i32 as u32,
                        _ => raw,
                    };
                    match self.heap.get_mut(obj)? {
                        Obj::Instance { fields, .. } => {
                            *fields
                                .get_mut(slot)
                                .ok_or_else(|| VmError::BadCode("field slot".into()))? = lo;
                            if wide {
                                *fields
                                    .get_mut(slot + 1)
                                    .ok_or_else(|| VmError::BadCode("field slot".into()))? = hi;
                            }
                        }
                        _ => return Err(VmError::BadCode("iput on a non-instance".into())),
                    }
                    pc += 2;
                }
                0x60..=0x66 => {
                    let fi = w!(1) as u32;
                    let v = if let Some(key) = self.static_key(fi)? {
                        self.ensure_init(key.0)?;
                        self.statics.get(&key).copied().unwrap_or(0)
                    } else {
                        let s = self
                            .dex()
                            .field_sig(fi)
                            .map_err(|e| VmError::Dex(e.to_string()))?;
                        self.native_static(&s)?
                    };
                    if op == 0x61 {
                        self.wrw(f, a8, v)?;
                    } else {
                        self.wr(f, a8, v as u32)?;
                    }
                    pc += 2;
                }
                0x67..=0x6d => {
                    let fi = w!(1) as u32;
                    let Some(key) = self.static_key(fi)? else {
                        return Err(VmError::UnresolvedField(
                            self.dex().field_sig(fi).unwrap_or_default(),
                        ));
                    };
                    self.ensure_init(key.0)?;
                    let raw = self.rd(f, a8)?;
                    let v: u64 = match op {
                        0x68 => self.rdw(f, a8)?,
                        0x6a => (raw & 1) as u64,
                        0x6b => raw as u8 as i8 as i32 as u32 as u64,
                        0x6c => raw as u16 as u64,
                        0x6d => raw as u16 as i16 as i32 as u32 as u64,
                        _ => raw as u64,
                    };
                    self.statics.insert(key, v);
                    pc += 2;
                }
                0x6e..=0x72 => {
                    let count = (w0 >> 12) & 0xf;
                    let g = (w0 >> 8) & 0xf;
                    let midx = w!(1) as u32;
                    let w2 = w!(2);
                    let regs_list = [
                        w2 & 0xf,
                        (w2 >> 4) & 0xf,
                        (w2 >> 8) & 0xf,
                        (w2 >> 12) & 0xf,
                        g,
                    ];
                    if count > 5 {
                        return Err(VmError::BadCode("invoke with more than 5 registers".into()));
                    }
                    let mut args = Vec::with_capacity(count);
                    for r in &regs_list[..count] {
                        args.push(self.rd(f, *r)?);
                    }
                    self.result = self.invoke(op, midx, args)?.unwrap_or(0);
                    pc += 3;
                }
                0x74..=0x78 => {
                    let count = a8;
                    let midx = w!(1) as u32;
                    let first = w!(2);
                    let mut args = Vec::with_capacity(count);
                    for i in 0..count {
                        args.push(self.rd(f, first + i)?);
                    }
                    self.result = self.invoke(op, midx, args)?.unwrap_or(0);
                    pc += 3;
                }
                0x7b..=0x8f => {
                    self.unary(f, op, a4, b4)?;
                    pc += 1;
                }
                0x90..=0x9a => {
                    let (b, c) = (w!(1) & 0xff, w!(1) >> 8);
                    let v = arith(op - 0x90, self.rd(f, b)? as i32, self.rd(f, c)? as i32)?;
                    self.wr(f, a8, v as u32)?;
                    pc += 2;
                }
                0x9b..=0xaf => {
                    let (b, c) = (w!(1) & 0xff, w!(1) >> 8);
                    self.binop_wide(f, op - 0x9b, a8, b, c, false)?;
                    pc += 2;
                }
                0xb0..=0xba => {
                    let v = arith(op - 0xb0, self.rd(f, a4)? as i32, self.rd(f, b4)? as i32)?;
                    self.wr(f, a4, v as u32)?;
                    pc += 1;
                }
                0xbb..=0xcf => {
                    self.binop_wide(f, op - 0xbb, a4, a4, b4, true)?;
                    pc += 1;
                }
                0xd0..=0xd7 => {
                    let kind = [0, 11, 2, 3, 4, 5, 6, 7][(op - 0xd0) as usize];
                    let v = arith(kind, self.rd(f, b4)? as i32, w!(1) as u16 as i16 as i32)?;
                    self.wr(f, a4, v as u32)?;
                    pc += 2;
                }
                0xd8..=0xe2 => {
                    let kind = [0, 11, 2, 3, 4, 5, 6, 7, 8, 9, 10][(op - 0xd8) as usize];
                    let (b, c) = (w!(1) & 0xff, (w!(1) >> 8) as u8 as i8 as i32);
                    let v = arith(kind, self.rd(f, b)? as i32, c)?;
                    self.wr(f, a8, v as u32)?;
                    pc += 2;
                }
                _ => {
                    return Err(VmError::Unimplemented {
                        opcode: op,
                        pc,
                        method: sig.to_string(),
                    })
                }
            }
        }
    }

    /// Long/float/double binary operations. `k` is 0..=10 long (add..ushr), 11..=15 float, 16..=20 double.
    /// `two_addr`: dest is also the first operand and `c` is the second operand register.
    fn binop_wide(
        &mut self,
        f: &Frame,
        k: u8,
        dst: usize,
        b: usize,
        c: usize,
        _two_addr: bool,
    ) -> Result<(), VmError> {
        match k {
            0..=10 => {
                let x = self.rdw(f, b)? as i64;
                let y = if k >= 8 {
                    self.rd(f, c)? as i64
                } else {
                    self.rdw(f, c)? as i64
                };
                let v = arith64(k, x, y)?;
                self.wrw(f, dst, v as u64)
            }
            11..=15 => {
                let v = arith_f(
                    k - 11,
                    f32::from_bits(self.rd(f, b)?),
                    f32::from_bits(self.rd(f, c)?),
                );
                self.wr(f, dst, v.to_bits())
            }
            _ => {
                let v = arith_d(
                    k - 16,
                    f64::from_bits(self.rdw(f, b)?),
                    f64::from_bits(self.rdw(f, c)?),
                );
                self.wrw(f, dst, v.to_bits())
            }
        }
    }

    fn unary(&mut self, f: &Frame, op: u8, a: usize, b: usize) -> Result<(), VmError> {
        match op {
            0x7b => {
                let v = (self.rd(f, b)? as i32).wrapping_neg();
                self.wr(f, a, v as u32)
            }
            0x7c => {
                let v = !self.rd(f, b)?;
                self.wr(f, a, v)
            }
            0x7d => {
                let v = (self.rdw(f, b)? as i64).wrapping_neg();
                self.wrw(f, a, v as u64)
            }
            0x7e => {
                let v = !self.rdw(f, b)?;
                self.wrw(f, a, v)
            }
            0x7f => {
                let v = -f32::from_bits(self.rd(f, b)?);
                self.wr(f, a, v.to_bits())
            }
            0x80 => {
                let v = -f64::from_bits(self.rdw(f, b)?);
                self.wrw(f, a, v.to_bits())
            }
            0x81 => {
                let v = self.rd(f, b)? as i32 as i64;
                self.wrw(f, a, v as u64)
            }
            0x82 => {
                let v = self.rd(f, b)? as i32 as f32;
                self.wr(f, a, v.to_bits())
            }
            0x83 => {
                let v = self.rd(f, b)? as i32 as f64;
                self.wrw(f, a, v.to_bits())
            }
            0x84 => {
                let v = self.rdw(f, b)? as u32;
                self.wr(f, a, v)
            }
            0x85 => {
                let v = self.rdw(f, b)? as i64 as f32;
                self.wr(f, a, v.to_bits())
            }
            0x86 => {
                let v = self.rdw(f, b)? as i64 as f64;
                self.wrw(f, a, v.to_bits())
            }
            0x87 => {
                let v = f32::from_bits(self.rd(f, b)?) as i32;
                self.wr(f, a, v as u32)
            }
            0x88 => {
                let v = f32::from_bits(self.rd(f, b)?) as i64;
                self.wrw(f, a, v as u64)
            }
            0x89 => {
                let v = f32::from_bits(self.rd(f, b)?) as f64;
                self.wrw(f, a, v.to_bits())
            }
            0x8a => {
                let v = f64::from_bits(self.rdw(f, b)?) as i32;
                self.wr(f, a, v as u32)
            }
            0x8b => {
                let v = f64::from_bits(self.rdw(f, b)?) as i64;
                self.wrw(f, a, v as u64)
            }
            0x8c => {
                let v = f64::from_bits(self.rdw(f, b)?) as f32;
                self.wr(f, a, v.to_bits())
            }
            0x8d => {
                let v = self.rd(f, b)? as u8 as i8 as i32;
                self.wr(f, a, v as u32)
            }
            0x8e => {
                let v = self.rd(f, b)? as u16 as u32;
                self.wr(f, a, v)
            }
            _ => {
                let v = self.rd(f, b)? as u16 as i16 as i32;
                self.wr(f, a, v as u32)
            }
        }
    }
}

fn cmp_f(o: Option<std::cmp::Ordering>, gt_bias: bool) -> i32 {
    match o {
        Some(o) => o as i32,
        None if gt_bias => 1,
        None => -1,
    }
}
