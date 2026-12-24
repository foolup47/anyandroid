//! The local reference table a JNI environment needs: the handles it issues, the frames that scope them,
//! and the answers the interface gives for both (docs/DECISIONS.md entries 233, 234 and 235, where the
//! loader path grew the same table for the pinned object's `JNI_OnLoad` and left local frames unmodelled).
//!
//! This is the table, not the interface. Nothing here is registered in `super::entries()`, so no name is
//! offered to a loaded object yet; what it holds is the reference lifetime an environment has to model
//! before it can answer `NewLocalRef`, `DeleteLocalRef`, `PushLocalFrame` and `PopLocalFrame` at all.
//!
//! The interface, chapter 4 of the JNI specification
//! (`https://docs.oracle.com/en/java/javase/21/docs/specs/jni/functions.html`):
//!
//! * `NewLocalRef`, index 25: "Creates a new local reference that refers to the same object as `ref`. The
//!   given `ref` may be a global, a local reference or `NULL`. Returns `NULL` if `ref` refers to `null`."
//! * `DeleteLocalRef`, index 23: "Deletes the local reference pointed to by `localRef`." "The function
//!   does nothing in the case of a `NULL` value passed here."
//! * `PushLocalFrame`, index 19: "Creates a new local reference frame, in which at least a given number of
//!   local references can be created." "Note that local references already created in previous local
//!   frames are still valid in the current local frame."
//! * `PopLocalFrame`, index 20: "Pops off the current local reference frame, frees all the local
//!   references, and returns a local reference in the previous local reference frame for the given
//!   `result` object." "Pass `NULL` as `result` if you do not need to return a reference to the previous
//!   frame." It returns "a local reference in the previous local reference frame for the given `result`
//!   object, or `NULL` if the given `result` object was `NULL`."
//!
//! Three decisions, because the interface leaves them to the implementation:
//!
//! * **A handle is a slot and a generation.** The interface calls a reference opaque; this table answers
//!   with an index into a slot vector plus the generation the slot held when the handle was issued. The
//!   index is what keeps a handle stable when the vector grows: growth moves the vector's buffer, and no
//!   handle is an address into it. The generation is what makes a freed handle refusable: freeing a slot
//!   bumps its generation, so an old handle names a slot whose generation has moved on, and this table
//!   refuses it instead of answering with whatever reference took the slot.
//! * **A frame records what it issued, not a watermark.** A slot freed before a frame was pushed can be
//!   reused inside it, and a reference issued before the frame can be deleted inside it. Each frame keeps
//!   the `(slot, generation)` pairs it issued, and a pop frees only pairs whose slot still holds that
//!   generation, so a reference is freed exactly once by the frame that made it.
//! * **`PopLocalFrame`'s result is carried out of the frame.** The interface names the argument and says
//!   what it returns, so a pop answers a fresh local reference in the previous frame to the object the
//!   argument named, and `NULL` when the argument was `NULL`. A reference that is not live is refused
//!   rather than promoted, and a refused result does not pop: the frame stays open with its references
//!   intact. The interface does not say what a `result` from an older frame means, because `result` is an
//!   object and an older frame's local reference is valid in the current one; this table carries it the
//!   same way, as a fresh local reference in the previous frame, and leaves the older frame's own handle
//!   live.
//!
//! What this table does not do, and the tests do not claim:
//!
//! * No global references belong to a table. `NewGlobalRef` and `DeleteGlobalRef` were added to this file by entry 387,
//!   and a global is issued into the process-wide space entry 790 describes rather than into the table that asked for
//!   it, because the interface's global is valid until it is deleted and from any thread.
//! * No exceptions. `PushLocalFrame` answers a negative `jint` and a pending `OutOfMemoryError` when it
//!   cannot reserve; this table has no exception machinery, so allocation failure is the host allocator's
//!   abort and `push_local_frame` has no error to return.
//! * No weak references, so the `NULL` answer `NewLocalRef` may give for a collected weak global does not
//!   arise.
//! * A global reference belongs to the process and not to the environment that issued it, and its handle is marked in
//!   the slot field so one type still carries both kinds. A local reference belongs to the frame that issued it, and a
//!   handle carried to a different table is refused there: the table has no thread check, and the rule it follows is
//!   the interface's own, that a local is scoped to a frame on the thread that made it (docs/DECISIONS.md entry 790).
//! * No interface table. The indices above are what a later step binds these four calls at; this change
//!   registers nothing.

