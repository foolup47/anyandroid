# AnyAndroid

Run Android APKs inside a Windows 10/11 x64 process: no VM, no full Android OS. Early research project. See docs/ARCHITECTURE.md and DISCLAIMER.md.

## Status: M1 (APK info)

    cargo run -p anyandroid-cli -- info [--json] app.apk

Prints package, version, SDK levels, permissions, activities, launcher activity, ABIs and dex files. Not done yet: resources.arsc parsing, DEX execution (M2), windows (M3), UI (M4), real app (M5).

Tests: `cargo test`. Set ANYANDROID_TEST_APK=path.apk to run the real-APK test.

Before a bundle is cut, `bash scripts/gate.sh` runs every blocking row the Linux CI job runs, the
boot DEX check included (docs/DECISIONS.md entry 75).

## M2 status: DEX parser + interpreter (subset)

- `anyandroid run-dex <file.dex> 'Lpkg/Main;'` runs a static `main(String[])`.
- Works: DEX parsing with limits and checksum (real DEX from 3 APKs parse), MUTF-8 to UTF-16, u32 handles (null = 0), raw u32 registers, conservative mark-and-sweep GC, native method registry (PrintStream, String, StringBuilder, Object init), arithmetic, branches, static calls, recursion with depth and native-stack limits, step limit.
- Not done: field access, arrays, wide math, switch, exceptions, invoke-super/interface, class init, most of the Java library. Unimplemented opcodes return a clear error. See `compat/tracker.json` (`dex_opcodes`).
- Tests use a Rust DEX builder (no javac available). Not run on Windows; CI never executed.

## M2.5: verifying the interpreter against real compilers

Risk: the builder and the interpreter could share one wrong reading of the DEX spec. M2.5 tests against code a real compiler produced.

- All 218 base opcodes are implemented, with real NPE / ArithmeticException / ArrayIndexOutOfBounds objects and try/catch.
- `scripts/diff-test.sh` compiles `tests/java/*.java` with javac, runs them on a real JVM (the oracle), converts with d8 (pinned R8 8.3.37 jar, sha256 checked, downloaded on first run), runs `anyandroid run-dex`, and diffs. Needs a JDK 11+. `--update-fixtures` refreshes `crates/vm/tests/fixtures/real`.
- `cargo test` runs the checked-in fixtures. With `ANYANDROID_TEST_APKS=<dir with the APKs>` it also runs 10 real static functions from the APKs' classes.dex against independent Rust oracles.
- `anyandroid opcode-histogram <apks>` counts opcodes; the result is in `docs/OPCODE_HISTOGRAM.txt` (counts only).
- Fixtures come only from our own Java in `tests/java`. Nothing derived from the GPL Notes APK is checked in.

Limits: no invoke-custom / lambdas, multi-dim `new int[a][b]` needs reflection natives, no ArrayStoreException, no collections or other Java library beyond ~150 natives. Not run on Windows by me; CI never ran on GitHub yet. Do not commit APKs; `target/` is in .gitignore.

## M2.5 (continued): Java core library

