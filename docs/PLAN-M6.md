# M6 plan: native code and the translation layer

Status: approved by Ayman on 2026-12-08, in his word "ابدا", after the TLS gate closed green. A0 is closed,
and its record is docs/DECISIONS.md entries 114 to 117 with the spike itself, `spike/fsgate`, as the evidence;
the tree is in 6b's B1 rather than in 6a's A1 - entries 621, 622 and 623 are B1's first three slices, 691 to 694
the refusal census and the pair, and 706 to 709 the bench against native and the gate's worktree refusal - and of 6a's A1 to
A5, five of the five have closure evidence: A1, A2 and A5 are closed on the entries the closure sentences below name, A3 and A4 are closed on 829 and 825, and 6b's B1 started at 621 before they closed (docs/DECISIONS.md entry 714).
That sentence read "A1 is the open stage; 6b is not started" while all of that was true, and it is corrected here.
The body below is the plan as it was written for that decision,
unchanged except where it stated this document's own status, which read "proposal for Ayman to decide. No M6
code exists. M6 is not approved." and is now this paragraph.

This is a decision document, not a schedule. It carries one date set, in the section above, and no effort promises for the
rungs. Each stage
below says what it would deliver, what evidence would prove it passed, what evidence would prove it
did not, and what the alternatives cost. Numbers appear only where something measured them, and each
one names where.

Base: the tree at commit `16797d4` (bundle O2, 353 files), read directly. The O3 bundle is not in
what I read: it adds a print-only font probe and changes no source this plan depends on.

## The schedule, and what this document can say about it

This document said it carried no dates. One date set is not this document's and has to be recorded in it, because it is the
one the work is measured against, and a reader who cannot find it here has to ask somebody who remembers a conversation.

On 2026-12-13 at 11:30:59 EET Ayman wrote that he is busy, that when he cannot be spoken to the project has to hold to the
schedule, that he wants to see it end on the deadline, and that there are no excuses. The schedule was stated back to him a
minute later: A1 first, then A2's bionic surface, then A3's JNI, then A4's thunks, and A5's Luanti acceptance last; the
target is the end of December 2026, mid-January 2027 is the outside limit, and a slip is reported the day it happens with
its reason rather than at the end.

What this document can say beside that date, without inventing one: the date names 6a's A1 to A5 and nothing in 6b. Five of the five have closure evidence - A1, A2 and A5 on the entries the closure sentences below name, and A3 and A4 are closed on 829 and 825. The work that filled December was 6b's B1, which started at 621 and which the date never named, so the
reason A3 and A4 closed after the date rather than on it is that sequencing rather than a stop in the work: the standing instruction was to start each stage
without waiting for the one before it. A reader comparing the date with the work should know that the December target was met on the date for A1, A2 and A5, with A3 and A4 closed after it, and that the stage being cut now is outside it.

For 6b's B1 to B7 there is no date here and none is invented: the estimate is not in the tree, it was given to Ayman in the
same conversation, and the project holds it rather than this file.

### Closure sentences

A stage ends with a closure sentence, and the sentence is written from its evidence rather than to a shape: the stage's own
pass sentence is quoted, every entry whose boundary bears on it is named, and each clause is marked as established or as
having nothing behind it. This document is what a reader has instead of the conversation a stage was decided in, and on
2026-12-22 two readers of it reached opposite conclusions about A5, and a set of closure sentences written before the entries
were read called two open stages closed (docs/DECISIONS.md entry 714).

- **A1 is closed** on entry 88, which builds `crates/native/tests/fixture/init_fixture.c` itself and measures the loads, the
  constructor order through `init_order`, a value only a constructor could have written through `ctor_slot`, and the RELRO
  protection, which the same probe prints as `check: the platform reports the relro page as readable, not writable, not
  executable: ok` and the gate's own loader row prints again as `a1 relro: the hardware holds what the loader intended`;
  entries 337 and 340 carry relocation of a released object on both hosts. It does not establish those four clauses on
  Windows: the fixture row is a `step_linux`, so only relocation is measured there, and the relocate row prints no relro
  lines.
- **A2 is closed** on entry 361, "The GL group is declared, and that closes A2".
- **A3 is closed** on entry 829, which states the four pass clauses against the entries that measure them: a call from a
  native thread the guest created in 792, a local reference freed correctly in 791, an exception raised natively that Java
  catches in 795, and a global reference that survives its thread in 790's process-wide space, which 830 made reachable
  through the interface: 790 measured the space below the naming layer and its own §7 says no attached thread had used a
  global, and 830 is the cut that asked and fixed what refused it. Two limits stand beside that closure rather than as
  reasons to leave the clauses unstated. The first is 396's: none of the four runs a released application. The second is
  Windows: the fourth clause is measured on Linux only, because the fixture row that measures it is a `step_linux` and
  builds its guest as an ELF object with the host compiler, so no Windows job runs it, and what would measure it there is
  the same fixture building a PE guest on a Windows host, which is a cut of its own (docs/DECISIONS.md entry 833).
- **A4 is closed** on entry 825, which states the six shapes against 429, 430, 431 and 638's cold run, records item 4's
  Windows half as an attempt behind a named limit, carries item 10 with its two open questions, and carries items 2, 5, 6, 7
  and 11 with a price and a reason each.
- **A5 is closed** on entry 597, which reports `row-luanti-value-host.sh` passing on the cold Windows run of 2026-12-19 with
  its five pin lines and the reproducible count of 1, and calls it the first cold run to show A5's Windows tuple green. It
  does not establish that the process finishes, which was 544's condition, and the five pin lines are quoted there in
  summary rather than whole, so a reader who needs them reads 597.

## 0. What M5 has proven, and what it has not

Two sentences, kept apart on purpose.

**Proven.** On the Windows runner the app's own activity, launched from its manifest as
`ACTION_MAIN` + `CATEGORY_LAUNCHER`, ran `performCreate` -> `Editor.onCreate` -> `setContentView` ->
inflation, painted its own window and its own bar, and completed its full lifecycle from create to
destroy with a real window closing behind it. Row 2 of the CI step exits 0. The frame is 360x749 with
20160 non-white pixels, and 360 x 56 = 20160 exactly, so every non-white pixel is in the 56px bar
strip.

