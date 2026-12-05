# Java core library plan

Status: approach approved by the user on 2026-12-05 (option C, hybrid). M3 3a-2 landed the interfaces and the first classes; the rest follows the order in section 5. This file records the rules the implementation must follow.

Update 3a-3: `HashMap`, `HashSet`, `AbstractCollection`, `AbstractSet`, `Comparator`, `Enum`, `Collections`, the rest of `Arrays` are in the boot DEX. The boxing classes stayed in Rust (a cache inside `Vm::box_value`) because boxes are a VM object kind; the identity behaviour is the same and is tested. The collision-tree order is the one known HashMap difference. Deviations are listed in `compat/tracker.json`. HashMap was written from the Javadoc and black-box runs; `HashOrderTest` is the check.

Implemented as of 3a-2 (`tests/java-lib/src`): `java.lang.Iterable`, `CharSequence`, `Comparable`; `java.util.Iterator`, `Collection`, `List`, `Set`, `Map` + `Map.Entry`, `ArrayList`, `ArrayListIterator`, `Objects`, `Arrays` (toString), `NoSuchElementException`. Compiled into `crates/vm/boot/classes.dex` by `scripts/build-boot-dex.sh`, shipped as `anyandroid_vm::BUILTIN_BOOT_DEX`, checked by `scripts/java-lib-test.sh` against a real JVM.

## 1. Licensing: we write it ourselves

The architecture document used to say "AOSP libcore (Apache-2.0)". That is wrong for `java.*`: the classes in `libcore/ojluni` are derived from OpenJDK and are GPLv2 with the Classpath Exception. Copying them into an Apache-2.0 project would relicense GPL code, so we do not.

- `java.*` and `javax.*` classes are written from the public API documentation and from observed JVM behaviour.
- No OpenJDK or `ojluni` source is read while writing them, and none is copied.
- Behaviour apps can observe (iteration order, box cache, exception messages) is matched on purpose, reproduced from the spec and from black-box JVM runs, not from source.
- `android.*` is different: AOSP framework code is Apache-2.0, so framework classes may later be adapted from AOSP with attribution in NOTICE.

## 2. Boundary rule

| Rust native | Java, compiled to a boot DEX |
|---|---|
| Classes the VM or the host must represent itself: `Object`, `Class`, `String`, `StringBuilder`, `Throwable` (and the exception constructors), `System`, `Math`, `Array.newInstance`, `System.arraycopy` | Pure logic on top of those: `ArrayList`, `HashMap`, `HashSet`, `Collections`, `Objects`, the boxing classes, `Iterator` implementations, `Arrays` helpers |
| Anything that touches the host: files, clock, stdout, later the window | Everything that is only object state and algorithms |

Boxing lives in Java on purpose: `Integer.valueOf` must return a cached object for -128..127, so `Integer.valueOf(100) == Integer.valueOf(100)` is true, as on a real JVM. A native that allocates a fresh box each call breaks that (the spike measured exactly this, see 3.3).

## 3. Build pipeline and spike result

### 3.1 What the tools do

A class in `java.*` cannot be compiled the normal way:

    $ javac -d out src/java/util/ArrayList.java
    src/java/util/ArrayList.java:1: error: package exists in another module: java.base

`--patch-module` fixes it:

    $ javac --patch-module java.base=src -d out src/java/util/ArrayList.java   # works

Two constraints follow:

- `--patch-module` is refused together with `-target 8` ("option --patch-module not allowed with target 1.8"). The library is therefore compiled with `-source 11 -target 11`, which is accepted and gives class file version 55 whatever JDK the machine has (CI uses JDK 17; without the pin the class file version would drift with the JDK).
- d8 8.3.37 accepts class file 55 without a warning, and the resulting DEX contains the `java.*` class. That was the open risk; it is closed.

The CI job uses the same pinned javac + d8 pipeline as `scripts/diff-test.sh`, and the boot DEX is embedded in the binary.

### 3.2 Spike: one ArrayList, end to end

