//! The JNI environment a loaded object's native method is called with, and the one place a `jobject`
//! is defined in this tree.
//!
//! A native method is called with `(JNIEnv *env, jclass clazz | jobject this, ...)`. Two things have to
//! be true before that call can be made at all, and they are what this module is:
//!
//! * **A `jobject` is a reference this environment issued, and the object behind it is the VM's own
//!   handle.** The VM represents an object as a `u32` handle into its heap (0 is null). This
//!   environment stores that handle, unchanged, as the object a reference names: nothing is copied,
//!   nothing is remapped, and no second object table exists. What the reference adds is the lifetime
//!   the JNI specification gives it, and that is `crate::shim::jni::Refs`, the slot-and-generation
//!   table this tree already has (docs/DECISIONS.md entry 268): a handle is a slot plus the generation
//!   that slot held, freeing a slot bumps the generation, and a stale handle is refused rather than
//!   answered with whatever took the slot. There is one reference table in this tree and this module
//!   does not add a second one.
//! * **A `JNIEnv *` is a pointer to a word that points at the function table.** That is the layout the
//!   specification gives and the one C code compiles against: `JNIEnv` is `const struct
//!   JNINativeInterface *`, so a native method's `JNIEnv *env` is a pointer to that pointer and
//!   `(*env)->NewLocalRef(env, ref)` is the call. `Env`'s first field is that word, so `&env` *is* the
//!   `JNIEnv *`, and a table entry recovers the environment by casting its `env` argument back.
//!
//! What a native may call, and what it may not: the table is [`ENTRIES`] entries long, the length of
//! the JNI 1.6 interface, and twenty-three of them answer - `GetVersion`, `Throw`, `ThrowNew`, `FindClass`, `IsSameObject`, `PushLocalFrame`,
//! `PopLocalFrame`, `DeleteLocalRef`, `NewLocalRef`, `NewGlobalRef`, `DeleteGlobalRef`, `ExceptionOccurred`,
//! `ExceptionClear`, `ExceptionCheck`, `NewString`, `GetStaticMethodID`, `CallStaticVoidMethod`, `GetStringLength`,
//! `GetStringUTFChars`, `GetFieldID`, `GetMethodID`, `NewObject` and `CallVoidMethod`. Every other entry is a refusal generated from the
//! pinned header, which prints the index and the name of the call it was asked for and ends the process: a native that needs `FindClass` or `GetMethodID` is
//! not answered with a plausible value, because a wrong answer there is a wrong program rather than a
//! missing feature. The refusal is the same shape the shim's own refusals take (entry 93).
//!
//! What this does not do, and the tests do not claim:
//!
//! * No weak references (`NewWeakGlobalRef`, `DeleteWeakGlobalRef`), no `EnsureLocalCapacity`.
//! * A global reference is not checked against the thread that made it: the interface lets any thread delete one, and
//!   this environment's table is behind `&mut self`, so the same lock that keeps two threads off one environment keeps
//!   them off its globals.
//! * No exceptions: this environment never has one pending, so the entries that report or clear one are
//!   refusals rather than a `NULL` that would be a claim about the VM.
//! * No `PopLocalFrame` capacity semantics beyond the table's own: the capacity is a floor, as the
//!   interface says, and `Refs` grows as it always does.
//! * Nothing about which thread a reference belongs to. `&mut self` keeps two threads off one
//!   environment, and a reference carried to another environment is not detected as foreign.

// The reference table this environment answers with, and the same file `shim.rs` declares as
// `shim::jni`: one implementation compiled under two module paths, because `crates/vm` includes this
// module by path (it may not depend on this crate) and would otherwise need a copy of the table.
#[allow(clippy::duplicate_mod)]
#[path = "shim/jni.rs"]
mod refs;

use core::ffi::c_void;
use refs::Refs;
use std::sync::OnceLock;

/// The bits of a reference that carry the index, and the ones above them that carry the environment.
///
/// A reference is the native's name for a handle in one environment's table, and two environments are two tables: thread
/// A's third reference and thread B's third reference are different references that used to share the number 3. So the
/// number carries the environment that issued it, and an entry handed one from another environment refuses it instead of
/// resolving whatever this environment happens to hold at that index (docs/DECISIONS.md entry 792).
pub const INDEX_BITS: u32 = 40;
const INDEX_MASK: u64 = (1 << INDEX_BITS) - 1;

/// The part of a reference a message prints: the index, without the environment that issued it. Every line that names a
/// reference keeps the number it had before the tag existed, because a quoted line is history.
pub fn shown(reference: u64) -> u64 {
    reference & INDEX_MASK
}

/// The process-wide table a global reference's name indexes: one entry per global name, holding the VM's own handle for
/// the object. It is shared by every environment in the process, because a global reference belongs to the process rather
/// than to the environment that issued it (docs/DECISIONS.md entries 790 and 830).
fn global_names() -> &'static std::sync::Mutex<Vec<refs::Handle>> {
    static NAMES: OnceLock<std::sync::Mutex<Vec<refs::Handle>>> = OnceLock::new();
    NAMES.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// Name a global handle in the process-wide space.
fn global_name(handle: refs::Handle) -> u64 {
    let mut names = global_names()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    names.push(handle);
    (Env::GLOBAL_SPACE << INDEX_BITS) | names.len() as u64
}

/// The handle a process-wide name stands for, refused when no environment in this process issued it.
fn global_handle(reference: u64) -> Result<Option<refs::Handle>, String> {
    let names = global_names()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match names.get(shown(reference).wrapping_sub(1) as usize) {
        Some(handle) => Ok(Some(*handle)),
        None => Err(format!(
            "reference {} was never issued as a global reference in this process, which has issued {}",
            shown(reference),
            names.len()
        )),
    }
}

/// The interface version this environment reports: JNI 1.6, the one `GetVersion` answers with.
pub const JNI_VERSION_1_6: i32 = 0x0001_0006;

// The length of the table lives in one file both this environment and the loader's runner read by path, so the
// two cannot disagree without the tree saying so (docs/DECISIONS.md entry 364). It is 233: the pinned header's
// `struct JNINativeInterface` has indices 0 to 232, and `GetObjectRefType` is the last of them.
#[path = "jni_entries.rs"]
mod jni_entries;
// One refusal per index, generated from the pinned header, so a native that calls an entry this environment does not
// answer is told which entry it called (docs/DECISIONS.md entry 365).
#[path = "jni_refusals.rs"]
mod jni_refusals;
// The entries the JNI specification allows with a pending exception, checked against the pinned header
// (docs/DECISIONS.md entry 369).
#[path = "jni_pending_safe.rs"]
mod jni_pending_safe;
pub use jni_entries::ENTRIES;

/// The environment one native method call is made in: a reference table, the references it has handed
/// out, and the function table word a `JNIEnv *` points at.
#[repr(C)]
pub struct Env {
    /// First field on purpose: this is the word a `JNIEnv *` points at, so `&env` is the `JNIEnv *`
    /// the specification describes, and the table entries recover `Env` from that address.
    functions: *const usize,
    /// Which environment this is, in the tag a reference carries. One per `Env`, from a process counter.
    id: u64,
    refs: Refs,
    /// The references this environment has handed to the native, in the order it issued them. A
    /// `jobject` is one plus an index here: the reference itself - its slot, its generation, its
    /// lifetime - is the table's, and this is only the name the native sees.
    issued: Vec<refs::Handle>,
    /// Where objects come from, when a heap is reachable. `None` is the ordinary case for this crate: a row that runs
    /// without a VM has no heap, and `NewString` refuses rather than inventing a reference.
    heap: Option<Box<dyn Objects>>,
    /// The exception currently pending in this environment, if one is: a reference to the throwable, which is the
    /// object `ExceptionOccurred` answers. It belongs to the environment and survives a frame pop, because an
    /// exception raised inside a pushed frame is still pending after the pop (docs/DECISIONS.md entry 369).
    pending: Option<u64>,
    /// The UTF-8 buffers `GetStringUTFChars` answered, held so the pointers it handed out stay valid for the process.
    utf: Vec<std::ffi::CString>,
    /// The fields this environment has answered a lookup for, in the order it answered them. A `jfieldID` is one plus an
    /// index here, in a namespace of its own: it is not a reference and lives in no frame
    /// (docs/DECISIONS.md entry 390).
    fields: Vec<FieldId>,
    /// The methods this environment has answered a lookup for, in the order it answered them. A `jmethodID` is one
    /// plus an index here. It is not a reference and lives in no frame: the specification keeps a method id valid until
    /// its class is unloaded, so a pop cannot free one and the object-release path never sees one
    /// (docs/DECISIONS.md entry 388).
    methods: Vec<Method>,
}

/// One method a lookup found: the class it belongs to, its name, the signature it was found under, and the heap's own
/// identifier for it. The signature is carried because the call entry that follows has to decode arguments from it
/// (docs/DECISIONS.md entry 388).
/// The namespace method identifiers live in. A `jmethodID` is opaque to a native, and this environment gives it a value
/// no reference name can take: reference names count from one, so the two spaces cannot collide and a method id passed
/// where a reference belongs is refused as a reference this environment never issued (docs/DECISIONS.md entry 388).
pub const METHOD_ID_BASE: u64 = 0x6a6d_6574_0000_0000;

/// The namespace field identifiers live in, distinct from the method one and from reference names for the same reason
/// (docs/DECISIONS.md entry 390).
pub const FIELD_ID_BASE: u64 = 0x6669_656c_6400_0000;

/// One field a lookup found, with the type it was found under so a field read knows what it is reading
/// (docs/DECISIONS.md entry 390).
pub struct FieldId {
    pub class: u32,
    pub name: String,
    pub signature: String,
    pub heap_id: u32,
}

pub struct Method {
    /// The VM's handle for the class the lookup was made on.
    pub class: u32,
    pub name: String,
    pub signature: String,
    /// The identifier the heap answered with, kept beside the one this environment hands the native.
    pub heap_id: u32,
}

impl Default for Env {
    fn default() -> Self {
        Env::new()
    }
}

/// Where objects come from, and where they go back to.
///
/// The environment names objects the VM's heap owns: a reference carries a handle the VM issued, and this crate has no
/// heap of its own and never will - it is dependency-free on purpose. So the two directions an environment cannot
/// answer alone are behind this trait, and the environment holds it as `Option`: with no heap it refuses `NewString`
/// by name rather than inventing a reference, and every row that runs without a VM keeps refusing
/// (docs/DECISIONS.md entry 377).
///
/// Both directions are here on purpose. Creating an object without releasing it is a leak, and our frames free local
/// references: if deletion does not reach the heap, every reference a guest's frame releases leaks the object behind
/// it.
/// Every method has a default that refuses, so an implementation says what it can do and inherits a refusal for the
/// rest: a heap that can make strings but cannot resolve classes refuses `FindClass` by name rather than answering a
/// reference to nothing (docs/DECISIONS.md entry 379).
/// What a heap answered when it was asked for a static method, or which of the ways the lookup failed. The four
/// failures are kept apart because a native sees a different thing in each, and a heap that answered every failure the
/// same way would be reporting a method missing that it never looked for (docs/DECISIONS.md entry 388).
pub enum StaticMethod {
    /// The class has this static method under this signature. `id` is the VM's own identifier for the method.
    Found { id: u32 },
    /// The class has no static method with this name: the specification answers `NoSuchMethodError`.
    NoSuchName,
    /// The class has a static method with this name but not under this signature: also `NoSuchMethodError`, and the
    /// signature is what differs.
    NoSuchSignature,
    /// The handle does not name a class this heap made.
    NotAClass,
    /// This heap resolves no methods at all.
    Unsupported,
}

/// One argument of a call this environment delivers to a heap, decoded from the method's signature. Only the kinds this
/// tree decodes are here: a signature that asks for another kind is refused by name rather than read as one of these
/// (docs/DECISIONS.md entry 389).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Argument {
    /// A reference this environment issued, or `0` for `NULL`.
    Object(u32),
    /// A `Z`, as 0 or 1.
    Boolean(u8),
    /// An `I`.
    Int(i32),
}