use core::fmt;
use core::num::NonZeroUsize;

/// The bit that marks a handle as naming the process-wide global space rather than the table that issued it.
///
/// A global reference belongs to the VM, not to an environment: the interface says a `NewGlobalRef` reference "remains
/// valid until it is explicitly deleted by the native code", and a native thread may use one from any thread. So the
/// space is process-wide, and the two kinds share one `Handle` type with this bit telling them apart. The slot vector
/// of one environment is bounded by its own allocations, so the high bit is free (docs/DECISIONS.md entry 790).
const GLOBAL: u32 = 1 << 31;

/// One slot of the process-wide global space.
struct GlobalSlot {
    /// The generation this slot held when its handle was issued, bumped by a delete so a freed handle is refused.
    generation: u32,
    /// The object the live global names, or `None` when the slot is free.
    object: Option<NonZeroUsize>,
}

/// Every global reference this process has issued, whichever environment issued it.
///
/// A global is not freed by a frame pop and is not scoped to the thread that made it, so it cannot live in a table that
/// is dropped when a native method returns or when a thread detaches. The lock is held only for the length of one
/// lookup, and an environment is behind `&mut self`, so two threads never hold one environment while reaching for it.
static GLOBALS: std::sync::Mutex<Vec<GlobalSlot>> = std::sync::Mutex::new(Vec::new());

/// The global space, locked.
fn globals() -> std::sync::MutexGuard<'static, Vec<GlobalSlot>> {
    GLOBALS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A global handle resolved against the process-wide space: live answers its object, a slot that was deleted answers
/// `Freed`, and a slot whose generation moved on answers `Reused`.
fn resolve_global(handle: Handle) -> Result<NonZeroUsize, Error> {
    let index = (handle.slot & !GLOBAL) as usize;
    let space = globals();
    match space.get(index) {
        Some(slot) => match slot.object {
            Some(object) if slot.generation == handle.generation => Ok(object),
            Some(_) => Err(Error::Reused { handle }),
            None => Err(Error::Freed { handle }),
        },
        None => Err(Error::Unknown { handle }),
    }
}

/// Serialises the tests that read the process-wide space, so a count one test asserts is not moved by a test running
/// beside it. The space is process-wide by design, which is the point of this cut.
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A local reference this table issued. Opaque: the two fields are this table's encoding, and a handle is
/// meaningful only to the table that issued it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Handle {
    /// The slot the reference lives in.
    slot: u32,
    /// The generation that slot held when this handle was issued.
    generation: u32,
}

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.slot & GLOBAL != 0 {
            write!(f, "global {}.{}", self.slot & !GLOBAL, self.generation)
        } else {
            write!(f, "handle {}.{}", self.slot, self.generation)
        }
    }
}

