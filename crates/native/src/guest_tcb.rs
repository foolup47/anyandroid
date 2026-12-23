//! The guest's thread control block, established before an object's start-up code runs (docs/DECISIONS.md entry 722).
//!
//! Why the loader owns this: `Image::load_with` is what decides to call an object's constructors, so it is what has to be
//! able to support the code it calls. Before entry 719 the arrays were read before relocation and were always empty, so
//! nothing of an object's ran and nothing noticed that on a host whose C library owns `%fs` there was no block for the
//! object's thread-local reads to land in. Entry 719 made the constructors run, and three Windows rows died in them.
//!
//! What it is not: a fix for a host that owns the register. On Linux `%fs` is the C library's and the object's
//! thread-local reads are answered from it, so `ensure` reports `NotThisHost` and writes nothing - the loader does not take
//! a register the process is using.

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

/// What `ensure` did, in the words a row can print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tcb {
    /// This host's C library owns `%fs`, so there is no block to build and none was written.
    NotThisHost,
    /// `ANYANDROID_NO_GUEST_TCB` was set: the step a row withholds to prove the block is what the constructor needed.
    Withheld,
    /// A block was already established for this process, and this is where it is.
    Already(usize),
    /// A block was built and `%fs` written to it.
    Built(usize),
    /// This host needs a block and one could not be built. Its own words, never the hook's: an allocation that fails and a
    /// step that was deliberately withheld are two different things and must not read the same
    /// (docs/DECISIONS.md entry 723).
    Failed(String),
}

impl Tcb {
    pub fn describe(&self) -> String {
        match self {
            Tcb::NotThisHost => "not this host: the C library owns the thread pointer".to_string(),
            Tcb::Withheld => "withheld by ANYANDROID_NO_GUEST_TCB".to_string(),
            Tcb::Already(at) => format!("already established at {at:#x}"),
            Tcb::Built(at) => format!("built at {at:#x}"),
            Tcb::Failed(why) => format!("the block could not be built: {why}"),
        }
    }
}

const NOTHING: u8 = 0;
const NOT_THIS_HOST: u8 = 1;
const WITHHELD: u8 = 2;
const ESTABLISHED: u8 = 3;
const FAILED: u8 = 4;

static LAST: AtomicU8 = AtomicU8::new(NOTHING);
static AT: AtomicUsize = AtomicUsize::new(0);

/// Establish the guest's thread block if this host needs one and none exists yet, and report what happened.
///
/// Idempotent by design: a caller that has already built a block - every example that did before the loader did - gets
/// `Already` back and nothing is written twice, so the existing calls stay and are harmless rather than removed.
pub fn ensure() -> Tcb {
    let outcome = establish();
    let (code, at) = match outcome {
        Tcb::NotThisHost => (NOT_THIS_HOST, 0),
        Tcb::Withheld => (WITHHELD, 0),
        Tcb::Already(at) => (ESTABLISHED, at),
        Tcb::Built(at) => (ESTABLISHED, at),
        Tcb::Failed(_) => (FAILED, 0),
    };
    LAST.store(code, Ordering::SeqCst);
    AT.store(at, Ordering::SeqCst);
    outcome
}

/// What the last `ensure` did, without acting. `NotThisHost` before the first call on a host with no block to build.
pub fn last() -> Tcb {
    match LAST.load(Ordering::SeqCst) {
        NOT_THIS_HOST => Tcb::NotThisHost,
        WITHHELD => Tcb::Withheld,
        ESTABLISHED => Tcb::Already(AT.load(Ordering::SeqCst)),
        FAILED => Tcb::Failed("the last attempt failed".to_string()),
        _ => Tcb::NotThisHost,
    }
}

#[cfg(windows)]
fn establish() -> Tcb {
    use std::sync::OnceLock;
    static BLOCK: OnceLock<usize> = OnceLock::new();
    if std::env::var_os("ANYANDROID_NO_GUEST_TCB").is_some() {
        return Tcb::Withheld;
    }
    if let Some(at) = BLOCK.get() {
        return Tcb::Already(*at);
    }
    let block = match crate::sys::alloc(4096) {
        Ok(block) => block,
        Err(e) => return Tcb::Failed(format!("the block could not be allocated: {e}")),
    };
    let dtv = match crate::sys::alloc(4096) {
        Ok(dtv) => dtv,
        Err(e) => return Tcb::Failed(format!("the block's dtv could not be allocated: {e}")),
    };
    crate::tcb::init(block, dtv);
    // Through the loader's own writer, so every write of `%fs` in this tree goes through one function
    // (docs/DECISIONS.md entry 564).
    crate::sys::write_fs_base(block as u64);
    let _ = BLOCK.set(block);
    Tcb::Built(block)
}

#[cfg(not(windows))]
fn establish() -> Tcb {
    if std::env::var_os("ANYANDROID_NO_GUEST_TCB").is_some() {
        return Tcb::Withheld;
    }
    Tcb::NotThisHost
}