**Not proven.** The app has not drawn its own first screen. A drawn empty `EditText` on white and an
undrawn content region are both white, so the frame cannot tell them apart, and
`editor-activity-frame.png` and `editor-layout.png` are still byte-identical (2733 bytes, sha256
`5689d91c`). Those two files must diverge before anything more is claimed.

Two smaller things are also unproven, and both matter to M6 more than they look:

- **We do not yet know that our renderer chooses the face it draws with.** On Linux, at 14px, four
  probes (our registered `Roboto`, the framework's default `sans-serif`, a family name that cannot
  exist, and our three families in order) all measured identically: width 7.868164, height 16, no
  unresolved glyph. So on Linux the family name is inert, one face serves every request, and the
  silent fallback is demonstrated rather than suspected: a name nothing could match was measured with
  no error. Windows has not answered the same probe yet.
- **The API breadth figures are floors.** `api-usage` counts invoke references in the dex, so it
  cannot see a class the inflater constructs from a layout tag, and it cannot see a framework member
  the app inherits and calls through its own class (docs/DECISIONS.md entry 19). The tracker's own
  count was also wrong until recently: 272 implemented members and 34 classes with an implemented
  member, against 200 and 27 as shipped, a 36% under-report.

Why this belongs in an M6 document at all: the M6 graphics gate is "a real app's frame on screen",
and it has exactly the same failure mode as the M5 first screen. Pixels that came from a face we did
not choose, or a surface we did not draw, still look like a pass. A graphics gate is worth nothing
while the renderer's own font handling is unexplained. That is a dependency, not a general caveat,
and it is stated where it bites in section 5.

## 1. The constraints that decide the shape

Ayman's, in his order. These are inputs to the plan, not conclusions of it.

1. **The TLS spike gates everything in 6a.** It is the first point that can stop the whole project,
   so it is spent before any other 6a investment.
2. **Play Integrity and anti-cheat are a hard boundary, named from the start.** Not a risk to
   engineer around, and not something better engineering gets past.
3. **Build versus adopt is a licensing and project-identity decision**, not only a technical one.
4. **Instruction coverage is explicit at the gate.** An interpreter that covers integer and branches
   but not floating point and Advanced SIMD has not passed, because a simple NDK app can pass without
   them and give false confidence.
5. **The order accepted:** ELF loading with the bionic shim and JNI first; an interpreter before any
   JIT; ANGLE before Vulkan; a real benchmark before any claim about performance.

Two facts about the direction frame all of it, and both are checked against primary sources in
section 11. First, Google Play requires published apps to support 64-bit architectures, and the
64-bit ARM ABI is `arm64-v8a`, so an app whose native code is ARM64 only cannot run on an x86_64 host
without a translation layer. That makes 6b the difference between "apps with native code" and
"games". Second, every translator that exists in the direction we need carries a licence or a shape
we cannot take.

## 2. The decision that sets everything else: what "adopt" can even mean

The direction is an ARM64 guest on an x86_64 Windows host. Everything that exists goes the other way,
and that is the whole of the argument.

| Project | Licence (verified) | Guest -> host | Usable how |
| --- | --- | --- | --- |
| FEX-Emu | MIT (`LICENSE`, copyright 2019 Ryan Houdek) | x86 / x86-64 -> ARM64 Linux | engineering reference only |
| Box64 | MIT (`LICENSE`, copyright 2020 ptitSeb) | x86_64 -> ARM64 | engineering reference only |
| QEMU user mode | GPL-2.0 (`COPYING`) | the direction we need | behavioural oracle in a separate process |
| ARM's own documentation | the architecture manual | the specification | the only authority on correctness |

FEX's own Readme says it "allows you to run x86 applications on ARM64 Linux devices, similar to
qemu-user and box64". Its frontend decodes x86, its recompiler emits ARM64, and its thunks forward
Linux x86 guest calls to Linux host libraries. None of those three pieces carries over to an ARM64
guest on an x86_64 host. What does carry over is the structure: an intermediate representation with
a defined block boundary, a block cache keyed on guest address, a policy for self-modifying code,
and a model for thunking guest calls into host libraries. Those are design shapes, not code.

### The options

**Option A: FEX core as an engineering reference, our own implementation.**
Read FEX's design for the four shapes above, write our interpreter and our own IR, record every
reading in `PROVENANCE.md` (section 8).
- **What it buys.** A shorter path to the questions that are easy to get wrong quietly: how a block
  is cut, how a cached block is invalidated when the guest writes to its own code, how a guest call
  into a host library is marshalled.
- **What it costs.** Reading time, and a provenance obligation on every contributor who reads it.
  It also creates the one legal risk this project has not had before: a file that was read and then
  re-derived can look copied, and only a contemporaneous record distinguishes the two.
- **Cost if wrong.** If reading it turns out to contaminate the work in practice (a reviewer cannot
  tell our block cache from theirs), the recovery is to stop reading it and to rewrite the affected
  module from the architecture manual. That is expensive, and it is why section 8 is a gate and not
  a note.

**Option B: write the ARM64 interpreter from scratch, architecture manual only.**
- **What it buys.** The cleanest possible provenance story, and no dependency on anyone's reading of
  the Arm ARM but ours.
- **What it costs.** Every design question is answered from the manual and from measurement, with no
  worked example. The self-modifying-code policy and the block-cache invalidation model in particular
  are the parts where a worked example saves the most mistakes.
- **Cost if wrong.** A design that is correct but slow to the point of being unusable, discovered at
  the benchmark gate rather than at the interpreter gate. That is a rewrite of the hot path, not of
  the semantics.

**Option C: link a translator. Named so it is visibly rejected, not quietly avoided.**
QEMU user mode is GPL-2.0 and this binary is Apache-2.0, so it cannot be linked. Neither can any
other GPL translator. This is the same line docs/M6_NOTES.md section 5 already draws.