/// Why a handle was refused. A live handle is never one of these, and the three dead kinds are kept apart
/// because they say different things about the table: a handle that was never issued, one whose reference
/// was freed, and one whose slot now holds a later reference.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// The handle names a slot this table never issued a reference in.
    Unknown { handle: Handle },
    /// The handle names a reference that was deleted, or freed with the frame that made it, and no
    /// later reference has taken the slot.
    Freed { handle: Handle },
    /// The handle names a slot that now holds a later live reference: the reference it named is gone, and
    /// this table refuses to answer with the one that took its place.
    Reused { handle: Handle },
    /// A frame was popped with no frame pushed. The base frame is the native method's own, and freeing it
    /// is the native method's return, not a call.
    NoFrame,
    /// The handle names a reference that is not a global, and only a global can be deleted through
    /// `DeleteGlobalRef`: a local belongs to the frame that issued it (docs/DECISIONS.md entry 387).
    NotGlobal { handle: Handle },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unknown { handle } => {
                write!(f, "{handle} was never issued by this table")
            }
            Error::Freed { handle } => {
                write!(f, "{handle} was deleted or freed with its frame")
            }
            Error::Reused { handle } => {
                write!(
                    f,
                    "{handle} is gone and its slot now holds a later reference"
                )
            }
            Error::NoFrame => {
                write!(f, "there is no pushed frame to pop")
            }
            Error::NotGlobal { handle } => {
                write!(
                    f,
                    "{handle} is not a global reference, and only a global is deleted through DeleteGlobalRef"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

/// One slot: the object a live reference names, the generation it holds, and whether it is live.
struct Slot {
    object: NonZeroUsize,
    generation: u32,
    live: bool,
}

/// One open frame: the references it issued, in the order it issued them, each as the slot index and the
/// generation the slot held at that moment.
struct Frame {
    issued: Vec<(u32, u32)>,
}

/// The local reference table of one environment, with the frame stack the interface scopes references by.
///
/// A table starts with one frame open, the base frame, which stands for the native method call itself: a
/// reference created with no `push_local_frame` belongs to it, and it is not poppable. Dropping the table
/// frees everything, which is what the interface does when the native method returns.
pub struct Refs {
    slots: Vec<Slot>,
    /// Slots that are not live, ready to be reused. LIFO, so a slot freed last is reused first, which is
    /// what makes the reuse path in the tests the one a frame actually takes.
    free: Vec<u32>,
    frames: Vec<Frame>,
    live: usize,
}

impl Default for Refs {
    fn default() -> Self {
        Refs::new()
    }
}

impl Refs {
    /// A table with the base frame open and no references issued.
    pub fn new() -> Refs {
        Refs {
            slots: Vec::new(),
            free: Vec::new(),
            frames: vec![Frame { issued: Vec::new() }],
            live: 0,
        }
    }

    /// Issue a local reference for an object. The interface has no function for this, because in a VM the
    /// object comes out of the VM; here it is what a call that answers an object (`FindClass`, `NewObject`,
    /// a field read) does with the object it found. The reference belongs to the innermost open frame.
    pub fn issue(&mut self, object: NonZeroUsize) -> Handle {
        let handle = self.allocate(object);
        self.frames
            .last_mut()
            .expect("a frame is always open")
            .issued
            .push((handle.slot, handle.generation));
        handle
    }

    /// Issue a global reference for an object: a handle in the process-wide space, recorded in no frame, so
    /// `pop_local_frame` cannot free it and `delete_global_ref` is the only path that does. The space is not this table's,
    /// so the handle is usable from any environment and outlives this one (docs/DECISIONS.md entries 387 and 790).
    pub fn issue_global(&mut self, object: NonZeroUsize) -> Handle {
        let mut space = globals();
        let index = match space.iter().position(|slot| slot.object.is_none()) {
            Some(index) => index,
            None => {
                space.push(GlobalSlot {
                    generation: 0,
                    object: None,
                });
                space.len() - 1
            }
        };
        let held = &mut space[index];
        held.object = Some(object);
        Handle {
            slot: GLOBAL | index as u32,
            generation: held.generation,
        }
    }

    /// `void DeleteGlobalRef(JNIEnv *env, jobject obj)`, index 22: free the global reference and answer the object
    /// it named, so a caller with a heap behind it can release that object once. `NULL` does nothing. A handle that
    /// is not live is refused rather than answered with the slot's next occupant, and a handle that is not a global
    /// is refused as well: deleting a local through this path would leave the frame that issued it holding a slot it
    /// will free again.
    pub fn delete_global_ref(
        &mut self,
        reference: Option<Handle>,
    ) -> Result<Option<NonZeroUsize>, Error> {
        let Some(handle) = reference else {
            return Ok(None);
        };
        if handle.slot & GLOBAL == 0 {
            return Err(Error::NotGlobal { handle });
        }
        let index = (handle.slot & !GLOBAL) as usize;
        let mut space = globals();
        let Some(slot) = space.get_mut(index) else {
            return Err(Error::Unknown { handle });
        };
        let Some(object) = slot.object else {
            return Err(Error::Freed { handle });
        };
        if slot.generation != handle.generation {
            return Err(Error::Reused { handle });
        }
        slot.object = None;
        slot.generation = slot.generation.wrapping_add(1);
        Ok(Some(object))
    }

    /// How many live references name this object, globals and locals together: what decides whether releasing one
    /// reference releases the object behind it (docs/DECISIONS.md entry 387). A global in the process-wide space counts
    /// whichever environment issued it, or an object a global still names would be released when the environment that
    /// made the global let go of its own references (docs/DECISIONS.md entry 790).
    pub fn references(&self, object: NonZeroUsize) -> usize {
        let locals = self
            .slots
            .iter()
            .filter(|slot| slot.live && slot.object == object)
            .count();
        let shared = globals()
            .iter()
            .filter(|slot| slot.object == Some(object))
            .count();
        locals + shared
    }

    /// How many global references are live in the process, whichever environment issued them.
    pub fn globals(&self) -> usize {
        globals()
            .iter()
            .filter(|slot| slot.object.is_some())
            .count()
    }

    /// Take a live slot for an object and answer its handle, recording it in no frame. The caller decides which
    /// list the handle belongs to.
    fn allocate(&mut self, object: NonZeroUsize) -> Handle {
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                self.slots.push(Slot {
                    object,
                    generation: 0,
                    live: false,
                });
                (self.slots.len() - 1) as u32
            }
        };
        let held = &mut self.slots[slot as usize];
        held.object = object;
        held.live = true;
        let handle = Handle {
            slot,
            generation: held.generation,
        };
        self.live += 1;
        handle
    }

    /// What a live handle names, for a caller that is about to use the reference.
    pub fn object(&self, handle: Handle) -> Result<NonZeroUsize, Error> {
        self.resolve(handle)
    }

    /// `jobject NewLocalRef(JNIEnv *env, jobject ref)`, index 25: a second local reference to the object
    /// `ref` names, in the innermost open frame. `NULL` answers `NULL`. A handle that is not live is
    /// refused rather than answered with a new reference to a slot's current occupant.
    pub fn new_local_ref(&mut self, reference: Option<Handle>) -> Result<Option<Handle>, Error> {
        match reference {
            Some(handle) => {
                let object = self.resolve(handle)?;
                Ok(Some(self.issue(object)))
            }
            None => Ok(None),
        }
    }

    /// `void DeleteLocalRef(JNIEnv *env, jobject localRef)`, index 23: free the one reference the handle
    /// names. `NULL` does nothing, as the interface says. Every other handle to the same object stays live,
    /// because a handle is a reference and not an object.
    pub fn delete_local_ref(&mut self, reference: Option<Handle>) -> Result<(), Error> {
        match reference {
            Some(handle) => {
                if handle.slot & GLOBAL != 0 {
                    return Err(Error::NotGlobal { handle });
                }
                self.resolve(handle)?;
                self.release(handle.slot, handle.generation);
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// `jint PushLocalFrame(JNIEnv *env, jint capacity)`, index 19: open a frame in which at least
    /// `capacity` local references can be created. The capacity is a floor, not a limit, as the interface
    /// says, so the table reserves the room and then grows as it always does; references from the frames
    /// below stay valid, which is the interface's own note.
    pub fn push_local_frame(&mut self, capacity: u32) {
        self.slots.reserve(capacity as usize);
        self.frames.push(Frame { issued: Vec::new() });
    }

    /// `jobject PopLocalFrame(JNIEnv *env, jobject result)`, index 20: close the innermost pushed frame,
    /// free the references it issued, and answer a fresh local reference in the frame below for the object
    /// `result` named, or `NULL` when `result` was `NULL`.
    ///
    /// The result is resolved before the frame frees anything, because the handle it names is normally one
    /// this frame issued and is gone once the pop has run. A handle that is not live is refused and the
    /// frame stays open. The base frame is not poppable.
    #[cfg(test)]
    pub fn pop_local_frame(&mut self, result: Option<Handle>) -> Result<Option<Handle>, Error> {
        self.pop_local_frame_returning_objects(result)
            .map(|(carried, _)| carried)
    }

    /// The same pop, and the objects its references named, so a caller with a heap behind it can release them. A pop
    /// frees a whole frame's references at once; without this the objects behind them are never released
    /// (docs/DECISIONS.md entry 378).
    pub fn pop_local_frame_returning_objects(
        &mut self,
        result: Option<Handle>,
    ) -> Result<(Option<Handle>, Vec<NonZeroUsize>), Error> {
        if self.frames.len() == 1 {
            return Err(Error::NoFrame);
        }
        let carried = match result {
            Some(handle) => Some(self.resolve(handle)?),
            None => None,
        };
        let frame = self.frames.pop().expect("a pushed frame");
        let mut freed = Vec::new();
        for (slot, generation) in frame.issued.into_iter().rev() {
            let object = match self.slots.get(slot as usize) {
                Some(held) if held.live && held.generation == generation => Some(held.object),
                _ => None,
            };
            self.release(slot, generation);
            if let Some(object) = object {
                freed.push(object);
            }
        }
        Ok((carried.map(|object| self.issue(object)), freed))
    }

    /// How many local references are live.
    pub fn live(&self) -> usize {
        self.live
    }

    /// How many frames are open, the base frame included.
    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    /// The object a live handle names, or which kind of dead handle it is.
    fn resolve(&self, handle: Handle) -> Result<NonZeroUsize, Error> {
        if handle.slot & GLOBAL != 0 {
            return resolve_global(handle);
        }
        match self.slots.get(handle.slot as usize) {
            Some(slot) if slot.live && slot.generation == handle.generation => Ok(slot.object),
            Some(slot) if slot.live => Err(Error::Reused { handle }),
            Some(_) => Err(Error::Freed { handle }),
            None => Err(Error::Unknown { handle }),
        }
    }

    /// Free one slot, if it still holds the generation the caller saw. A slot freed and reused before the
    /// frame that made the handle pops is not freed twice: the second release finds a different generation
    /// and does nothing.
    fn release(&mut self, slot: u32, generation: u32) {
        let index = slot as usize;
        let held = match self.slots.get_mut(index) {
            Some(held) if held.live && held.generation == generation => held,
            _ => return,
        };
        held.live = false;
        held.generation = held.generation.wrapping_add(1);
        self.live -= 1;
        self.free.push(slot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An object address. The table never dereferences one, so any non-zero number stands for an object,
    /// and two different numbers stand for two different objects.
    fn object(address: usize) -> NonZeroUsize {
        NonZeroUsize::new(address).expect("a non-null object address")
    }

    /// A global belongs to the process, a local belongs to the table that issued it, and the two deletes refuse each
    /// other's kind. This is the negative case the move owes: a local offered to `DeleteGlobalRef` and a global offered to
    /// `DeleteLocalRef` are refused rather than freed through a path that would free them twice
    /// (docs/DECISIONS.md entry 790).
    #[test]
    fn a_global_is_usable_from_another_table_and_each_delete_refuses_the_other_kind() {
        let _guard = test_lock();
        let mut first = Refs::new();
        let global = first.issue_global(object(0x5000));
        assert_eq!(
            first.object(global).expect("the global names its object"),
            object(0x5000)
        );
        // A second table is what a second thread gets: it did not issue the global, and it resolves it anyway.
        let mut second = Refs::new();
        assert_eq!(
            second
                .object(global)
                .expect("a global is usable from another environment"),
            object(0x5000)
        );
        // A local issued by the first table is not a handle the second one knows.
        let local = first.issue(object(0x5000));
        assert!(
            matches!(second.object(local), Err(Error::Unknown { .. })),
            "a local reference belongs to the table that issued it"
        );
        // The interface allows a global as `NewLocalRef`'s argument, so a table can promote one into its own frame.
        let promoted = second
            .new_local_ref(Some(global))
            .expect("a global is a legal argument")
            .expect("a local reference");
        assert_eq!(second.object(promoted).expect("live"), object(0x5000));
        assert!(matches!(
            first.delete_global_ref(Some(local)),
            Err(Error::NotGlobal { .. })
        ));
        assert!(matches!(
            second.delete_local_ref(Some(global)),
            Err(Error::NotGlobal { .. })
        ));
        assert_eq!(
            first.references(object(0x5000)),
            2,
            "the shared global and the first table's local both name the object, and a global counts in any table"
        );
        assert_eq!(
            second.references(object(0x5000)),
            2,
            "the second table holds the promoted local, and the shared global counts in every table"
        );
        second.delete_local_ref(Some(promoted)).expect("the local");
        first.delete_global_ref(Some(global)).expect("the global");
        assert!(
            matches!(second.object(global), Err(Error::Freed { .. })),
            "a global deleted on one table is freed on the other, not answered"
        );
        assert_eq!(
            first.references(object(0x5000)),
            1,
            "only the first table's local is left"
        );
        assert_eq!(
            second.references(object(0x5000)),
            0,
            "the second table holds nothing that names the object"
        );
        first.delete_local_ref(Some(local)).expect("the local");
        assert_eq!(second.globals(), 0, "the space is empty again");
    }

    #[test]
    fn new_local_ref_answers_a_second_handle_to_the_same_object() {
        let mut refs = Refs::new();
        let first = refs.issue(object(0x1000));
        let second = refs
            .new_local_ref(Some(first))
            .expect("a live handle")
            .expect("a handle, not null");
        assert_ne!(first, second, "a new reference is a new handle");
        assert_eq!(refs.object(second).unwrap(), object(0x1000));
        assert_eq!(
            refs.object(first).unwrap(),
            object(0x1000),
            "the handle it was made from is still live"
        );
        assert_eq!(refs.live(), 2);
    }

    #[test]
    fn delete_local_ref_invalidates_only_the_handle_it_was_given() {
        let mut refs = Refs::new();
        let first = refs.issue(object(0x2000));
        let second = refs.new_local_ref(Some(first)).unwrap().unwrap();
        refs.delete_local_ref(Some(second)).expect("a live handle");
        assert_eq!(
            refs.object(first).unwrap(),
            object(0x2000),
            "the other reference to the same object is untouched"
        );
        assert_eq!(refs.object(second), Err(Error::Freed { handle: second }));
        assert_eq!(refs.live(), 1);
    }

    #[test]
    fn null_is_null_and_not_an_error() {
        let mut refs = Refs::new();
        assert_eq!(refs.new_local_ref(None), Ok(None));
        assert_eq!(refs.delete_local_ref(None), Ok(()));
        assert_eq!(refs.live(), 0);
    }

    #[test]
    fn a_popped_frame_frees_what_it_created_and_keeps_the_reference_from_before_it() {
        let mut refs = Refs::new();
        let outer = refs.issue(object(0x3000));
        refs.push_local_frame(16);
        let inner = refs.issue(object(0x3100));
        assert_eq!(
            refs.object(outer).unwrap(),
            object(0x3000),
            "a reference from a previous frame is valid in this one, as the interface notes"
        );
        assert_eq!(refs.pop_local_frame(None), Ok(None));
        assert_eq!(refs.object(outer).unwrap(), object(0x3000));
        assert_eq!(refs.object(inner), Err(Error::Freed { handle: inner }));
        assert_eq!(refs.live(), 1);
    }

    #[test]
    fn a_handle_from_a_popped_frame_never_answers_the_reference_that_took_its_slot() {
        let mut refs = Refs::new();
        refs.push_local_frame(1);
        let gone = refs.issue(object(0x4000));
        refs.pop_local_frame(None).expect("a pushed frame");
        refs.push_local_frame(1);
        let now = refs.issue(object(0x4100));
        assert_eq!(
            now.slot, gone.slot,
            "the slot is reused, which is what makes the next assertion the one that matters"
        );
        assert_ne!(now, gone);
        assert_eq!(
            refs.object(gone),
            Err(Error::Reused { handle: gone }),
            "the old handle is refused, not answered with 0x4100"
        );
        assert_eq!(refs.object(now).unwrap(), object(0x4100));
    }

    #[test]
    fn pop_local_frame_carries_its_result_into_the_previous_frame() {
        let mut refs = Refs::new();
        refs.push_local_frame(4);
        let inside = refs.issue(object(0x5000));
        let carried = refs
            .pop_local_frame(Some(inside))
            .expect("a pushed frame")
            .expect("a handle, not null");
        assert_ne!(carried, inside, "the answer is a fresh reference");
        assert_eq!(
            carried.slot, inside.slot,
            "the pop freed the slot and the carried reference took it back, which is the case the next line is about"
        );
        assert_eq!(refs.object(carried).unwrap(), object(0x5000));
        assert_eq!(
            refs.object(inside),
            Err(Error::Reused { handle: inside }),
            "the old handle is refused rather than answered with the reference that took its slot"
        );
        assert_eq!(
            refs.live(),
            1,
            "the frame's references are freed and the carried one is issued"
        );
    }

    #[test]
    fn a_carried_reference_belongs_to_the_frame_it_was_carried_into() {
        let mut refs = Refs::new();
        refs.push_local_frame(2);
        refs.push_local_frame(2);
        let inside = refs.issue(object(0x6000));
        let carried = refs.pop_local_frame(Some(inside)).unwrap().unwrap();
        refs.pop_local_frame(None).expect("the frame below");
        assert_eq!(refs.object(carried), Err(Error::Freed { handle: carried }));
        assert_eq!(refs.live(), 0);
    }

    #[test]
    fn a_null_result_answers_null_and_still_frees_the_frame() {
        let mut refs = Refs::new();
        refs.push_local_frame(1);
        let inside = refs.issue(object(0x7000));
        assert_eq!(refs.pop_local_frame(None), Ok(None));
        assert_eq!(refs.object(inside), Err(Error::Freed { handle: inside }));
    }

    #[test]
    fn pop_local_frame_refuses_an_invalid_result_and_leaves_the_frame_open() {
        let mut refs = Refs::new();
        refs.push_local_frame(2);
        let deleted = refs.issue(object(0x8000));
        let live = refs.issue(object(0x8100));
        refs.delete_local_ref(Some(deleted)).unwrap();
        assert_eq!(
            refs.pop_local_frame(Some(deleted)),
            Err(Error::Freed { handle: deleted })
        );
        assert_eq!(refs.frames(), 2, "the refusal is not a pop");
        assert_eq!(
            refs.object(live).unwrap(),
            object(0x8100),
            "the frame's other references are untouched"
        );
    }

    #[test]
    fn a_result_from_an_older_frame_is_carried_and_stays_live_in_its_own_frame() {
        let mut refs = Refs::new();
        let outer = refs.issue(object(0x9000));
        refs.push_local_frame(2);
        let carried = refs
            .pop_local_frame(Some(outer))
            .expect("a pushed frame")
            .expect("a handle, not null");
        assert_ne!(carried, outer);
        assert_eq!(refs.object(carried).unwrap(), object(0x9000));
        assert_eq!(
            refs.object(outer).unwrap(),
            object(0x9000),
            "the outer frame's own handle was not in the popped frame, so the pop did not free it"
        );
    }

    #[test]
    fn the_base_frame_is_not_poppable() {
        let mut refs = Refs::new();
        assert_eq!(refs.pop_local_frame(None), Err(Error::NoFrame));
        assert_eq!(refs.frames(), 1);
    }

    #[test]
    fn nested_frames_free_only_their_own_references() {
        let mut refs = Refs::new();
        let base = refs.issue(object(0xb000));
        refs.push_local_frame(2);
        let outer = refs.issue(object(0xb100));
        refs.push_local_frame(2);
        let inner = refs.issue(object(0xb200));
        for (handle, address) in [(base, 0xb000), (outer, 0xb100), (inner, 0xb200)] {
            assert_eq!(refs.object(handle).unwrap(), object(address));
        }
        refs.pop_local_frame(None).unwrap();
        assert_eq!(refs.object(inner), Err(Error::Freed { handle: inner }));
        assert_eq!(refs.object(outer).unwrap(), object(0xb100));
        assert_eq!(refs.object(base).unwrap(), object(0xb000));
        refs.pop_local_frame(None).unwrap();
        assert_eq!(refs.object(outer), Err(Error::Freed { handle: outer }));
        assert_eq!(refs.object(base).unwrap(), object(0xb000));
    }

    #[test]
    fn a_slot_freed_and_reused_inside_one_frame_is_freed_once_when_the_frame_pops() {
        let mut refs = Refs::new();
        refs.push_local_frame(1);
        let first = refs.issue(object(0xc000));
        refs.delete_local_ref(Some(first)).unwrap();
        let second = refs.issue(object(0xc100));
        assert_eq!(
            second.slot, first.slot,
            "the deleted slot is the one reused"
        );
        refs.pop_local_frame(None).unwrap();
        assert_eq!(refs.live(), 0);
        let a = refs.issue(object(0xc200));
        let b = refs.issue(object(0xc300));
        assert_ne!(
            a.slot, b.slot,
            "a slot freed twice would be handed out twice, and the second issue would overwrite the first"
        );
        assert_eq!(refs.object(a).unwrap(), object(0xc200));
        assert_eq!(refs.object(b).unwrap(), object(0xc300));
    }

    #[test]
    fn a_frame_that_asked_for_one_reference_still_issues_more() {
        let mut refs = Refs::new();
        refs.push_local_frame(1);
        let handles: Vec<Handle> = (0..8).map(|n| refs.issue(object(0xd000 + n))).collect();
        assert_eq!(refs.live(), 8, "the capacity is a floor, not a limit");
        refs.pop_local_frame(None).unwrap();
        assert_eq!(refs.live(), 0);
        for handle in handles {
            assert!(refs.object(handle).is_err());
        }
    }

    #[test]
    fn growth_keeps_every_live_handle_valid_and_naming_the_same_object() {
        let mut refs = Refs::new();
        let first = refs.issue(object(0xa000));
        let room_before = refs.slots.capacity();
        let mut issued = vec![first];
        for n in 1..2000 {
            issued.push(refs.issue(object(0xa000 + n)));
        }
        assert!(
            refs.slots.capacity() > room_before,
            "the table grew: {} slots of room, from {room_before}",
            refs.slots.capacity()
        );
        assert_eq!(refs.object(first).unwrap(), object(0xa000));
        for (n, handle) in issued.iter().enumerate() {
            assert_eq!(refs.object(*handle).unwrap(), object(0xa000 + n));
        }
        assert_eq!(refs.live(), issued.len());
    }
}
