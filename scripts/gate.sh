#!/usr/bin/env bash
# The local gate: the blocking checks the Linux job runs, in the order it runs them, so a bundle is
# checked before it is sent instead of after CI finds it.
#   scripts/gate.sh
#
# Why a script and not a list in somebody's head: AJ changed tests/java-lib/src/android/view/
# ViewHost.java, the builder's own list of checks did not include the boot DEX check, and run #72
# failed on it while every row that was run came back green (docs/DECISIONS.md entry 75). A check
# that lives only in CI is a check the person cutting the bundle forgets.
set -euo pipefail
cd "$(dirname "$0")/.."
# How the rows are selected, and how a set of runs becomes one record (docs/DECISIONS.md entry 466). A full pass
# outlasts the call limit where a bundle is cut, so it is run in chunks and the chunk summaries are merged into the one
# line an entry quotes. The merge is not a second opinion about whether the rows passed: it adds up what the runs said
# and refuses a set that does not tile the rows exactly.
#   scripts/gate.sh --count              -> the number of rows this script would run, without running any
#   scripts/gate.sh --rows 51:100        -> rows 51 to 100 of that order
#   scripts/gate.sh --merge a.log b.log  -> one line for the runs in a.log and b.log, or a failure that names the gap
cold=0
count_only=0
# The ordinal each row's header carries, and the count it is measured against: the gate's own row list, read from this file,
# so a row added here moves both together (docs/DECISIONS.md entry 745). A row that drives gate-step inside itself does not
# set GATE_ORDINALS, so a nested run prints no ordinal and a shipment check needs to know nothing about nesting.
GATE_ORDINALS=1
export GATE_ORDINALS
gate_total_rows=$(grep -cE '^(step|step_linux) ' "$0")
export gate_total_rows
GATE_ROWS_ARG=""
merge_logs=()
while [ $# -gt 0 ]; do
  case "$1" in
    --cold) cold=1;;
    --count) count_only=1;;
    --rows)
      [ $# -ge 2 ] || { echo "gate: --rows needs a range like 51:100" >&2; exit 2; }
      GATE_ROWS_ARG=$2
      shift
      ;;
    --merge)
      shift
      merge_logs=("$@")
      break
      ;;
    *)
      echo "gate: unknown argument: $1" >&2
      exit 2
      ;;
  esac
  shift
done
if [ "${#merge_logs[@]}" -gt 0 ] || [ "${1:-}" = "--merge" ]; then
  # The total the chunks have to add up to is the row count of this very script, so a set that misses rows is red here
  # rather than reading as a complete pass.
  expected=$(GATE_COUNT_ONLY=1 bash "$0" --count | sed -n 's/^gate: \([0-9][0-9]*\) rows$/\1/p')
  if [ -z "$expected" ]; then
    echo "gate: the row count could not be read from this script, so the chunk set cannot be checked" >&2
    exit 1
  fi
  exec bash scripts/gate-merge.sh --expect "$expected" "${merge_logs[@]}"
fi
# Deliberately not exported: a row that runs the gate itself - the skip-count row, the budget row, the chunk row - would
# inherit a range or a count-only flag and measure a chunk while reporting about a pass, which is the defect this whole
# instrument exists to stop (docs/DECISIONS.md entry 467).
if [ "$count_only" = 1 ]; then
  GATE_COUNT_ONLY=1
fi
if [ -n "$GATE_ROWS_ARG" ]; then
  GATE_ROWS=$GATE_ROWS_ARG
fi
# The rows run with core dumps off, for the reason scripts/ci-log.sh gives: it keeps a row that ends a process
# from leaving a core file here, and it does not decide whether the kernel sets the core-dumped bit in a wait
# status, because a host whose core_pattern is a pipe dumps regardless (docs/DECISIONS.md entries 107 and 108).
ulimit -c 0 2>/dev/null || true
# The gate certifies a commit, so the tree it reads has to be that commit's (docs/DECISIONS.md entry 709). Without this a run
# can pass while the file it read differs from the one at HEAD: on 708's first pass the pair row's commit line and the entry's
# stamp agreed with each other and with nothing else, because the stamp had been written and not committed, so the run
# certified a commit whose entry was not the entry it read. scripts/bundle.sh refuses the same state, but it runs after the
# gate, which is how that pass was caught - by the cut refusing rather than by the gate. The check sits before the log is
# truncated, so a refused run leaves the previous log as it was instead of emptying it, and a count-only run skips it because
# it measures nothing and writes nothing.
if [ "$count_only" = 0 ]; then
  dirty=$(git status --porcelain 2>/dev/null || true)
  if [ -n "$dirty" ]; then
    echo "gate: refusing: the worktree is not clean, so the commit this run would certify is not the tree it reads; the files that differ are:"
    printf '%s\n' "$dirty" | head -10 | sed 's/^/  /'
    exit 2
  fi
fi
# The log this run produces, which the last row reads. Every fenced block in the newest entry of
# docs/DECISIONS.md has to appear in it (docs/DECISIONS.md entry 97): four entries quoted a block that was
# shorter than the number beside it, and a reading did not catch any of them.
# A chunked run has to hand every chunk the same log file. The default used to be a fresh `mktemp` per invocation, so a
# chunk that ran one of the rows that read the log gave it a file holding only that chunk's lines, and the row reported
# missing lines for blocks that were in the run all along: a check measuring a fragment and reporting on the whole
# (docs/DECISIONS.md entry 495). The CI job already sets one `GATE_LOG` for its chunks; this makes the local path the
# same shape. A run that starts at the first row starts a new log, and a chunk that starts later appends to the one it
# finds, so `--rows 1:40` then `--rows 41:76` is one log and `--rows 41:76` on its own is a fragment that says so.
if [ -z "${GATE_LOG:-}" ]; then
  mkdir -p target
  GATE_LOG=target/gate.log
fi
# The truncation is the same rule whoever supplied the path: a run that starts at the first row is a new run and starts a
# new log, and a chunk that starts later appends to the one it finds. The CI job's chunks start at row 1 and continue, so
# this is what it already relied on its own `: >` for.
# A count-only run measures nothing and writes nothing, so it must not wipe a log a run is in the middle of writing: it
# prints the path and leaves the file alone.
if [ "$count_only" = 1 ]; then
  :
else
  case "${GATE_ROWS:-}" in
    ""|1:*)
      : > "$GATE_LOG"
      # The fetch marker is state for one run, not for the workspace. `scripts/arm64-object.sh` writes `target/fetch-failed`
      # when both of its attempts fail, and the rows that read the object turn that marker into a failure rather than a
      # skip; left in the tree it outlives the run that wrote it and reds a later run's rows for a reason that belongs to an
      # earlier one, which is a measurement of the wrong thing (docs/DECISIONS.md entry 757). Swept here, once, where a run
      # begins, so a marker a row reads inside a run was written inside that run.
      rm -f target/fetch-failed
      # The shim DLL is the same shape of state: `scripts/build-shim-dll.sh` publishes it to `target/shim/` so the path it
      # prints outlives the directory it linked into, and a copy a row left behind must not be read by a later row that
      # thinks it just built one - that is a measurement of the wrong object rather than a missing file, which is worse
      # (docs/DECISIONS.md entry 758).
      rm -rf target/shim
      # The row-time store is the same shape of state: it is written by every run and read by `row-gate-schedule.sh`, and a
      # run that removed rows leaves the old numbers in it, so the row refuses a store describing a gate that no longer
      # exists. Swept where a run begins, with the log it describes (docs/DECISIONS.md entry 807).
      rm -f target/gate-row-times.txt
      ;;
    *) [ -f "$GATE_LOG" ] || : > "$GATE_LOG";;
  esac