**Option D: keep QEMU as a behavioural oracle.** A separate process, not a linked component, not
distributed with us: run the same guest program under `qemu-aarch64` and under our engine and compare
the results. This is the only oracle this project can have for an instruction set, and without it
"our interpreter agrees with the manual" is an assertion rather than a measurement. It is also the
answer to the M2.5 lesson, where the builder and the interpreter shared one wrong reading of the DEX
spec and only a real compiler caught it.

**Recommendation.** B for the interpreter, A for reading the four design shapes, D as the oracle in
CI, C rejected. The decision that belongs to Ayman is not which code to take, since none can be
taken; it is whether the project accepts reading translator source at all, under a provenance rule
that makes each reading a recorded event. That is decision D1 in section 10.

## 3. Stage 6a: x86_64 native code, the part that needs no translator

6a runs guest code on the CPU. There is no interpreter in it, so there is no performance question in
it either. What 6a has to build is the whole environment an Android `.so` expects to wake up inside:
a loader, a libc, a JNI, and a calling-convention boundary.

### A0. The TLS spike. Gate before any 6a investment.

This is Ayman's first constraint and docs/M6_NOTES.md section 3 already defines what it must prove:
our own loader maps the segments, `JNI_OnLoad` is entered and returns a version with a `JavaVM` and
`JNIEnv` we provide, a JNI call that touches thread-local state works, and control returns with the
process healthy.

The thread-local part is the risk, and it is worth stating exactly why. Android x86_64 code assumes
`%fs` holds the thread pointer. On Windows x64 the thread environment block is at `%gs`, and segment
bases are set through model-specific registers, which user mode cannot write directly. Microsoft does
document that the instructions which write them can be present: `IsProcessorFeaturePresent` with
`PF_RDWRFSGSBASE_AVAILABLE` (22) reports whether `RDFSBASE`, `RDGSBASE`, `WRFSBASE` and `WRGSBASE` are
available. Whether the kernel then tolerates a thread whose `%fs` base is a guest block rather than
anything it manages is a different question, and it is exactly the question the spike answers.

Two mechanisms, and the cheap test that says which one we need:

1. **Set the FS base per thread** with `WRFSBASE` to a block we own, leaving `%gs` as the TEB.
   This works for any TLS access model, including initial-exec, because the guest's own
   `%fs:offset` accesses land in our block.
2. **Intercept `__tls_get_addr`** and hand back a pointer into our own block. This works only for
   the general-dynamic model, where the guest calls out instead of touching `%fs` itself.

Which one is needed is decided by a relocation census, which is cheap and needs no spike at all: read
the guest `.so` files' dynamic relocations and count `R_X86_64_TPOFF64` (initial-exec, touches `%fs`
directly) against `R_X86_64_DTPMOD64` / `R_X86_64_DTPOFF64` (general dynamic, goes through
`__tls_get_addr`). If a real game's libraries are full of `R_X86_64_TPOFF64`, mechanism 2 is not
enough on its own and the spike must make mechanism 1 work.

- **What proves it passed.** All four of docs/M6_NOTES.md section 3's steps, on the Windows runner,
  with the guest's own `%fs`-relative read returning the value the guest wrote, in a thread we
  created, on the second and third thread as well as the first. A pass on one thread proves nothing:
  the FS base is per thread, and so is every failure mode.
- **What proves it did not.** A guest read of `%fs:0` returning the TEB or zero, a crash on
  `WRFSBASE`, the kernel resetting the base, or a value that survives the first call and is wrong
  after a context switch.
- **What failure means.** 6a cannot be built as "run the guest's own code". The recovery is a
  translator that rewrites TLS accesses, which merges 6a and 6b into one project. That is a decision
  for Ayman, not something to improvise inside the milestone. This is why the spike is the gate.

### A1. ELF loading and relocation

The Windows PE loader cannot load an ELF file, so the mapping is ours: `PT_LOAD` segments at their
`p_vaddr` in a reservation we choose, the dynamic section read from `PT_DYNAMIC`, relocations applied
(`R_X86_64_RELATIVE`, `R_X86_64_GLOB_DAT`, `R_X86_64_JUMP_SLOT`, `R_X86_64_64`, the TLS kinds from
A0), `DT_INIT` and `DT_INIT_ARRAY` run in order, and `PT_GNU_RELRO` re-protected after relocation.

One Windows-specific trap worth naming before it is discovered the hard way: Windows reserves and
commits memory at 64 KB allocation granularity, while an ELF's segments are page-aligned at 4 KB, and
RELRO and the W^X policy are expressed as `mprotect` on page ranges. A protection change that does not
fall on a 64 KB boundary has to be emulated (track the intended per-page protection and give the
hardware the union). Wine carries the same problem in the other direction.

- **What proves it passed.** A `.so` we build ourselves with a known data layout loads, its
  constructors run in order, a function in it returns a value only that function could produce, and
  a RELRO page reports the protection we intended.
- **What proves it did not.** A relocation applied at the wrong base, an `init_array` entry skipped,
  a page whose protection is not what the loader believes it is, or a load that only works when the
  image happens to land where we guessed.

### A2. The bionic surface

An Android `.so` declares what it needs in `DT_NEEDED` and imports the rest by symbol. The shim has
to cover the libraries that actually appear, and the honest way to size that is a census rather than
a list from memory: for every `lib/<abi>/*.so` in the target app, print `DT_NEEDED` and the undefined
dynamic symbols, and group them by library. The usual suspects are `libc`, `libm`, `libdl`, `liblog`,
`libandroid`, `libEGL`, `libGLESv2`, `libGLESv3`, `libOpenSLES`, `libaaudio`, `libjnigraphics`,
`libz`, and sometimes a `libc++_shared.so` the APK ships itself.

Two surfaces are worth separating because they cost very differently. The libc surface is large but
shallow: most of it is allocation, strings, math and pthreads, and a wrong answer shows up as a wrong
number rather than a wrong picture. The graphics and audio surfaces are small but deep, because each
entry point has state behind it.

- **What proves it passed.** A real app's own `.so` loads with every `DT_NEEDED` satisfied, and the
  census is empty of unsatisfied symbols at the point the app calls into it.
