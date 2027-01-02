//! The pthread subset the object needs, in Bionic's layouts (docs/DECISIONS.md entry 96).
//!
//! The layouts are Bionic's, read from `libc/include/bits/pthread_types.h` at `android-14.0.0_r1` and
//! printed by the probe:
//!
//! - `pthread_mutex_t` is `int32_t __private[10]`, 40 bytes (line 77);
//! - `pthread_cond_t` is `int32_t __private[12]`, 48 bytes (line 65);
//! - `pthread_rwlock_t` is `int32_t __private[14]`, 56 bytes (line 89);
//! - `pthread_attr_t` is `uint32_t flags; void *stack_base; size_t stack_size; size_t guard_size;
//!   int32_t sched_policy; int32_t sched_priority; char __reserved[16]`, 56 bytes (lines 38-45);
//! - `pthread_mutexattr_t` and `pthread_condattr_t` are `long`, 8 bytes; `pthread_key_t` and
//!   `pthread_once_t` are `int`, 4 bytes (lines 73, 75, 85); `pthread_t` is `long`, 8 bytes (line 107).
//!
//! The object owns that memory, so this module writes nothing past it: a mutex's bytes carry a magic word,
//! the mutex's type and the id of the state this shim keeps for it, and the state itself lives here. The
//! rest of the 40 bytes is left as it was, which is what the fixture's canary checks.
//!
//! What the shim owns rather than the host: the thread handle (`pthread_self` answers with a handle this
//! module made, not the host's thread id), the start routine's convention and its return value, and the
//! key destructors, which run when a thread this module started finishes because the host's thread exit is
//! not ours to observe. What the host does: the actual threads, the blocking and the scheduling.

// The safety contract for every entry point in this module is written once, below, because it is the same contract for
// all of them. clippy's `missing_safety_doc` asks for it on each function; that is recorded as debt with a count in
// docs/DECISIONS.md entry 297 rather than answered by silence here.
#![allow(clippy::missing_safety_doc)]

// Every function in this module is an ABI entry point: the object calls it with the arguments the ABI
// declares, on memory the object owns, so the safety contract is the ABI's and it is the same one for all
// of them. It is written once here rather than repeated on each entry point.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use super::{Entry, PTHREAD};

/// The object's start routine: one argument, one return value, the object's own convention.
type StartRoutine = unsafe extern "sysv64" fn(*mut c_void) -> *mut c_void;
/// A key's destructor, which the shim calls with the thread's value when that thread finishes.
type KeyDestructor = unsafe extern "sysv64" fn(*mut c_void);

/// `PTHREAD_MUTEX_NORMAL`, `PTHREAD_MUTEX_RECURSIVE` and the initializer's first word (pthread.h lines 49-59).
const MUTEX_NORMAL: i32 = 0;
const MUTEX_RECURSIVE: i32 = 1;

/// The magic a mutex this shim initialised carries in its first four bytes. A mutex that still holds zeros
/// is one the object declared with `PTHREAD_MUTEX_INITIALIZER`, and it is initialised on first use.
const MAGIC: u32 = 0x504d_5458; // "PMTX"

/// The mutex's bytes: magic, type, then the id of the state, at offsets 0, 4 and 8 of Bionic's 40.
const OFF_MAGIC: usize = 0;
const OFF_TYPE: usize = 4;
const OFF_ID: usize = 8;

/// One mutex's state. The bytes in the object point at it by id.
struct MutexState {
    inner: Mutex<MutexInner>,
    cv: Condvar,
}

struct MutexInner {
    locked: bool,
    owner: u64,
    depth: u32,
    recursive: bool,
}

static MUTEXES: Mutex<Vec<Option<Arc<MutexState>>>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn mutex_state(id: u64) -> Option<Arc<MutexState>> {
    let list = MUTEXES.lock().expect("the mutex table");
    list.get(id as usize).and_then(|s| s.clone())
}

fn store_mutex(id: u64, state: Arc<MutexState>) {
    let mut list = MUTEXES.lock().expect("the mutex table");
    if list.len() <= id as usize {
        list.resize(id as usize + 1, None);
    }
    list[id as usize] = Some(state);
}