/// What a heap answered when it was asked for an instance field, kept apart the same way `StaticMethod` is: a field
/// that is absent, one that is present under another type, and a handle that is not a class are three different things
/// a native would see (docs/DECISIONS.md entry 390).
pub enum Field {
    /// The class has this field under this type. `id` is the VM's own identifier for the field.
    Found {
        id: u32,
    },
    NoSuchName,
    NoSuchSignature,
    NotAClass,
    Unsupported,
}

pub trait Objects {
    /// A new String from UTF-16, answered as a handle the VM's heap owns. The default makes nothing.
    fn new_string(&mut self, _utf16: &[u16]) -> Option<u32> {
        None
    }

    /// The object behind a handle this environment is done naming. Called when a reference is deleted or a frame pops.
    /// The default has nothing to do, which is right for a heap that never made the object.
    fn release(&mut self, _object: u32) {}

    /// The class with this binary name (`java/lang/String`), answered as a handle the VM's heap owns. The default
    /// resolves nothing.
    fn find_class(&mut self, _name: &str) -> Option<u32> {
        None
    }

    /// The static method `name` with `signature` on the class `class`. The default resolves no methods at all, which is
    /// a different answer from "this class has no such method" and is reported as its own
    /// (docs/DECISIONS.md entry 388).
    fn static_method(&mut self, _class: u32, _name: &str, _signature: &str) -> StaticMethod {
        StaticMethod::Unsupported
    }

    /// Deliver a static void call the environment decoded to the VM that owns the method. The default runs nothing and
    /// says so: a heap that cannot run a method must not answer as though it had
    /// (docs/DECISIONS.md entry 389).
    fn call_static_void(
        &mut self,
        _class: u32,
        _method: u32,
        _arguments: &[Argument],
    ) -> Result<(), String> {
        Err("this heap runs no static methods".to_string())
    }

    /// The instance field `name` with `type` on the class `class`. The default resolves no fields, which is reported as
    /// its own answer rather than as a field that is missing (docs/DECISIONS.md entry 390).
    fn field(&mut self, _class: u32, _name: &str, _type: &str) -> Field {
        Field::Unsupported
    }

    /// The instance method `name` with `signature` on the class `class`, answered the same way a static lookup is. The
    /// default resolves no methods, which is reported as its own answer (docs/DECISIONS.md entry 391).
    fn instance_method(&mut self, _class: u32, _name: &str, _signature: &str) -> StaticMethod {
        StaticMethod::Unsupported
    }

    /// Build an instance from a constructor this heap resolved and the arguments the environment decoded. The default
    /// makes nothing: an environment that answered a reference to an object no constructor built would be inventing
    /// one (docs/DECISIONS.md entry 391).
    fn instantiate(&mut self, _class: u32, _method: u32, _arguments: &[Argument]) -> Option<u32> {
        None
    }

    /// Run an instance void method on an object this heap made. The default runs nothing and says so.
    fn call_void(
        &mut self,
        _object: u32,
        _method: u32,
        _arguments: &[Argument],
    ) -> Result<(), String> {
        Err("this heap runs no instance methods".to_string())
    }

    /// A throwable of this class with this message, answered as a handle the heap owns, or nothing when the heap cannot
    /// make one. The default makes none, so `ThrowNew` refuses rather than raising a reference to nothing
    /// (docs/DECISIONS.md entry 397).
    fn throwable(&mut self, _class: u32, _message: &str) -> Option<u32> {
        None
    }

    /// The UTF-8 bytes of a string object, without a terminating NUL. The default holds no string.
    fn string_utf8(&mut self, _object: u32) -> Option<Vec<u8>> {
        None
    }

    /// The length of a string object in UTF-16 code units, which is what `GetStringLength` answers. The default holds
    /// no string.
    fn string_length(&self, _object: u32) -> Option<usize> {
        None
    }
}

/// A heap more than one environment can reach.
///
/// A `JNIEnv` belongs to a thread and each environment owns its `Box<dyn Objects>`, so a thread that attaches would get an
/// environment with no heap and could not resolve a class. This wrapper is the box every environment on one VM holds: the
/// heap behind it is shared, and each call takes the lock for the length of one answer. It is what the JavaVM hands a
/// thread that attaches, so the environment a guest thread gets reaches the same objects the loading thread's does
/// (docs/DECISIONS.md entry 792).
pub struct SharedHeap(std::sync::Arc<std::sync::Mutex<Box<dyn Objects + Send>>>);

impl SharedHeap {
    pub fn new(heap: std::sync::Arc<std::sync::Mutex<Box<dyn Objects + Send>>>) -> SharedHeap {
        SharedHeap(heap)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Box<dyn Objects + Send>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Objects for SharedHeap {
    fn new_string(&mut self, utf16: &[u16]) -> Option<u32> {
        self.lock().new_string(utf16)
    }
    fn release(&mut self, object: u32) {
        self.lock().release(object)
    }
    fn find_class(&mut self, name: &str) -> Option<u32> {
        self.lock().find_class(name)
    }
    fn static_method(&mut self, class: u32, name: &str, signature: &str) -> StaticMethod {
        self.lock().static_method(class, name, signature)
    }
    fn call_static_void(
        &mut self,
        class: u32,
        method: u32,
        arguments: &[Argument],
    ) -> Result<(), String> {
        self.lock().call_static_void(class, method, arguments)
    }
    fn field(&mut self, class: u32, name: &str, field_type: &str) -> Field {
        self.lock().field(class, name, field_type)
    }
    fn instance_method(&mut self, class: u32, name: &str, signature: &str) -> StaticMethod {
        self.lock().instance_method(class, name, signature)
    }
    fn instantiate(&mut self, class: u32, method: u32, arguments: &[Argument]) -> Option<u32> {
        self.lock().instantiate(class, method, arguments)
    }
    fn call_void(
        &mut self,
        object: u32,
        method: u32,
        arguments: &[Argument],
    ) -> Result<(), String> {
        self.lock().call_void(object, method, arguments)
    }
    fn throwable(&mut self, class: u32, message: &str) -> Option<u32> {
        self.lock().throwable(class, message)
    }
    fn string_utf8(&mut self, object: u32) -> Option<Vec<u8>> {
        self.lock().string_utf8(object)
    }
    fn string_length(&self, object: u32) -> Option<usize> {
        self.lock().string_length(object)
    }
}

/// One counter per table index, so a run can say which entries a guest actually called. Counted always; printed only
/// when `AA_JNI_TRACE` is set, so the ordinary gate rows stay quiet (docs/DECISIONS.md entry 375).
static CALLS: std::sync::OnceLock<Vec<std::sync::atomic::AtomicUsize>> = std::sync::OnceLock::new();

fn calls() -> &'static Vec<std::sync::atomic::AtomicUsize> {
    CALLS.get_or_init(|| {
        (0..ENTRIES)
            .map(|_| std::sync::atomic::AtomicUsize::new(0))
            .collect()
    })
}

/// Count one call of the entry at `index`.
pub fn note(index: usize) {
    if let Some(counter) = calls().get(index) {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Whether the run asked for the call trace.
pub fn tracing() -> bool {
    std::env::var_os("AA_JNI_TRACE").is_some()
}

/// The entries called so far and how many times each, in index order, for a run that asked for the trace.
pub fn trace() -> Vec<(usize, usize)> {
    calls()
        .iter()
        .enumerate()
        .map(|(index, counter)| (index, counter.load(std::sync::atomic::Ordering::Relaxed)))
        .filter(|(_, count)| *count > 0)
        .collect()
}

/// Print the trace to stderr when the run asked for it. Called before a refusal ends the process, because the trace up
/// to the stop is the useful part: it names the first entry the guest needed and this environment does not answer.
pub fn print_trace(why: &str) {
    if !tracing() {
        return;
    }
    let trace = trace();
    eprintln!("jni trace: {why}");
    if trace.is_empty() {
        eprintln!("jni trace: no entry was called before this point");
    }
    for (index, count) in trace {
        eprintln!("jni trace: entry {index} was called {count} time(s)");
    }
}

/// The sentence for a reference this environment cannot use. The reason is a clause after a colon, not a sentence
/// of its own: pasting `{handle} was deleted or freed with its frame` after `reference {n} is` welded two sentences
/// into "reference 2 is handle 1.0 was deleted or freed with its frame" (docs/DECISIONS.md entry 368). Every refusal
/// that carries a reason goes through this, so the wording is fixed in one place.
/// The kinds of argument this environment decodes from a method signature. Only these three: a signature that asks for
/// another kind is refused by name, because reading a `J` or a `D` from the wrong register would be a plausible wrong
/// value (docs/DECISIONS.md entry 389).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Object,
    Boolean,
    Int,
}

/// The arguments a signature declares, or why this environment cannot decode it. The return type must be `V` for a void
/// call, and a signature that names an object or a primitive this environment does not decode is refused by name.
fn decode_arguments(signature: &str) -> Result<Vec<Kind>, String> {
    let bytes = signature.as_bytes();
    if bytes.first() != Some(&b'(') {
        return Err(format!("the signature {signature} does not start with ("));
    }
    let Some(close) = signature.rfind(')') else {
        return Err(format!("the signature {signature} has no closing )"));
    };
    let returns = &signature[close + 1..];
    if returns != "V" {
        return Err(format!(
            "the signature {signature} returns {returns}, and CallStaticVoidMethod takes a void method"
        ));
    }
    let mut kinds = Vec::new();
    let mut rest = &signature[1..close];
    while !rest.is_empty() {
        let first = rest.as_bytes()[0] as char;
        match first {
            'L' => {
                let Some(end) = rest.find(';') else {
                    return Err(format!(
                        "the signature {signature} has an object type with no ;"
                    ));
                };
                kinds.push(Kind::Object);
                rest = &rest[end + 1..];
            }
            'Z' => {
                kinds.push(Kind::Boolean);
                rest = &rest[1..];
            }
            'I' => {
                kinds.push(Kind::Int);
                rest = &rest[1..];
            }
            other => {
                return Err(format!(
                    "the signature {signature} asks for {other}, and this environment decodes L, Z and I arguments only"
                ));
            }
        }
    }
    Ok(kinds)
}

fn unusable(reference: u64, why: impl std::fmt::Display) -> String {
    format!("reference {} cannot be used: {why}", shown(reference))
}

impl Env {
    /// An environment with the base frame open and no references issued.
    pub fn new() -> Env {
        static ENVIRONMENTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Env {
            id: ENVIRONMENTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
            functions: table().as_ptr(),
            refs: Refs::new(),
            issued: Vec::new(),
            heap: None,
            pending: None,
            utf: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
        }
    }

    /// An environment that can make objects: the same environment with the heap it asks for them.
    pub fn with_objects(heap: Box<dyn Objects>) -> Env {
        Env {
            heap: Some(heap),
            ..Env::new()
        }
    }

    /// `jclass FindClass(JNIEnv *env, const char *name)`: the named class, as a local reference in the innermost frame.
    ///
    /// What this does not do, and the difference from a device: the specification resolves the name through the class
    /// loader of the method that is calling, and this environment has no caller frame, so it asks the heap for the name
    /// and takes what it is given. A guest that expects its own loader's version of a class gets whatever the VM hands
    /// in (docs/DECISIONS.md entry 379).
    ///
    /// # Safety
    /// `name` must be a NUL-terminated string when it is not null.
    pub unsafe fn find_class(
        &mut self,
        name: *const core::ffi::c_char,
    ) -> Result<Option<u64>, String> {
        if name.is_null() {
            return Err("FindClass: a null class name".to_string());
        }
        let name = unsafe { std::ffi::CStr::from_ptr(name) };
        let name = name
            .to_str()
            .map_err(|_| "FindClass: the class name is not UTF-8".to_string())?;
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "FindClass needs an object heap, and this environment has none: crates/native holds no heap, so the \
VM that owns one hands it in through jnienv::Objects; a reference to a class that does not exist would be a \
plausible wrong value"
                    .to_string(),
            );
        };
        let object = heap
            .find_class(name)
            .ok_or_else(|| format!("FindClass: the heap resolved no class for {name}"))?;
        Ok(self.reference(object))
    }