Approach: hybrid (the user's decision, 2026-12-05). Rust natives for classes the VM or the host must represent itself; Java compiled to a boot DEX for pure logic. `docs/LIBRARY_PLAN.md` has the boundary rule, the build pipeline and the measured order of work.

- Licensing correction: `java.*` is written clean-room from the public API documentation and observed JVM behaviour. AOSP `libcore/ojluni` is OpenJDK-derived GPLv2 with the Classpath Exception and is not copied into this Apache-2.0 project. `android.*` is Apache-2.0 in AOSP and may be adapted later with attribution.
- `scripts/boot-dex-spike.sh` proves the pipeline: plain javac refuses a `java.*` class ("package exists in another module: java.base"), `javac --patch-module java.base=src` compiles it (class file 55), d8 8.3.37 accepts it without a warning, and the VM runs a program against our own `java.util.ArrayList`. 6 of 7 output lines match a real JVM; the box cache line does not, because `Integer.valueOf` is still a Rust native that allocates.
- Same script, second case: `android.app.Activity` written in Java, subclassed by the app. Override dispatch and `super.onCreate` work, 4 of 4 lines identical to the JVM.
- `docs/JAVA_USAGE.txt`: 188,487 `java.*` invoke references in the 3 test APKs, 2,640 distinct methods; the top 200 cover 88.3% of references.
- Not done yet: the library itself, and multiple DEX with boot-first class lookup (the spike merged boot and app classes into one DEX).

## M3 3a-1: boot DEX loader

- `anyandroid run-dex --boot boot.dex app.dex 'Lpkg/Main;'` loads a boot DEX before the app DEX. Class lookup walks the boot DEXes first, so a boot class always wins over an app class with the same name.
- The app may not define a class in `java.*`, `javax.*` or `android.*`: `run-dex` refuses such a DEX with the list of offending classes, and the VM never resolves one of those names to an app class.
- Class data, signatures and field slots are parsed and cached on first use, not at startup. Class-name lookup results are cached too.
- Works across DEX files: the receiver's class is carried as a descriptor, and methods are resolved by name and proto string, so app code can subclass a boot class and boot code can call an app override.
- Tests: `crates/vm/tests/boot.rs` (boot wins, app copy used without a boot DEX, app classes still load, platform classes blocked, boot may define platform classes). `scripts/boot-dex-spike.sh` now builds the two DEX files separately.

## M3 3a-2: Java core library, first classes

`tests/java-lib/src` holds clean-room implementations of `java.lang.Iterable`, `CharSequence`, `Comparable` and `java.util.Iterator`, `Collection`, `List`, `Set`, `Map` (with `Map.Entry`), `ArrayList`, `ArrayListIterator`, `Objects`, `Arrays`, `NoSuchElementException`.

- `scripts/build-boot-dex.sh` compiles them with the pinned javac + d8 into `crates/vm/boot/classes.dex`, which ships inside the binary as `anyandroid_vm::BUILTIN_BOOT_DEX`. `--check` rebuilds and fails if the checked-in DEX is stale; CI runs it.
- `anyandroid run-dex` uses the built-in boot DEX unless `--boot` is given.
- `scripts/java-lib-test.sh` runs `tests/java-lib/*Test.java` on a real JVM and on the interpreter with that boot DEX, then diffs. Both pass: ArrayList (add, insert, remove by index and by value, set, indexOf/lastIndexOf, iterator with remove, toString, toArray, growth past the initial capacity) and the library's exceptions.
- Observable behaviour is matched on purpose, not by accident: exception messages (`Index 3 out of bounds for length 0`, `Index: 5, Size: 2`), iterator `remove` semantics and `IllegalStateException`, and the `toString` format.
- Not yet: `HashMap`/`HashSet` and their iteration order, the box cache, `Enum`, `Collections`, `Arrays.sort`/`copyOf`.

## Windows window (M3 3c)
`anyandroid run-activity --window [--auto-close-ms N] app.dex Lpkg/Main;` opens an empty window on Windows and runs the
Activity lifecycle. Built for Windows and smoke-tested under Wine only (`scripts/wine-smoke.sh`); never tried on real Windows.

## Render a layout (Linux, M4 4b)

    scripts/fetch-fonts.sh && scripts/linklibs.sh
    cargo run -p anyandroid-cli --features render -- render-layout app.apk res/layout/main.xml out.png

This draws with Skia CPU raster. It has not been built for or run on Windows.

## M5 (in progress)

Target app: `org.billthefarmer.editor` 1.98 from F-Droid. It is a plain `android.app.Activity` with one dex, no native code and no invoke-custom, which is what the gates in `docs/M5_BRIEF.md` ask for.

    cargo run -p anyandroid-cli -- api-usage app.apk [--json]

`api-usage` reports the distinct `android.*` and `java.*` members an app references, by class, name and prototype, with totals per package. It is the gate that decides whether an APK is in reach, and it is the first piece of M5, done.

## M6 (not started)

Native code: `docs/M6_NOTES.md`. The direction is an ARM64 guest on an x86_64 Windows host, which is why Box64 and FEX do not fit and why QEMU user mode cannot be linked (GPL-2.0). 6a is the x86_64 ELF loader, Bionic shim, JNI and calling-convention thunks, running on the CPU; 6b is ARM64 to x86_64 translation, a separate decision. A TLS spike gates 6a.
