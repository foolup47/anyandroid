//! Does this host keep a user-written `%fs` base across a scheduling event? (docs/DECISIONS.md entry 566.)
//!
//! Everything measured on the value row now fits one story: one writer, traced, two writes both correct; no exception
//! but the fatal one; one thread; a guest function with no calls between the load and the check; the base correct
//! immediately before entry and zero at the epilogue, at an iteration that moves (2, 14, 19 on the same block). Nothing
//! in this process can do that from its own code, so the remaining explanation is that the register is taken away by
//! the scheduler.
//!
//! This row tests that directly and needs no object at all: write a known value to `%fs`, force a scheduling event,
//! read the value back, and count the losses over a few thousand iterations. Each event kind is measured separately,
//! because "the platform does not preserve it" and "the platform preserves it but preemption on a busy machine loses it"
//! are different answers.
//!
//! Two readings, both useful, and neither is a pass or a failure of the build: losses with a rate and an event kind mean
//! a guest cannot rely on `%fs` on this host; no losses in thousands of iterations mean the platform is fine and the
//! clearing is inside the process after all.
//!
//! The value written is a page this row owns, with the stack-guard slot initialised, so a stray TLS read inside the
//! window reads zeros rather than faulting. Nothing between the write and the restore touches Rust's own thread-locals
//! on Windows (where those live off the TEB), and the print happens after the restore.