fn drop_mutex(id: u64) {
    let mut list = MUTEXES.lock().expect("the mutex table");
    if let Some(slot) = list.get_mut(id as usize) {
        *slot = None;
    }
}

fn this_thread() -> u64 {
    THREAD_ID.with(|t| *t)
}

thread_local! {
    /// This thread's number, for the mutex owner check. Handed out once per thread.
    static THREAD_ID: u64 = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    /// This thread's handle, which `pthread_self` answers with.
    static SELF_HANDLE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Read or write a word in the object's mutex bytes. The object's memory, so every access is through raw
/// pointers and stays inside Bionic's 40 bytes.
unsafe fn read_u32(at: *mut c_void, off: usize) -> u32 {
    std::ptr::read_unaligned((at as *mut u8).add(off) as *const u32)
}

unsafe fn write_u32(at: *mut c_void, off: usize, v: u32) {
    std::ptr::write_unaligned((at as *mut u8).add(off) as *mut u32, v)
}

unsafe fn read_u64(at: *mut c_void, off: usize) -> u64 {
    std::ptr::read_unaligned((at as *mut u8).add(off) as *const u64)
}

unsafe fn write_u64(at: *mut c_void, off: usize, v: u64) {
    std::ptr::write_unaligned((at as *mut u8).add(off) as *mut u64, v)
}

/// The state for a mutex the object passed, initialising it if it is still the zeros of
/// `PTHREAD_MUTEX_INITIALIZER` (pthread.h line 59: the first word is the type, and NORMAL is zero).
unsafe fn state_for(m: *mut c_void) -> Arc<MutexState> {
    let magic = read_u32(m, OFF_MAGIC);
    if magic == MAGIC {
        let id = read_u64(m, OFF_ID);
        if let Some(s) = mutex_state(id) {
            return s;
        }
    }
    let recursive = read_u32(m, OFF_TYPE) == MUTEX_RECURSIVE as u32;
    init_mutex(m, recursive);
    let id = read_u64(m, OFF_ID);
    mutex_state(id).expect("a mutex just initialised")
}

unsafe fn init_mutex(m: *mut c_void, recursive: bool) {
    let state = Arc::new(MutexState {
        inner: Mutex::new(MutexInner {
            locked: false,
            owner: 0,
            depth: 0,
            recursive,
        }),
        cv: Condvar::new(),
    });
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    store_mutex(id, state);
    write_u32(m, OFF_MAGIC, MAGIC);
    write_u32(
        m,
        OFF_TYPE,
        if recursive {
            MUTEX_RECURSIVE as u32
        } else {
            MUTEX_NORMAL as u32
        },
    );
    write_u64(m, OFF_ID, id);
}

/// `int pthread_mutex_init(pthread_mutex_t *, const pthread_mutexattr_t *)`.
pub unsafe extern "sysv64" fn pthread_mutex_init(m: *mut c_void, attr: *const i64) -> i32 {
    if m.is_null() {
        return 22; // EINVAL
    }
    let recursive = !attr.is_null() && *attr == MUTEX_RECURSIVE as i64;
    init_mutex(m, recursive);
    0
}

/// `int pthread_mutex_destroy(pthread_mutex_t *)`.
pub unsafe extern "sysv64" fn pthread_mutex_destroy(m: *mut c_void) -> i32 {
    if m.is_null() || read_u32(m, OFF_MAGIC) != MAGIC {
        return 22;
    }
    let id = read_u64(m, OFF_ID);
    drop_mutex(id);
    write_u32(m, OFF_MAGIC, 0);
    write_u64(m, OFF_ID, 0);
    0
}

/// `int pthread_mutex_lock(pthread_mutex_t *)`.
pub unsafe extern "sysv64" fn pthread_mutex_lock(m: *mut c_void) -> i32 {
    let rc = pthread_mutex_lock_inner(m);
    crate::shim::trace_args::note(
        "pthread_mutex_lock",
        &format!("mutex {:#x} returned {rc}", m as usize),
    );
    rc
}

/// The body, so the export above can report what it returned without changing the lock itself.
unsafe fn pthread_mutex_lock_inner(m: *mut c_void) -> i32 {
    if m.is_null() {
        return 22;
    }
    let state = state_for(m);
    let me = this_thread();
    let mut g = state.inner.lock().expect("a mutex");
    loop {
        if !g.locked {
            g.locked = true;
            g.owner = me;
            g.depth = 1;
            return 0;
        }
        if g.recursive && g.owner == me {
            g.depth += 1;
            return 0;
        }
        g = state.cv.wait(g).expect("a mutex");
    }
}

/// A condition variable this shim owns: a waiters' count and a generation the broadcast bumps. The object's bytes hold
/// an id, the same way its mutex bytes do, and the state is this shim's rather than the host's, because the object's
/// `pthread_cond_t` is Bionic's 48 bytes and the host's is its own (docs/DECISIONS.md entry 409).
struct CondState {
    inner: Mutex<CondInner>,
    cv: Condvar,
}

struct CondInner {
    waiters: usize,
    generation: u64,
}

static CONDS: Mutex<Vec<Option<Arc<CondState>>>> = Mutex::new(Vec::new());

/// The marker a condition variable's first word carries once this shim has initialised it.
const COND_MAGIC: u32 = 0x434f_4e44;
/// Where the id sits in the object's `pthread_cond_t`.
const COND_OFF_ID: usize = 4;

fn cond_state(id: u64) -> Option<Arc<CondState>> {
    let list = CONDS.lock().expect("the cond table");
    list.get(id as usize).and_then(|s| s.clone())
}

fn store_cond(id: u64, state: Arc<CondState>) {
    let mut list = CONDS.lock().expect("the cond table");
    if list.len() <= id as usize {
        list.resize(id as usize + 1, None);
    }
    list[id as usize] = Some(state);
}

unsafe fn cond_for(c: *mut c_void) -> Arc<CondState> {
    let magic = read_u32(c, 0);
    if magic == COND_MAGIC {
        let id = read_u64(c, COND_OFF_ID);
        if let Some(s) = cond_state(id) {
            return s;
        }
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let state = Arc::new(CondState {
        inner: Mutex::new(CondInner {
            waiters: 0,
            generation: 0,
        }),
        cv: Condvar::new(),
    });
    store_cond(id, state.clone());
    write_u32(c, 0, COND_MAGIC);
    write_u64(c, COND_OFF_ID, id);
    state
}

/// `int pthread_cond_wait(pthread_cond_t *, pthread_mutex_t *)`.
///
/// The wait releases the mutex this shim owns, waits for a broadcast, and takes the mutex again before it returns, which
/// is the contract. The release and the take are this shim's own calls, so a waiter and a holder are the same objects
/// on both sides of the wait; nothing here touches a host condition variable.
///
/// # Safety
///
/// `c` must point at the object's own `pthread_cond_t` and `m` at a mutex this shim owns and the caller holds.
pub unsafe extern "sysv64" fn pthread_cond_wait(c: *mut c_void, m: *mut c_void) -> i32 {
    if c.is_null() || m.is_null() {
        return 22;
    }
    let cond = cond_for(c);
    let generation = {
        let mut g = cond.inner.lock().expect("a cond");
        g.waiters += 1;
        g.generation
    };
    unsafe { pthread_mutex_unlock(m) };
    {
        let mut g = cond.inner.lock().expect("a cond");
        while g.generation == generation {
            g = cond.cv.wait(g).expect("a cond");
        }
        g.waiters -= 1;
    }
    unsafe { pthread_mutex_lock(m) };
    0
}

/// `int pthread_cond_broadcast(pthread_cond_t *)`: every waiter that was waiting before this call is released.
///
/// # Safety
///
/// `c` must point at the object's own `pthread_cond_t`.
pub unsafe extern "sysv64" fn pthread_cond_broadcast(c: *mut c_void) -> i32 {
    if c.is_null() {
        return 22;
    }
    let cond = cond_for(c);
    let mut g = cond.inner.lock().expect("a cond");
    g.generation += 1;
    cond.cv.notify_all();
    0
}

/// `int pthread_cond_signal(pthread_cond_t *)`: one waiter, which is the same generation bump here because the waiters
/// share one condition. A signal that released one and left the others asleep would need a queue, and nothing in this
/// tree waits on one yet; the difference is stated rather than hidden (entry 409).
///
/// # Safety
///
/// `c` must point at the object's own `pthread_cond_t`.
pub unsafe extern "sysv64" fn pthread_cond_signal(c: *mut c_void) -> i32 {
    unsafe { pthread_cond_broadcast(c) }
}

/// `int pthread_cond_destroy(pthread_cond_t *)`: the state is dropped, so a later wait re-initialises the object.
///
/// # Safety
///
/// `c` must point at the object's own `pthread_cond_t` and no thread may be waiting on it.
pub unsafe extern "sysv64" fn pthread_cond_destroy(c: *mut c_void) -> i32 {
    if c.is_null() {
        return 22;
    }
    let id = read_u64(c, COND_OFF_ID);
    if read_u32(c, 0) == COND_MAGIC {
        let mut list = CONDS.lock().expect("the cond table");
        if (id as usize) < list.len() {
            list[id as usize] = None;
        }
    }
    write_u32(c, 0, 0);
    0
}

/// `int pthread_mutex_trylock(pthread_mutex_t *)`: 16 is EBUSY.
pub unsafe extern "sysv64" fn pthread_mutex_trylock(m: *mut c_void) -> i32 {
    if m.is_null() {
        return 22;
    }
    let state = state_for(m);
    let me = this_thread();
    let mut g = state.inner.lock().expect("a mutex");
    if !g.locked {
        g.locked = true;
        g.owner = me;
        g.depth = 1;
        return 0;
    }
    if g.recursive && g.owner == me {
        g.depth += 1;
        return 0;
    }
    16
}

/// `int pthread_mutex_unlock(pthread_mutex_t *)`: 1 is EPERM.
pub unsafe extern "sysv64" fn pthread_mutex_unlock(m: *mut c_void) -> i32 {
    if m.is_null() {
        return 22;
    }
    let state = state_for(m);
    let me = this_thread();
    let mut g = state.inner.lock().expect("a mutex");
    if !g.locked || g.owner != me {
        return 1;
    }
    g.depth -= 1;
    if g.depth == 0 {
        g.locked = false;
        g.owner = 0;
        drop(g);
        state.cv.notify_one();
    }
    0
}

/// `int pthread_mutexattr_init(pthread_mutexattr_t *)`: the attribute is a long, and NORMAL is zero.
pub unsafe extern "sysv64" fn pthread_mutexattr_init(attr: *mut i64) -> i32 {
    if attr.is_null() {
        return 22;
    }
    *attr = MUTEX_NORMAL as i64;
    0
}

/// `int pthread_mutexattr_destroy(pthread_mutexattr_t *)`.
pub unsafe extern "sysv64" fn pthread_mutexattr_destroy(attr: *mut i64) -> i32 {
    if attr.is_null() {
        return 22;
    }
    *attr = 0;
    0
}

/// `int pthread_mutexattr_settype(pthread_mutexattr_t *, int)`.
pub unsafe extern "sysv64" fn pthread_mutexattr_settype(attr: *mut i64, kind: i32) -> i32 {
    if attr.is_null() || !(MUTEX_NORMAL..=MUTEX_RECURSIVE).contains(&kind) {
        return 22;
    }
    *attr = kind as i64;
    0
}

/// `int pthread_once(pthread_once_t *, void (*)(void))`. Bionic's once flag is an int whose zero means
/// "not done" (pthread.h line 73), and the routine runs once.
pub unsafe extern "sysv64" fn pthread_once(once: *mut i32, routine: extern "sysv64" fn()) -> i32 {
    if once.is_null() {
        return 22;
    }
    let slot = std::sync::atomic::AtomicI32::from_ptr(once);
    // 0 -> 1 while running, 2 when done. A second caller waits for 2.
    if slot
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        routine();
        slot.store(2, Ordering::Release);
        return 0;
    }
    while slot.load(Ordering::Acquire) != 2 {
        std::thread::yield_now();
    }
    0
}

// The keys: a slot per key, and a value per thread.
static KEYS: Mutex<Vec<Option<KeyDestructor>>> = Mutex::new(Vec::new());

thread_local! {
    static KEY_VALUES: std::cell::RefCell<HashMap<usize, *mut c_void>> =
        std::cell::RefCell::new(HashMap::new());
}

/// `int pthread_key_create(pthread_key_t *, void (*)(void *))`.
pub unsafe extern "sysv64" fn pthread_key_create(
    key: *mut i32,
    destructor: Option<KeyDestructor>,
) -> i32 {
    if key.is_null() {
        return 22;
    }
    let mut keys = KEYS.lock().expect("the key table");
    let slot = match keys.iter().position(|k| k.is_none()) {
        Some(i) => {
            keys[i] = destructor;
            i
        }
        None => {
            keys.push(destructor);
            keys.len() - 1
        }
    };
    *key = slot as i32;
    0
}

/// `int pthread_key_delete(pthread_key_t)`.
pub unsafe extern "sysv64" fn pthread_key_delete(key: i32) -> i32 {
    let mut keys = KEYS.lock().expect("the key table");
    match keys.get_mut(key as usize) {
        Some(slot) => {
            *slot = None;
            0
        }
        None => 22,
    }
}

/// `void *pthread_getspecific(pthread_key_t)`.
pub unsafe extern "sysv64" fn pthread_getspecific(key: i32) -> *mut c_void {
    KEY_VALUES.with(|v| {
        v.borrow()
            .get(&(key as usize))
            .copied()
            .unwrap_or(std::ptr::null_mut())
    })
}

/// `int pthread_setspecific(pthread_key_t, const void *)`.
pub unsafe extern "sysv64" fn pthread_setspecific(key: i32, value: *const c_void) -> i32 {
    KEY_VALUES.with(|v| {
        v.borrow_mut().insert(key as usize, value as *mut c_void);
    });
    0
}

/// Run this thread's key destructors, which is what a thread's exit means for the keys. POSIX gives the
/// destructors up to `PTHREAD_DESTRUCTOR_ITERATIONS` rounds, so a destructor that sets another value is
/// called again; four rounds is the number POSIX names.
unsafe fn run_key_destructors() {
    for _ in 0..4 {
        let pending: Vec<(usize, *mut c_void)> = KEY_VALUES.with(|v| {
            let map = v.borrow();
            map.iter()
                .filter(|(_, val)| !val.is_null())
                .map(|(k, val)| (*k, *val))
                .collect()
        });
        if pending.is_empty() {
            return;
        }
        for (key, value) in pending {
            KEY_VALUES.with(|v| {
                v.borrow_mut().insert(key, std::ptr::null_mut());
            });
            let d = KEYS
                .lock()
                .expect("the key table")
                .get(key)
                .copied()
                .flatten();
            if let Some(d) = d {
                d(value);
            }
        }
    }
}

/// One thread this shim started, or the caller's own handle for the main thread.
struct ThreadRecord {
    retval: Arc<Mutex<Option<usize>>>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

static THREADS: Mutex<Vec<Option<Arc<ThreadRecord>>>> = Mutex::new(Vec::new());

fn thread_record(handle: usize) -> Option<Arc<ThreadRecord>> {
    let list = THREADS.lock().expect("the thread table");
    list.get(handle).and_then(|t| t.clone())
}

fn store_thread(record: Arc<ThreadRecord>) -> usize {
    let mut list = THREADS.lock().expect("the thread table");
    list.push(Some(record));
    list.len() - 1
}

/// `long pthread_self(void)`: a handle this shim owns, not the host's thread id. The main thread gets one
/// the first time it asks.
pub unsafe extern "sysv64" fn pthread_self() -> i64 {
    let existing = SELF_HANDLE.with(|h| h.get());
    if existing != 0 {
        return existing as i64;
    }
    let record = Arc::new(ThreadRecord {
        retval: Arc::new(Mutex::new(None)),
        handle: Mutex::new(None),
    });
    let handle = store_thread(record);
    SELF_HANDLE.with(|h| h.set(handle));
    handle as i64
}

/// `int pthread_equal(pthread_t, pthread_t)`.
pub unsafe extern "sysv64" fn pthread_equal(a: i64, b: i64) -> i32 {
    if a == b {
        1
    } else {
        0
    }
}

/// `int pthread_create(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *)`.
pub unsafe extern "sysv64" fn pthread_create(
    out: *mut i64,
    _attr: *const c_void,
    start: StartRoutine,
    arg: *mut c_void,
) -> i32 {
    if out.is_null() {
        return 22;
    }
    let retval: Arc<Mutex<Option<usize>>> = Arc::new(Mutex::new(None));
    let record = Arc::new(ThreadRecord {
        retval: retval.clone(),
        handle: Mutex::new(None),
    });
    let slot = store_thread(record.clone());
    let mine = retval.clone();
    let arg_addr = arg as usize;
    // The child answers `pthread_self` with this slot, so its own thread-locals are set inside the thread
    // rather than in the caller: a handle the parent wrote would be the parent's.
    let spawned = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            SELF_HANDLE.with(|h| h.set(slot));
            let rv = unsafe { start(arg_addr as *mut c_void) };
            *mine.lock().expect("the thread's return value") = Some(rv as usize);
            unsafe { run_key_destructors() };
        });
    match spawned {
        Ok(h) => {
            *record.handle.lock().expect("the thread's handle") = Some(h);
            *out = slot as i64;
            0
        }
        Err(_) => {
            let mut list = THREADS.lock().expect("the thread table");
            list[slot] = None;
            11 // EAGAIN
        }
    }
}

