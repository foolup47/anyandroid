# Native shim plan

Status: proposed. Nothing here is implemented, and nothing here is approved. The measurements it rests on are in
`docs/NATIVE_SHIM_SPIKE.md`.

## 1. Where it lives: a crate of its own

Proposed: a new workspace member, `crates/shim`, built as one or more `cdylib`s plus a small static library, with
its own rows and its own fixtures. Reasons, in order of weight:

1. It is not linked into the VM. It is loaded into a guest process ahead of the guest's own libraries, and its
   interface is the bionic ABI, not any Rust API of ours. A crate boundary says that; a module inside the VM crate
   would not.
2. It has a separate test story. Its rows load real `.so` files and watch what they call. That is a different
   harness from the VM's, and mixing them would make both slower to run and harder to read.
3. The VM must not depend on it. If it lives inside `crates/native`, the temptation to call across is permanent, and
   the shim's correctness would then depend on the VM's build.

Alternatives considered and rejected: growing the spike directory into the product (it would become the product by
accident, with no rows and no review), and adding it to `crates/native` (that file is the VM-side dispatch table,
which is a different thing with a different ABI).

## 2. What the shim is

A set of shared objects exporting the names a guest asks for, with three kinds of entry point:

- **bionic-shaped objects** where the guest writes into memory we own: pthread mutexes, condition variables, and the
  attribute families; locale handles; stdio streams. These are ours, sized and laid out as bionic sizes and lays
  them out.
- **forwarders** where the object never crosses: the math family, string and memory, the time family, environment,
  number parsing, aligned allocation. These call the host's own implementation and return.
- **traps** for everything not yet reached, which print the symbol name and the return address that called it and
  stop. The trap is the map: the next stop announces itself.

There is no fourth kind. **No entry point in this shim may return a plausible wrong value.** A forwarder is allowed
because the host does the real thing; a bionic-shaped object is allowed because it does the real thing in the
guest's layout; everything else traps. A function that returns zero and hopes is the one thing the shim must never
contain, because a stub that lies is worse than a stub that fails: a wrong value travels, and a trap does not.

## 3. pthread

A four-byte mutex, as bionic has it, implemented over an atomic word with a futex wait on contention. Condition
variables and the attribute families in the same shape: four-byte objects, operations on them, no forwarding.

`pthread_create` stays trapped and unimplemented until something asks for it. The spike measured that nothing on
this path creates a thread, so a thread implementation now would be code with no caller and no test that means
anything.

What this deliberately does not claim: real concurrency. The mutex is correct for the single-threaded and the
blocked-waiter cases the guest can reach here, and no memory-ordering claim is made beyond what the atomics
themselves provide. That sentence belongs in the code's own comment as well as here.

## 4. stdio: the decision to write down before implementing

The spike's evidence says the guest's stream handle is not the object we export, that it is not a glibc `FILE`, and
that a copy relocation freezes whatever the shim's data segment holds at load time. So the streams cannot be host
`FILE*`s, and cannot be assigned after load. Three options:

| option | what it is | what it costs | what it does not cover |
|---|---|---|---|
| A | reimplement bionic's `FILE` layout exactly | the layout is bionic's private struct; we would be copying an internal layout and owing it forever | nothing about the guest is hidden, which is the point |
| B | our own object whose visible prefix matches bionic's layout, with the descriptor where a guest can see it | we must decide how much of the layout is visible and keep it stable | a guest that reads a field we did not model |
| C | an opaque object, with the three stream globals defined as data of the right layout | least code | a guest that allocates its own `FILE` or reads a field |

### The field-visibility decision, written before the code

The object is bionic's `FILE` in the parts a guest can see, and ours behind that. Concretely:

- The three standard streams are our objects, exported as data, sized and aligned as bionic's `FILE` is, so a copy
  relocation of `stdin`, `stdout` or `stderr` resolves to a real object with a descriptor in it.
- An object returned by `fopen` has the same visible prefix. The fields a guest can see are the ones bionic's own
  headers expose: the read and write pointers and counts, the flags word, the descriptor, and the buffer. The
  descriptor sits where bionic puts it, because that is the field a guest is most likely to read.
- A field we did not model reads as zero, and that is a decision rather than an accident: a zero is a value a guest
  can see is wrong, whereas a plausible pointer into nothing is one it cannot. If a guest is found reading a field
  that must mean something, the fix is to model the field, not to fill it with something that looks right.
- Changing this layout changes what every guest sees. Any change to it gets a row that asserts the visible fields
  and their offsets, and a line in `docs/DECISIONS.md`.

Proposed: **C for the three standard streams, B for anything the guest obtains from `fopen`**. The standard streams
are passed back to us and never inspected in the runs measured so far; `fopen`'s result is the one a guest might
reason about. The decision to record, before any code, is which bionic fields are visible in B and what a guest sees
if it reads one we did not model.

## 5. Locale: keep the spike's answer