fi
export GATE_LOG
# The marker for this chunk, written here because this is the only place that knows the log has just been opened or truncated
# and the chunk is about to start. A marker written by whoever drove the chunk was destroyed by the truncation above when the
# chunk began at row 1, and a marker without a tree attests nothing (docs/DECISIONS.md entry 799).
if [ "$count_only" != 1 ]; then
  # `grep -c` prints 0 and exits 1 on a log with no marker, and the pipeline is under `pipefail`, so the count is taken as a
  # value of its own rather than through `|| echo 0`, which fed the arithmetic two numbers and stopped the marker being written.
  _count=$(grep -c '^pass: run ' "$GATE_LOG" 2>/dev/null) || true
  _count=${_count:-0}
  _run=$(( _count + 1 ))
  _tree=$(python3 scripts/entry-tree-recipe.py HEAD 2>/dev/null | cut -d' ' -f1)
  # The record's digest travels with the marker for the same reason the tree does: the tree hash leaves docs/DECISIONS.md
  # out, so a chunk can run under one version of the record and a bundle can carry another while every marker still names one
  # tree. A marker that names both is a marker a reader can check the record rows against (docs/DECISIONS.md entry 805).
  _record=$(sha256sum docs/DECISIONS.md 2>/dev/null | cut -c1-8)
  _commit=$(git rev-parse HEAD 2>/dev/null || echo unknown)
  # The commit travels with the tree: a tree digest names the files, so two commits that differ only in the record share
  # one, and the verifier ties a log to a bundle by sha rather than by tree alone (docs/DECISIONS.md entry 933).
  printf 'pass: run %d starting chunk %s at tree %s commit %s record %s\n' "$_run" "${GATE_ROWS:-all}" "${_tree:-unknown}" "${_commit:-unknown}" "${_record:-unknown}" >> "$GATE_LOG"
fi
# Rows, not lines: the log now carries a marker line and every row header, so a line count moves whenever anything else
# starts writing to it and a reader that reported it would be reporting the writer rather than the run (docs/DECISIONS.md
# entry 799). What a chunk found is how many rows the log already had.
echo "gate: the log is $GATE_LOG ($(if [ -f "$GATE_LOG" ]; then grep -c '^==== \[' "$GATE_LOG" || true; else echo 0; fi) row(s) before this run)"
# The cargo test row links libfreetype and libfontconfig, and a machine with only the runtime packages has no
# .so for the linker to find. scripts/linklibs.sh makes them linkable; it runs here, before the rows, so a
# first-time reader meets a gate that works rather than a stop they have to read the README to explain
# (docs/DECISIONS.md entry 269).
. scripts/gate-step.sh
gate_setup "create target" mkdir -p target
if [ "$count_only" = 1 ]; then
  : # a count-only run measures nothing, so it prepares nothing
elif [ "${ANYANDROID_PLATFORM:-$(uname -s)}" = "Linux" ]; then
  if ! bash scripts/linklibs.sh > target/linklibs.log 2>&1; then
    echo "gate: scripts/linklibs.sh could not make libfreetype and libfontconfig linkable; the cargo test row will fail:" >&2
    tail -3 target/linklibs.log >&2
    failed=$((failed + 1))
    failed_names="${failed_names:+$failed_names; }setup: linklibs"
  fi
else
  # linklibs makes Linux system libraries linkable; on another platform it has nothing to do, and a warning about it
  # reads as a defect rather than as a platform difference (docs/DECISIONS.md entry 296).
  echo "gate: linklibs skipped, it makes Linux system libraries linkable - this is not Linux"
fi
# Every row script parses, first, because a script that does not parse kills the row it is in and every row
# after it (docs/DECISIONS.md entry 99: an apostrophe in ci-log.sh's message stopped the CI job before a single
# row ran).
# What a cold run means (docs/DECISIONS.md entry 136): every input a row fetches rather than builds, deleted in
# one step before the first row runs.
#   scripts/gate.sh --cold
# "Cold" used to mean whichever directory the person cutting the bundle happened to delete. A run that deleted
# target/bionic-maps and nothing else left target/android-object on disk from an earlier run, so a row that reads
# the pinned APK's object passed on an object this run had not fetched, and the gate reported green for a tree it
# had not tested. That is the same defect as a warm-cache fence and a stale artifact read: state from before the
# run deciding what the run says. The list below is every directory or file a row downloads rather than builds,
# and it is a property of this script so that nobody has to remember it.
# Free space, before any row runs. A row that fails because the disk filled reports its own reason - a missing object, a
# truncated write, an ENOSPC deep inside a build - and the run it costs is the one that would have said what the tree does.
# So the floor is measured once, here, and a run that cannot fit refuses by name instead of reddening rows that measured
# nothing wrong (docs/DECISIONS.md entry 865). GATE_MIN_DISK_KB overrides the floor; the default is two gigabytes, which is
# the size of the scratch a full pass writes. The prefix is "gate disk:" rather than "gate:" so nothing that parses the
# chunk summary's lines mistakes this for one of them.
if [ "$count_only" = 0 ]; then
  gate_min_disk_kb=${GATE_MIN_DISK_KB:-2097152}
  gate_disk_kb=$(df -Pk . | awk 'NR == 2 {print $4}')
  case "${gate_disk_kb:-}" in
    '' | *[!0-9]*)
      echo "gate disk: refusing to run: df gave no number for $(pwd), so this run cannot say whether it fits" >&2
      exit 3
      ;;
  esac
  if [ "$gate_disk_kb" -lt "$gate_min_disk_kb" ]; then
    echo "gate disk: refusing to run: $(pwd) has $gate_disk_kb kB free and a run needs $gate_min_disk_kb kB, so this is a full disk and not a failing row" >&2
    exit 3
  fi
  echo "gate disk: $gate_disk_kb kB free, floor $gate_min_disk_kb kB"
