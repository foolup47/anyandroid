//! The thread control block a Bionic guest expects at its thread pointer.
//!
//! A Windows process has no `%fs` base at all, and the object's stack-protector prologue reads `%fs:0x28`. On
//! Android that address is `TLS_SLOT_STACK_GUARD` inside the block `__get_tls()` returns, so a guest running
//! here needs a block of that shape before any of its code runs. The layout below is Bionic's, read at
//! `android-14.0.0_r1` (docs/DECISIONS.md entry 151):
//!
//! - `libc/private/bionic_tls.h:52-53` — `struct bionic_tcb { void* raw_slots_storage[BIONIC_TLS_SLOTS]; }`,
//!   and `:54-55` — "Return a reference to a slot given its TP-relative TLS_SLOT_xxx index. The thread pointer
//!   (i.e. `__get_tls()`) points at `&tls_slot(0)`."
//! - `libc/platform/bionic/tls_defines.h:89-104`, the `__i386__ || __x86_64__` block — `MIN_TLS_SLOT 0`,
//!   `TLS_SLOT_SELF 0`, `TLS_SLOT_THREAD_ID 1`, `TLS_SLOT_STACK_GUARD 5`, `TLS_SLOT_DTV 8`, `MAX_TLS_SLOT 9`.
//! - `libc/platform/bionic/tls_defines.h:124` — `BIONIC_TLS_SLOTS (MAX_TLS_SLOT - MIN_TLS_SLOT + 1)`, which is
//!   9 - 0 + 1 = 10.
//! - `libc/bionic/__libc_init_main_thread.cpp:79-86` — `__init_tcb` points slot 0 at itself, "On x86, slot 0
//!   must point to itself so code can read the thread pointer by loading %fs:0 or %gs:0", and puts the thread
//!   in slot 1; `:87-92` — `__init_tcb_dtv` points slot 8 at a static empty `TlsDtv`.
//! - `libc/bionic/pthread_create.cpp:54-56` — `__init_tcb_stack_guard` copies `__stack_chk_guard` into slot 5.
//!   `libc/private/bionic_ssp.h:34` declares it as `extern uintptr_t __stack_chk_guard;`.
//!
//! Slot 5 of a `usize` array is byte offset 0x28, which is the address the object read.

/// `BIONIC_TLS_SLOTS` on x86_64: slots 0 through 9.
pub const SLOTS: usize = 10;

/// One slot. The guest is x86_64, so a slot is a pointer-sized word.
pub const SLOT_SIZE: usize = core::mem::size_of::<usize>();

/// The block's size in bytes, which is all of `bionic_tcb`'s storage and nothing else.
pub const BLOCK_BYTES: usize = SLOTS * SLOT_SIZE;

/// `TLS_SLOT_SELF`: the slot the thread pointer points at, which holds the thread pointer.
pub const TLS_SLOT_SELF: usize = 0;

/// `TLS_SLOT_THREAD_ID`: Bionic's `pthread_internal_t*`. Nothing here supplies one.
pub const TLS_SLOT_THREAD_ID: usize = 1;

/// `TLS_SLOT_STACK_GUARD`: the guard the object's prologue reads.
pub const TLS_SLOT_STACK_GUARD: usize = 5;

/// `TLS_SLOT_DTV`: the dynamic thread vector, which starts empty.
pub const TLS_SLOT_DTV: usize = 8;

/// The guard's byte offset from the thread pointer: 5 slots of 8 bytes, so 0x28.
pub const STACK_GUARD_OFFSET: usize = TLS_SLOT_STACK_GUARD * SLOT_SIZE;

/// The guard this row plants in slot 5. Bionic's own is random, from `__libc_safe_arc4random_buf`; the object
/// cannot tell the difference, because its prologue and its epilogue read the same slot.
pub const GUARD: usize = 0x5a17_2024_6b10_0001;

/// Fill a block with the four slots Bionic's `__init_tcb` and `__init_tcb_dtv` fill, and leave the rest zero.
///
/// `block` must point at at least [`BLOCK_BYTES`] writable, zeroed bytes, aligned to [`SLOT_SIZE`] at least;
/// `dtv` must point at a zeroed area the block's slot 8 can refer to for the life of the thread.
pub fn init(block: usize, dtv: usize) {
    // SAFETY: the caller guarantees `block` is writable for `BLOCK_BYTES` bytes and word-aligned, and every
    // index below is less than `SLOTS`.
    unsafe {
        let slots = block as *mut usize;
        slots.add(TLS_SLOT_SELF).write(block);
        slots.add(TLS_SLOT_THREAD_ID).write(0);
        slots.add(TLS_SLOT_STACK_GUARD).write(GUARD);
        slots.add(TLS_SLOT_DTV).write(dtv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard_sits_at_the_address_the_object_read() {
        assert_eq!(STACK_GUARD_OFFSET, 0x28);
    }

    #[test]
    fn the_block_is_ten_slots_and_fits_in_one_page() {
        assert_eq!(SLOTS, 10);
        assert_eq!(BLOCK_BYTES, 80);
        const { assert!(BLOCK_BYTES <= 4096) };
        const { assert!(TLS_SLOT_DTV < SLOTS) };
        const { assert!(TLS_SLOT_STACK_GUARD < SLOTS) };
    }

    #[test]
    fn init_writes_the_self_pointer_the_thread_the_guard_and_the_dtv() {
        let mut words = [0usize; SLOTS];
        let block = words.as_mut_ptr() as usize;
        init(block, 0xdead_0000);
        assert_eq!(words[TLS_SLOT_SELF], block);
        assert_eq!(words[TLS_SLOT_THREAD_ID], 0);
        assert_eq!(words[TLS_SLOT_STACK_GUARD], GUARD);
        assert_eq!(words[TLS_SLOT_DTV], 0xdead_0000);
        const { assert!(GUARD != 0) };
        // Every other slot stays as the allocation left it.
        for (slot, word) in words.iter().enumerate() {
            if !matches!(
                slot,
                TLS_SLOT_SELF | TLS_SLOT_THREAD_ID | TLS_SLOT_STACK_GUARD | TLS_SLOT_DTV
            ) {
                assert_eq!(*word, 0, "slot {slot} was written");
            }
        }
    }
}