#[cfg(windows)]
fn main() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    unsafe extern "system" {
        fn Sleep(milliseconds: u32);
        fn SwitchToThread() -> i32;
        fn CreateEventW(
            attributes: *const core::ffi::c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> *mut core::ffi::c_void;
        fn SetEvent(event: *mut core::ffi::c_void) -> i32;
        fn WaitForSingleObject(event: *mut core::ffi::c_void, milliseconds: u32) -> u32;
        fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
    }

    /// How many handoffs the token test makes. It is the measurement that separates "a real wait resets the base" from
    /// "a context switch does", and it has no `Sleep` anywhere in it: two threads pass a token through auto-reset events,
    /// as tightly as the scheduler allows, and the base is written before the first handoff and read after the last
    /// (docs/DECISIONS.md entry 575).
    const HANDOFFS: usize = 2000;

    /// The page the base points at while an event is forced: one slot for the guard, so a read of `%fs:0x28` is zero
    /// and not a fault.
    struct Block([u64; 512]);

    let before = anyandroid_native::sys::read_fs_base();
    let mut block = Block([0; 512]);
    let block_base = block.0.as_mut_ptr() as u64;

    println!(
        "fsbase-survival: host {}, the base before this row ran 0x{before:x}, the base it will write 0x{block_base:x}",
        std::env::consts::OS
    );

    // A second thread spinning, so that preemption of this thread is likely rather than hypothetical.
    let stop = Arc::new(AtomicBool::new(false));
    let spin_stop = Arc::clone(&stop);
    let spinner = std::thread::spawn(move || {
        let mut n = 0u64;
        while !spin_stop.load(Ordering::Relaxed) {
            n = n.wrapping_add(1);
            std::hint::spin_loop();
        }
        n
    });

    // The events, in the order they are measured, with the iteration count each gets. `Sleep(1)` is milliseconds, so it
    // gets fewer iterations than the others; the rate is per iteration and comparable either way.
    let events: [(&str, usize); 4] = [
        ("Sleep(0)", 2000),
        ("SwitchToThread", 2000),
        ("a busy second thread on another core", 2000),
        ("Sleep(1)", 200),
    ];

    // The token test first, because its answer decides how the rest is read: if the base is lost here, the platform does
    // not preserve a user-written base across a context switch at all, and the shim cannot fix that; if it survives here
    // and is lost across Sleep(1), the story is narrower than it looks.
    let to_worker = unsafe { CreateEventW(core::ptr::null(), 0, 0, core::ptr::null()) };
    let to_main = unsafe { CreateEventW(core::ptr::null(), 0, 0, core::ptr::null()) };
    if to_worker.is_null() || to_main.is_null() {
        println!("fsbase-survival: the token test could not create its events, so it did not run");
    } else {
        // Both handles travel into the worker as integers: a raw pointer is not `Send`, and the handles live until the
        // worker is joined below, so the cast is sound for the closure's lifetime.
        let worker_waits_on = to_worker as usize;
        let worker_signals = to_main as usize;
        let worker = std::thread::spawn(move || {
            let waits_on = worker_waits_on as *mut core::ffi::c_void;
            let signals = worker_signals as *mut core::ffi::c_void;
            for _ in 0..HANDOFFS {
                unsafe {
                    WaitForSingleObject(waits_on, 0xffff_ffff);
                    SetEvent(signals);
                }
            }
        });
        anyandroid_native::sys::write_fs_base(block_base);
        let mut lost_handoffs = 0usize;
        let mut first_handoff_loss = None;
        for handoff in 1..=HANDOFFS {
            unsafe {
                SetEvent(to_worker);
                WaitForSingleObject(to_main, 0xffff_ffff);
            }
            let read_back = anyandroid_native::sys::read_fs_base();
            if read_back != block_base {
                lost_handoffs += 1;
                if first_handoff_loss.is_none() {
                    first_handoff_loss = Some((handoff, read_back));
                }
                anyandroid_native::sys::write_fs_base(block_base);
            }
        }
        anyandroid_native::sys::write_fs_base(before);
        let _ = worker.join();
        unsafe {
            CloseHandle(to_worker);
            CloseHandle(to_main);
        }
        match first_handoff_loss {
            Some((handoff, read_back)) => println!(
                "fsbase-survival: across {HANDOFFS} token handoffs between two threads with no Sleep anywhere: {lost_handoffs} of {HANDOFFS} lost the base, the first at handoff {handoff} (wrote 0x{block_base:x}, read back 0x{read_back:x})"
            ),
            None => println!(
                "fsbase-survival: across {HANDOFFS} token handoffs between two threads with no Sleep anywhere: 0 of {HANDOFFS} lost the base"
            ),
        }
    }

    let mut any_lost = false;
    for (name, iterations) in events {
        let mut lost = 0usize;
        let mut first_loss = None;
        for iteration in 1..=iterations {
            anyandroid_native::sys::write_fs_base(block_base);
            match name {
                "Sleep(0)" => unsafe { Sleep(0) },
                "SwitchToThread" => {
                    unsafe { SwitchToThread() };
                }
                "a busy second thread on another core" => std::hint::spin_loop(),
                _ => unsafe { Sleep(1) },
            }
            let read_back = anyandroid_native::sys::read_fs_base();
            anyandroid_native::sys::write_fs_base(before);
            if read_back != block_base {
                lost += 1;
                if first_loss.is_none() {
                    first_loss = Some((iteration, read_back));
                }
            }
        }
        any_lost |= lost > 0;
        match first_loss {
            Some((iteration, read_back)) => println!(
                "fsbase-survival: across {name}: {lost} of {iterations} lost the base, the first at iteration {iteration} (wrote 0x{block_base:x}, read back 0x{read_back:x})"
            ),
            None => println!(
                "fsbase-survival: across {name}: 0 of {iterations} lost the base"
            ),
        }
    }

    stop.store(true, Ordering::Relaxed);
    let spins = spinner.join().unwrap_or(0);
    let after = anyandroid_native::sys::read_fs_base();
    println!(
        "fsbase-survival: the second thread spun {spins} iteration(s); the base at the end is 0x{after:x}, and it was 0x{before:x} before the row started"
    );
    println!(
        "fsbase-survival: {}",
        if any_lost {
            "at least one event kind lost the base, so a guest cannot rely on %fs across that event on this host"
        } else {
            "no event kind lost the base in this run, so the platform preserved it and the clearing measured on the value row is inside the process"
        }
    );
}

#[cfg(not(windows))]
fn main() {
    println!(
        "fsbase-survival: this host's C library owns %fs, so this row does not write the register and cannot answer the question here; it measures on Windows only"
    );
}