fi
if [ "$cold" = 1 ] && [ "$count_only" = 0 ]; then
  # The guest the fixture job hands over is an input another job owns, and the list below is this script's own property.
  # If a hand-over ever resolves inside a path this run deletes, the run deletes it before the first row and the rows that
  # measure it report a missing input that nothing connects to the deletion. Checked rather than remembered: the list is
  # not the place a hand-over is written down, so nothing in either file would notice the coupling
  # (docs/DECISIONS.md entry 638).
  cold_delete="target/bionic-maps target/android-object target/tools target/arm64-b1a target/arm64-b2 target/arm64-b4 target/arm64-b4b target/arm64-b5a target/arm64-b5b target/arm64-b5c target/arm64-b5d target/arm64-b5e target/arm64-b5f target/arm64-b5g target/arm64-b5h target/arm64-b5i target/arm64-b5j target/arm64-b5k target/arm64-b6a target/arm64-b6b target/arm64-b6c target/arm64-b6e target/arm64-b6f target/arm64-b6g target/elf-aarch64 target/elf-image target/elf-run target/arm64-b7a target/arm64-b3cfi target/native-dispatch-row target/arm64-adrp target/arm64-translate target/arm64-body-call"
  if [ -n "${THUNK_RAISE_GUEST:-}" ]; then
    # The directory has to resolve even when it does not exist yet: a path this guard cannot resolve is a path it cannot
    # rule out, and a check that answers "outside" for something it could not look at is the defect this is for.
    guest_dir=$(cd "$(dirname "$THUNK_RAISE_GUEST")" 2> /dev/null && pwd)
    guest_here=${guest_dir:-$(dirname "$THUNK_RAISE_GUEST")}/$(basename "$THUNK_RAISE_GUEST")
    for deleted in $cold_delete; do
      case "$guest_here" in
        "$PWD/$deleted"/*)
          echo "gate: FAILED: THUNK_RAISE_GUEST is $guest_here and this cold run deletes $PWD/$deleted, so the guest another job handed over would be deleted before the first row measured it" >&2
          exit 1
          ;;
      esac
    done
    echo "gate: cold run, the handed-over guest at $guest_here is outside every path this run deletes"
  fi
  rm -rf $cold_delete || setup_failed "delete the fetched inputs"
  rm -f target/editor-198.apk || setup_failed "delete the pinned apk"
  rm -f assets/fonts/Roboto.ttf assets/fonts/NotoSansArabic.ttf assets/fonts/NotoEmoji.ttf assets/fonts/RobotoMono.ttf || setup_failed "delete the fetched fonts"
  echo "gate: cold run, fetched inputs deleted"
  # The fonts are the one fetched input no row fetches: the UI tests fail without them and nothing in this
  # script downloads them. Since 763 the bytes are committed and `scripts/fetch-fonts.sh` verifies rather than
  # fetches, so the restore is a checkout from the commit that carries them and the pins are checked afterwards.
  # Calling the verify-only script alone was the defect: it failed, the four files stayed deleted for the rest of
  # the run, rows 2 to 5 failed behind it, and the worktree stayed dirty, so every nested gate a row runs refused
  # with exit 2 - `row-gate-log-shared.sh`'s red in the same run was that refusal and not the row's own subject
  # (docs/DECISIONS.md entry 823). Everything else on the list is fetched by the row that reads it.
  gate_setup "restore the fonts from the commit" git checkout -- assets/fonts
  gate_setup "check the restored fonts against their pins" bash scripts/fetch-fonts.sh
fi
step bash scripts/syntax-check.sh
step cargo fmt --all -- --check
step cargo clippy --all-targets -- -D warnings
step cargo clippy -p anyandroid-cli --features render --all-targets -- -D warnings
# The crate has to build for Windows here, not in CI first (docs/DECISIONS.md entry 100): entry 97 shipped a
# crate that did not compile for x86_64-pc-windows-msvc, and entry 98's row then called it green while only
# type-checking, so an ELF-only assembler directive got through. This row builds, which assembles. It refuses
# to skip itself when the target is missing, because that silence is what let the first one through.
step bash scripts/windows-build.sh
step cargo test --all
# `cargo test --all` builds an example target and does not run the tests inside it, so the guard row's tests for its own
# phase assertion would be compiled and never executed (docs/DECISIONS.md entry 587).
step bash scripts/row-winconf-test-bites.sh
step bash scripts/row-shim-path-conversion.sh
step bash scripts/row-winlocale-names.sh
step bash scripts/row-shim-crt-consistency.sh
step bash scripts/row-bounded-step.sh
step bash scripts/row-arm64-frontier.sh
step cargo test -p anyandroid-native --example guard
step cargo test -p anyandroid-ui --test font_probe -- --nocapture
step cargo test -p anyandroid-ui --test caret --test monospace -- --nocapture
# The boot DEX ships inside the binary. A stale one is a binary that does not carry the Java that was
# just changed, and that failure shows up as a behaviour difference, not as a build error.
step bash scripts/build-boot-dex.sh --check
step cargo build -p anyandroid-cli --features render
step bash scripts/java-lib-test.sh
# The headless keyed rows, which also carry the focus line into the log. This row needs the binary the
# step above builds: a binary without the render feature dies in onCreate at setContentView with "no
# window is attached", which reads like a wall in the repository and is a build configuration
# (docs/WORKING_RULES.md, "A build configuration is part of the measurement").
step bash scripts/editor-key-delivery.sh
# The ELF loader objects: build them and load them. They need a C compiler, and they exercise
# crates/native end to end (docs/DECISIONS.md entry 82, entry 85 for the object that calls out of
# itself, entry 87 for the object that names a dependency and imports versioned symbols, and entry 88 for
# the object that runs code of its own before anything calls into it). The fixture row prints the compiler and each object's size and sha256, so the object a block
# quotes is attributable to the compiler that built it (entry 84).
step_linux "builds its fixtures as ELF objects with the host cc" bash scripts/native-fixture.sh
# The guest object the TLS gate loads (docs/DECISIONS.md entry 112). It is built here because the gate
# runs on Windows and the object has to be an ELF64 x86_64 shared object; the artifact carries it to that
# job. The census over it is the coverage claim: an initial-exec access, the general-dynamic pair, the
# canary and the __tls_get_addr import, each named so a partial pass cannot read as a whole one.
step_linux "builds its fixtures as ELF objects with the host cc" bash scripts/tls-gate-guest.sh
# The TLS gate's own crate (docs/DECISIONS.md entry 113): the block arithmetic as tests, and the plan the
# loader will follow, printed from the object the row above just built. Both run on any host, which is the
# point: the arithmetic and the parse are checked where the bundle is cut, and only the %fs base needs Windows.
step cargo test --manifest-path spike/fsgate/Cargo.toml -- --nocapture
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run --manifest-path spike/fsgate/Cargo.toml -- --inspect target/native-fixture/libtlsgate.so
# The Windows half, compiled where the bundle is cut: `check` does not link, so no MSVC linker is needed. Without this row
# the first Windows run is where a type error in the loader would be found, and a red row for a reason that is not the gate
# is the thing this row set exists to prevent (docs/DECISIONS.md entry 113). It ensures the target itself rather than
# relying on the row that installs it at 78, because a chunk has to be runnable on its own (docs/DECISIONS.md entry 482).
step bash scripts/row-fsgate-windows-check.sh
# A1's acceptance rows (docs/DECISIONS.md entry 121): the object the plan asks for is built here and loaded by
# the probe beside it, so the four acceptance lines and the widening row are printed into this log rather than
# asserted somewhere the guard cannot read.
step_linux "builds its fixtures as ELF objects with the host cc" bash scripts/loader-fixture.sh
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-loader --example a1 -- target/loader-fixture/liba1fixture.so
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example probe -- target/native-fixture/libtlsfixture.so
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example undefined -- target/native-fixture/libundef.so
# The resolver's two answers to a name nothing provides (docs/DECISIONS.md entry 126): the object whose imports
# are global is refused five times, each time naming the name the host table left out, and the object whose
# imports are weak loads with its three slots at zero, one call through a zero slot in a child, and one of the
# three provided so the weak rule is shown to apply only when nothing defines the name.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example weak -- target/native-fixture/libweakstrong.so target/native-fixture/libweak.so
# The object with the shape a real one has: a DT_NEEDED dependency, the GNU hash table as its only
# symbol table, and versioned references, one of which the host first offers at the wrong version
# (docs/DECISIONS.md entry 87). It takes two paths because the dependency is loaded first.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example real -- target/native-fixture/libreal.so target/native-fixture/libdep.so
# The object's own start-up code and the protection around its GOT (docs/DECISIONS.md entry 88): the
# constructors and destructors in the order a loader runs them, the read-only page read back from the
# platform rather than asserted, and the flags the file sets, with one object built to set a flag the
# loader refuses. Two paths: the second object exists only to be refused.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example init -- target/native-fixture/libinit.so target/native-fixture/libinitnodelete.so
# The shim's first slice (docs/DECISIONS.md entry 89): the table, with its count; the object that imports
# a name outside the table refused by name; the same object loaded once that name is added; and every
# routine it imported checked from its own code. The calls are real calls because the fixture is built
# -fno-builtin, so this row fails if the shim forwards to anything that is not the host's own runtime.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example shim -- target/native-fixture/libshimfixture.so
# The widened table (docs/DECISIONS.md entry 90): one object that calls a name from each family the table
# gained, loaded twice - once with the table as it is, which has to refuse snprintf by name because it is
# variadic, and once with a formatter the probe supplies for that one call site, after which every value the
# object computes is checked.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example shimwide -- target/native-fixture/libshimwide.so
# Bionic's FILE and the stdio family on top of it (docs/DECISIONS.md entry 92): the layout printed field by
# field from offset_of! against the size the header declares, then an object that imports __sF and indexes
# it with its own copy of that layout, with every call it makes checked against a number the row prints.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example stdio -- target/native-fixture/libstdiofixture.so
# The platform stand-ins (docs/DECISIONS.md entry 93): the object that imports a platform name and never
# calls it loads, the object that calls one runs as a child process, and the row reads the child's exit
# status and the exact line the stand-in printed. Tolerance at load, refusal at call.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example platform -- target/native-fixture/libplatform.so target/native-fixture/libplatformcall.so
# What a refused call does to the process (docs/DECISIONS.md entry 105): the refusal in a child and a plain
# std::process::abort() in another child of the same binary, both statuses printed side by side. On this host the
# children die on a signal, so this row's lines here are what the unix side of that question looks like.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example refusal_status -- target/native-fixture/libplatformcall.so
# The C++ ABI's atexit list (docs/DECISIONS.md entry 95): the order the handlers run in, the dso scoping,
# the thread-local variant, and the loader's unload path. The expected orders come from the fixture's source.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example atexit -- target/native-fixture/libatexitfixture.so
# The pthread subset (docs/DECISIONS.md entry 96): Bionic's layouts printed, a mutex with a canary after it,
# a thread whose return value comes back through join, the once flag and a key's destructor at thread exit.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example pthread -- target/native-fixture/libpthreadfixture.so
# The variadic entries (docs/DECISIONS.md entry 97): the save area the stubs build, and four calls whose
# produced bytes are compared with literals the fixture wrote out.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example variadic -- target/native-fixture/libvariadicfixture.so
# Bionic's struct tm and the time calls that fill it (docs/DECISIONS.md entry 101): the layout printed field by
# field against the header's declaration, the host's sizeof(struct tm) from the same object beside it, and the
# fields the shim filled for the epoch and for a date that went out through timegm, read back out of the object's
# own memory at those offsets.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example time -- target/native-fixture/libtimefixture.so
# The honest measurement (docs/DECISIONS.md entry 89): one real x86_64 Android object, fetched at run
# time from a pinned URL, never committed, counted rather than loaded: its soname, what it needs, the
# symbol table it carries, its imports, how many the shim satisfies, the refusal, and the gap grouped by
# Bionic header. The row fails if the fetch fails: a measurement that quietly measured nothing is worse
# than a red row.
step_linux "builds its fixtures as ELF objects with the host cc" bash scripts/android-object.sh
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example android -- target/android-object/libmain.so crates/native/tests/fixture/bionic-headers.txt
# Which of the probe job's objects call a name that can end the process, and how each row observes it
# (docs/DECISIONS.md entry 102). The rows are read from the workflow, so a step added there is covered here
# without anyone remembering to add it, and an undeclared name fails this row. It runs after the row above
# because the chain row reads the pinned APK's own object, and a sweep that runs before the object is fetched
# skips that row with "could not be read" and passes on an object it never opened (docs/DECISIONS.md entry 136).
step_linux "builds its fixtures as ELF objects with the host cc" bash scripts/probe-refusals.sh
# The measured object's own start-up code (docs/DECISIONS.md entry 94): the load runs DT_INIT and
# DT_INIT_ARRAY, so this is the first time a real third-party object's code runs under the loader. The row
# runs it in a child with a hard timeout and reports what happened, including a hang.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example objectinit -- target/android-object/libmain.so target/native-fixture/libinit.so
# Which of the names nothing provides the app's own start-up code reaches (docs/DECISIONS.md entry 133): a probe
# row, not the loader's behaviour. Every name nothing provides is bound to a fatal trap in a host table built for
# this row alone, the object is loaded in a child, and the trap that ends the child names what it was bound to.
# The trap returns no value, so a name it reaches is a name the app really called.
step_linux "runs a Rust example against an ELF fixture built on Linux" cargo run -p anyandroid-native --example chain -- target/android-object/libmain.so
# The first value the measured object's own code returns to a caller (docs/DECISIONS.md entry 147): the object is
# loaded in a child, `GetVersionString` is called through its exported entry point, and the row fails unless the
# returned string occurs in the object and in neither dex, so Java cannot have produced it. It runs after the row
# that fetches the object and the two dexes, and next to the chain row it extends.
step_linux "runs a Rust example against an ELF fixture built on Linux, with the example's own stub table" cargo run -p anyandroid-native --example jni -- target/android-object/libmain.so target/android-object/classes.dex target/android-object/classes2.dex
# A2's census (docs/DECISIONS.md entries 124, 127 and 128): the surface the measured app's own x86_64 libraries
# need, read out of the pinned APK rather than recalled, and attributed to the object's version need, to a platform
# library's own export list, or to nothing, so every count in the entries is printed by a row in this log. The row
# fetches the eight version scripts first, at the tag pinned by sha256.
step_linux "reads a Linux ELF object with objdump and nm" bash scripts/bionic-census.sh
# The retry rule behind that row (docs/DECISIONS.md entry 130): a host that answers 503, resets or times out gets
# three attempts and a message about the host, while a 404, a 403 or bytes that are not the pinned ones fail on
# their first answer with a message about the pin. No network: the cases are made by a fake opener.
step_linux "reads /proc/<pid>/maps" python3 scripts/bionic-maps-retry-test.py
# The relocation census behind the TLS gate (docs/DECISIONS.md entry 110): the counter is proved on three
# control objects, one per TLS access model, and each has to land in the bucket its model predicts before the
# app is measured. Then every x86_64 library in the measured app, with the %fs: accesses a relocation count
# cannot see, because the stack guard reads %fs with no relocation at all.
# Rung B1 of the ARM64 execution layer, bundle B1a (docs/DECISIONS.md entry 164): the integer data-processing and
# branch groups, assembled once by clang and run twice, by the interpreter in crates/arm64 and by the oracle, at
# the same addresses, with every register and the condition flags compared case by case.
# Every committed ARM64 fixture matches its pinned digest (docs/DECISIONS.md entry 589): the fixtures are bytes in the
# tree now, so what says which bytes they are has to be a row.
step bash scripts/row-arm64-fixture-pins.sh
step bash scripts/row-arm64-b1a.sh
step bash scripts/row-arm64-guard.sh
step bash scripts/row-arm64-block.sh
# The reconciliation between the arms and the table: every arm that accepts a word has a `COVERED` row, every declared
# arm is exercised by the committed corpora, and no arm accepts anonymously. It is the row the guard removal depends on,
# and the one that would have caught the P0's cause - an arm with no row, accepting words nothing claims - before the P0
# (docs/DECISIONS.md entry 677).
step bash scripts/row-arm64-arm-row-reconciliation.sh
# The accepts table the census reads: every free field of every row, probed from the arms themselves, with both ways the
# table can be wrong shown red. It runs before the census so a table that disagrees with the arms reds before a number is
# counted from it (docs/DECISIONS.md entry 930).
step bash scripts/row-arm64-accept-probe.sh
# The object census, counted the way the arms decide rather than the way the masks admit: it skips with a printed line when
# the object is not on the host, so it is safe in the gate, and it is the row that produced the coverage numbers in entries
# 676 and 677 (docs/DECISIONS.md entry 676).
step bash scripts/row-arm64-object-coverage.sh
# The families behind the object's refused words, counted in that same pass and reconciled against its own coverage figure:
# 574,271 refused words in 23 families, and a word forced into a neighbouring family is caught (docs/DECISIONS.md entry 718).
# The families ranked by exact sum, named by what their words disassemble to, with the mask and predicate counts beside each
# (docs/DECISIONS.md entry 941): the worklist's own ranking carried a label no one had checked against a word.
step bash scripts/row-arm64-family-rank.sh
step bash scripts/row-arm64-object-families.sh
# A family figure is a sum over its encodings, and a sum is a count of words only when the encodings tile the family: this
# row asserts sum against union in one named unit and refuses a mask that lets two encodings take the same word, which is the
# defect behind both of this record's wrong family figures (docs/DECISIONS.md entry 932).
step bash scripts/row-arm64-family-partition.sh
# The rows that existed outside the gate until 677's audit found them: a row outside the gate is indistinguishable from a
# row that was deleted, and each of these passes on a host with no network because the fetch rows run a server they own and
# the guard-null pair reports its own skip (docs/DECISIONS.md entry 677).
step bash scripts/row-a1-granule.sh
step bash scripts/row-fetch-cache-path.sh
step bash scripts/row-fetch-loop.sh
step bash scripts/row-fs-writers.sh
step bash scripts/row-guard-null-repro.sh
step bash scripts/row-guard-null-repro-detector.sh
step bash scripts/row-shim-versions-numbers-mutations.sh
step bash scripts/row-arm64-form-census.sh
step bash scripts/row-arm64-translate-bench.sh
step bash scripts/row-arm64-body-call.sh
step bash scripts/row-arm64-sp-sweep.sh
step bash scripts/row-arm64-fixture-regen-check.sh
step bash scripts/row-arm64-fixture-bootstrap.sh
step bash scripts/row-arm64-refusal-census.sh
step bash scripts/row-arm64-stops.sh
step bash scripts/row-arm64-pair.sh
# The feature the emitted code needs from the host, refused by name before the first block is built
# (docs/DECISIONS.md entry 901). It sits beside the pair because it is the other half of the same question: the pair
# asks whether the code is right, this asks whether the host can run it at all.
step bash scripts/row-host-features.sh
step bash scripts/row-arm64-pair-histogram.sh
# What P0 actually executes, form by form, and what the reference does with the word the pair's trap named
# (docs/DECISIONS.md entry 694). The object histogram ranked bytes; this one ranks the instructions a run executes.
step bash scripts/row-arm64-p0-histogram.sh
# What a block run costs before it runs anything, split from what a guest instruction costs (docs/DECISIONS.md entry 697)
step bash scripts/row-arm64-block-micro.sh
# The two figures that were measured inside entry-figures.py rather than by a row (docs/DECISIONS.md entry 680): the crate
# test count and the object drift. Both print a line the figures block is read from, and both say by name when they cannot
# measure here, so a host without the census or without cargo reports the keys as uncompared instead of a red.
step bash scripts/row-crate-tests.sh
step bash scripts/row-arm64-object-drift.sh
# The worklist ordered by the object rather than by the refusal count (docs/DECISIONS.md entry 921): the ordering the
# record uses, printed from the object, the table and the refused list so it moves when any of the three moves.
step bash scripts/row-arm64-object-worklist.sh
# The landing sequence as a script rather than three commands typed at a prompt (docs/DECISIONS.md entry 922): it refuses
# a cut whose parent is not main's tip and reads the pushed sha back from the remote. It runs here against a scratch origin,
# which is a real remote for every purpose git has, so the delete, the push and the readback are proved without a network.
step bash scripts/row-land-cut.sh
# The fetch retries once for an environment and never for a changed pinned input, and this row proves both directions
# (docs/DECISIONS.md entry 715).
step bash scripts/row-arm64-object-retry.sh
step bash scripts/row-arm64-negcache.sh
step bash scripts/row-arm64-adrp-sections.sh
# Rung B2 of the same layer (docs/DECISIONS.md entry 167): the load and store exclusives with their monitor,
# the LSE read-modify-write family, compare-and-swap, the load-acquire and store-release pair, the barriers and
# the unaligned widths. Same fixture shape and same comparison, assembled for armv8.2-a because those
# instructions are not encodable for an older architecture.
step bash scripts/row-arm64-b2.sh
# The encoding space this layer refuses (docs/DECISIONS.md entry 168), measured on the B3 fixture object's
# disassembly rather than on a fixture written to match the decoder: every word in that census is run through
# the interpreter on its own, a SIMD&FP word that executes instead of being refused fails the row, and so does
# a general-register pair that stops executing.
step bash scripts/row-arm64-refusals.sh
step bash scripts/row-arm64-simd-offset-partition.sh
step bash scripts/row-arm64-scalar-fp-partition.sh
# Rung B4's first slice (docs/DECISIONS.md entry 169): scalar floating point in both widths, two sources at a
# time, over a table of values a host's own arithmetic gets wrong, compared bit for bit against the oracle.
step bash scripts/row-arm64-b4.sh
# Rung B4's second slice (docs/DECISIONS.md entry 170): the conversions, the compare and select, the square
# root, the round-to-integral family, and the four rounding modes read back out of FPCR.
step bash scripts/row-arm64-b4b.sh
# Rung B5's first slice (docs/DECISIONS.md entry 171): a 128-bit vector in and out of memory, a lane out with
# UMOV at every width, and a general register into a lane with MOV.
step bash scripts/row-arm64-b5a.sh
# Rung B5's second slice (docs/DECISIONS.md entry 172): the integer three-same families, and the vector pair
# load and store that entry 168's refusals row had been holding open.
step bash scripts/row-arm64-b5b.sh
# Rung B5's third slice (docs/DECISIONS.md entry 173): movi, mvni and dup, and the post- and pre-indexed pair
# modes that the second slice decoded but never exercised.
step bash scripts/row-arm64-b5c.sh
# The figures the newest entry quotes, regenerated from the log this run writes and compared with the block it carries. It
# sits after every row whose line it reads - the arm row, the census, the form census, the sweep, the pair, the crate tests,
# the drift row and b5c - because a log a row has not written to yet is a figure it cannot compare (docs/DECISIONS.md entry
# 930). Until this cut it was run by hand, which is the shape of the two hand-kept lists that have cost the record.
step bash scripts/row-entry-figures.sh
# Rung B5's fourth slice (docs/DECISIONS.md entry 175): the signed and unsigned compare and min/max families,
# and the shifts by immediate, moved out of the refusals row's negative list as their fixtures landed.
step bash scripts/row-arm64-b5d.sh
# Rung B5's fifth slice (docs/DECISIONS.md entry 176): the shifts by a register and the widening shifts.
step bash scripts/row-arm64-b5e.sh
# Rung B5's sixth slice (docs/DECISIONS.md entry 177): cmge, addp and addv, and the lane-extract mask that had
# been claiming three-same words.
step bash scripts/row-arm64-b5f.sh
# Rung B5's seventh slice (docs/DECISIONS.md entry 178): the compare aliases, the rounding right shifts, and
# neighbouring families added to the negative list so a mask widened over them shows up.
step bash scripts/row-arm64-b5g.sh
# Rung B5's eighth slice (docs/DECISIONS.md entry 179): the saturating and insert shifts, and the lane widths
# the earlier slices left untested.
step bash scripts/row-arm64-b5h.sh
# Rung B5's ninth slice (docs/DECISIONS.md entry 265): the saturating subtracts, and the 64-bit lane the
# saturating adds left out.
step bash scripts/row-arm64-b5i.sh
# Rung B5's tenth slice (docs/DECISIONS.md entry 266): the integer multiply family, MUL, MLA and MLS.
step bash scripts/row-arm64-b5j.sh
# Rung B5's eleventh slice (docs/DECISIONS.md entry 267): the byte, halfword and word reversals.
step bash scripts/row-arm64-b5k.sh
# Rung B6's first slice (docs/DECISIONS.md entry 180): the thread pointer, and two guest threads over one
# shared memory image. The stack, varargs and __tls_get_addr are not in this slice.
step bash scripts/row-arm64-b6a.sh
step bash scripts/row-arm64-b2contend.sh
# Rung B6's second slice (docs/DECISIONS.md entry 181): a compiled `__thread` program run as two threads over
# one shared image, which is the program the rung's acceptance line asks for.
step bash scripts/row-arm64-b6b.sh
# Rung B6's third slice (docs/DECISIONS.md entry 182): two compiled modules' global-dynamic TLS through a
# descriptor, with the resolver scoped to the harness. The classic __tls_get_addr pair is not covered.
step bash scripts/row-arm64-b6c.sh
# Rung B6's fifth slice (docs/DECISIONS.md entry 183): the classic TLSGD pair and __tls_get_addr, hand-written,
# with the resolver scoped to the harness and the expected results written out as arithmetic on the seed.
step bash scripts/row-arm64-b6e.sh
# Rung B6's sixth slice (docs/DECISIONS.md entry 184): a compiled variadic call, and the regression for the
# `cmp` that wrote the stack pointer instead of the flags alone.
step bash scripts/row-arm64-b6f.sh
# Rung B6's seventh slice (docs/DECISIONS.md entry 185): a call that crosses a thunk, answered by a call back
# into guest code, with the expected value written out as the seed plus 101.
step bash scripts/row-arm64-b6g.sh
step bash scripts/tls-census.sh
# Our own ELF reader on a real ARM64 library (docs/DECISIONS.md entry 186): parsing only, checked field by
# field against readelf, with the x86_64-only entry point still refusing the file by machine.
step bash scripts/row-elf-aarch64.sh
# Mapping and relocation application on a repo-owned AArch64 fixture (docs/DECISIONS.md entry 187): the fixture
# is written by fixtures/arm64/elf/make.py because this host has no AArch64 linker.
step bash scripts/row-elf-image.sh
# Executing a mapped AArch64 fixture at two bases (docs/DECISIONS.md entry 188), with a deferred import that is
# refused before it can be called and fails loudly if the refusal is overridden.
step bash scripts/row-elf-run.sh
# Rung B7's first slice (docs/DECISIONS.md entry 189): walking the frame chain and recovering each frame's
# return address and stack pointer, checked against addresses computed from the fixture's own symbols.
step bash scripts/row-arm64-b7a.sh
# The native dispatch path (docs/DECISIONS.md entry 270): a DEX-declared native method reached from Java,
# both call paths, and the two causes of UnsatisfiedLinkError kept apart.
step bash scripts/row-vm-native-dispatch.sh
# What a native sees on the other side of the crossing: a class this VM cannot name answered NULL with a
# NoClassDefFoundError pending, and a Java `catch` around a call the native raised inside (the frontier this row
# measures until the VM reads the pending exception after the call).
step bash scripts/row-jni-native-catch.sh
# The B1 probe: the interpreter counts the words it executes when asked, and prints no counts when it is not asked. It
# asserts the shape of the counts, not their values, and records the numbers on a tagged line (docs/DECISIONS.md entry 796).
step bash scripts/row-b1-words.sh
# An expression in a workflow `env:` block must be a context GitHub provides where it is written: a workflow-level `runner`
# refused both workflows before they made a job (docs/DECISIONS.md entry 796).
step python3 scripts/row-workflow-contexts.py
# Every artifact upload says what an absent file means, and the shim DLL is uploaded from the job that builds it: an upload
# in a job that cannot produce the file succeeded by uploading nothing, and the artifact a fault record needed never existed
# (docs/DECISIONS.md entry 803).
step python3 scripts/row-workflow-uploads.py
# A job that disappears from a workflow is a red here, and a deliberate one is named by the newest entry: a cut deleted
# the whole cold-windows job as collateral and both gates stayed green, because no row read the job set at all
# (docs/DECISIONS.md entry 850).
step python3 scripts/row-workflow-jobs.py
# Two defects in one night lived behind cfg(windows) where no row on this host could see them: the crate now compiles for
# the Windows target here, and VirtualQuery's single declaration is counted even where that target is missing
# (docs/DECISIONS.md entry 858).
step bash scripts/row-shim-windows-check.sh
# The Windows C compiler discovery is one script both the crate's build script and the DLL script call, and this row asks it
# the build's questions against a fabricated Visual Studio and SDK so a wrong one is caught here (docs/DECISIONS.md entry 864).
step bash scripts/row-windows-cc-discovery.sh
# The 24 C implementations forward the guest's convention through a Rust sysv64 function, and the two variadic names do
# not: the pairing is checked in both directions, because a C body under the guest's own name reads the host's registers
# and returns something plausible rather than trapping (docs/DECISIONS.md entry 859).
step python3 scripts/row-c-export-abi.py
# The export-call trace puts this tree's own code in front of every export, so its thunk has to forward every argument
# register and jump rather than call; the row runs the tests that prove it (docs/DECISIONS.md entry 861).
step bash scripts/row-export-call-trace.sh
step bash scripts/row-msys-bash.sh
step bash scripts/row-build-tools.sh
step bash scripts/row-windows-libs.sh
step bash scripts/row-fault-overflow-line.sh
# The frames a record names are offsets until something resolves them against the build that produced the record
# (docs/DECISIONS.md entry 881).
step bash scripts/row-fault-symbolize.sh
# Every chunk summary must have a marker above it naming a tree, and every marker must name the same tree: the markers were
# written outside the gate and one chunk's was destroyed by the truncation (docs/DECISIONS.md entry 799).
step python3 scripts/row-gate-markers.py
# A log whose chunks are out of order or overlapping is not a pass, and the bundle refuses it long after the gate would have
# (docs/DECISIONS.md entry 805).
step python3 scripts/row-gate-log-order.py
# The record rows live in scripts/record-gate.sh and nowhere else, and every record row in this tree is run there: a split
# that is not checked drifts back the moment a row is added to the wrong file (docs/DECISIONS.md entry 806).
step python3 scripts/row-record-gate-split.py
# A Python row that shells out to a bare `bash` gets the WSL launcher on the Windows runner, so the interpreter is
# resolved in one place and this row reads the tree for the shape (docs/DECISIONS.md entry 812).
step python3 scripts/row-bare-bash.py
# B3 groundwork (docs/DECISIONS.md entry 190): unwinding a frame with no frame pointer out of the assembler's own
# .eh_frame, with the recovered addresses checked against the fixture's symbols.
step bash scripts/row-arm64-b3cfi.sh
# B3 groundwork (docs/DECISIONS.md entry 203): a compiled fixture whose three nested frames survive compilation,
# checked in the object that is built, with the same source without noinline refused by the same check.
step bash scripts/row-arm64-b3frames.sh
# The rows this script runs and the rows the fixture job runs have to be the same rows in the same order: a row
# that runs only here prints its lines into a log the guard never reads, so a block quoted from it fails in CI
# while this gate is green, which is what happened at c890ef1 (docs/DECISIONS.md entry 106).
# A1's relocation half, first slice: what kinds the objects carry and whether the loader takes every one (entry 316).
step bash scripts/row-a1-relocations.sh
# Where a PLT slot whose symbol nothing provides fails: at load or at the first call (entry 320).
step bash scripts/row-a1-pltslot.sh
step bash scripts/row-a1-relocs.sh
step bash scripts/row-a1-relocate.sh
step bash scripts/row-a2-resolve-real.sh
step bash scripts/row-windows-target-check.sh
step bash scripts/row-extern-declarations.sh
step bash scripts/row-a5-data-symbols.sh
step bash scripts/row-pipe-closure.sh
step bash scripts/row-shim-assets.sh
step bash scripts/row-shim-census-agreement.sh
step bash scripts/row-shim-window.sh
step bash scripts/row-shim-looper.sh
step bash scripts/row-shim-zstd-trace.sh
step bash scripts/row-jni-table.sh
step bash scripts/row-jni-frames.sh
step bash scripts/row-jni-exceptions.sh
step bash scripts/row-jni-pending.sh
step bash scripts/row-jni-javavm.sh
step bash scripts/row-jni-attach.sh
step bash scripts/row-jni-objects.sh
step_linux "runs the guest object against this environment and compares the frontier" bash scripts/row-jni-guest-frontier.sh
step_linux "builds a guest of our own and drives its call back into Java, including both refusal paths" bash scripts/row-jni-guest-fixture.sh
step_linux "measures what a guest that unwinds sees at the boundary, and names what stands in the way" bash scripts/row-thunk-unwind.sh
step_linux "compares the load bias a guest's dl_iterate_phdr callback reads with the one this loader recorded" bash scripts/row-thunk-phdr.sh
step_linux "checks that the unwind row reports its own verdict truthfully, on both paths" bash scripts/row-thunk-unwind-selftest.sh
step bash scripts/row-shim-gl-traps.sh
step bash scripts/row-windows-pe-reader.sh
step bash scripts/row-shim-windows-census.sh
step bash scripts/row-windows-guest.sh
step bash scripts/row-thunk-transition.sh
step bash scripts/row-thunk-reverse.sh
step_linux "walks the stack across the thunk with _Unwind_Backtrace from the host side" bash scripts/row-thunk-cfi.sh
# The row is re-run as MINGW64_NT to prove its skip path works, and its output is labelled rather than cat'ed plain: the
# skip counter reads any line of the form "<row name>: skipped, <reason>" from a row's own output, so an unlabelled copy of
# a row's skip line counted this test as a third skipped row and the Windows summary said "3 skipped" where two rows
# skipped (docs/DECISIONS.md entry 528). The prefix makes the line visibly the test's output, and the counter no longer
# sees a row declaring anything.
step bash -c 'ANYANDROID_PLATFORM=MINGW64_NT bash scripts/row-thunk-cfi.sh > target/thunk-cfi-skip.log 2>&1; sed "s/^/[skip-path test] /" target/thunk-cfi-skip.log; grep -q "this row needs Linux" target/thunk-cfi-skip.log'
# A Windows build of the probes with warnings as errors: `cargo check` exits 0 with a dead-code warning, which is how the
# unix-only helper made the Windows tip red (docs/DECISIONS.md entry 436).
step bash scripts/row-windows-clippy.sh
# The helper that installs the Windows target says only what it measured, and a rustup that exits 0 without installing is
# refused (docs/DECISIONS.md entry 483).
step bash scripts/row-windows-target-ensure.sh
step_linux "raises through libgcc's unwinder and catches in a C++ frame compiled with exceptions" bash scripts/row-thunk-throw.sh
# The row A4 owes: the guest's own unwinder crossing a thunk whose frame only our FDE describes, with the three facts
# printed and the control that withholds the registration. Red on Windows until the Linux job's guest is handed to
# that job as an artifact (docs/DECISIONS.md entry 460).
step bash scripts/row-thunk-raise.sh
# The guest's own walker across the thunk, on both hosts, with the frames on both sides named by the guest and a control
# that withholds the thunk's FDE and reads the frames that go missing (docs/DECISIONS.md entry 480).
step bash scripts/row-thunk-backtrace.sh
# The frame that row registers, decoded by an independent reader: the CIE and FDE bytes assembled into a real .eh_frame and
# read by readelf, with every instruction and every register number checked, and a mutation that puts the CIE pointer back
# to the zero this tree used to write (docs/DECISIONS.md entry 468).
step bash scripts/row-thunk-fde.sh
# Every symbol the fixture guest imports, and whether this tree answers it on every host or declares it with a reason: the
# check that would have caught the versioned import the Windows row was red on (docs/DECISIONS.md entry 470).
step bash scripts/row-guest-imports.sh
# The guest the Windows job measures, built here and described by its sha256, and the hand-off taken on the other side:
# the same two scripts the workflow runs, so the transfer path is exercised where it can be run and not only on the
# Windows job (docs/DECISIONS.md entry 461).
step_linux "builds the guest the Windows job measures and records its sha256" bash scripts/thunk-guest-artifact.sh
step_linux "takes the handed-over guest and prints the sha256 recorded for it" bash scripts/thunk-guest-receive.sh
step bash scripts/row-windows-pdata.sh
step bash scripts/row-pdata-evidence.sh
step python3 scripts/row-parity.py
# The quoted blocks of entries 105, 107, 110, 111, 112 and 113, against the log this run produced. A block that is not in
# the log fails here with its line number, rather than being read as verbatim and being short, and the step's name
# carries the same list so the two cannot drift apart in silence.
# The shim's own three rows (docs/NATIVE_SHIM_PLAN.md, section 7): the trap is under test, the pthread objects are
# four bytes and ours, and the stream a guest writes to is the object this shim exports.
step bash scripts/row-shim-trap.sh
step bash scripts/row-shim-pthread.sh
step bash scripts/row-shim-stdio.sh
step bash scripts/row-shim-stdio-threads.sh
step bash scripts/row-shim-linked.sh
step bash scripts/row-shim-nm-status.sh
step bash scripts/row-shim-report-sum.sh
step bash scripts/row-shim-fortify.sh
step bash scripts/row-a5-sha256.sh
step bash scripts/row-workflow-yaml.sh
# Does the plan's own prose agree with its closure sentences about every stage? One file said two things about A5 on
# 2026-12-22, and a set of closure sentences called two open stages closed (docs/DECISIONS.md entry 714).
step python3 scripts/row-plan-closure.py
# The row that compares the newest entry's statements about the pass with the pass: a commit must be an ancestor, a tree
# line must be the recipe's value, a quoted merge line must be the log's (docs/DECISIONS.md entry 793).
step bash scripts/row-tracked-writes.sh
# Three rows in one cut were green on the host that carried what they read and red on the host that did not, so this row
# hides every optional dependency and runs them all in the mode CI runs in (docs/DECISIONS.md entry 678).
step bash scripts/row-degraded-mode.sh
step bash scripts/row-python-encoding.sh
# Is each command the gate passes arguments to the program it means? `timeout` resolves to a different program on Windows,
# and a gate that believes it has a watchdog and has none reports a hang as a job that never ends (docs/DECISIONS.md
# entry 679).
step bash scripts/row-shell-identity.sh
step bash scripts/row-gate-row-budget.sh
step bash scripts/row-gate-schedule.sh
step bash scripts/row-unsafe-safety-docs.sh
step bash scripts/row-gate-skip-count.sh
step bash scripts/row-gate-fault-per-row.sh
# The chunked instrument itself (docs/DECISIONS.md entry 466): the row-range selector runs its rows and only its rows, the
# chunk summary names the range, and the merge adds chunks up and refuses a gap, a failure or a log it cannot read - each
# check proved able to fail by a mutation of the thing it checks.
step bash scripts/row-gate-chunks.sh
# The Linux gate has to run in CI on the pushed sha, in chunks, merged, so the Linux half of an entry's claim is produced by
# a run rather than by a shell (docs/DECISIONS.md entry 482).
step bash scripts/row-ci-gate-linux.sh
step bash scripts/row-a5-forwarded.sh
# A5 step 1: the pinned Luanti APK and every x86_64 object inside it, named by sha256 (docs/DECISIONS.md entry 483).
step bash scripts/row-a5-luanti-inputs.sh
# The spike's input table agrees with the APK it describes: the x86_64 digests were filed under arm64-v8a paths
# (docs/DECISIONS.md entry 484).
step bash scripts/row-a5-input-table.sh
# A5 step 2: the census is re-derived from the pinned objects and the document's numbers have to be the ones they give
# (docs/DECISIONS.md entry 484).
step bash scripts/row-a5-census.sh
# A5 step 3: the real libluanti.so loads against the shim built for its census and every one of its names resolves to a
# non-zero address (docs/DECISIONS.md entry 488).
step bash scripts/row-a5-luanti-load.sh
step bash scripts/row-p0-ceiling.sh
# A5 step 4: the pinned object's own SHA-1 over fixed inputs, against an oracle computed in the row (docs/DECISIONS.md
# entry 490).
step bash scripts/row-a5-luanti-sha1.sh
# A5 step 5: a value that is the app's own, the object's SHA-1 over its own .text, against an oracle read out of the APK
# (docs/DECISIONS.md entry 491).
step bash scripts/row-a5-luanti-own-bytes.sh
# The same value through this tree's own loader, on whatever host the gate runs on (docs/DECISIONS.md entry 493).
step bash scripts/row-luanti-value-host.sh
# The object's TLS surface, asserted against the pin rather than printed (docs/DECISIONS.md entry 579): it is the number
# the next stage's shape rests on, and a number nothing re-runs rots.
step bash scripts/row-tls-surface.sh
# The Skia archive is retried, and a source build that cannot work is refused rather than attempted (entry 493).
step bash scripts/row-skia-binaries.sh
# A guest's own dependency image is loaded and in the resolution scope (docs/DECISIONS.md entry 494).
step bash scripts/row-loader-dependencies.sh
# The chain probe's narrowed runs, on a fixture where the search actually narrows: the measured object completes its load in
# the first run here, so this is the only place the narrowed path executes (docs/DECISIONS.md entry 721).
step bash scripts/row-chain-narrowing.sh
# The arrays a real object's constructors are called from, read after the relocations that fill their slots: the fixture's
# start-up slot is zero in the file, so the old order loses it and the row proves the ordering rather than the count
# (docs/DECISIONS.md entry 719).
step bash scripts/row-loader-init-order.sh
# The guest's thread block, established by the loader before an object's start-up code runs: on this host it proves the call
# site and the withholding hook, and on Windows it proves the block (docs/DECISIONS.md entry 722).
step bash scripts/row-loader-guest-tcb.sh
# The shim's shared object and the shim's Rust table answer the same census names (docs/DECISIONS.md entry 495).
step bash scripts/row-shim-table-agreement.sh
# A chunked gate hands every chunk the same log (docs/DECISIONS.md entry 495).
step bash scripts/row-gate-log-shared.sh
# The host-forwarded names in the table are the build's, not a list someone edits (docs/DECISIONS.md entry 496).
step bash scripts/row-shim-forwards-generated.sh
# The table's trap column is the build's, generated (docs/DECISIONS.md entry 497).
step bash scripts/row-shim-traps-generated.sh
# A name this slice implements is never answered by a lower rung (docs/DECISIONS.md entry 497).
step bash scripts/row-shim-table-precedence.sh
# A row that reads the gate's log takes the path the gate wrote (docs/DECISIONS.md entry 499).
step bash scripts/row-gate-log-readers.sh
# A chunk set has to end at the row count, and a chunk summary prints the last row it ran (docs/DECISIONS.md entry 485).
step bash scripts/row-gate-merge-end.sh
step bash scripts/row-guest-surface.sh
step_linux "checks entry blocks against a log the Linux rows produced" bash scripts/entry-blocks-a5.sh "$GATE_LOG" --kind record --entry 287 --entry 288 --entry 289 --entry 290 --entry 291 --entry 292 --entry 294 --entry 296 --entry 298 --entry 299 --entry 300
# Entries 282, 283 and 285 quote rows that run here and in the probe-guard job, not in the fixture job: their fences
# are tagged for that log and checked by it (docs/DECISIONS.md entry 311).
step_linux "checks the probe-guard rows' blocks against a log the Linux rows produced" python3 scripts/entry-blocks.py docs/DECISIONS.md "$GATE_LOG" --kind probe-guard --entry 282 --entry 283 --entry 285
# The block guard's declared exceptions, on a three-entry tree and mutated once per rule the guard states: the two lines
# entries 102 and 103 quote were renamed and recounted by entry 473, and a log line is not a permanent interface
# (docs/DECISIONS.md entry 474). The row below reads scripts/entry-block-exceptions.txt by default.
step bash scripts/row-block-exceptions.sh
# The record quotes of entries 93, 94, 95, 96, 97 and 136, against the file's own history. A quote of the record at a
# commit whose log has expired cannot be checked against a log, and a fence nothing checks is a fence that drifts
# (docs/DECISIONS.md entry 140). This tree is not a repository, so the row prints how many it did not check and why;
# CI has the repository and fails there instead, including on a sha that does not resolve.
step python3 scripts/entry-blocks.py docs/DECISIONS.md "$GATE_LOG" --kind record --entry 93 --entry 94 --entry 95 --entry 96 --entry 97 --entry 136 --entry 140 --entry 274 --entry 276 --entry 279 --entry 280 --entry 281 --entry 282 --entry 284 --entry 286 --entry 287 --entry 288 --entry 289 --entry 290 --entry 291 --entry 292 --entry 294 --entry 296 --entry 298 --entry 299 --entry 300 --entry 265 --entry 266 --entry 267 --entry 279 --entry 280 --entry 399 --entry 400 --entry 404 --entry 497
# Every entry that carries a fence has to be named by a guard list of that kind. The guard reads only the entries it
# is handed, so an entry in no list is checked by nothing and the run prints green anyway: entries 93 to 106 and 136
# carried 47 blocks between them and 25 of those no longer reproduced (docs/DECISIONS.md entry 140).
# A printed line written inline in a paragraph, where the block guard cannot read it, and the counts of the shapes
# this row does not fail on, so the gap between the rule and the row stays visible (docs/DECISIONS.md entry 140).
step python3 scripts/inline-quote-lint.py docs/DECISIONS.md "$GATE_LOG" --strict
# Every script that reads a fetched input fetches and verifies it itself, so a row cannot pass because of the order the
# gate happens to run in (docs/DECISIONS.md entry 307).
step bash scripts/row-fetch-inputs.sh
# The shim's four numbers are printed by a row, so an entry that quotes them has a log line behind it (entry 485).
step bash scripts/row-shim-versions-numbers.sh
# Every CI job that runs a row sets GATE_LOG for it (entry 485).
step bash scripts/row-ci-job-logs.sh
# The arm64 rows' oracle install fails out loud instead of dying silently (docs/DECISIONS.md entry 487).
step bash scripts/row-arm64-oracle-failure.sh
# Where the control stops, so a host that cannot run the whole process says which region the fault is in (entry 743).
step bash scripts/row-p0-control-stops.sh
# The crash rows' own records, resolved to functions: this runs after the last row that writes one, because a row that reads
# four records has to run after the fourth (docs/DECISIONS.md entry 882).
step bash scripts/row-fault-symbolize-records.sh
# The map a build writes and the map a reader opens are one name, compared by running both sides and printing both (entry
# 846). It runs beside the control row because that row is where the instrument's own case lives.
step bash scripts/row-map-name-agreement.sh
# The placement's order - `.exe` before the bare name - is only tested by the case where both names exist, and a self-test
# that passed under either order would leave it untested (entry 846).
step bash scripts/row-map-order-case.sh
# The protection a page carries and the protection the image's own headers ask for, printed side by side for one address
# (entry 847).
step bash scripts/row-section-protection.sh
# Where a mutex pointer came from: the shim's trace, compared against the process's own map (entry 848).
step bash scripts/row-mutex-trace.sh
# The relocation reader: which slots wrote a value into an executable range, and which wrote the destination (entry 850).
step bash scripts/row-reloc-slots.sh
# The names the shim aliases, asked of the Windows CRT in both forms, and checked as exports of the built DLL (entry 744).
step bash scripts/row-shim-host-names.sh
# No row may discard a build's reason: the shapes that cost a Windows run are refused (entry 745).
step bash scripts/row-build-output-capture.sh
# Two callees that differ in whether they use the red zone, called through the loader (entry 746).
step bash scripts/row-redzone-call.sh
step bash scripts/row-shim-publish.sh
step bash scripts/row-shim-diagnostic-prints.sh
step bash scripts/row-fixture-provenance-split.sh
# A guest rounding mode must not leak into the host: MXCSR is read back rather than assumed (entry 900).
step bash scripts/row-fpcr-mxcsr.sh
if [ "$count_only" = 1 ]; then
  echo "gate: $rows rows"
  exit 0
fi
gate_summary