    /// `jstring NewString(JNIEnv *env, const jchar *unicode, jsize len)`: a new String, as a local reference in the
    /// innermost frame. With no heap reachable this is an error naming that, not a reference to nothing.
    ///
    /// # Safety
    /// `utf16` must point at `len` readable `u16`s when `len` is positive, and may be null only when `len` is zero.
    /// A negative `len` is refused without reading.
    pub unsafe fn new_string(
        &mut self,
        utf16: *const u16,
        len: i32,
    ) -> Result<Option<u64>, String> {
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "NewString needs an object heap, and this environment has none: crates/native holds no heap, so the \
VM that owns one hands it in through jnienv::Objects; a reference to an object that does not exist would be a \
plausible wrong value"
                    .to_string(),
            );
        };
        if len < 0 {
            return Err(format!("NewString: a negative length {len}"));
        }
        if len == 0 {
            let object = heap.new_string(&[]).unwrap_or(0);
            return Ok(self.reference(object));
        }
        if utf16.is_null() {
            return Err("NewString: a null string with a non-zero length".to_string());
        }
        let chars = unsafe { std::slice::from_raw_parts(utf16, len as usize) };
        let object = heap
            .new_string(chars)
            .ok_or_else(|| "NewString: the heap answered no object".to_string())?;
        Ok(self.reference(object))
    }

    /// The `JNIEnv *` to call a native method with. The caller must not move the environment while the
    /// native holds the pointer: a table entry recovers `Env` from this address.
    pub fn as_jni_env(&mut self) -> *mut c_void {
        self as *mut Env as *mut c_void
    }

    /// The reference a native sees for one of the VM's handles. `0` is null and stays null: the
    /// specification's `NULL` is not a reference, so it is not issued one.
    pub fn reference(&mut self, object: u32) -> Option<u64> {
        if object == 0 {
            return None;
        }
        let handle = self
            .refs
            .issue(std::num::NonZeroUsize::new(object as usize)?);
        Some(self.name(handle))
    }

    /// The VM's handle a reference names, for a `jobject` a native returned or passed back. `0` is
    /// null; a reference this environment did not issue, or one whose frame has been popped, is
    /// refused with the table's own reason.
    pub fn object(&mut self, reference: u64) -> Result<u32, String> {
        let handle = self.handle(reference)?;
        match handle {
            None => Ok(0),
            Some(handle) => match self.refs.object(handle) {
                Ok(object) => Ok(object.get() as u32),
                Err(e) => Err(unusable(reference, e)),
            },
        }
    }

    /// Make `reference` the pending exception. Nothing in the interface calls this yet: no entry here constructs a
    /// throwable, so `Throw` and `ThrowNew` are refusals and this is the only way a pending exception exists - the VM
    /// will call it when an interpreted `athrow` or a failed call has one (docs/DECISIONS.md entry 369).
    pub fn raise(&mut self, reference: u64) {
        self.pending = Some(reference);
    }

    /// The reference that is pending, if one is.
    pub fn pending(&self) -> Option<u64> {
        self.pending
    }

    /// Why an entry may not run now, or `None` when it may. An entry that is not in the specification's safe set
    /// must not run while an exception is pending, and the message names both the entry and the pending exception so
    /// a native's caller can see which call it was and what it was carrying.
    pub fn pending_refusal(&self, index: usize, name: &str) -> Option<String> {
        let pending = self.pending?;
        if jni_pending_safe::safe(index) {
            return None;
        }
        Some(format!(
            "JNI entry {index} ({name}) was called with exception reference {} pending; the specification allows \
ExceptionOccurred, ExceptionDescribe, ExceptionClear, ExceptionCheck, the Release family, DeleteLocalRef, \
DeleteGlobalRef, DeleteWeakGlobalRef, MonitorExit, PushLocalFrame and PopLocalFrame while one is pending, and this \
entry is not one of them",
            shown(pending)
        ))
    }

    /// `jboolean ExceptionCheck(JNIEnv *env)`: whether an exception is pending.
    pub fn exception_check(&self) -> bool {
        self.pending.is_some()
    }

    /// `void ExceptionClear(JNIEnv *env)`: clear the pending exception. No exception pending is not an error.
    pub fn exception_clear(&mut self) {
        self.pending = None;
    }

    /// `jthrowable ExceptionOccurred(JNIEnv *env)`: the pending exception, as a local reference in the innermost
    /// frame, or `NULL` when none is pending.
    pub fn exception_occurred(&mut self) -> Option<u64> {
        self.pending
    }

    /// `jobject NewLocalRef(JNIEnv *env, jobject ref)`: a second reference to the same object, in the
    /// innermost open frame. `NULL` answers `NULL`.
    pub fn new_local_ref(&mut self, reference: u64) -> Result<Option<u64>, String> {
        let Some(handle) = self.handle(reference)? else {
            return Ok(None);
        };
        match self.refs.new_local_ref(Some(handle)) {
            Ok(Some(handle)) => Ok(Some(self.name(handle))),
            Ok(None) => Ok(None),
            Err(e) => Err(unusable(reference, e)),
        }
    }

    /// `jobject NewGlobalRef(JNIEnv *env, jobject obj)`: a reference that outlives every frame, so a native can hold an
    /// object past the call that made it. `NULL` answers `NULL`. The object behind it is the VM's own handle, as with
    /// every other reference in this tree (docs/DECISIONS.md entry 387).
    pub fn new_global_ref(&mut self, reference: u64) -> Result<Option<u64>, String> {
        let Some(handle) = self.handle(reference)? else {
            return Ok(None);
        };
        let object = self
            .refs
            .object(handle)
            .map_err(|e| unusable(reference, e))?;
        let handle = self.refs.issue_global(object);
        Ok(Some(global_name(handle)))
    }

    /// `void DeleteGlobalRef(JNIEnv *env, jobject obj)`: free a global reference and take its object back to the heap
    /// once. A local reference is refused rather than deleted: the frame that issued it owns it, and freeing it here
    /// would leave that frame with a slot to free a second time (docs/DECISIONS.md entry 387).
    pub fn delete_global_ref(&mut self, reference: u64) -> Result<(), String> {
        let Some(handle) = self.handle(reference)? else {
            return Ok(());
        };
        let object = self
            .refs
            .delete_global_ref(Some(handle))
            .map_err(|e| unusable(reference, e))?;
        if let Some(object) = object {
            if self.refs.references(object) == 0 {
                if let Some(heap) = self.heap.as_mut() {
                    heap.release(object.get() as u32);
                }
            }
        }
        Ok(())
    }

    /// `jmethodID GetStaticMethodID(JNIEnv *env, jclass clazz, const char *name, const char *sig)`: the method the class
    /// has under that name and signature, answered as an identifier that is not a reference.
    ///
    /// What it does not do: the specification answers `NoSuchMethodError` for a name the class lacks and for a
    /// signature that does not match, and this environment has no throwable to raise, so each of those stops with a
    /// message naming which of the two it was rather than with a `NULL` that would be a claim about the class
    /// (docs/DECISIONS.md entry 388).
    pub fn static_method(
        &mut self,
        class: u64,
        name: &str,
        signature: &str,
    ) -> Result<u64, String> {
        let Some(handle) = self.handle(class)? else {
            return Err("GetStaticMethodID: a null jclass".to_string());
        };
        let object = self.refs.object(handle).map_err(|e| unusable(class, e))?;
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "GetStaticMethodID needs an object heap, and this environment has none: crates/native holds no heap, \
so the VM that owns one hands it in through jnienv::Objects; a method id that names no method would be a plausible \
wrong value"
                    .to_string(),
            );
        };
        match heap.static_method(object.get() as u32, name, signature) {
            StaticMethod::Found { id } => {
                let index = self.methods.len() as u64;
                self.methods.push(Method {
                    class: object.get() as u32,
                    name: name.to_string(),
                    signature: signature.to_string(),
                    heap_id: id,
                });
                Ok(METHOD_ID_BASE + index)
            }
            StaticMethod::NoSuchName => Err(format!(
                "GetStaticMethodID: the class has no static method {name}, which a VM answers with NoSuchMethodError"
            )),
            StaticMethod::NoSuchSignature => Err(format!(
                "GetStaticMethodID: the class has a static method {name} but not under {signature}, which a VM answers \
with NoSuchMethodError"
            )),
            StaticMethod::NotAClass => Err(format!(
                "GetStaticMethodID: reference {class} does not name a class this heap made, and GetStaticMethodID takes a \
jclass"
            )),
            StaticMethod::Unsupported => Err(format!(
                "GetStaticMethodID: this heap resolves no static methods, so it did not look for {name}{signature}"
            )),
        }
    }

    /// `void CallStaticVoidMethod(JNIEnv *env, jclass clazz, jmethodID methodID, ...)`: the call the object makes, decoded
    /// from the signature the lookup was made under and handed to the heap that owns the method.
    ///
    /// The arguments arrive as the words the C caller passed, because a variadic entry cannot read its own arguments in
    /// Rust: the entry that calls this reads a fixed number of registers and this decodes only as many as the signature
    /// declares, so a signature longer than the words the entry reads is refused rather than decoded from whatever was in
    /// the register (docs/DECISIONS.md entry 389).
    ///
    /// A mismatch is refused in both directions: an object argument must be a name this environment issued, and a
    /// boolean must be 0 or 1 and must not be a name this environment issued, which is what a string passed where the
    /// signature says `Z` or `I` looks like. The limit is stated rather than hidden: a primitive whose value happens to
    /// equal a name this environment issued is refused too.
    pub fn call_static_void(&mut self, method_id: u64, words: &[u64]) -> Result<(), String> {
        let Some(method) = self.method(method_id) else {
            return Err(format!(
                "CallStaticVoidMethod: {method_id:#x} is not a method this environment answered"
            ));
        };
        let class = method.class;
        let heap_id = method.heap_id;
        let kinds = decode_arguments(&method.signature)?;
        let arguments = self.decode_words(&kinds, words)?;
        if tracing() {
            // The proof that the call carried what the object meant: each object argument is read back through this
            // environment's own GetStringLength and GetStringUTFChars before the call is delivered, so the text is
            // printed even when the guest stops at its next call (docs/DECISIONS.md entry 389).
            for (index, argument) in arguments.iter().enumerate() {
                let Argument::Object(object) = argument else {
                    continue;
                };
                if *object == 0 {
                    continue;
                }
                let read = self.reference(*object).map(|reference| {
                    let units = self.string_length(reference).ok();
                    let text = self
                        .get_string_utf_chars(reference)
                        .ok()
                        .map(|pointer| unsafe { std::ffi::CStr::from_ptr(pointer) })
                        .map(|text| text.to_string_lossy().to_string());
                    (units, text)
                });
                eprintln!(
                    "jni trace: CallStaticVoidMethod argument {index} read back: GetStringLength {:?}, GetStringUTFChars {:?}",
                    read.as_ref().and_then(|(units, _)| *units),
                    read.as_ref().and_then(|(_, text)| text.clone())
                );
            }
        }
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "CallStaticVoidMethod needs an object heap, and this environment has none: crates/native holds no heap, \
so the VM that owns one hands it in through jnienv::Objects; a call reported as delivered that ran nothing would be \
a plausible wrong value"
                    .to_string(),
            );
        };
        heap.call_static_void(class, heap_id, &arguments)
    }

    /// `jsize GetStringLength(JNIEnv *env, jstring string)`: the string's length in UTF-16 code units. A reference this
    /// environment did not issue, or one that names something the heap does not hold as a string, is refused.
    pub fn string_length(&mut self, reference: u64) -> Result<i32, String> {
        let object = self.string_object(reference)?;
        let Some(heap) = self.heap.as_ref() else {
            return Err(
                "GetStringLength needs an object heap, and this environment has none".to_string(),
            );
        };
        let length = heap.string_length(object).ok_or_else(|| {
            format!("GetStringLength: the heap holds no string for object {object}")
        })?;
        Ok(length as i32)
    }

    /// `const char *GetStringUTFChars(JNIEnv *env, jstring string, jboolean *isCopy)`: the string's UTF-8 bytes, held by
    /// this environment until the process ends, which is why `ReleaseStringUTFChars` is still a refusal: freeing the
    /// buffer would leave a pointer a native may still hold (docs/DECISIONS.md entry 389).
    pub fn get_string_utf_chars(
        &mut self,
        reference: u64,
    ) -> Result<*const core::ffi::c_char, String> {
        let object = self.string_object(reference)?;
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "GetStringUTFChars needs an object heap, and this environment has none".to_string(),
            );
        };
        let bytes = heap.string_utf8(object).ok_or_else(|| {
            format!("GetStringUTFChars: the heap holds no string for object {object}")
        })?;
        let text = std::ffi::CString::new(bytes).map_err(|_| {
            "GetStringUTFChars: the string contains a NUL, which UTF-8 does not".to_string()
        })?;
        let pointer = text.as_ptr();
        self.utf.push(text);
        Ok(pointer)
    }

    /// The object a reference names, for the two string entries, refusing a reference this environment did not issue.
    fn string_object(&mut self, reference: u64) -> Result<u32, String> {
        let Some(handle) = self.handle(reference)? else {
            return Err("a null jstring".to_string());
        };
        let object = self
            .refs
            .object(handle)
            .map_err(|e| unusable(reference, e))?;
        Ok(object.get() as u32)
    }

    /// The words a call carries, decoded against the kinds its signature declares, with each word checked before it
    /// becomes an `Argument`. The count is checked first: a signature that declares more arguments than the entry reads
    /// is refused rather than decoded from registers that were never passed (docs/DECISIONS.md entry 391).
    fn decode_words(&mut self, kinds: &[Kind], words: &[u64]) -> Result<Vec<Argument>, String> {
        if kinds.len() != words.len() {
            return Err(format!(
                "the signature declares {} argument(s) and the entry reads {}",
                kinds.len(),
                words.len()
            ));
        }
        let mut arguments = Vec::with_capacity(kinds.len());
        for (index, kind) in kinds.iter().enumerate() {
            let word = words[index];
            arguments.push(match kind {
                Kind::Object => match self.handle(word)? {
                    None => Argument::Object(0),
                    Some(handle) => {
                        let object = self
                            .refs
                            .object(handle)
                            .map_err(|e| unusable(word, e))?;
                        Argument::Object(object.get() as u32)
                    }
                },
                Kind::Boolean => {
                    if word > 1 {
                        return Err(format!(
                            "argument {index} is {word}, and the signature says Z, so it is neither 0 nor 1"
                        ));
                    }
                    Argument::Boolean(word as u8)
                }
                Kind::Int => {
                    if word != 0 && self.handle(word).is_ok() {
                        return Err(format!(
                            "argument {index} is {word}, a name this environment issued, and the signature says I; an object was passed where the signature declares an int"
                        ));
                    }
                    Argument::Int(word as i32)
                }
            });
        }
        Ok(arguments)
    }

    /// `jmethodID GetMethodID(JNIEnv *env, jclass clazz, const char *name, const char *sig)`: an instance method, answered
    /// with the same kind of identifier `GetStaticMethodID` answers and the same four failures kept apart
    /// (docs/DECISIONS.md entry 391).
    pub fn instance_method(
        &mut self,
        class: u64,
        name: &str,
        signature: &str,
    ) -> Result<u64, String> {
        let Some(handle) = self.handle(class)? else {
            return Err("GetMethodID: a null jclass".to_string());
        };
        let object = self.refs.object(handle).map_err(|e| unusable(class, e))?;
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "GetMethodID needs an object heap, and this environment has none: crates/native holds no heap, so the \
VM that owns one hands it in through jnienv::Objects; a method id that names no method would be a plausible wrong \
value"
                    .to_string(),
            );
        };
        match heap.instance_method(object.get() as u32, name, signature) {
            StaticMethod::Found { id } => {
                let index = self.methods.len() as u64;
                self.methods.push(Method {
                    class: object.get() as u32,
                    name: name.to_string(),
                    signature: signature.to_string(),
                    heap_id: id,
                });
                Ok(METHOD_ID_BASE + index)
            }
            StaticMethod::NoSuchName => Err(format!(
                "GetMethodID: the class has no method {name}, which a VM answers with NoSuchMethodError"
            )),
            StaticMethod::NoSuchSignature => Err(format!(
                "GetMethodID: the class has a method {name} but not under {signature}, which a VM answers with \
NoSuchMethodError"
            )),
            StaticMethod::NotAClass => Err(format!(
                "GetMethodID: reference {class} does not name a class this heap made, and GetMethodID takes a jclass"
            )),
            StaticMethod::Unsupported => Err(format!(
                "GetMethodID: this heap resolves no methods, so it did not look for {name}{signature}"
            )),
        }
    }

    /// `jobject NewObject(JNIEnv *env, jclass clazz, jmethodID methodID, ...)`: an instance the constructor built, as a
    /// local reference in the innermost frame.
    ///
    /// The constructor's signature declares `V`, as a constructor's does, and its argument count has to match the words
    /// the entry read: an object built from the wrong arguments is refused rather than made
    /// (docs/DECISIONS.md entry 391).
    pub fn new_object(&mut self, method_id: u64, words: &[u64]) -> Result<u64, String> {
        let Some(method) = self.method(method_id) else {
            return Err(format!(
                "NewObject: {method_id:#x} is not a method this environment answered"
            ));
        };
        let class = method.class;
        let heap_id = method.heap_id;
        let kinds = decode_arguments(&method.signature)?;
        let arguments = self.decode_words(&kinds, words)?;
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "NewObject needs an object heap, and this environment has none".to_string(),
            );
        };
        let Some(object) = heap.instantiate(class, heap_id, &arguments) else {
            return Err(format!(
                "NewObject: the heap made no object from constructor {method_id:#x} on class {class}"
            ));
        };
        let reference = self.reference(object).ok_or_else(|| {
            "NewObject: the heap answered handle 0, which is no object".to_string()
        })?;
        Ok(reference)
    }

    /// `void CallVoidMethod(JNIEnv *env, jobject obj, jmethodID methodID, ...)`: an instance call, decoded from the
    /// signature the lookup was made under and delivered to the heap that owns the object.
    pub fn call_void(&mut self, object: u64, method_id: u64, words: &[u64]) -> Result<(), String> {
        let Some(handle) = self.handle(object)? else {
            return Err("CallVoidMethod: a null object".to_string());
        };
        let target = self.refs.object(handle).map_err(|e| unusable(object, e))?;
        let Some(method) = self.method(method_id) else {
            return Err(format!(
                "CallVoidMethod: {method_id:#x} is not a method this environment answered"
            ));
        };
        let heap_id = method.heap_id;
        let kinds = decode_arguments(&method.signature)?;
        let arguments = self.decode_words(&kinds, words)?;
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "CallVoidMethod needs an object heap, and this environment has none".to_string(),
            );
        };
        heap.call_void(target.get() as u32, heap_id, &arguments)
    }

    /// `jfieldID GetFieldID(JNIEnv *env, jclass clazz, const char *name, const char *sig)`: the instance field the class has
    /// under that name and type, answered as an identifier that is not a reference.
    ///
    /// The four failures are kept apart for the reason `GetStaticMethodID`'s are: a field the class does not have, one it
    /// has under another type, a handle that is not a class, and a heap that resolves no fields are four different things
    /// (docs/DECISIONS.md entry 390).
    pub fn field(&mut self, class: u64, name: &str, signature: &str) -> Result<u64, String> {
        let Some(handle) = self.handle(class)? else {
            return Err("GetFieldID: a null jclass".to_string());
        };
        let object = self.refs.object(handle).map_err(|e| unusable(class, e))?;
        let Some(heap) = self.heap.as_mut() else {
            return Err(
                "GetFieldID needs an object heap, and this environment has none: crates/native holds no heap, so the \
VM that owns one hands it in through jnienv::Objects; a field id that names no field would be a plausible wrong value"
                    .to_string(),
            );
        };
        match heap.field(object.get() as u32, name, signature) {
            Field::Found { id } => {
                let index = self.fields.len() as u64;
                self.fields.push(FieldId {
                    class: object.get() as u32,
                    name: name.to_string(),
                    signature: signature.to_string(),
                    heap_id: id,
                });
                Ok(FIELD_ID_BASE + index)
            }
            Field::NoSuchName => Err(format!(
                "GetFieldID: the class has no field {name}, which a VM answers with NoSuchFieldError"
            )),
            Field::NoSuchSignature => Err(format!(
                "GetFieldID: the class has a field {name} but not of type {signature}, which a VM answers with \
NoSuchFieldError"
            )),
            Field::NotAClass => Err(format!(
                "GetFieldID: reference {class} does not name a class this heap made, and GetFieldID takes a jclass"
            )),
            Field::Unsupported => Err(format!(
                "GetFieldID: this heap resolves no fields, so it did not look for {name} {signature}"
            )),
        }
    }

    /// The field an identifier this environment answered names. An identifier it never answered is `None`.
    pub fn field_by_id(&self, id: u64) -> Option<&FieldId> {
        let index = id.checked_sub(FIELD_ID_BASE)?;
        self.fields.get(index as usize)
    }

    /// How many fields this environment has answered a lookup for.
    pub fn fields(&self) -> usize {
        self.fields.len()
    }

    /// The method an identifier this environment answered names, for the call entry that follows. An identifier it never
    /// answered is `None`.
    pub fn method(&self, id: u64) -> Option<&Method> {
        let index = id.checked_sub(METHOD_ID_BASE)?;
        self.methods.get(index as usize)
    }

    /// How many methods this environment has answered a lookup for.
    pub fn methods(&self) -> usize {
        self.methods.len()
    }

    /// How many global references are live.
    pub fn globals(&self) -> usize {
        self.refs.globals()
    }

    /// `void DeleteLocalRef(JNIEnv *env, jobject ref)`: free the one reference the name holds. Every
    /// other reference to the same object stays live, and `NULL` does nothing, as the interface says.
    pub fn delete_local_ref(&mut self, reference: u64) -> Result<(), String> {
        let Some(handle) = self.handle(reference)? else {
            return Ok(());
        };
        let object = self.refs.object(handle).ok();
        match self.refs.delete_local_ref(Some(handle)) {
            Ok(()) => {
                // The reference is gone; the object behind it goes back to the heap when one is reachable and no live
                // reference names it any more. Without a heap there is nothing to release and nothing was ever made
                // here (docs/DECISIONS.md entry 377), and a global and a local can name the same object, so releasing
                // it on the first of them would leave the second dangling (docs/DECISIONS.md entry 387).
                if let Some(object) = object {
                    if self.refs.references(object) == 0 {
                        if let Some(heap) = self.heap.as_mut() {
                            heap.release(object.get() as u32);
                        }
                    }
                }
                Ok(())
            }
            Err(e) => Err(unusable(reference, e)),
        }
    }

    /// `jint PushLocalFrame(JNIEnv *env, jint capacity)`: open a frame. The capacity is a floor, not a
    /// limit, as the interface says.
    pub fn push_local_frame(&mut self, capacity: u32) {
        self.refs.push_local_frame(capacity);
    }

    /// `jobject PopLocalFrame(JNIEnv *env, jobject result)`: close the innermost pushed frame, free the
    /// references it issued and answer a fresh reference in the frame below for the object `result`
    /// named, or `NULL` when `result` was `NULL`.
    pub fn pop_local_frame(&mut self, reference: u64) -> Result<Option<u64>, String> {
        let handle = self.handle(reference)?;
        match self.refs.pop_local_frame_returning_objects(handle) {
            Ok((carried, freed)) => {
                // Every reference the frame freed takes its object back to the heap, when one is reachable: a pop that
                // only freed references would leak every object the frame made (docs/DECISIONS.md entry 378). Only when
                // no live reference names it: a global made from a local in this frame outlives the pop, and releasing
                // its object here would leave the global dangling (docs/DECISIONS.md entry 387).
                let mut released: Vec<std::num::NonZeroUsize> = Vec::new();
                for object in freed {
                    if !released.contains(&object) && self.refs.references(object) == 0 {
                        released.push(object);
                    }
                }
                if let Some(heap) = self.heap.as_mut() {
                    for object in released {
                        heap.release(object.get() as u32);
                    }
                }
                Ok(carried.map(|handle| self.name(handle)))
            }
            Err(e) => Err(format!("PopLocalFrame cannot pop: {e}")),
        }
    }

    /// `jint Throw(JNIEnv *env, jthrowable obj)`: make an existing throwable the pending exception. A null throwable is
    /// refused, because the specification answers `NullPointerException` for it and this environment has no exception to
    /// raise without an object (docs/DECISIONS.md entry 397).
    pub fn throw(&mut self, reference: u64) -> Result<(), String> {
        let Some(handle) = self.handle(reference)? else {
            return Err("Throw: a null throwable".to_string());
        };
        self.refs
            .object(handle)
            .map_err(|e| unusable(reference, e))?;
        self.raise(reference);
        Ok(())
    }

    /// `jint ThrowNew(JNIEnv *env, jclass clazz, const char *message)`: a throwable the heap makes, made pending. The
    /// heap is what constructs it, so an environment with no heap, or one whose heap makes no throwable, refuses rather
    /// than raising a reference to nothing (docs/DECISIONS.md entry 397).
    pub fn throw_new(&mut self, class: u64, message: &str) -> Result<(), String> {
        let Some(handle) = self.handle(class)? else {
            return Err("ThrowNew: a null jclass".to_string());
        };
        let object = self.refs.object(handle).map_err(|e| unusable(class, e))?;
        let Some(heap) = self.heap.as_mut() else {
            return Err("ThrowNew needs an object heap, and this environment has none".to_string());
        };
        let Some(throwable) = heap.throwable(object.get() as u32, message) else {
            return Err(format!(
                "ThrowNew: the heap made no throwable of class {} with a message",
                object.get()
            ));
        };
        let reference = self.reference(throwable).ok_or_else(|| {
            "ThrowNew: the heap answered handle 0, which is no throwable".to_string()
        })?;
        self.raise(reference);
        Ok(())
    }

    /// `jboolean IsSameObject(JNIEnv *env, jobject a, jobject b)`: whether two references name the same
    /// object, with `NULL` equal to `NULL` and to nothing else.
    pub fn is_same_object(&mut self, a: u64, b: u64) -> Result<bool, String> {
        let left = self.handle(a)?;
        let right = self.handle(b)?;
        match (left, right) {
            (None, None) => Ok(true),
            (Some(x), Some(y)) => {
                let ox = self
                    .refs
                    .object(x)
                    .map_err(|e| format!("reference {a} is {e}"))?;
                let oy = self
                    .refs
                    .object(y)
                    .map_err(|e| format!("reference {b} is {e}"))?;
                Ok(ox == oy)
            }
            _ => Ok(false),
        }
    }

    /// How many references are live.
    pub fn live(&self) -> usize {
        self.refs.live()
    }

    /// How many frames are open, the base frame included.
    pub fn frames(&self) -> usize {
        self.refs.frames()
    }

    /// The table this environment's `JNIEnv *` points at, as addresses. Exposed so a caller that has to
    /// answer "which entries does this environment implement" can read it rather than count.
    pub fn functions(&self) -> &'static [usize] {
        table()
    }

    /// The id the process-wide reference space carries: environments are numbered from one, so zero is free, and a global
    /// reference's name goes in this space rather than in the issuing environment's. Before this, a global's name carried
    /// the id of the environment that issued it and every other environment refused it at the id check below, so the
    /// process-wide space 790 built was reachable by a `Handle` and by no guest (docs/DECISIONS.md entry 830).
    const GLOBAL_SPACE: u64 = 0;

    /// The name a reference is known by: one plus its index in `issued`.
    fn name(&mut self, handle: refs::Handle) -> u64 {
        self.issued.push(handle);
        (self.id << INDEX_BITS) | self.issued.len() as u64
    }

    /// The table handle a reference name stands for, or `None` for `NULL`.
    fn handle(&self, reference: u64) -> Result<Option<refs::Handle>, String> {
        if reference == 0 {
            return Ok(None);
        }
        if reference >> INDEX_BITS == Env::GLOBAL_SPACE {
            // A global reference belongs to the process, so its name is resolved against the process's own table and not
            // against this environment's. A local from another environment still fails the check below, which is 792's
            // refusal and must keep refusing (docs/DECISIONS.md entries 790 and 830).
            return global_handle(reference);
        }
        if reference >> INDEX_BITS != self.id {
            return Err(format!(
                "reference {} was issued by another environment: a local reference belongs to the thread and the environment that made it, and this one is not that",
                shown(reference)
            ));
        }
        match self.issued.get(shown(reference).wrapping_sub(1) as usize) {
            Some(handle) => Ok(Some(*handle)),
            None => Err(format!(
                "reference {} was never issued by this environment, which has issued {}",
                shown(reference),
                self.issued.len()
            )),
        }
    }
}