`scripts/boot-dex-spike.sh` compiles a minimal clean-room `java.util.ArrayList` (in `tests/java-lib/`) with `--patch-module`, compiles a small test program against it, merges both into one DEX with d8, runs the program on a real JVM and on `anyandroid run-dex`, and diffs.

Result (2026-12-05): 6 of 7 output lines identical (size, element access, indexOf, set, toString of 25 elements). The 7th differs:

    System.out.println(Integer.valueOf(100) == Integer.valueOf(100));   // JVM: true   ours: false

That is the box cache, and it is why the boxing classes move to Java as described in section 2.

### 3.3 Boot classes win, apps cannot define `java.*`

The VM must load the boot DEX before the app DEX and resolve `java.*` / `android.*` there first. A class in an app DEX whose descriptor starts with `Ljava/` or `Ljavax/` is ignored (or rejected with a clear error); otherwise an app could replace the core library and break every assumption above.

Implemented in M3 3a-1 (`crates/vm/src/vm.rs`): `Vm::with_boot(&[Dex], &Dex, out)`. Lookup walks the boot DEXes in order, then the app DEX; an app class in `java.*`, `javax.*` or `android.*` is never returned, and `Vm::forbidden_app_classes` lists them so `run-dex` can refuse the DEX outright. Class data, signatures, field slots and class-name lookups are parsed and cached on first use.

## 4. Intrinsics

The native registry keys methods by full signature, so any Java method can be replaced by a native with the same signature without touching call sites. If `ArrayList.get` turns out to be a bottleneck, it moves to Rust with no API change. The reverse also holds: a native that needs object state can be rewritten in Java.

## 5. Order of work (measured, not guessed)

`cargo run --release -p anyandroid-vm --example javause -- <apks>` counts `java.*` invoke references in the code of the three test APKs. Full output: `docs/JAVA_USAGE.txt`.

    188,487 java.* invoke references, 2,640 distinct methods
    top 10 methods   45.2% of references
    top 25 methods   60.1%
    top 50 methods   72.6%
    top 100 methods  81.8%
    top 200 methods  88.3%
    top 400 methods  93.4%
    top 800 methods  97.1%
    top 1600         99.3%

Most-referenced classes: `StringBuilder` (45k), `Object` (40k), `ArrayList` (8.2k), `String` (7.7k), `List` (7.6k), `Iterator` (6.3k), `Integer` (6.2k), `Math` (5.2k), `Map` (5.1k), `Float` (4.2k), `Collection` (3.2k), `Enum` (3.1k), `Boolean` (2.5k), `Class` (2.3k), `HashMap` (2.1k), `BigInteger` (2.1k), `Set` (1.7k), `Long` (1.6k), `System` (1.6k).

Order: interfaces and the top classes first (`List`, `Collection`, `Iterator`, `Map`, `Set`, `Iterable`, `CharSequence`), then `ArrayList`, `HashMap`/`HashSet`, `Objects`, `Arrays`, boxing, `Enum`, `String`/`StringBuilder` gaps, then `BigInteger`, `Hashtable`, `Map.Entry`, and only then the long tail. Kotlin's standard library ships inside the APKs, so it is not our job; only `java.*` is counted.

## 6. Differential tests

Every library class gets a program that runs on a real JVM and on the interpreter, and the two outputs must match. Beyond return values:

- `HashMap` and `HashSet` iteration order for the same insertion sequence, because apps do depend on it and it is visible.
- `Integer`/`Long`/`Short`/`Byte`/`Character`/`Boolean` box caches and `==` results.
- Exception type, message and the `toString` of the throwable.
- `toString` formats (`ArrayList`, `HashMap`, `Arrays.toString`).

Where our clean-room implementation cannot match the JDK exactly, the difference is written down in `compat/tracker.json` (`java_library.deviations`) rather than silently accepted.

## 7. Not in scope yet

- `java.io`, `java.nio`, threads, `java.util.concurrent`, reflection beyond what is needed, `java.time`.
- `invoke-custom` (lambdas) and multi-dimensional array creation: both are VM features, tracked separately.