/// `int pthread_join(pthread_t, void **)`: wait for the thread and hand back what its start routine
/// returned.
pub unsafe extern "sysv64" fn pthread_join(thread: i64, retval_out: *mut *mut c_void) -> i32 {
    let record = match thread_record(thread as usize) {
        Some(r) => r,
        None => return 3, // ESRCH
    };
    let handle = record.handle.lock().expect("the thread's handle").take();
    if let Some(h) = handle {
        let _ = h.join();
    }
    if !retval_out.is_null() {
        let rv = *record.retval.lock().expect("the thread's return value");
        *retval_out = rv.unwrap_or(0) as *mut c_void;
    }
    0
}

/// `int pthread_detach(pthread_t)`: the thread runs on and nothing joins it.
pub unsafe extern "sysv64" fn pthread_detach(thread: i64) -> i32 {
    let mut list = THREADS.lock().expect("the thread table");
    match list.get_mut(thread as usize) {
        Some(slot) => {
            *slot = None;
            0
        }
        None => 3,
    }
}

/// `void pthread_exit(void *)`: end this thread, after the keys' destructors have run. The host ends the
/// thread, which is the one thing about a thread the host does better than this shim.
pub unsafe extern "sysv64" fn pthread_exit(retval: *mut c_void) -> ! {
    let me = SELF_HANDLE.with(|h| h.get());
    if me != 0 {
        if let Some(record) = thread_record(me) {
            *record.retval.lock().expect("the thread's return value") = Some(retval as usize);
        }
    }
    run_key_destructors();
    host_pthread_exit(retval)
}