// The two facts the `JNIEnv *` cast rests on. A build where either moved would hand C a pointer that
// does not point at the table, and every native call would read the wrong word.
const _: () = assert!(std::mem::offset_of!(Env, functions) == 0);
const _: () = assert!(std::mem::size_of::<refs::Handle>() == 8);

/// The function table, built once. A `OnceLock` rather than a `static` array so the entries are written
/// where they are named, and so the address a `JNIEnv *` carries is stable for the process.
fn table() -> &'static [usize] {
    static TABLE: OnceLock<[usize; ENTRIES]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0usize; ENTRIES];
        for (index, entry) in t.iter_mut().enumerate() {
            *entry = jni_refusals::REFUSALS[index] as usize;
        }
        t[4] = get_version as *const () as usize;
        // The trampoline that reads the return address is x86-64 Linux's; elsewhere entry 6 is the plain function, and
        // the return-address trace is simply not available (docs/DECISIONS.md entry 384).
        #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
        {
            t[6] = jni_find_class_entry as *const () as usize;
        }
        #[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
        {
            t[6] = find_class as *const () as usize;
        }
        t[15] = exception_occurred as *const () as usize;
        t[163] = new_string as *const () as usize;
        t[17] = exception_clear as *const () as usize;
        t[228] = exception_check as *const () as usize;
        t[19] = push_local_frame as *const () as usize;
        t[20] = pop_local_frame as *const () as usize;
        t[23] = delete_local_ref as *const () as usize;
        t[24] = is_same_object as *const () as usize;
        t[25] = new_local_ref as *const () as usize;
        t[21] = new_global_ref as *const () as usize;
        t[13] = throw as *const () as usize;
        t[14] = throw_new as *const () as usize;
        t[94] = get_field_id as *const () as usize;
        t[33] = get_method_id as *const () as usize;
        t[28] = new_object as *const () as usize;
        t[61] = call_void as *const () as usize;
        t[113] = get_static_method_id as *const () as usize;
        t[141] = call_static_void as *const () as usize;
        t[164] = get_string_length as *const () as usize;
        t[169] = get_string_utf_chars as *const () as usize;
        t[22] = delete_global_ref as *const () as usize;
        t
    })
}