- **What proves it did not.** A symbol resolved to a stub that returns zero. That is the same failure
  docs/M5_BRIEF.md section 4 refuses for `System.loadLibrary`, and it has to be refused here too: a
  silent zero in a libc shim becomes a wrong pixel or a hang three layers away.
- **What this does not prove.** That the app works. Loading is not running, and running is not
  drawing.

### A3. JNI

`JNI_OnLoad` hands the guest a `JavaVM*` and, per thread, a `JNIEnv*`. Both are function tables we
own, so the work is not the table's shape but the semantics behind it: local reference frames per
native call, global and weak global references, `GetStringUTFChars` allocation and release,
`GetPrimitiveArrayCritical` and the contract that comes with it, pending exceptions and the rule that
most JNI functions are illegal while one is pending, and `AttachCurrentThread` from a thread the guest
created.

Our object model is index handles into one heap (`docs/OBJECT_MODEL.md`), which is friendly here: a
handle fits in a `jobject` and needs no pinning.

- **What proves it passed.** A guest `.so` that calls back into Java from a native thread it created,
  with a local reference that is freed correctly, an exception raised natively that Java catches, and
  a global reference that survives its thread.
- **What proves it did not.** A local reference that outlives its frame without being noticed, an
  exception that crosses the boundary and is lost, or a second thread that attaches and then reads
  another thread's local frame.

### A4. The calling-convention boundary

Guest x86_64 code uses the System V convention; Windows uses its own. Microsoft documents the Windows
side: integer arguments in `RCX`, `RDX`, `R8`, `R9`, floating point in `XMM0` to `XMM3`, a shadow
store of four slots the caller always allocates, 16-byte alignment of the stack outside prolog and
epilog, structs of other sizes passed by pointer, and nonleaf functions annotated with `pdata` and
`xdata` so they can be unwound.

Every crossing needs a thunk: our code calling a guest function, a guest function calling back into
our shim, and a guest callback invoked by us. The two directions have different hazards. Calling in,
we must build the SysV frame and translate the return. Calling out, the guest expects the SysV
convention and our shim is Windows code, so the thunk sits on the shim side of every exported
function.

The hazard that is easy to miss is unwinding. Guest code has no `pdata` and no `xdata`, so a Windows
exception or a structured exception cannot unwind through a guest frame. C++ exceptions thrown inside
a guest `.so` are the visible case, and they are common in games. Whether they work depends on the
guest's own unwinder being able to walk its own frames, which is plausible because the guest's frames
are its own, and fails the moment the unwind has to cross a thunk.

- **What proves it passed.** A hand-written `.so` with one function per argument shape: six integers,
  nine integers (stack spill), floats and doubles mixed with integers, a 16-byte struct, a struct by
  pointer, a vararg call, and a callback the shim invokes. Each returns a value computed inside the
  guest.
- **What proves it did not.** A float argument arriving in an integer register, a stack argument
  read from the wrong offset, a callback that corrupts the caller's nonvolatile registers, or a
  process that survives every call and then fails at the first unwind.

### A5. 6a acceptance

One real, publicly released APK whose `lib/x86_64/*.so` does something the Java side cannot fake: a
checksum computed natively, a codec, a physics step. Acceptance is that value reaching Java, printed
in the log with the APK's sha256 pinned the way M5 pins its APK. That run happens under a single-thread
model, where `Thread.start` runs its Runnable inline on the calling thread (docs/DECISIONS.md entry 143):
the value still reaches Java, and the log names the class that ran inline, so the acceptance does not
rest on a thread this tree does not have.

This is the gate that makes 6a worth having. It is also the gate that must not be oversold: 6a makes
apps whose native code is x86_64 runnable. Most games ship ARM64 only, so 6a is not "games". It is the
instrument that builds and proves the loader, the libc surface, the JNI and the thunks, all of which
6b needs unchanged, using a guest whose instruction set the CPU already speaks.

## 4. Stage 6b: the ARM64 execution layer

6b is a separate decision, taken after 6a's gates and not implied by them. The order inside it follows
Ayman's fourth constraint: coverage is explicit, rung by rung, and a rung passes only when its output
matches the oracle's.

| Rung | Covers | Proves it passed | Proves it did not |
| --- | --- | --- | --- |
| B1 | integer, branches, loads and stores, the base encoding groups | a fixture per instruction group whose result equals `qemu-aarch64`'s, including the flag-setting forms | a fixture that only runs without crashing; a result that matches on the easy operand forms and not on the shifted-register ones |
| B2 | memory ordering, atomics (`LDXR`/`STXR`, `LDADD`, `CAS`), unaligned access, `mprotect` behaviour | a multi-threaded fixture whose result is stable over repeated runs and equals the oracle's, plus a self-modifying-code fixture that invalidates a cached block | an atomic implemented as a plain load-store; a block cache that serves stale code after a guest write |
| B3 | exceptions, unwinding, `setjmp`-class control flow | a C++ `.so` that throws and catches across guest frames, and a fixture where the unwind crosses a thunk | a throw that terminates the process, or a catch that lands in the wrong frame |
| B4 | scalar floating point: single and double, conversions, rounding modes, the FP status register | bit-exact comparison against the oracle over a table of edge values (NaN payloads, denormals, signed zero, conversion saturation) | approximate equality used as the check, or a rounding mode that is never exercised |
| B5 | Advanced SIMD (NEON): the full data-processing, load/store and permute families | bit-exact comparison against the oracle over vector fixtures that cover lane widths, saturating arithmetic, pairwise operations and shuffles | an implementation that covers the "common" opcodes and traps the rest; a game's physics or math path will find the gap |
| B6 | threads, TLS placement in code we generate, the system-call and ABI details (`TPIDR_EL0`, the stack, varargs, `__tls_get_addr`) | a threaded fixture whose TLS values are correct per thread, and an oracle match on a program that uses `__thread` | a TLS model that works single-threaded |
| B7 | acceptance: a real game's own `arm64-v8a` `.so` runs | the game's own native code returns a value only it can produce, with its APK sha256 pinned | a run that reaches a Java frame and never enters the native code |

B5 is the rung Ayman named, and it deserves the emphasis: a simple NDK app passes without touching
Advanced SIMD. The rung is not passed because a game starts; it is passed when the vector results are
bit-identical to the oracle's.