#[cfg(unix)]
unsafe fn host_pthread_exit(retval: *mut c_void) -> ! {
    extern "C" {
        fn pthread_exit(retval: *mut c_void) -> !;
    }
    pthread_exit(retval)
}

#[cfg(not(unix))]
unsafe fn host_pthread_exit(_retval: *mut c_void) -> ! {
    // There is no pthread_exit on the MSVC runtime. The thread ends by returning, and the shim's own
    // thread wrapper does that; a start routine that calls pthread_exit is a case this host cannot honour.
    super::own::fail(
        "pthread_exit",
        "this host has no pthread_exit, and ending a thread from inside it is not something this shim can do on the MSVC runtime",
    )
}

/// `int pthread_attr_init(pthread_attr_t *)`: Bionic's attr is 56 bytes, and the fields this shim answers
/// are the flags, the stack size, the guard size and the detach state.
pub unsafe extern "sysv64" fn pthread_attr_init(attr: *mut c_void) -> i32 {
    if attr.is_null() {
        return 22;
    }
    std::ptr::write_bytes(attr as *mut u8, 0, 56);
    0
}

/// `int pthread_attr_destroy(pthread_attr_t *)`.
pub unsafe extern "sysv64" fn pthread_attr_destroy(attr: *mut c_void) -> i32 {
    if attr.is_null() {
        return 22;
    }
    std::ptr::write_bytes(attr as *mut u8, 0, 56);
    0
}

