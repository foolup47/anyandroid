# Native shim spike: what a real app asks for

Status: measured, not planned. Every line below is a run on the development host of a real Android application's
native libraries against a stub shim, and the run stops where the record says it stops. Nothing here is on a
device, and nothing here is in a crate yet.

Inputs, all from one APK and checked by digest before use. The ABI column is part of the input: the census below and
every run in this document are over the **x86_64** objects, and this table used to put their digests in `lib/arm64-v8a/`
paths - a document naming a thing the bytes do not say (docs/DECISIONS.md entry 484). The arm64-v8a pair is listed
because the APK carries it, and it is not what the census measured.

| input | ABI | sha256 | bytes |
|---|---|---|---|
| `luanti.apk` | - | `6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac` | 43564723 |
| `lib/x86_64/libluanti.so` | x86_64 | `23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2` | 20555728 |
| `lib/x86_64/libc++_shared.so` | x86_64 | `39faf2d59346e65a18980f207794fab2f1faff8a8de3f087b8319a181fa16fbd` | 1390752 |
| `lib/arm64-v8a/libluanti.so` | arm64-v8a | `468a51d769a2943e3b83a28defb3d0f26857a10c91a3f74c3bed65151dd58aa1` | 19544336 |
| `lib/arm64-v8a/libc++_shared.so` | arm64-v8a | `b5d97c38a728afe28d341cda3369f512d35eaf9c680c1b0563cd6a63e395230f` | 1423696 |

Every line of that table is checked against the APK by `scripts/row-a5-input-table.sh`, which fails when a path, a digest
or a size disagrees with the bytes: the table is a claim about the artifact, so the artifact is what decides.

The undefined-symbol census over both libraries is 818 unique names (758 from `libluanti.so`, 161 from
`libc++_shared.so`, 101 of them shared). The stub set exports all 818 and traps on every call it has not
implemented, printing the symbol name and stopping with `SIGILL`, so the first unimplemented call in the guest's own
order is the one that reports.

## 1. What the guest asked for, in order

Each row is one run: implement the family above it, run again, read the next trap.

| # | first symbol hit | library it resolved from | family | outcome |
|---|---|---|---|---|
| 1 | `pthread_mutex_lock` | `libc.so` | pthread objects | **cannot be wrapped** |
| 2 | `syscall` | `libc.so` | variadic syscall | forwarded |
| 3 | string, memory, allocator | `libc.so` | libc basics | implemented / forwarded |
| 4 | `newlocale` | `libc.so` | locale objects | **bionic-shaped, cheap** |
| 5 | `mbtowc` | `libc.so` | multibyte, ctype | implemented (C locale) |
| 6 | `__cxa_atexit` | `libc.so` | C++ runtime hooks | implemented |
| 7 | `clock_gettime` | `libc.so` | time | forwarded |
| 8 | `powf` | **`libm.so`** | math | forwarded |
| 9 | `pthread_mutexattr_init` | `libc.so` | pthread attribute objects | **bionic-shaped** |
| 10 | `getenv` | `libc.so` | environment, number parsing | forwarded |
| 11 | `posix_memalign` | `libc.so` | aligned allocation, scheduler, time | forwarded |
| 12 | `sincos` | **`libc.so`** (already answered by `libm.so`) | math | forwarded from both |
| 13 | `fwrite`, `fflush` | `libc.so` | stdio streams | **cannot be wrapped** |

## 2. The eight families that forwarded

Proven wrappable by the only test that proves it: the call was reached, the shim passed it to the host's own
implementation, and the run continued to the next trap. They are `syscall`; string, memory and allocator; the
multibyte and ctype functions; `__cxa_atexit` and `__cxa_finalize`; `clock_gettime` and the time family; the math
family (44 forwarders); environment and number parsing; aligned allocation, `sysconf`, `sched_yield`, `nanosleep`.

Two of these needed care rather than a plain forwarder: `snprintf` and its relatives are variadic, so each takes a
`va_list` and calls the host's `vsnprintf`; and `__cxa_atexit` needs a real table, because a shim that returns
success without registering a destructor changes the guest's shutdown.

## 3. The three that cannot be wrapped

### 3.1 pthread objects

bionic's `pthread_mutex_t` is four bytes. glibc's is forty. A forwarding wrapper hands the guest's four-byte object
to glibc, which writes past the end of it and corrupts whatever follows in the guest's struct: the run segfaults
inside `libc++_shared`'s initialisation, before the guest's own code is reached. The object has to be ours, sized as
bionic sizes it, and the operations have to be implemented on it.

### 3.2 Locale objects

The cheap one, and the reason it is cheap is measured rather than assumed: `libc++` calls `newlocale`, hands the
handle back to `uselocale`, and frees it with `freelocale`. It never dereferences it and never passes it into
`std::locale` machinery that expects glibc's layout. A bionic-shaped four-byte object that answers what the guest
asks is therefore enough. A shim that modelled glibc's locale here would be work with no caller.

### 3.3 stdio streams

The most interesting stop, and the paragraph worth keeping, because it is the kind of thing that is otherwise
discovered by a crash three layers away:

- `fwrite` and `fflush` arrive with the same stream pointer, and that pointer is equal to none of the three stream
  objects the shim exports. Checked by identity at the call, not inferred.
- It is not a glibc `FILE*`. Passing it to the host's `fflush` crashes inside `_IO_fflush` with `si_addr = 0`.
- `dladdr` places it inside the shim's own `libc.so` mapping, past the last dynamic text symbol, so it is one of the
  shim's data objects, and not the one exported as `stderr`.
- It cannot be fixed by assigning the export later: a copy relocation freezes the value at load time, before any
  constructor runs. A guest that references `stderr` gets a copy of whatever the shim's data segment held at load.

So stdio needs a bionic-layout `FILE` of our own, with the stream globals defined as data of that layout, and the
stdio calls implemented over file descriptors.

## 4. Two facts no symbol census could have given

- The math family has to be answered from `libc.so` **and** `libm.so`. `sincos` was trapped from `libc.so` after
  `libm.so` was already answering it, because the guest resolves the same names from each library. A census lists
  names, not which library a guest asks.
- Nothing on this path creates a thread. `pthread_create` is trapped and has not fired. The `pthread_t` question can
  wait until something asks for it.

## 5. What this record does not establish

- That anything past stdio works. The run stops at the first stdio call, so everything after it is unmeasured.
- That the forwarded families behave as bionic behaves. What is established is that the call reaches the host and
  the run continues; the semantics of each are the host's, and they have not been compared to bionic's.
- That the guest's stdio is the same shape on a device as it is here. The evidence above is this guest on this host.
- Anything about real hardware, and anything about a real app's first frame. This is a loader-and-stub experiment.