One difference from 6a is worth stating because it changes where the risk sits. In 6a the guest's TLS
accesses are the guest's own code, which we cannot rewrite, so A0 is a question about the host. In 6b
we generate the code, so TLS is ours to place; the question becomes whether our placement is correct
under threads, which is a correctness gate (B6) rather than a feasibility gate.

JIT is not in this table. An interpreter comes first because it is the instrument that proves the
semantics; a JIT is a decision taken after B1 to B6 pass, with its own correctness oracle and its own
performance evidence, and it is not part of what "6b" promises here.

## 5. Graphics

### C1 and C2: GLES through ANGLE

ANGLE's Readme documents translation from OpenGL ES 2.0, 3.0 and 3.1 to Vulkan, desktop GL, GLES,
Direct3D 9 and Direct3D 11, with ES 2.0 and 3.0 complete on D3D11, ES 3.1 not listed for D3D11, and
ES 3.2 in progress on desktop GL and GLES and complete on Vulkan. So the target for the first two
gates is **GLES 2.0 and 3.0 through ANGLE to Direct3D 11**.

A correction to the brief that this document was written from: it says "GLES through ANGLE to
D3D11/12". ANGLE's own documentation lists D3D9 and D3D11 as its Windows backends and no D3D12
backend, so a D3D12 claim is unverified and this plan does not make it. (The repo already carries the
mirror-image correction in docs/ARCHITECTURE.md section 5, where skia-safe's D3D feature is D3D12 and
D3D11 is reachable only through GL on ANGLE. The two documents should not disagree about which
Direct3D version is in play, so this is flagged rather than silently aligned.)

The work is not "call ANGLE". An Android app's native graphics path starts at `libEGL.so` and
`libGLESv2.so`, which are the libraries it links against, and it hands `eglCreateWindowSurface` an
`ANativeWindow*`. So the shim has to own: the EGL display and config surface (a small, fixed set of
configs is enough for the first gate), the window surface, which means translating `ANativeWindow`
into an `HWND` and its buffer geometry into something ANGLE can present to, and the GLES entry points
the app actually imports, which the A2 census already lists.

- **What proves C1 passed.** A real GLES 2.0 NDK app, built by us for the test, drawing one frame
  into a Windows window, with the frame captured and looked at by a person, and the same app run on a
  device or an emulator for comparison. Not a triangle we drew in Rust: the app's own rendering code
  has to be the thing that ran.
- **What proves it did not.** A frame that is the clear colour only; a context created with a config
  the app did not ask for; a shader that compiles on ANGLE's GLSL translator but produces different
  pixels from the device.
- **What C1 does not prove.** That any game works. Games sit on ES 3.x, on extensions, and on asset
  formats this gate never touches.

C2 adds ES 3.0, which ANGLE documents as complete on D3D11: instancing, transform feedback, uniform
buffer objects, and the `#version 300 es` shader path. Its evidence is the same shape, one rung up.

### C3: the feature-gap gate, which is where games actually fail

This is the gate the plan wants to reach before promising anything about 2D or 3D games, and it is a
measurement, not an implementation: take the target game, enumerate what it asks the driver for
(`uses-feature` `glEsVersion` in the manifest, the extension strings it queries, the compressed
texture formats in its assets, whether it uses compute shaders or framebuffer fetch), and compare
that list against what ANGLE's D3D11 backend documents.

Known gaps to check, each of which is a wall rather than a bug: ASTC compressed textures, which are
native on mobile GPUs and not on D3D11 (a decompression or transcoding step is needed); ES 3.1 and
3.2 features including compute; `GL_EXT_shader_framebuffer_fetch`, which is a mobile convenience with
no D3D equivalent; and any vendor extension the game probes for.

- **What proves it passed.** The gap list for the target game is empty, or every entry has a decided
  substitute with evidence it produces the same pixels.
- **What proves it did not.** A game that runs and renders wrongly, with the gap list never written
  down. That is the failure mode this gate exists to prevent.

### C4: Vulkan, its own decision

Vulkan is not a bigger GLES; it is a second driver surface with its own loader, its own memory model
and its own window-system integration. Two candidate routes, neither verified here:

1. **The host's Vulkan driver.** Windows machines with AMD, NVIDIA or Intel GPUs ship a Vulkan
   driver and a `vulkan-1.dll` loader. If the runner has one, the guest's `libvulkan.so` can be
   shimmed onto it, and the work becomes the surface: Android's `VK_KHR_android_surface` and
   `ANativeWindow` become `VK_KHR_win32_surface` and an `HWND`, plus the Android-specific extensions
   and the swapchain behaviour apps expect.
2. **Vulkan on top of D3D12**, the shape of the vkd3d and Dozen projects, which translates the API
   rather than using the driver.

- **The cheap test that decides whether route 1 is even available.** One small program that calls
  `vkEnumeratePhysicalDevices` on the Windows runner and prints what it finds. Until that runs,
  "Windows has Vulkan" is an assumption, and the runner is a virtual machine.
- **Recommendation.** Not in M6. Decide after C1 and C2 have a frame, because a Vulkan path multiplies
  the graphics surface and the first frame does not need it. Apps that require Vulkan are out of
  reach until this decision is taken, and saying so is cheaper than discovering it at a game's first
  frame.

### The M5 dependency, stated where it belongs

C1 to C3 are gated on M5's first screen landing, and not only because they share the window and the
renderer. The font question is the reason: if our renderer's text metrics come from a face the
platform chose, then "the app drew its own screen" can be satisfied by glyphs we never bundled, and a
graphics gate built on top of that would certify the wrong thing. The same failure would make a
game's HUD text untrustworthy while every pixel count stayed green. So the graphics section inherits
M5's open font question as a precondition, and the interpreter work in 6a and 6b does not.

## 6. Audio, input, lifecycle

These are the parts a game notices immediately and a benchmark never measures.

### D1. Audio

The guest's native audio path is AAudio (API 26 and later) or OpenSL ES (older). Google's AAudio page
notes that Oboe wraps both, calling AAudio when available and falling back to OpenSL ES, which means
supporting the two real APIs covers the library most games use. On Windows the sink is WASAPI.