`libc++` calls `newlocale`, hands the handle back to `uselocale`, and frees it with `freelocale`; it never
dereferences it. A bionic-shaped four-byte object that answers what the guest asks is enough. This is the cheap
answer and it is recorded here so the next person does not wonder why the locale family is four bytes of nothing.

## 6. Forwarders and traps

Keep the forwarders the spike wrote, and keep the trap for everything not reached. A row that pins the ordered list
of traps keeps the map honest: when a family starts forwarding, the list changes and the row says so.

## 6a. What the shim exports: measured, not a copy of the census

The spike's stub `libc.so` exported the whole 818-name union because that was the shortest way to make a load
succeed. That is not the shim's design, and the difference was measured rather than argued:

- A guest that links a shim exporting `malloc` dies at load with no signal handler able to run; the same guest with
  the same shim not exporting `malloc` runs. The export interposes on the loader's own allocation path, and the
  loader's PLT is not ready when it does.
- So the shim exports only what the host cannot answer, plus the bionic-shaped objects. Everything else is left
  undefined in the shim on purpose, and the loader finds the host's own definition, which is a real implementation.

`build.rs` decides this mechanically: it reads the host's dynamic symbol tables (`libc`, `libm`, `libdl`,
`libpthread`, `librt`, `libgcc_s`, `libstdc++`) and traps only the census names absent from them. On the development
host that is 818 names: 21 implemented in this crate, 408 left to the host, 389 trapped. The report is written to
`OUT_DIR/exports-report.txt` so the exported set can be read rather than inferred, and a row asserts the two halves
of the decision: the C runtime is not exported, and a name the host cannot answer is.

That is why there is no C layer in this crate. The names the Rust runtime itself defines cannot be exported from
Rust, and they do not need to be: the host answers them. A C file here would be a C runtime, which is the thing this
section rules out.

## 6b. Bionic's version node, and the aliases that carry it

`readelf -V` on the guest objects shows one version node, `LIBC`, required from `libc.so`, `libdl.so` and `libm.so`,
and no other. A versioned reference cannot be satisfied by a symbol of another version, so a name the host answers as
`free@GLIBC_2.2.5` does not answer the guest's `free@LIBC`, and leaving it to the host - which is what keeps this
shim from interposing on the loader - is not available on its own.

So every name the guest requires at `LIBC` is re-exported from this shim at that node, as a non-default version, in
one of three ways, with the precedence stated once and enforced by the generator: **implemented beats forwarded beats
trapped**. An implemented name is exported as an alias of the crate's own definition; a forwarded name is a tail jump
(`jmp name@PLT`), which is signature-agnostic and passes every argument through untouched; anything else is an alias
of its trap. A name appears in exactly one of the three, and a name in the forwarded set must be absent from the trap
set.

Two things this cost, both measured rather than argued:

- A Rust cdylib cannot carry it: `rustc` passes its own `--version-script` for the export list and a second one from
  the crate is dropped, which `nm -D` showed by exporting nothing. The crate therefore builds a static library and
  `scripts/build-shim.sh` links the shared object with our version script and the C aliases in one link.
- A non-default version is what keeps the interposition fix intact: an unversioned lookup - the loader's own - still
  finds glibc's definition. Measured with `LD_DEBUG=bindings` over the real guest load: zero bindings to the shim, and
  `strlen` and `pthread_once` binding to the host's `libc.so.6` from both `libgcc_s` and the shim itself.

## 7. How it is verified

- Every stub library exports all 818 names the census found, because a guest that cannot resolve a name fails at
  load with a different error and the experiment then measures the loader, not the shim.
- One row per family, each asserting the call was reached and the run continued, with the exit code asserted.
- One row that reproduces the stdio evidence as a regression: the stream pointer the guest passes is not equal to
  any object we export, and that is asserted rather than described.
- One row that asserts nothing creates a thread on this path, so the `pthread_create` trap stays a measurement.
- One row that tests the trap itself: an unimplemented symbol must abort with its own name and its caller's address.
  Without it, a later change can turn a trap into a return, a null or a log-and-continue and no row would notice.
- One row that prints the ordered list of traps the guest reaches, so a family that starts forwarding shows up as a
  diff in the log rather than as a change nobody notices. The same idea as the entry fences, applied to the shim's
  own map.
- No row claims behaviour on a device. Every row says what host it ran on.

## 8. Open questions

- Which bionic `FILE` fields are visible in option B, and what a guest sees if it reads one we did not model.
- Answered: the futex wait uses the host's `syscall()` symbol rather than hardcoded numbers, because the numbers are
  the host's and a wrong one is a hang rather than an error.
- Answered: `liblog`, `libandroid`, `libGLESv2`, `libOpenSLES` and `libz` stay stubs. The spike's guest reached none
  of them, and when one is reached the trap will say so, which is the right order of work.
- Whether the shim ships as one library or several stays open until the first row that needs two of them answers
  it, which is cheaper than deciding it now.