/// The environment a table entry was called on.
///
/// # Safety
/// `env` must be the address `Env::as_jni_env` returned for a live `Env`.
unsafe fn env<'a>(env: *mut c_void) -> &'a mut Env {
    unsafe { &mut *(env as *mut Env) }
}

/// `jint GetVersion(JNIEnv *env)`.
unsafe extern "C" fn get_version(env: *mut c_void) -> i32 {
    note(4);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(4, "GetVersion") {
        stop(&why);
    }
    JNI_VERSION_1_6
}

// The one hand-written entry in the table, and only to read the return address: the guest's call lands here, this
// reads [rsp] before any prologue has touched it, and jumps to the Rust side so the guest's own return address is still
// on the stack for it to return to (docs/DECISIONS.md entry 384). Every other entry stays generated.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
core::arch::global_asm!(
    ".globl jni_find_class_entry",
    ".hidden jni_find_class_entry",
    "jni_find_class_entry:",
    "mov rdx, [rsp]",
    "jmp {target}",
    target = sym find_class_with_return_address,
);

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
extern "C" {
    fn jni_find_class_entry();
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
unsafe extern "C" fn find_class_with_return_address(
    env: *mut c_void,
    name: *const core::ffi::c_char,
    return_address: usize,
) -> *mut c_void {
    if tracing() {
        eprintln!(
            "jni trace: FindClass called from {return_address:#x} (raw; subtract the object's load base to read it)"
        );
    }
    unsafe { find_class(env, name) }
}

unsafe extern "C" fn find_class(env: *mut c_void, name: *const core::ffi::c_char) -> *mut c_void {
    note(6);
    // What we were handed, printed before anything is read from it: a name pointer that is the environment pointer, or
    // inside it, is our own argument-order or signature error and not the guest's encoding
    // (docs/DECISIONS.md entry 381).
    if tracing() {
        let env_at = env as usize;
        let name_at = name as usize;
        let distance = name_at as i128 - env_at as i128;
        eprintln!(
            "jni trace: FindClass env = {env_at:#x}, name = {name_at:#x}, name - env = {distance} ({})",
            if distance.abs() <= 64 {
                "inside or beside the environment"
            } else {
                "away from the environment"
            }
        );
        // A wider window than the name itself: a class name a few bytes to one side of the pointer shows up here, and
        // that is cheaper than any instrument (docs/DECISIONS.md entry 384).
        let bytes: [u8; 64] = if name_at == 0 {
            [0; 64]
        } else {
            unsafe { std::ptr::read_unaligned(name as *const [u8; 64]) }
        };
        eprintln!(
            "jni trace: FindClass 64 bytes from the name = {}",
            bytes
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        eprintln!(
            "jni trace: FindClass those bytes printable = {:?}",
            bytes
                .iter()
                .map(|b| if (0x20..0x7f).contains(b) {
                    *b as char
                } else {
                    '.'
                })
                .collect::<String>()
        );
        // The bytes around the pointer: a name that starts before the pointer would say the guest passed an address
        // into the middle of a string rather than the string (docs/DECISIONS.md entry 381).
        if name_at > 32 {
            let before: [u8; 32] =
                unsafe { std::ptr::read_unaligned((name_at - 32) as *const [u8; 32]) };
            eprintln!(
                "jni trace: FindClass the 32 bytes before the name = {:?}",
                String::from_utf8_lossy(&before)
            );
        }
    }
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(6, "FindClass") {
        stop(&why);
    }
    match unsafe { e.find_class(name) } {
        Ok(Some(reference)) => reference as *mut c_void,
        Ok(None) => std::ptr::null_mut(),
        Err(why) => {
            print_trace(
                "entry 6 (FindClass) could not answer; the environment raises NoClassDefFoundError",
            );
            e.cannot("Ljava/lang/NoClassDefFoundError;", &why);
            std::ptr::null_mut()
        }
    }
}

unsafe extern "C" fn new_string(env: *mut c_void, utf16: *const u16, len: i32) -> *mut c_void {
    note(163);
    // What the object passed, printed before it is read: if this is garbage too, the corruption is before both calls
    // and the class name is not where it starts (docs/DECISIONS.md entry 382).
    if tracing() {
        let at = utf16 as usize;
        eprintln!("jni trace: NewString utf16 = {at:#x}, len = {len}");
        // Read the units the caller says are there, not a fixed 32 of them: a 40-unit string read into a 32-unit array
        // and then sliced to its length panicked inside this `extern "C"` function, and a panic that cannot unwind
        // aborts the process - the object's own call ended the run (docs/DECISIONS.md entry 393).
        if at != 0 && (0..4096).contains(&len) {
            let units = unsafe { std::slice::from_raw_parts(utf16, len as usize) };
            let text: String = units
                .iter()
                .map(|u| char::from_u32(*u as u32).unwrap_or('?'))
                .collect();
            let shown = &units[..units.len().min(32)];
            eprintln!("jni trace: NewString units = {shown:?}");
            eprintln!("jni trace: NewString text = {text:?}");
        }
    }
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(163, "NewString") {
        stop(&why);
    }
    match unsafe { e.new_string(utf16, len) } {
        Ok(Some(reference)) => {
            // The reference this entry answered, printed so a later read can be joined to it by name rather than by a
            // count that two different strings could share (docs/DECISIONS.md entry 394).
            if tracing() {
                eprintln!("jni trace: NewString answered reference {reference}");
            }
            reference as *mut c_void
        }
        Ok(None) => std::ptr::null_mut(),
        Err(why) => {
            // The entry is answered in name and stops for a reason of its own (no heap), so the trace says which entry
            // the guest reached before the stop, the same line a refusal prints (docs/DECISIONS.md entry 377).
            print_trace(
                "entry 163 (NewString) could not answer; the environment raises RuntimeException",
            );
            e.cannot("Ljava/lang/RuntimeException;", &why);
            std::ptr::null_mut()
        }
    }
}

unsafe extern "C" fn exception_check(env: *mut c_void) -> u8 {
    note(228);
    let e = unsafe { self::env(env) };
    u8::from(e.exception_check())
}

unsafe extern "C" fn exception_clear(env: *mut c_void) {
    note(17);
    let e = unsafe { self::env(env) };
    e.exception_clear();
}

unsafe extern "C" fn exception_occurred(env: *mut c_void) -> *mut c_void {
    note(15);
    let e = unsafe { self::env(env) };
    match e.exception_occurred() {
        Some(reference) => reference as *mut c_void,
        None => std::ptr::null_mut(),
    }
}

/// `jint PushLocalFrame(JNIEnv *env, jint capacity)`: 0 for success, which is the only answer this
/// environment can give (a reservation that fails is the host allocator's abort, not a `jint`).
unsafe extern "C" fn push_local_frame(env: *mut c_void, capacity: i32) -> i32 {
    note(19);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(19, "PushLocalFrame") {
        stop(&why);
    }
    e.push_local_frame(capacity.max(0) as u32);
    0
}

/// `jobject PopLocalFrame(JNIEnv *env, jobject result)`.
unsafe extern "C" fn pop_local_frame(env: *mut c_void, result: *mut c_void) -> *mut c_void {
    note(20);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(20, "PopLocalFrame") {
        stop(&why);
    }
    match e.pop_local_frame(result as u64) {
        Ok(Some(reference)) => reference as *mut c_void,
        Ok(None) => std::ptr::null_mut(),
        Err(why) => stop(&why),
    }
}

/// `void DeleteLocalRef(JNIEnv *env, jobject ref)`.
unsafe extern "C" fn delete_local_ref(env: *mut c_void, reference: *mut c_void) {
    note(23);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(23, "DeleteLocalRef") {
        stop(&why);
    }
    if let Err(why) = e.delete_local_ref(reference as u64) {
        stop(&why);
    }
}

/// `jboolean IsSameObject(JNIEnv *env, jobject a, jobject b)`.
unsafe extern "C" fn is_same_object(env: *mut c_void, a: *mut c_void, b: *mut c_void) -> u8 {
    note(24);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(24, "IsSameObject") {
        stop(&why);
    }
    match e.is_same_object(a as u64, b as u64) {
        Ok(same) => same as u8,
        Err(why) => stop(&why),
    }
}

/// `jobject NewLocalRef(JNIEnv *env, jobject ref)`.
unsafe extern "C" fn new_local_ref(env: *mut c_void, reference: *mut c_void) -> *mut c_void {
    note(25);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(25, "NewLocalRef") {
        stop(&why);
    }
    match e.new_local_ref(reference as u64) {
        Ok(Some(reference)) => reference as *mut c_void,
        Ok(None) => std::ptr::null_mut(),
        Err(why) => stop(&why),
    }
}

/// `jmethodID GetStaticMethodID(JNIEnv *env, jclass clazz, const char *name, const char *sig)`.
///
/// # Safety
/// `name` and `signature` must be NUL-terminated strings when they are not null.
unsafe extern "C" fn get_static_method_id(
    env: *mut c_void,
    class: *mut c_void,
    name: *const core::ffi::c_char,
    signature: *const core::ffi::c_char,
) -> *mut c_void {
    note(113);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(113, "GetStaticMethodID") {
        stop(&why);
    }
    let read = |at: *const core::ffi::c_char, what: &str| -> Result<String, String> {
        if at.is_null() {
            return Err(format!("GetStaticMethodID: a null {what}"));
        }
        unsafe { core::ffi::CStr::from_ptr(at) }
            .to_str()
            .map(str::to_string)
            .map_err(|_| format!("GetStaticMethodID: the {what} is not UTF-8"))
    };
    let looked_up = read(name, "method name").and_then(|name| {
        read(signature, "signature")
            .and_then(|signature| e.static_method(class as u64, &name, &signature))
    });
    match looked_up {
        Ok(id) => id as *mut c_void,
        Err(why) => {
            // The entry is answered in name and stops for a reason of its own, so the trace says which entry the guest
            // reached before the stop, the same line a refusal prints (docs/DECISIONS.md entry 388).
            print_trace("entry 113 (GetStaticMethodID) could not answer; the environment raises NoSuchMethodError");
            e.cannot("Ljava/lang/NoSuchMethodError;", &why);
            std::ptr::null_mut()
        }
    }
}

/// `jint Throw(JNIEnv *env, jthrowable obj)`.
unsafe extern "C" fn throw(env: *mut c_void, reference: *mut c_void) -> i32 {
    note(13);
    let e = unsafe { self::env(env) };
    match e.throw(reference as u64) {
        Ok(()) => 0,
        Err(why) => {
            print_trace("the guest stopped at JNI table slot 13 (Throw)");
            stop(&why)
        }
    }
}

/// `jint ThrowNew(JNIEnv *env, jclass clazz, const char *message)`.
///
/// # Safety
/// `message` must be a NUL-terminated string when it is not null.
unsafe extern "C" fn throw_new(
    env: *mut c_void,
    class: *mut c_void,
    message: *const core::ffi::c_char,
) -> i32 {
    note(14);
    let e = unsafe { self::env(env) };
    let text = if message.is_null() {
        String::new()
    } else {
        match unsafe { core::ffi::CStr::from_ptr(message) }.to_str() {
            Ok(text) => text.to_string(),
            Err(_) => {
                print_trace("the guest stopped at JNI table slot 14 (ThrowNew)");
                stop("ThrowNew: the message is not UTF-8")
            }
        }
    };
    match e.throw_new(class as u64, &text) {
        Ok(()) => 0,
        Err(why) => {
            print_trace("the guest stopped at JNI table slot 14 (ThrowNew)");
            stop(&why)
        }
    }
}

/// `jmethodID GetMethodID(JNIEnv *env, jclass clazz, const char *name, const char *sig)`.
///
/// # Safety
/// `name` and `signature` must be NUL-terminated strings when they are not null.
unsafe extern "C" fn get_method_id(
    env: *mut c_void,
    class: *mut c_void,
    name: *const core::ffi::c_char,
    signature: *const core::ffi::c_char,
) -> *mut c_void {
    note(33);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(33, "GetMethodID") {
        stop(&why);
    }
    let read = |at: *const core::ffi::c_char, what: &str| -> Result<String, String> {
        if at.is_null() {
            return Err(format!("GetMethodID: a null {what}"));
        }
        unsafe { core::ffi::CStr::from_ptr(at) }
            .to_str()
            .map(str::to_string)
            .map_err(|_| format!("GetMethodID: the {what} is not UTF-8"))
    };
    let looked_up = read(name, "method name").and_then(|name| {
        read(signature, "signature")
            .and_then(|signature| e.instance_method(class as u64, &name, &signature))
    });
    match looked_up {
        Ok(id) => id as *mut c_void,
        Err(why) => {
            print_trace(
                "entry 33 (GetMethodID) could not answer; the environment raises NoSuchMethodError",
            );
            e.cannot("Ljava/lang/NoSuchMethodError;", &why);
            std::ptr::null_mut()
        }
    }
}

/// `jobject NewObject(JNIEnv *env, jclass clazz, jmethodID methodID, ...)`.
unsafe extern "C" fn new_object(
    env: *mut c_void,
    _class: *mut c_void,
    method: *mut c_void,
    first: usize,
    second: usize,
) -> *mut c_void {
    note(28);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(28, "NewObject") {
        stop(&why);
    }
    match e.new_object(method as u64, &[first as u64, second as u64]) {
        Ok(reference) => reference as *mut c_void,
        Err(why) => {
            print_trace("NewObject could not answer; the environment raises RuntimeException");
            e.cannot("Ljava/lang/RuntimeException;", &why);
            std::ptr::null_mut()
        }
    }
}

/// `void CallVoidMethod(JNIEnv *env, jobject obj, jmethodID methodID, ...)`.
unsafe extern "C" fn call_void(
    env: *mut c_void,
    object: *mut c_void,
    method: *mut c_void,
    first: usize,
    second: usize,
) {
    note(61);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(61, "CallVoidMethod") {
        stop(&why);
    }
    match e.call_void(object as u64, method as u64, &[first as u64, second as u64]) {
        Ok(()) => {}
        Err(why) => {
            print_trace("entry 61 (CallVoidMethod) could not answer; the environment raises RuntimeException");
            e.cannot("Ljava/lang/RuntimeException;", &why);
        }
    }
}

/// `jfieldID GetFieldID(JNIEnv *env, jclass clazz, const char *name, const char *sig)`.
///
/// # Safety
/// `name` and `signature` must be NUL-terminated strings when they are not null.
unsafe extern "C" fn get_field_id(
    env: *mut c_void,
    class: *mut c_void,
    name: *const core::ffi::c_char,
    signature: *const core::ffi::c_char,
) -> *mut c_void {
    note(94);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(94, "GetFieldID") {
        stop(&why);
    }
    let read = |at: *const core::ffi::c_char, what: &str| -> Result<String, String> {
        if at.is_null() {
            return Err(format!("GetFieldID: a null {what}"));
        }
        unsafe { core::ffi::CStr::from_ptr(at) }
            .to_str()
            .map(str::to_string)
            .map_err(|_| format!("GetFieldID: the {what} is not UTF-8"))
    };
    let looked_up = read(name, "field name").and_then(|name| {
        read(signature, "field type").and_then(|signature| e.field(class as u64, &name, &signature))
    });
    match looked_up {
        Ok(id) => id as *mut c_void,
        Err(why) => {
            print_trace(
                "entry 94 (GetFieldID) could not answer; the environment raises NoSuchFieldError",
            );
            e.cannot("Ljava/lang/NoSuchFieldError;", &why);
            std::ptr::null_mut()
        }
    }
}

/// `void CallStaticVoidMethod(JNIEnv *env, jclass clazz, jmethodID methodID, ...)`.
///
/// The two argument words are read from the registers a SysV x86-64 caller passes its first two arguments in. A variadic
/// entry cannot read its own arguments in Rust, so this is a fixed arity that matches the signature the object uses:
/// `(Ljava/lang/String;Z)V` is two words, and `decode_arguments` refuses a signature that declares more than the words
/// this entry reads (docs/DECISIONS.md entry 389).
unsafe extern "C" fn call_static_void(
    env: *mut c_void,
    _class: *mut c_void,
    method: *mut c_void,
    first: usize,
    second: usize,
) {
    note(141);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(141, "CallStaticVoidMethod") {
        stop(&why);
    }
    match e.call_static_void(method as u64, &[first as u64, second as u64]) {
        Ok(()) => {}
        Err(why) => {
            print_trace("entry 141 (CallStaticVoidMethod) could not answer; the environment raises RuntimeException");
            e.cannot("Ljava/lang/RuntimeException;", &why);
        }
    }
}

/// `jsize GetStringLength(JNIEnv *env, jstring string)`.
unsafe extern "C" fn get_string_length(env: *mut c_void, reference: *mut c_void) -> i32 {
    note(164);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(164, "GetStringLength") {
        stop(&why);
    }
    match e.string_length(reference as u64) {
        Ok(length) => length,
        Err(why) => {
            print_trace("entry 164 (GetStringLength) could not answer; the environment raises RuntimeException");
            e.cannot("Ljava/lang/RuntimeException;", &why);
            0
        }
    }
}

/// `const char *GetStringUTFChars(JNIEnv *env, jstring string, jboolean *isCopy)`.
unsafe extern "C" fn get_string_utf_chars(
    env: *mut c_void,
    reference: *mut c_void,
    is_copy: *mut u8,
) -> *const core::ffi::c_char {
    note(169);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(169, "GetStringUTFChars") {
        stop(&why);
    }
    match e.get_string_utf_chars(reference as u64) {
        Ok(pointer) => {
            if !is_copy.is_null() {
                unsafe { *is_copy = 0 };
            }
            pointer
        }
        Err(why) => {
            print_trace("entry 169 (GetStringUTFChars) could not answer; the environment raises RuntimeException");
            e.cannot("Ljava/lang/RuntimeException;", &why);
            std::ptr::null()
        }
    }
}

/// `jobject NewGlobalRef(JNIEnv *env, jobject obj)`.
unsafe extern "C" fn new_global_ref(env: *mut c_void, reference: *mut c_void) -> *mut c_void {
    note(21);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(21, "NewGlobalRef") {
        stop(&why);
    }
    match e.new_global_ref(reference as u64) {
        Ok(Some(reference)) => reference as *mut c_void,
        Ok(None) => std::ptr::null_mut(),
        Err(why) => stop(&why),
    }
}

/// `void DeleteGlobalRef(JNIEnv *env, jobject obj)`.
unsafe extern "C" fn delete_global_ref(env: *mut c_void, reference: *mut c_void) {
    note(22);
    let e = unsafe { self::env(env) };
    if let Some(why) = e.pending_refusal(22, "DeleteGlobalRef") {
        stop(&why);
    }
    if let Err(why) = e.delete_global_ref(reference as u64) {
        stop(&why);
    }
}

/// A reference this environment was asked about and cannot answer: the table's own refusal, printed,
/// then the process ends rather than a reference being invented for it.
fn stop(why: &str) -> ! {
    eprintln!("jni: {why}");
    std::process::abort()
}

impl Env {
    /// Answer a served entry that could not do its job.
    ///
    /// Every one of these failures has an exception in the specification, and on a VM a native sees it as a pending
    /// exception and a NULL or zero answer rather than as the process ending. With a heap that is what happens here: the
    /// named class is resolved through the heap, a throwable of it is made with the reason as its message, and the reason
    /// is printed so the line a reader saw before this existed is still the line they see. With no heap there is nowhere
    /// to put a throwable and no Java to catch one, so the reason is printed and the process ends, which is what every
    /// row that runs without a VM expects (docs/DECISIONS.md entry 377).
    ///
    /// This is not the path an unserved entry takes: an entry this table does not answer has no answer to invent, and an
    /// entry called with an exception already pending, or with a reference this environment never issued, is a call the
    /// specification defines nothing for. Those still end the process, through `stop`.
    pub fn cannot(&mut self, class: &str, why: &str) {
        eprintln!("jni: {why}");
        // The heap is asked for a class by the name `FindClass` takes, `java/lang/RuntimeException`, while the callers here
        // name the class by its descriptor because that is what the VM stores. One strip, in one place.
        let binary = class
            .strip_prefix('L')
            .and_then(|rest| rest.strip_suffix(';'))
            .unwrap_or(class);
        let made = if let Some(heap) = self.heap.as_mut() {
            match heap.find_class(binary) {
                Some(handle) => heap.throwable(handle, why),
                None => None,
            }
        } else {
            None
        };
        match made {
            Some(throwable) => self.pending = self.reference(throwable),
            None => std::process::abort(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An object address. The environment never dereferences one, so any non-zero number stands for an
    /// object and two numbers stand for two objects.
    fn object(handle: u32) -> u32 {
        handle
    }

    /// A heap that records what it released, so a test can say an object was released once and not twice, and that
    /// resolves one class.
    struct RecordingHeap {
        released: std::rc::Rc<std::cell::RefCell<Vec<u32>>>,
        class: u32,
    }

    impl Objects for RecordingHeap {
        fn find_class(&mut self, _name: &str) -> Option<u32> {
            Some(self.class)
        }

        fn release(&mut self, object: u32) {
            self.released.borrow_mut().push(object);
        }
    }

    fn recording_env(class: u32) -> (Env, std::rc::Rc<std::cell::RefCell<Vec<u32>>>) {
        let released = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let env = Env::with_objects(Box::new(RecordingHeap {
            released: std::rc::Rc::clone(&released),
            class,
        }));
        (env, released)
    }

    fn string_class(env: &mut Env) -> u64 {
        let name = b"java/lang/String\0";
        unsafe { env.find_class(name.as_ptr() as *const core::ffi::c_char) }
            .expect("a class name")
            .expect("a reference")
    }

    #[test]
    fn a_global_reference_outlives_the_frame_it_was_made_in_and_its_object_is_released_once() {
        // The global space is process-wide, so a count this test asserts has to be read with no other test issuing a
        // global beside it (docs/DECISIONS.md entry 790).
        let _guard = refs::test_lock();
        let (mut env, released) = recording_env(object(0x2000));
        env.push_local_frame(4);
        let class = string_class(&mut env);
        let global = env
            .new_global_ref(class)
            .expect("a live local reference")
            .expect("a global reference");
        assert_eq!(env.globals(), 1);
        env.pop_local_frame(0).expect("a pop");
        assert_eq!(
            env.object(global)
                .expect("the global still names its object"),
            0x2000,
            "a global reference belongs to no frame, so the pop cannot free it"
        );
        assert!(
            env.object(class).is_err(),
            "the local reference went with the frame it was made in"
        );
        assert_eq!(
            *released.borrow(),
            Vec::<u32>::new(),
            "the pop did not release an object a global still names"
        );
        env.delete_global_ref(global)
            .expect("the global is deleted");
        assert_eq!(
            *released.borrow(),
            vec![0x2000],
            "the object was released exactly once, by the delete"
        );
        assert_eq!(env.globals(), 0);
    }

    /// A heap that resolves one class and one table of static methods, and refuses the rest the way the four failures
    /// are kept apart.
    struct MethodHeap {
        class: u32,
        methods: Vec<(&'static str, &'static str)>,
        calls: Vec<(u32, u32, Vec<Argument>)>,
        strings: Vec<(u32, Vec<u16>)>,
        /// A heap that answers a lookup and still makes no instance, which is what a class it does not know looks like
        /// from the environment's side (docs/DECISIONS.md entry 391).
        refuse_instantiation: bool,
    }

    impl Objects for MethodHeap {
        fn find_class(&mut self, _name: &str) -> Option<u32> {
            Some(self.class)
        }

        fn static_method(&mut self, class: u32, name: &str, signature: &str) -> StaticMethod {
            if class != self.class {
                return StaticMethod::NotAClass;
            }
            let named: Vec<&(&'static str, &'static str)> = self
                .methods
                .iter()
                .filter(|(known, _)| *known == name)
                .collect();
            if named.is_empty() {
                return StaticMethod::NoSuchName;
            }
            if !named.iter().any(|(_, known)| *known == signature) {
                return StaticMethod::NoSuchSignature;
            }
            StaticMethod::Found { id: 7 }
        }

        fn call_static_void(
            &mut self,
            class: u32,
            method: u32,
            arguments: &[Argument],
        ) -> Result<(), String> {
            self.calls.push((class, method, arguments.to_vec()));
            Ok(())
        }

        fn instance_method(&mut self, class: u32, name: &str, _signature: &str) -> StaticMethod {
            if class != self.class {
                return StaticMethod::NotAClass;
            }
            if !self.methods.iter().any(|(known, _)| *known == name) {
                return StaticMethod::NoSuchName;
            }
            StaticMethod::Found { id: 11 }
        }

        fn instantiate(&mut self, class: u32, method: u32, _arguments: &[Argument]) -> Option<u32> {
            if class != self.class || self.refuse_instantiation {
                return None;
            }
            let _ = method;
            Some(0x4000)
        }

        fn field(&mut self, class: u32, name: &str, signature: &str) -> Field {
            if class != self.class {
                return Field::NotAClass;
            }
            if name != "surface" {
                return Field::NoSuchName;
            }
            if signature != "J" {
                return Field::NoSuchSignature;
            }
            Field::Found { id: 3 }
        }

        fn throwable(&mut self, class: u32, message: &str) -> Option<u32> {
            if class != self.class {
                return None;
            }
            self.strings
                .push((0x8000, message.encode_utf16().collect::<Vec<u16>>()));
            Some(0x8000)
        }

        fn string_utf8(&mut self, object: u32) -> Option<Vec<u8>> {
            let (_, units) = self.strings.iter().find(|(known, _)| *known == object)?;
            Some(String::from_utf16_lossy(units).into_bytes())
        }

        fn string_length(&self, object: u32) -> Option<usize> {
            self.strings
                .iter()
                .find(|(known, _)| *known == object)
                .map(|(_, units)| units.len())
        }
    }

    fn method_env() -> Env {
        Env::with_objects(Box::new(MethodHeap {
            class: object(0x2000),
            methods: vec![
                ("decode", "(Ljava/lang/String;)I"),
                ("displayToastMsg", "(Ljava/lang/String;Z)V"),
                ("count", "(I)V"),
                ("count", "(J)V"),
                ("<init>", "(Ljava/lang/String;Z)V"),
                ("<init>", "()V"),
            ],
            calls: Vec::new(),
            strings: vec![(0x3000, "Dolphin".encode_utf16().collect())],
            refuse_instantiation: false,
        }))
    }

    #[test]
    fn a_method_id_is_not_a_reference_and_survives_a_frame_pop() {
        let mut env = method_env();
        env.push_local_frame(4);
        let class = string_class(&mut env);
        let id = env
            .static_method(class, "decode", "(Ljava/lang/String;)I")
            .expect("the class has that method");
        assert_eq!(env.methods(), 1);
        assert_eq!(
            env.method(id).map(|method| method.signature.as_str()),
            Some("(Ljava/lang/String;)I"),
            "the method id carries the signature the call entry will decode arguments from"
        );
        env.pop_local_frame(0).expect("a pop");
        assert!(
            env.method(id).is_some(),
            "a method id lives in no frame, so a pop cannot free it"
        );
        assert!(
            env.object(id).is_err(),
            "a method id is not a reference and is refused as one"
        );
    }

    #[test]
    fn a_missing_name_and_a_wrong_signature_are_two_different_refusals() {
        let mut env = method_env();
        let class = string_class(&mut env);
        let missing = env
            .static_method(class, "encode", "(Ljava/lang/String;)I")
            .expect_err("the class has no such method");
        let wrong = env
            .static_method(class, "decode", "(I)V")
            .expect_err("the signature does not match");
        assert!(
            missing.contains("has no static method encode")
                && missing.contains("NoSuchMethodError"),
            "a name the class lacks says so: {missing}"
        );
        assert!(
            wrong.contains("but not under (I)V") && wrong.contains("NoSuchMethodError"),
            "a signature that does not match says that instead: {wrong}"
        );
        assert_ne!(missing, wrong, "the two failures are not the same answer");
        assert_eq!(env.methods(), 0, "a refused lookup answers no identifier");
    }

    #[test]
    fn a_reference_that_is_not_a_class_is_refused_by_the_lookup() {
        let mut env = method_env();
        let class = string_class(&mut env);
        let other = env
            .reference(0x3000)
            .expect("a reference to something else");
        let why = env
            .static_method(other, "decode", "(Ljava/lang/String;)I")
            .expect_err("0x3000 is not a class this heap made");
        assert!(
            why.contains("does not name a class this heap made"),
            "the refusal names what the reference is not: {why}"
        );
        assert_eq!(env.methods(), 0);
        let _ = class;
    }

    #[test]
    fn a_call_decodes_its_arguments_from_the_signature_and_delivers_them() {
        let mut env = method_env();
        let class = string_class(&mut env);
        let id = env
            .static_method(class, "displayToastMsg", "(Ljava/lang/String;Z)V")
            .expect("the class has that method");
        let text = env.reference(0x3000).expect("a reference to the string");
        env.call_static_void(id, &[text, 1])
            .expect("the call is delivered");
        assert_eq!(
            env.method(id).expect("the method").signature,
            "(Ljava/lang/String;Z)V"
        );
    }

    #[test]
    fn a_string_passed_where_the_signature_says_int_is_refused() {
        let mut env = method_env();
        let class = string_class(&mut env);
        let id = env
            .static_method(class, "count", "(I)V")
            .expect("the class has that method");
        let text = env.reference(0x3000).expect("a reference to the string");
        let why = env
            .call_static_void(id, &[text])
            .expect_err("a reference is not an int");
        assert!(
            why.contains("an object was passed where the signature declares an int"),
            "the refusal says what the mismatch is: {why}"
        );
    }

    #[test]
    fn a_signature_this_environment_does_not_decode_is_refused_by_name() {
        let mut env = method_env();
        let class = string_class(&mut env);
        let id = env
            .static_method(class, "count", "(J)V")
            .expect("the class has that method");
        let why = env
            .call_static_void(id, &[0, 0])
            .expect_err("a long argument is not decoded");
        assert!(
            why.contains("asks for J") && why.contains("decodes L, Z and I"),
            "the refusal names the type it cannot read: {why}"
        );
    }

    #[test]
    fn a_field_id_is_not_a_reference_and_survives_a_frame_pop() {
        let mut env = method_env();
        env.push_local_frame(4);
        let class = string_class(&mut env);
        let id = env
            .field(class, "surface", "J")
            .expect("the class has that field");
        assert_eq!(env.fields(), 1);
        env.pop_local_frame(0).expect("a pop");
        assert!(
            env.field_by_id(id).is_some(),
            "a field id lives in no frame, so a pop cannot free it"
        );
        assert!(
            env.object(id).is_err(),
            "a field id is not a reference and is refused as one"
        );
        assert_eq!(env.field_by_id(id).map(|f| f.signature.as_str()), Some("J"));
    }

    #[test]
    fn a_missing_field_a_wrong_type_and_a_non_class_are_three_different_refusals() {
        let mut env = method_env();
        let class = string_class(&mut env);
        let missing = env
            .field(class, "texture", "J")
            .expect_err("the class has no such field");
        let wrong = env
            .field(class, "surface", "I")
            .expect_err("the field is not that type");
        let other = env
            .reference(0x3000)
            .expect("a reference to something else");
        let not_class = env
            .field(other, "surface", "J")
            .expect_err("0x3000 is not a class this heap made");
        assert!(
            missing.contains("has no field texture") && missing.contains("NoSuchFieldError"),
            "{missing}"
        );
        assert!(
            wrong.contains("but not of type I") && wrong.contains("NoSuchFieldError"),
            "{wrong}"
        );
        assert!(
            not_class.contains("does not name a class this heap made"),
            "{not_class}"
        );
        assert_eq!(env.fields(), 0, "a refused lookup answers no identifier");
    }

    #[test]
    fn a_constructor_with_the_wrong_argument_count_is_refused_rather_than_built() {
        let mut env = method_env();
        let class = string_class(&mut env);
        let id = env
            .instance_method(class, "<init>", "(Ljava/lang/String;Z)V")
            .expect("the class has that constructor");
        let why = env
            .new_object(id, &[0])
            .expect_err("one word where the signature declares two");
        assert!(
            why.contains("declares 2 argument(s) and the entry reads 1"),
            "the refusal names the count it saw and the count it read: {why}"
        );
    }

    #[test]
    fn a_constructor_the_heap_cannot_build_is_refused_by_name() {
        let mut env = Env::with_objects(Box::new(MethodHeap {
            class: object(0x2000),
            methods: vec![("<init>", "()V")],
            calls: Vec::new(),
            strings: Vec::new(),
            refuse_instantiation: true,
        }));
        let class = string_class(&mut env);
        let id = env
            .instance_method(class, "<init>", "()V")
            .expect("the class has that constructor");
        let why = env
            .new_object(id, &[])
            .expect_err("this heap makes no instance");
        assert!(
            why.contains("the heap made no object from constructor") && why.contains("on class"),
            "the refusal names the constructor and the class: {why}"
        );
    }

    #[test]
    fn a_heap_made_throwable_becomes_pending_and_refuses_an_unsafe_entry() {
        let mut env = Env::with_objects(Box::new(MethodHeap {
            class: object(0x2000),
            methods: Vec::new(),
            calls: Vec::new(),
            strings: Vec::new(),
            refuse_instantiation: false,
        }));
        let class = string_class(&mut env);
        env.throw_new(class, "raised")
            .expect("the heap makes a throwable");
        let pending = env.pending().expect("an exception is pending");
        assert_ne!(pending, 0);
        let why = env
            .pending_refusal(6, "FindClass")
            .expect("FindClass is outside the safe set");
        assert!(why.contains("exception reference"), "{why}");
        assert!(
            env.pending_refusal(17, "ExceptionClear").is_none(),
            "ExceptionClear is in the safe set"
        );
        env.exception_clear();
        assert!(env.pending().is_none());
    }

    #[test]
    fn throwing_nothing_and_making_no_throwable_are_two_refusals() {
        let mut env = method_env();
        let null = env.throw(0).expect_err("a null throwable");
        assert!(null.contains("a null throwable"), "{null}");
        // An environment with no heap at all refuses ThrowNew rather than raising nothing.
        let mut bare = Env::new();
        let bare_class = bare.reference(0x2000).expect("a reference");
        let why = bare
            .throw_new(bare_class, "message")
            .expect_err("this environment has no heap");
        assert!(why.contains("needs an object heap"), "{why}");
        let _ = string_class(&mut env);
        assert!(
            env.pending().is_none(),
            "a refused throw leaves nothing pending"
        );
    }

    #[test]
    fn a_string_reads_back_through_the_length_and_utf8_entries() {
        let mut env = method_env();
        let reference = env.reference(0x3000).expect("a reference to the string");
        assert_eq!(env.string_length(reference).expect("a length"), 7);
        let pointer = env
            .get_string_utf_chars(reference)
            .expect("the string's bytes");
        let text = unsafe { std::ffi::CStr::from_ptr(pointer) };
        assert_eq!(text.to_str().unwrap(), "Dolphin");
    }

    #[test]
    fn a_deleted_global_is_refused_and_not_answered_with_the_slot_that_took_it() {
        // This test issues a global, and the space it lands in is process-wide, so it takes the same lock the other two
        // tests that issue one take. Without it a count another test asserts moves while it runs: CI read two live globals
        // where this crate's own test expected one (docs/DECISIONS.md entry 843).
        let _guard = refs::test_lock();
        let (mut env, _released) = recording_env(object(0x2000));
        let class = string_class(&mut env);
        let global = env
            .new_global_ref(class)
            .expect("a global")
            .expect("a reference");
        env.delete_global_ref(global)
            .expect("the global is deleted");
        // A new reference takes the slot the deleted global held.
        let _later = string_class(&mut env);
        assert!(
            env.object(global).is_err(),
            "a deleted global is refused rather than answered with the slot's next occupant"
        );
    }

    #[test]
    fn a_local_reference_is_not_deleted_through_delete_global_ref() {
        let (mut env, released) = recording_env(object(0x2000));
        let class = string_class(&mut env);
        let why = env
            .delete_global_ref(class)
            .expect_err("a local reference is not a global");
        assert!(
            why.contains("not a global"),
            "the refusal says what the reference is: {why}"
        );
        assert_eq!(
            env.object(class).expect("the local reference is untouched"),
            0x2000
        );
        assert_eq!(*released.borrow(), Vec::<u32>::new());
    }

    #[test]
    fn a_reference_names_the_vms_handle_it_was_issued_for() {
        let mut env = Env::new();
        let first = env.reference(object(7)).expect("a non-null handle");
        let second = env.reference(object(7)).expect("a non-null handle");
        assert_ne!(first, second, "two references are two names");
        assert_eq!(env.object(first).unwrap(), 7);
        assert_eq!(env.object(second).unwrap(), 7);
        assert_eq!(env.live(), 2);
    }

    #[test]
    fn null_is_not_a_reference() {
        let mut env = Env::new();
        assert_eq!(env.reference(0), None);
        assert_eq!(env.object(0).unwrap(), 0);
        assert_eq!(env.new_local_ref(0).unwrap(), None);
        assert!(env.delete_local_ref(0).is_ok());
        assert_eq!(env.live(), 0);
    }

    #[test]
    fn a_name_this_environment_never_issued_is_refused_and_so_is_one_another_environment_issued() {
        let mut env = Env::new();
        let mine = env.reference(object(1)).expect("a handle");
        let why = env.object(mine + 100).unwrap_err();
        assert!(why.contains("never issued"), "{why}");
        // The same index in another environment is another reference, and this one refuses it rather than resolving
        // whatever it holds at that index (docs/DECISIONS.md entry 792).
        let mut other = Env::new();
        let theirs = other.reference(object(2)).expect("a handle");
        assert_eq!(
            shown(theirs),
            shown(mine),
            "the two references carry the same index and are still different references"
        );
        let why = env.object(theirs).unwrap_err();
        assert!(why.contains("another environment"), "{why}");
        assert!(other.object(mine).is_err(), "and the refusal is mutual");
        assert_eq!(env.object(mine).expect("its own reference"), 1);
    }

    #[test]
    fn a_reference_from_a_popped_frame_is_refused_and_not_answered_with_the_slot_that_took_it() {
        let mut env = Env::new();
        let outer = env.reference(object(1)).expect("a handle");
        env.push_local_frame(1);
        let inner = env.reference(object(2)).expect("a handle");
        assert_eq!(env.pop_local_frame(0).unwrap(), None);
        assert_eq!(
            env.object(outer).unwrap(),
            1,
            "the frame below is untouched"
        );
        let why = env.object(inner).unwrap_err();
        assert!(
            why.contains("freed with its frame") || why.contains("gone"),
            "{why}"
        );
    }

    #[test]
    fn a_popped_frame_carries_its_result_into_the_frame_below() {
        let mut env = Env::new();
        env.push_local_frame(2);
        let inside = env.reference(object(3)).expect("a handle");
        let carried = env.pop_local_frame(inside).unwrap().expect("a reference");
        assert_ne!(carried, inside, "the answer is a fresh reference");
        assert_eq!(env.object(carried).unwrap(), 3);
        assert!(
            env.object(inside).is_err(),
            "the reference it was made from is gone"
        );
        assert_eq!(env.frames(), 1);
    }

    #[test]
    fn is_same_object_compares_the_object_not_the_reference() {
        let mut env = Env::new();
        let a = env.reference(object(4)).expect("a handle");
        let b = env.new_local_ref(a).unwrap().expect("a reference");
        assert!(env.is_same_object(a, b).unwrap());
        assert!(!env.is_same_object(a, 0).unwrap());
        assert!(env.is_same_object(0, 0).unwrap());
        let other = env.reference(object(5)).expect("a handle");
        assert!(!env.is_same_object(a, other).unwrap());
    }

    #[test]
    fn the_table_is_the_length_of_the_interface_and_answers_what_this_environment_implements() {
        let env = Env::new();
        let table = env.functions();
        assert_eq!(table.len(), ENTRIES);
        let answering = table
            .iter()
            .enumerate()
            .filter(|(index, entry)| **entry != jni_refusals::REFUSALS[*index] as usize)
            .count();
        assert_eq!(
            answering, 23,
            "GetVersion, FindClass, IsSameObject, the six reference calls, ExceptionOccurred, ExceptionClear, ExceptionCheck, NewString, GetStaticMethodID, CallStaticVoidMethod, GetStringLength and GetStringUTFChars"
        );
        for index in [
            4usize, 6, 15, 17, 19, 20, 21, 22, 23, 24, 25, 113, 141, 163, 164, 169, 228,
        ] {
            assert_ne!(
                table[index],
                jni_refusals::REFUSALS[index] as usize,
                "entry {index} answers"
            );
        }
    }

    /// The table is as long as the header says, because a guest indexes it with the header's numbers. With the
    /// length one short, entry 232 - `GetObjectRefType`, the header's last - was outside the table, and a call
    /// through it read the word after the table and called that (docs/DECISIONS.md entry 364).
    #[test]
    fn the_last_entry_of_the_header_is_inside_the_table() {
        let table = table();
        assert_eq!(
            table.len(),
            233,
            "the header's table is 233 entries, indices 0 to 232"
        );
        assert_eq!(
            table[232],
            jni_refusals::REFUSALS[232] as usize,
            "GetObjectRefType is inside the table and refuses, rather than being off the end of it"
        );
    }
}