The work is not the API shape, it is the timing contract: AAudio's data callback runs on a thread
with a deadline, and a missed deadline is an audible glitch, so the shim has to own a real-time
thread with the right priority and a ring buffer between it and WASAPI. Format conversion is the
other half: sample rates, channel counts and layouts, and float against 16-bit. Android also expects
device enumeration and routing that WASAPI does not provide in the same terms.

The Java side (`AudioTrack`, `AudioRecord`, `MediaPlayer`) is a separate surface. `MediaPlayer` in
particular is a decoder and a container parser, not an output device, and it is the reason a game
with music can fail while its sound effects work.

- **What proves it passed.** A fixture that plays a known waveform for a fixed duration, recorded
  back from the output device or captured at the WASAPI boundary, with no underruns counted, and a
  real app's audio heard by a person.
- **What proves it did not.** A silent stream that reports success, a callback that meets its
  deadline on an idle machine and misses it under load, or a sample rate that is quietly resampled.

### D2. Input

The Java path exists and is tested: Win32 mouse messages become `MotionEvent`s, dispatch follows
Android's documented order, and a click reaches a Java listener (docs/ARCHITECTURE.md, M4 4c). Games
mostly do not use it. They use the NDK's `AInputQueue` and `AInputEvent` through `ALooper` and
`ANativeActivity`, or `android_native_app_glue`.

Two honest problems live here. A desktop mouse is not a touchscreen: one pointer, no multi-touch, and
games that expect two thumbs will not be playable however correct the dispatch is. And a desktop has
no accelerometer or gyroscope, so games that require motion input are out of reach, not merely
degraded. Both belong in the boundary list (section 9) rather than in a hope.

- **What proves it passed.** A native-input fixture that receives a down, a move and an up through
  `AInputQueue`, with the same coordinates the window saw, plus a real app's native UI responding to
  a real mouse.
- **What proves it did not.** Input that reaches Java and not the native queue, or coordinates that
  are correct at 100% scale and wrong at any other DPI.

### D3. Native lifecycle

`android_native_app_glue` expects a specific contract: a thread, a looper, `ANativeActivity`
callbacks, and the app's `android_main` running until it returns. Our host already pumps a single UI
thread with a message queue and runs the Activity lifecycle in order, so this is a mapping rather
than a new model, but it is a mapping that has to be built and tested, because a game's `android_main`
blocking the UI thread and a game's render thread being separate are both normal.

- **What proves it passed.** A native-activity app that creates its window, receives input, and
  destroys cleanly, with the lifecycle order printed and matching Android's.
- **What proves it did not.** A lifecycle that runs in the right order single-threaded and deadlocks
  when the app creates its own thread.

## 7. Performance and the frame budget

The 30 million instructions per second figure in docs/M5_BRIEF.md section 8 is a budget for the DEX
interpreter and does not apply to native code, which 6a runs on the CPU (docs/M6_NOTES.md section 4).
For 6b the number is unknown and this document does not invent one.

What can be stated without a promise:

- An interpreter is a correctness instrument first. Its speed decides whether a JIT is worth building,
  and that decision is taken on measurement, not on the shape of the code.
- The benchmark gate comes before any claim, and it is a fixed scene with a fixed camera path, frame
  times reported as a distribution rather than an average, and the machine named. The Windows runner
  is a virtual machine with a virtual display, so its numbers are a floor for what a real machine does
  and must never be quoted as a device figure. docs/M5_BRIEF.md section 7 already draws this line for
  M5 and the same line applies here.
- A frame budget claim needs three numbers kept apart: instructions executed per frame, time per
  frame, and pixels drawn per frame. A plan that reports only the third cannot tell a fast engine from
  a small window.

## 8. Provenance hygiene around external references

A binding item, next to the structural-reference decision in section 2, in Ayman's terms: if anyone
opens FEX or QEMU source while writing the interpreter, that has to be recorded, in a file or a
comment that names the design that influenced the work. The point is to keep "learned by reading"
distinct from "copied and then modified", technically and legally, as the project grows.

### What the project already does

This is not a new principle, and the mechanism should extend the existing practice rather than
replace it:

- `NOTICE` records, per file or per area, whether AOSP source was read for behaviour. Its last
  paragraph is the precedent: the action bar's placement of a custom view is attributed to reading
  `ActionBarView.java` and `WindowDecorActionBar.java`, with the statement that no AOSP code was
  copied and a pointer to docs/DECISIONS.md entries 51 and 52 for what was learned and left out.
- docs/DECISIONS.md entry 6 refuses Robolectric source entirely, on the ground that a subset of its
  files contain copied Android sources and reading them would break the clean-room line kept since
  3a, whatever the licence permits.
- docs/LIBRARY_PLAN.md section 1 states that no OpenJDK or `ojluni` source is read while writing
  `java.*`, and that observable behaviour is matched from the specification and from black-box JVM
  runs.
- docs/DECISIONS.md entry 10 keeps AOSP's `attrs.xml` out of the repo unless its header is reviewed
  and logged in `NOTICE`.

So the project has two records already: `NOTICE` for what was read and not copied, and `DECISIONS.md`
for what was decided and why. What it does not have is a place where a reading is logged at the
moment it happens, by the person who did it, before the code that embodies it lands.

### Recommended mechanism

**A repo-root `PROVENANCE.md`, one entry per reading, written in the same bundle as the code the
reading influenced, plus one rule in `WORKING_RULES.md` that says when, plus a CI check that makes
the rule real.**

Where each thing lives, and why they are not the same file:

- `PROVENANCE.md` answers "where did this design come from, and did anyone read the source". It is
  read by contributors and, if the project ever needs one, by a lawyer. Entries accumulate for
  readings that produced no copied code at all, which is most of them; there is nothing to attribute
  in `NOTICE` for a reading that only confirmed what the documentation already said, and that entry
  is exactly the one that proves a later similarity is not derivation.
- `NOTICE` keeps its job: what we distribute, under what licence, with what attribution. It is read
  by users and it is a legal artefact about the artifact, not about the process.