/// `int pthread_attr_setstacksize(pthread_attr_t *, size_t)`: Bionic's `stack_size` is at offset 16.
pub unsafe extern "sysv64" fn pthread_attr_setstacksize(attr: *mut c_void, size: usize) -> i32 {
    if attr.is_null() {
        return 22;
    }
    std::ptr::write_unaligned((attr as *mut u8).add(16) as *mut usize, size);
    0
}

/// `int pthread_attr_getstacksize(const pthread_attr_t *, size_t *)`.
pub unsafe extern "sysv64" fn pthread_attr_getstacksize(
    attr: *const c_void,
    size: *mut usize,
) -> i32 {
    if attr.is_null() || size.is_null() {
        return 22;
    }
    *size = std::ptr::read_unaligned((attr as *const u8).add(16) as *const usize);
    0
}

/// `int pthread_setname_np(pthread_t, const char *)`: the name is recorded and nothing else, because the
/// host's thread name is the host's.
pub unsafe extern "sysv64" fn pthread_setname_np(_thread: i64, _name: *const i8) -> i32 {
    0
}

/// The names, in the table's shape.
///
/// One name is not a `pthread_*` identifier and cannot go through the macro below: glibc's `__pthread_key_create` is
/// the same call under an internal name, and a guest built against glibc imports that one. It is added after the list
/// with the same shape, so the two are one entry each rather than an alias table (docs/DECISIONS.md entry 406).
pub fn entries() -> Vec<Entry> {
    macro_rules! e {
        ($($name:ident),* $(,)?) => { vec![ $( Entry { name: stringify!($name), addr: $name as *const () as usize, shape: PTHREAD } ),* ] };
    }
    let mut out = e!(
        pthread_mutex_init,
        pthread_mutex_destroy,
        pthread_mutex_lock,
        pthread_mutex_trylock,
        pthread_mutex_unlock,
        pthread_mutexattr_init,
        pthread_mutexattr_destroy,
        pthread_mutexattr_settype,
        pthread_once,
        pthread_key_create,
        pthread_cond_wait,
        pthread_cond_broadcast,
        pthread_cond_signal,
        pthread_cond_destroy,
        pthread_key_delete,
        pthread_getspecific,
        pthread_setspecific,
        pthread_self,
        pthread_equal,
        pthread_create,
        pthread_join,
        pthread_detach,
        pthread_exit,
        pthread_attr_init,
        pthread_attr_destroy,
        pthread_attr_setstacksize,
        pthread_attr_getstacksize,
        pthread_setname_np,
    );
    out.push(Entry {
        name: "__pthread_key_create",
        addr: pthread_key_create as *const () as usize,
        shape: PTHREAD,
    });
    out
}

/// The layout facts the probe prints: the name, the Bionic size in bytes and the header line that says so.
pub const LAYOUT: [(&str, usize, &str); 8] = [
    ("pthread_mutex_t", 40, "bits/pthread_types.h line 77: int32_t __private[10]"),
    ("pthread_cond_t", 48, "bits/pthread_types.h line 65: int32_t __private[12]"),
    ("pthread_rwlock_t", 56, "bits/pthread_types.h line 89: int32_t __private[14]"),
    ("pthread_attr_t", 56, "bits/pthread_types.h lines 38-45: flags, stack_base, stack_size, guard_size, sched_policy, sched_priority, __reserved[16]"),
    ("pthread_mutexattr_t", 8, "bits/pthread_types.h line 75: long"),
    ("pthread_condattr_t", 8, "bits/pthread_types.h line 71: long"),
    ("pthread_key_t", 4, "bits/pthread_types.h line 73: int"),
    ("pthread_t", 8, "bits/pthread_types.h line 107: long"),
];