- `WORKING_RULES.md` carries the trigger, in the same voice as its existing rule that the
  instruction is the intent and the source is the behaviour: the record is written when the source is
  opened, not when the code is finished. (That file is in bundle O3, not in the bundle this document
  was written from; the rule above is quoted from the record of it being written.)

An entry, with the fields in a fixed order so a diff is readable:

```
## 2026-12-06 - action bar custom view placement (entries 51, 52)
- Read: AOSP frameworks/base, core/java/com/android/internal/widget/ActionBarView.java (onMeasure,
  onLayout) and core/java/com/android/internal/app/WindowDecorActionBar.java (setCustomView).
- Licence of what was read: Apache-2.0, Copyright The Android Open Source Project.
- Learned: the vertical gravity arms and the NO_GRAVITY substitution; which layout params a custom
  view carries.
- Not taken: no code, no constant table, no comment text. The behaviour is re-implemented in Rust.
- Influenced: crates/ui, the ActionBar view kind; docs/DECISIONS.md entries 51 and 52.
- Recorded by: <agent or person>; reviewed by: <person>.
```

The first entry in the file should be this one, backfilled from `NOTICE`'s existing paragraph, so the
file starts as a record of something that already happened rather than as an empty promise.

**When it must be written.** Before or with the code that embodies the reading, in the same bundle.
A reading that changed nothing still gets an entry, with `Influenced: nothing; confirmed the documented
behaviour`. A reading that arrives after the code is a reconstruction and should be labelled as one.

**The CI check, in the pattern the repo already uses.** `scripts/signature-audit.py` and its baseline
are the model: a check that fails on a new deviation and passes on accepted ones. The analogue is a
list of provenance-sensitive paths (the ARM64 execution layer, the ELF loader, the bionic shim, the
JNI table) and a check that fails when a bundle touches one of them without a `PROVENANCE.md` entry
naming the same bundle. It does not try to detect copying; it makes forgetting visible.

**Why not a comment header in the source instead.** A comment is invisible in review of a diff that
does not include the comment, is deleted by the next refactor, and cannot be counted. The repo already
treats `NOTICE` and `DECISIONS.md` as the durable records; provenance belongs beside them.

## 9. The hard boundaries

Named here so they are not discovered later as bugs.

### Play Integrity

Google's overview of the Play Integrity API says it checks that requests come from "your genuine app,
installed by Google Play, running on a genuine and certified Android-powered device", that it detects
"tampered app versions, untrustworthy devices, or emulated environments", and that it returns
`appIntegrity` (whether the binary is the unmodified one Google Play recognizes) and `deviceIntegrity`
(whether the app runs on "a genuine certified Android-powered device or a genuine instance of Google
Play Games for PC") verdicts, using hardware-backed signals that are "highly resilient to attacks and
circumvention".

Consequences, stated plainly:

- A Windows-hosted runtime cannot produce these verdicts. It is not a certified Android device, and it
  is not Google's own PC offering. This is not a gap in our implementation that more work closes.
- Attempting to satisfy the check by other means is attacking a security boundary, and it is outside
  what this project is for. The project's own disclaimer already says interoperability and research,
  users supply their own APKs.
- The honest comparison is worth stating once: Google Play Games for PC is Google's own answer to
  running Android games on Windows, and it depends on Google Play services, which this project
  excludes by rule. Apps that require Play Integrity are therefore out of reach permanently, and the
  plan should say so rather than list them as future work.

### Anti-cheat

The same shape and a wider surface. Kernel-mode components, driver signing, attestation, and
server-side behavioural analysis. A multiplayer title that ships anti-cheat will not run here, and
the failure will not look like a missing symbol; it will look like a ban, a refusal to start, or a
silent disconnect. The right response is to identify such apps before investing in them, not to
defeat the check.

### Obfuscated and protected native code

Four different problems that are often named together:

- **Packed or encrypted `.so`.** A loader stub decrypts the real code at runtime. Our loader can load
  the stub; whether the stub's own runtime requirements (usually `mmap` with specific flags, and
  `mprotect` to executable) are satisfiable is a real question, and the A1 protection model has to
  answer it.
- **Control-flow flattening (OLLVM and similar).** Correct execution is still correct execution, so
  this is a performance problem, not a feasibility one. It interacts badly with an interpreter, which
  is one argument for 6b's JIT decision being taken on measurement.
- **VM-protected code.** A bytecode interpreter inside the `.so`. It runs, slowly, and nothing in our
  design needs to know.
- **Self-integrity checks and environment checks.** The guest's own code deciding it is not on
  Android, reading `/proc`, `/sys`, `ro.build.*` properties, or checking for a debugger. A shim that
  answers those reads with plausible values is a decision with a moral shape, not a detail: the same
  line as Play Integrity, enforced by the app instead of by Google.

### Licence

The Apache-2.0 line, the GPL line (section 2), the provenance rule (section 8), and one boundary that
is Ayman's rather than mine: supplying a framework resource table is a licence decision
(docs/DECISIONS.md entry 13 already records it as such), and it is the same kind of decision for a
pinned framework-res oracle used by a graphics gate.

### Out of scope, stated so the omission is visible

- 32-bit `armeabi-v7a` guest code: a second translator with its own ABI, its own TLS model and its own
  instruction set. Not planned, and named here so that "ARM support" is never read as "all ARM".
- Google Play services, WebView, and anything that requires a signed-in Google account.
- Physical devices: the runner is a virtual machine, and every performance claim carries that.

## 10. Decisions for Ayman

Each one is his to take, with my recommendation and what the other choice costs. Nothing in M6 should start
before the first two are answered. Note added 2026-12-08: Ayman approved M6 and A1 has started, with D1 and D2
not yet answered in the record, so this sentence describes the order the plan argued for rather than the order
things happened in; D1 to D6 remain his to take.

**D1. Does the project accept reading translator source (FEX, and any other) at all, under a
provenance rule?**
Recommendation: yes, read, record, never copy, with `PROVENANCE.md` as the record and the CI check as
the enforcement. The alternative is a rule that nobody can follow consistently, because reading is
how anyone learns a block cache design. Cost of the other choice (no reading at all): slower design
work and a weaker result on the two shapes that are hardest to get right, self-modifying code and
thunking.

**D2. Is x86_64-only native support (6a) worth building before any ARM64 translation exists?**
Recommendation: yes, because 6a builds and proves the loader, the bionic surface, JNI and the thunks,
which 6b needs unchanged, and it does so with a guest the CPU already runs, so a failure is a failure
of our code rather than of our understanding of an instruction set. But it must be sold as what it is:
a platform for apps with x86_64 libraries, not "games". Cost of the other choice (6b first): the same
platform work still has to happen, and it would happen while an unproven interpreter sits underneath
it, so every bug has two possible homes.

**D3. Does the project accept QEMU user mode as a behavioural oracle in CI, as a separate process?**
Recommendation: yes. Nothing GPL is linked or distributed; QEMU is fetched and run the way `d8` and
`aapt2` already are, and it is the only oracle an instruction set can have. Cost of the other choice:
every rung of B1 to B5 is pinned by tests we wrote from the same reading of the manual that the
implementation used, which is precisely the M2.5 failure mode that docs/DECISIONS.md entry 19 records
more than once.

**D4. Vulkan: in M6, or a later decision?**
Recommendation: later, after C1 and C2 produce a frame. Cost of the other choice: a second driver
surface built before the first one is proven, and a feature-gap analysis done against the wrong API.

**D5. 32-bit ARM: out, explicitly?**
Recommendation: out, and stated in the README so no user expects it. Cost: apps that ship only
`armeabi-v7a` are unreachable, which is now a small share and shrinking.

**D6. A pinned framework resource oracle for graphics fidelity.**
Recommendation: treat it as the same decision as entry 13's framework-table provider: a run-time
provider that is never committed, so the repo stays free of AOSP-derived data. Cost of the other
choice (vendor the data): a licence decision taken by accident, which is the one thing this project
has consistently refused to do.

## 11. What this document could not verify

Everything below is either verified with a source I read, or marked unverified with where I looked.

**Verified against primary sources:**

- FEX is MIT: `github.com/FEX-Emu/FEX`, file `LICENSE`, "MIT License, Copyright (c) 2019 Ryan
  Houdek". Its Readme describes it as emulating x86 programs on ARM64 and says it can run alongside
  Wine and Proton for Windows games.
- Box64 is MIT: `github.com/ptitSeb/box64`, file `LICENSE`, copyright 2020 ptitSeb.
- QEMU user mode is GPL-2.0: `github.com/qemu/qemu`, file `COPYING`, GNU General Public License
  version 2.
- ANGLE translates GLES 2.0, 3.0 and 3.1 to Vulkan, desktop GL, GLES, D3D9 and D3D11, with ES 2.0
  and 3.0 complete on D3D11 and ES 3.1 not listed for D3D11: `github.com/google/angle`, `README.md`,
  the support tables.
- Play Integrity verdicts and their hardware-backed basis: `developer.android.com/google/play/
  integrity/overview`, quoted in section 9.
- AAudio is the API 26+ native audio API, OpenSL ES is the older one, and Oboe wraps both:
  `developer.android.com/ndk/guides/audio/aaudio/aaudio`.
- Android ABIs include `armeabi-v7a`, `arm64-v8a`, `x86` and `x86_64`: `developer.android.com/ndk/
  guides/abis`. Play requires 64-bit support: `developer.android.com/google/play/requirements/
  64-bit`.
- The Windows x64 calling convention: `learn.microsoft.com/en-us/cpp/build/x64-calling-convention`
  (RCX/RDX/R8/R9, XMM0-3, shadow store, 16-byte alignment, `pdata`/`xdata` unwinding).
- `IsProcessorFeaturePresent` with `PF_RDWRFSGSBASE_AVAILABLE` (22) reports whether `RDFSBASE`,
  `RDGSBASE`, `WRFSBASE` and `WRGSBASE` are available:
  `learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-
  isprocessorfeaturepresent`.

**Unverified, and named so nobody plans on them:**

- **Whether Windows tolerates a guest `%fs` base.** That the instruction can be present is documented
  (above); that the kernel leaves a thread alone whose `%fs` base is not something it manages is not
  established here, and it is the single question A0 exists to answer. One secondary source (a
  developer note on segment registers on x64) claims the kernel validates the TEB on `WRGSBASE` and
  states uncertainty about `WRFSBASE`; I did not find a Microsoft statement either way.
- **Whether the Windows runner has a Vulkan driver.** Unverified. The cheap test is
  `vkEnumeratePhysicalDevices` on the runner.
- **How large the bionic surface really is for a real game.** Unverified, and deliberately not
  estimated: the A2 census answers it per app, and the M5 lesson (docs/DECISIONS.md entry 19) is that
  a count read as an order of work is how a plan goes wrong.
- **What a game's GLES feature set is.** Unverified until C3's enumeration runs.
- **The M5 font question on Windows.** Open. The probe exists in O3 and the Windows answer is not in
  anything I read.
- **M5's own state.** Taken from the run reports and the bundle, not from a fresh run of my own; the
  two capture files being byte-identical is from the recorded canary, not from an inspection I did.

**What I did not read at all:** the O3 bundle (font probe), any CI run log, the APK of any target
game, and any FEX or QEMU source. The last of those is on purpose: this document argues that reading
it should be a recorded event, so it would be a poor start to read it while writing the argument.

## 12. What is decided, and what is not

Decided by Ayman and carried here: the five constraints in section 1, the 6a/6b split, the TLS spike as the
gate before 6a, and, on 2026-12-08 and after that gate closed green, that M6 is approved and 6a is the stage
in progress.

Decided in this document, and reversible: the order of gates within each stage, the evidence shape
for each gate, the recommendation to write the interpreter rather than adopt one, the recommendation
to use QEMU as an oracle, and the `PROVENANCE.md` mechanism.

Not decided, and needed before any code: D1 to D6 in section 10, and the target app for A5 and B7.
The plan is written to work without those, the way docs/M5_BRIEF.md is written to work without its
APK, but the acceptance gates cannot run until they are named.
