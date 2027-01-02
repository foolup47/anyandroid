#!/bin/bash
# Where the control stops, so a host that segfaults says which region the fault is in (docs/DECISIONS.md entry 743).
#
# The Windows control is one process that registers three modules, loads the object, resolves a symbol and then calls it,
# and a segfault in that process says nothing about which of those it was. `ANYANDROID_CONTROL_STOP` makes the same binary
# stop after the modules are registered (`modules`) or after the load and the symbol (`loaded`) and exit 0, so one run on
# that host narrows the fault to a region instead of leaving it a guess.
#
# What this row asserts, and it runs wherever the gate runs: each stop prints its own marker, exits 0, and does not print a
# line that only the later region can print; and a value that is neither stop does not stop anything, which is what says
# the two markers are the two stops rather than a message printed on every run.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "p0 control stops: FAILED: $1" >&2; failures=$((failures + 1)); }

cargo build -q -p anyandroid-native --example p0_control || {
  echo "p0 control stops: FAILED: the control example did not build, and cargo's own words are above" >&2
  exit 1
}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The object and the shim are the ones this host actually loads, built here rather than taken from whatever an earlier row
# left in target: the crate declares `staticlib` and `rlib`, so `cargo build` produces no .so at all, and a row that loaded
# one from target/ passed only because another row had already made it (docs/DECISIONS.md entry 743).
#
# A build's output is never discarded. The first version of this row sent both builds to /dev/null, so when build-shim.sh
# produced nothing on MINGW64 the log said only that the file was not there - the reason was thrown away and it cost a
# Windows run (docs/DECISIONS.md entry 745).
platform=$(uname -s 2>/dev/null || echo unknown)
shim=""
if [ "$platform" = "Linux" ]; then
  object=$work/libanyandroid_shim.so
  if ! bash scripts/build-shim.sh "$object" > "$work/build.txt" 2>&1; then
    echo "p0 control stops: skipped unexpectedly: scripts/build-shim.sh did not build the shim on this host, so no stop can be measured here, and on a host that can build it that is a failure rather than a skip. Its own words:"
    sed 's/^/p0 control stops:   /' "$work/build.txt"
    exit 0
  fi
elif [ "${platform%%_NT-*}" = "MINGW64" ] || [ "${platform%%_NT-*}" = "MSYS" ]; then
  # A prefix, not an equality: the runner reports `MINGW64_NT-10.0-26100`, so an exact test against `MINGW64_NT-10.0` never
  # matched and this row has never taken its Windows branch on any host it has run on - it left 745's failing list by
  # skipping, which is why that gate went from five failures to four (docs/DECISIONS.md entry 748).
  # Windows loads the DLL, not the ELF .so: build-shim.sh makes a Linux object and nothing on MINGW64, which is exactly what
  # the failed run reported (docs/DECISIONS.md entry 745).
  # Both streams into one capture, and the path taken from the last line only on success: build-shim-dll.sh reports its two
  # terminal failures on stdout ("the build itself failed (exit N)", "no anyandroid_shim*.dll was produced"), so a capture
  # that kept only stderr printed "Its own words:" and then nothing (docs/DECISIONS.md entry 745).
  dll_capture=$(bash scripts/build-shim-dll.sh 2>&1) || dll_rc=$?
  dll_rc=${dll_rc:-0}
  if [ "$dll_rc" -ne 0 ]; then
    echo "p0 control stops: skipped unexpectedly: scripts/build-shim-dll.sh did not build the DLL on this host (exit $dll_rc), so no stop can be measured here, and on a host that can build it that is a failure rather than a skip. Its own words:"
    printf '%s\n' "$dll_capture" | sed 's/^/p0 control stops:   /'
    exit 0
  fi
  shim=$(printf '%s\n' "$dll_capture" | tail -1)
  if [ ! -f "$shim" ]; then
    echo "p0 control stops: skipped unexpectedly: the DLL build exited 0 and named $shim, which is not a file, so no stop can be measured here. Its own words:"
    printf '%s\n' "$dll_capture" | sed 's/^/p0 control stops:   /'
    exit 0
  fi
  apk=${A5_CACHE:-$HOME/.cache/a5}/net.minetest.minetest_5180001.apk
  [ -f "$apk" ] || { echo "p0 control stops: skipped: the pinned APK is not at $apk, so the object the control loads is not here"; exit 0; }
  # Every object taken out of the APK is hashed and the hash is printed, and the C++ runtime is pinned: an analysis of a
  # fault inside `libc++_shared.so + 0xfbe00` is an analysis of one file, and a row that loads an object and does not say
  # which one leaves the next reader unable to tell whether the layout, the FDE reading and the mid-instruction conclusion
  # are about the file that ran (docs/DECISIONS.md entry 807).
  python3 - "$apk" "$work" <<'PYAPK'
import hashlib, sys, zipfile
apk, work = sys.argv[1], sys.argv[2]
PINNED = "39faf2d59346e65a18980f207794fab2f1faff8a8de3f087b8319a181fa16fbd"
with zipfile.ZipFile(apk) as z:
    for member, out in (
        ("lib/x86_64/libluanti.so", "libluanti-x86_64.so"),
        ("lib/x86_64/libc++_shared.so", "libc++_shared.so"),
    ):
        data = z.read(member)
        digest = hashlib.sha256(data).hexdigest()
        open(work + "/" + out, "wb").write(data)
        print("p0 control stops: %s out of the pinned APK is sha256 %s" % (out, digest))
        if out == "libc++_shared.so" and digest != PINNED:
            sys.exit(
                "p0 control stops: FAILED: the C++ runtime in the pinned APK is %s and this row's fault analysis is about %s, "
                "so the object this row loads is not the object that was read" % (digest, PINNED)
            )
print("p0 control stops: the x86_64 object is out of the pinned APK")
PYAPK
  object=$work/libluanti-x86_64.so
  . "$(dirname "$0")/find-zlib.sh"
  zlib=${ANYANDROID_ZLIB:-}
  if [ -z "$zlib" ] && find_zlib "p0 control stops"; then zlib=$ZLIB; fi
  echo "p0 control stops: host $platform, the control loads $object with shim $shim and zlib ${zlib:-none}"
else
  echo "p0 control stops: skipped: this host is $platform, and neither the ELF .so nor the Windows DLL is built here, so no stop can be measured"
  exit 0
fi
# Exported only when there is something to export: an empty ANYANDROID_SHIM is a path, and the control reads it as one and
# fails to load "" (docs/DECISIONS.md entry 745).
[ -n "${shim:-}" ] && export ANYANDROID_SHIM="$shim"
[ -n "${zlib:-}" ] && export ANYANDROID_ZLIB="$zlib"
if [ -n "${shim:-}" ]; then
  symbol=mbedtls_des3_crypt_ecb
else
  # Read to the end of nm's output rather than exiting early: `awk ... exit` closes the pipe and nm takes SIGPIPE, which is
  # the 141 that reds a row on a race rather than on a fact (docs/DECISIONS.md entries 742 and 743).
  symbol=$(nm -D --defined-only "$object" | awk '$2 == "T" && !taken { print $3; taken = 1 }')
  [ -n "$symbol" ] || { echo "p0 control stops: FAILED: $object exports no text symbol to resolve" >&2; exit 1; }
fi
control=target/debug/examples/p0_control
[ -x "$control" ] || { echo "p0 control stops: FAILED: $control is not executable after the build" >&2; exit 1; }

# 1. How far the load got, run FIRST of the three stops. The Windows reading put the death between "after the modules" and
#    "after the load and the symbol", which is three stages of work with no line between them (docs/DECISIONS.md entries 748
#    and 750), and the step that reports where a load died cannot sit behind a step that dies first: under `set -e` an
#    assignment from a control that segfaults ends the row, so this run is above both stops and carries its own `|| rc=$?`.
#
#    Each line carries the module it belongs to. One object load loads its dependencies through the same function, so the
#    Windows run printed ten stages for one object and the last one belonged to a dependency rather than to the object
#    (docs/DECISIONS.md entries 750 and 753). With the module on the line the row can say which load stopped where instead of
#    inferring it from the order of the code.
trace_rc=0
# The relocation trace is turned on here, where the load is, and captured rather than left to interleave: an instrument
# nothing sets ships dead, and 761's did exactly that - the variable was read in the loader and set nowhere, so the Windows
# run would have printed the same 4-of-6 with no relocation line anywhere (docs/DECISIONS.md entry 762).
trace=$(ANYANDROID_LOAD_TRACE=1 ANYANDROID_TRACE_RELOC=1 ANYANDROID_FAULT_LOG="$work/fault.log" ANYANDROID_TRACE_CALLS=1 ANYANDROID_TRACE_CALL_ARGS=1 ANYANDROID_CONTROL_STOP=loaded "$control" "$object" "$symbol" 1 2>&1) || trace_rc=$?
# DIAGNOSTIC, never merged (branch diag/calltrace-pe): print what each instrument said, including when it said nothing, so
# silence is a statement about the instrument rather than an absence a reader has to interpret.
call_trace_lines=$(printf '%s\n' "$trace" | grep '^call trace: ' || true)
if [ -n "$call_trace_lines" ]; then
  echo "p0 control stops: the export-call trace printed $(printf '%s\n' "$call_trace_lines" | grep -c .) line(s), and they are:"
  printf '%s\n' "$call_trace_lines" | sed 's/^/p0 control stops:   /'
else
  echo "p0 control stops: the export-call trace printed no line at all on this run"
fi
call_args_lines=$(printf '%s\n' "$trace" | grep '^call args: ' || true)
if [ -n "$call_args_lines" ]; then
  echo "p0 control stops: the argument trace printed $(printf '%s\n' "$call_args_lines" | grep -c .) line(s), and they are:"
  printf '%s\n' "$call_args_lines" | sed 's/^/p0 control stops:   /'
else
  echo "p0 control stops: the argument trace printed no line at all on this run, so either its switch did not reach the shim or the guest made no call before it died"
fi
echo "p0 control stops: the load ran with trace_rc=$trace_rc and printed $(printf '%s\n' "$trace" | grep -c . || true) line(s); the last 30 of them are:"
printf '%s\n' "$trace" | tail -30 | sed 's/^/p0 control stops:   /'
relocs=$(printf '%s\n' "$trace" | grep '^loader reloc: ' || true)
reloc_count=$(printf '%s\n' "$relocs" | grep -c '^loader reloc: #' || true)
# The relro instrument rides the same variable, and it is counted separately so that a load which relocates everything and
# then dies in apply_relro carries the numbers of the range it was protecting (docs/DECISIONS.md entry 764).
relro_lines=$(printf '%s\n' "$trace" | grep '^loader relro: ' || true)
relro_count=$(printf '%s\n' "$relro_lines" | grep -c . || true)
# The startup-array instrument rides the same variable again, and it is counted here for the same reason: it is the call the
# load after 764 died in, so a run that says nothing about it says nothing about the death (docs/DECISIONS.md entry 765).
array_lines=$(printf '%s\n' "$trace" | grep '^loader arrays: ' || true)
array_count=$(printf '%s\n' "$array_lines" | grep -c . || true)
# The initialiser instrument is the newest one, and on a dead load its last line is the constructor that died, so it is counted
# and printed like the others (docs/DECISIONS.md entry 767).
init_lines=$(printf '%s\n' "$trace" | grep '^loader init: ' || true)
init_count=$(printf '%s\n' "$init_lines" | grep -c . || true)
# The canary report is printed for every module on the load path and is not behind a variable, so this row counts it too: a
# load that prints no such line is a load whose patch report never reached the reader (docs/DECISIONS.md entry 771).
canary_lines=$(printf '%s\n' "$trace" | grep '^loader canary: ' || true)
canary_count=$(printf '%s\n' "$canary_lines" | grep -c . || true)
# The fault table is filled on every host and printed on every load, so this row measures the part of the fault handler that can
# be measured here; the handler itself is Windows-only and its line is checked by a unit test instead (docs/DECISIONS.md 772).
fault_lines=$(printf '%s\n' "$trace" | grep '^loader fault: ' || true)
fault_count=$(printf '%s\n' "$fault_lines" | grep -c . || true)
stages=$(printf '%s\n' "$trace" | grep -c '^p0 load stage: ' || true)
# The fault handler writes to the file this row names and nowhere else, so this row is the one that has to set it and print
# what came out: a handler whose file nobody names is a handler that prints nothing, and the next Windows run would learn
# nothing from it (docs/DECISIONS.md entry 772).
if [ -f "$work/fault.log" ]; then
  fault_file_lines=$(grep -c . "$work/fault.log" || true)
  echo "p0 control stops: the fault handler wrote $fault_file_lines line(s) to its own file, and they are:"
  sed 's/^/p0 control stops:   /' "$work/fault.log"
  # The fault line names a module and an offset. Turning that offset into a function needs the symbol map the Windows link
  # writes beside the DLL, and this row reads it rather than the loader resolving names: a row cannot break a load, and the
  # answer then appears in the row's own output on the first Windows run after this lands. A missing map, or an offset
  # outside every function, is said by name rather than printed as an offset nobody can resolve (docs/DECISIONS.md entry 780).
  fault_offset=$(sed -n 's/.*which is [^ ]*\.dll + 0x\([0-9a-f]*\).*/\1/p' "$work/fault.log" | head -1)
  fault_module=$(sed -n 's/.*which is \([^ ]*\.dll\) + 0x[0-9a-f]*.*/\1/p' "$work/fault.log" | head -1)
  if [ -n "$fault_offset" ]; then
    # The fault line names the module by the path the loader used, so the map the link wrote beside it is that path with `.map`
    # appended. The first version searched for it with `find ... -name "${fault_module}.map"`, and `-name` matches the last path
    # component only, so a pattern carrying separators matches nothing on any host - the Windows refusal named
    # `D:\...\target\shim\anyandroid_shim.dll.map` as missing while the publish had put the file exactly there
    # (docs/DECISIONS.md entry 783). The path is tested directly, so nothing stands between the row and the file it wants.
    shim_map="${fault_module}.map"
    if [ -f "$shim_map" ]; then
      # Found is not the same as useful: a map that does not cover this offset is the same trap one step later, so the file has
      # to have bytes and the lookup has to place the offset inside a function rather than refuse it.
      map_lookup=$(python3 scripts/shim-map-lookup.py "$shim_map" "$fault_offset" 2>&1) || map_lookup="the lookup exited non-zero and said: $map_lookup"
      case "$map_lookup" in
        *"past the last function"*|*"below the first function"*|*"not a file"*|*"exited non-zero"*)
          echo "p0 control stops: the map beside ${fault_module} was found at $shim_map ($(wc -c < "$shim_map" | tr -d ' ') bytes) and does not cover 0x${fault_offset}, so no function is named rather than one from a different section: ${map_lookup}"
          ;;
        *)
          echo "p0 control stops: the fault is ${fault_module} + 0x${fault_offset}, which is ${map_lookup}"
          ;;
      esac
    else
      echo "p0 control stops: the fault is ${fault_module} + 0x${fault_offset}, and ${shim_map} does not exist, so the function cannot be named from this host. The maps that are under the build's shim directory are:"
      find "${CARGO_TARGET_DIR:-target}/shim" -maxdepth 3 -name '*.map' 2>/dev/null | head -20 | sed 's/^/p0 control stops:   /'
      # An absence for the shim is this row failing rather than a line in its output: the map is the only thing that names the
      # function, and a row that printed its absence and passed would read as a host fact on the one host where it matters.
      # A module that is not the shim is not held to this, because a fault in the control executable has no map of its own here.
      fault_module_name=${fault_module##*[\\/]}
      case "$fault_module_name" in
        anyandroid_shim*.dll) fail "the map beside ${fault_module} does not exist at ${shim_map}, so the fault offset cannot be named and this row cannot say what the stack word is" ;;
      esac
    fi
  fi
  # A file with no lines is right for a load that did not fault and wrong for one that did: a child that died with an empty
  # fault file is a handler that was installed and saw nothing, which is the case this row exists to catch (entry 775).
  if [ "$fault_file_lines" -eq 0 ] && [ "${trace_rc:-0}" -ne 0 ]; then
    fail "the traced load exited ${trace_rc} and the fault handler wrote no line, so the handler did not see the exception that ended it"
  fi
elif [ "$platform" = "Linux" ]; then
  echo "p0 control stops: the fault log file was not created, which is what a host without the handler produces"
else
  fail "the fault handler was installed but created no file at ANYANDROID_FAULT_LOG, so a Windows run would print no fault lines"
fi
# The map lookup the fault branch uses is measured here on every host, against a map written by the lookup's own case: an
# offset inside a static symbol, one inside a public symbol, one below the first function and one past the last. Without this
# the static block could stop being read and nothing would notice until a Windows run named the wrong function
# (docs/DECISIONS.md entry 781).
# The example's own link, asked whether it wrote a map beside the image. 832's RUSTFLAGS produced a map for the shim and
# none for any example, and nothing in the job said so; this is the instrument that says which of the two it is, on the
# host that builds the example (docs/DECISIONS.md entry 835).
# Captured with the idiom the shim build above uses, and for the reason it exists there: under `set -Eeuo pipefail` a bare
# assignment from a command that exits non-zero aborts the row before its status can be read, so the instrument's own
# output never printed and its `fail` never fired (docs/DECISIONS.md entry 835).
# The placement's own case runs on every host: a map written away from the image is placed beside it, a map named after the
# image with `.exe` stripped is placed beside an image that carries `.exe` (that is the name the build script writes), and a
# map named after a different image is not. Without it the placement could stop working and nothing would say so until a
# Windows run needed the map (docs/DECISIONS.md entries 840 and 842).
place_out=$(bash scripts/example-map-check.sh --self-test 2>&1) || true
if grep -q 'foo.map and foo.exe.map are both placed beside foo.exe' <<<"$place_out"; then
  echo "p0 control stops: $place_out"
else
  fail "the map placement's own case did not pass: $place_out"
fi
# The shared script's own case runs here as well as the instrument's: the naming rule lives in one file, and a row that ran
# only the instrument would leave that file's cases to nobody (docs/DECISIONS.md entry 845).
place_rule_out=$(bash scripts/place-example-map.sh --self-test 2>&1) || true
if grep -q 'foo.map and foo.exe.map are both placed beside foo.exe' <<<"$place_rule_out"; then
  echo "p0 control stops: the placement's own rule: $place_rule_out"
else
  fail "the shared placement's own case did not pass: $place_rule_out"
fi
example_rc=0
example_out=$(bash scripts/example-map-check.sh p0_control 2>&1) || example_rc=$?
printf '%s\n' "$example_out" | sed 's/^/p0 control stops: /'
if [ "$example_rc" -ne 0 ]; then
  fail "the control example's link did not write a map beside its image, and the instrument printed what the build was given"
fi
map_out=$(python3 scripts/shim-map-lookup.py --self-test 2>&1) || true
if grep -q 'the static block is read, the public block is read, and both refusals fire' <<<"$map_out"; then
  echo "p0 control stops: the map lookup reads the static block and the public block, and refuses an offset below the first function and one past the last"
else
  fail "the map lookup's own cases did not pass: $map_out"
fi
# The record resolver reads a whole fault file rather than one offset, and it is the instrument that turns the harness
# return addresses into functions, so its own cases run here on every host: one module with a map beside it, one without,
# and a record holding no pair at all (docs/DECISIONS.md entry 832).
fault_out=$(python3 scripts/fault-functions.py --self-test 2>&1) || true
if grep -q 'a record resolves against the map beside its module, an absent map is named, and an empty record says so' <<<"$fault_out"; then
  echo "p0 control stops: a fault record resolves against the map beside its module, an absent map is named, and an empty record says so"
else
  fail "the record resolver's own cases did not pass: $fault_out"
fi
last=$(printf '%s\n' "$trace" | sed -n 's/^p0 load stage: //p' | tail -1)
# The stage the load actually stopped after, and the module that printed it: the sentence below used to name the object's own
# last stage as the death's position, which was true of the object and false of the load - the load died inside a dependency
# after the object had printed its last stage, and three cuts read a dependency's numbers as the object's because of it
# (docs/DECISIONS.md entry 767).
last_stage=$(printf '%s' "$last" | awk '{print $1}')
last_module=$(printf '%s' "$last" | awk '{print $2}')
# The object's own stages, counted apart from its dependencies': the loader prints six per load, and a total that includes a
# dependency's six says nothing about whether the object's own load finished.
own=$(printf '%s\n' "$trace" | awk -v want="$(basename "$object")" '$1=="p0" && $2=="load" && $3=="stage:" { m=$5; sub(/.*\//, "", m); if (m == want) print $4 }')
own_stages=$(printf '%s' "$own" | grep -c . || true)
own_last=$(printf '%s\n' "$own" | tail -1)
expected_stages=6
echo "p0 control stops: the trace names $(printf '%s\n' "$trace" | sed -n 's/^p0 load stage: [a-z_]* //p' | sort -u | tr '\n' ' ')"
if [ "$trace_rc" -ne 0 ]; then
  # The whole trace, not its tail: a red row costs nothing to be verbose on, and the tail threw away the object's own stages
  # that would have said whether its load completed (docs/DECISIONS.md entry 753).
  echo "p0 control stops: the traced load exited $trace_rc after $stages stage(s); the last stage printed by any module is ${last_stage:-none}, by $(basename "${last_module:-no module}"), and $(basename "$object") completed $own_stages of $expected_stages of its own, the last being ${own_last:-none}"
  # The canary report comes first of all: it is the newest line and the one that says whether a module's text was rewritten,
  # which is the question a dead load in a constructor turns on (docs/DECISIONS.md entry 771).
  if [ "$canary_count" -gt 0 ]; then
    canary_printed=$(printf '%s\n' "$canary_lines" | grep -c . || true)
    echo "p0 control stops: the last line of the canary report before the death, then all $canary_printed line(s) of it:"
    printf '%s\n' "$canary_lines" | tail -1 | sed 's/^/p0 control stops:   last: /'
    printf '%s\n' "$canary_lines" | sed 's/^/p0 control stops:   /'
  else
    echo "p0 control stops: the canary report printed nothing, so the load died before the patch ran, or the line is not reaching the load"
  fi
  # The initialiser block comes before every other block: it is the newest instrument, and on a dead load its last line names
  # the constructor that died rather than the call before it (docs/DECISIONS.md entry 767).
  if [ "$init_count" -gt 0 ]; then
    init_printed=$(printf '%s\n' "$init_lines" | grep -c . || true)
    echo "p0 control stops: the last line of the initialiser trace before the death, then all $init_printed line(s) of it:"
    printf '%s\n' "$init_lines" | tail -1 | sed 's/^/p0 control stops:   last: /'
    printf '%s\n' "$init_lines" | sed 's/^/p0 control stops:   /'
  else
    echo "p0 control stops: the initialiser trace printed nothing, so the load died before run_init, or the instrument is not reaching it - and this row cannot tell those apart from here"
  fi
  # The startup-array block comes first, ahead of the relro block and the relocation dump: it is the newest instrument and the
  # call the death is now between, so on a dead load it is the reading, and a reading below thousands of relocation lines is a
  # reading nobody finds (docs/DECISIONS.md entry 765).
  if [ "$array_count" -gt 0 ]; then
    array_printed=$(printf '%s\n' "$array_lines" | grep -c . || true)
    echo "p0 control stops: the last line of the startup-array trace before the death, then all $array_printed line(s) of it:"
    printf '%s\n' "$array_lines" | tail -1 | sed 's/^/p0 control stops:   last: /'
    printf '%s\n' "$array_lines" | sed 's/^/p0 control stops:   /'
  else
    echo "p0 control stops: the startup-array trace printed nothing, so the load died before read_startup_arrays, or the instrument is not reaching it - and this row cannot tell those apart from here"
  fi
  # The relro block comes before the relocation dump, not after it: a dead load can print thousands of relocation lines, and the
  # relro numbers are the reading this instrument exists for, so they must not be below that dump (docs/DECISIONS.md entry 764).
  # It is the branch that matters most as well: the Windows run is a dead load by definition.
  # The relro lines get the same block on a dead load, and that is the branch that matters: the Windows run is a dead load by
  # definition, so an instrument that only becomes a block on a load that completes is an instrument that is silent exactly where
  # it is needed (docs/DECISIONS.md entry 764).
  if [ "$relro_count" -gt 0 ]; then
    relro_printed=$(printf '%s\n' "$relro_lines" | grep -c . || true)
    echo "p0 control stops: the last line of the relro trace before the death, then all $relro_printed line(s) of it:"
    printf '%s\n' "$relro_lines" | tail -1 | sed 's/^/p0 control stops:   last: /'
    printf '%s\n' "$relro_lines" | sed 's/^/p0 control stops:   /'
  else
    echo "p0 control stops: the relro trace printed nothing, so the load died before apply_relro, or the relro instrument is not reaching it - and this row cannot tell those apart from here"
  fi
  # The relocation trace, last line first and then all of it: the last line before the death is the reading, and the whole
  # trace is what makes it checkable (docs/DECISIONS.md entry 762).
  if [ "$reloc_count" -gt 0 ]; then
    # The count is the number of lines printed, not the number of relocation lines: the capture also carries the relro sentence,
    # the summary and the weak list, and a sentence that says "all N" and then prints N+4 is a sentence that cannot be true on
    # the branch it prints on (docs/DECISIONS.md entry 763).
    printed=$(printf '%s\n' "$relocs" | grep -c . || true)
    echo "p0 control stops: the last line of the relocation trace before the death, then all $printed line(s) of it:"
    printf '%s\n' "$relocs" | tail -1 | sed 's/^/p0 control stops:   last: /'
    printf '%s\n' "$relocs" | sed 's/^/p0 control stops:   /'
  else
    echo "p0 control stops: the relocation trace printed nothing, so the load died before the relocation loop, or ANYANDROID_TRACE_RELOC is not reaching the load - and this row cannot tell those apart from here"
  fi
  printf '%s\n' "$trace" | sed 's/^/p0 control stops:   /'
  fail "the load died with the last stage printed being ${last_stage:-none}, by $(basename "${last_module:-no module}"), on $platform; $(basename "$object") printed $own_stages of its own $expected_stages stages, the last being ${own_last:-none}, and $reloc_count relocation line(s) were printed"
elif [ "$own_stages" -ne "$expected_stages" ]; then
  fail "the traced load exited 0 with $(basename "$object") completing $own_stages of its own $expected_stages stages, the last being ${own_last:-none}, so the load is short and the trace says where it stopped: $trace"
else
  # A load that completes still has to have printed relocations: an instrument that prints nothing on the run it is wired
  # for is the same defect as one nothing sets, and this is where it would show (docs/DECISIONS.md entry 762).
  if [ "$reloc_count" -eq 0 ]; then
    fail "the load completed but printed no relocation line, so ANYANDROID_TRACE_RELOC is not reaching the loop this row is instrumenting"
  fi
  echo "p0 control stops: the relocation trace printed $reloc_count line(s) for this load"
  if [ "$relro_count" -eq 0 ]; then
    fail "the load completed but printed no relro line, so the relro instrument is not reaching apply_relro"
  else
    echo "p0 control stops: the relro instrument printed $relro_count line(s), the last being: $(printf '%s\n' "$relro_lines" | tail -1 | cut -c1-160)"
  fi
  if [ "$fault_count" -eq 0 ]; then
    fail "the load completed but printed no fault-table line, so the fault table is not reaching the load path"
  elif ! grep -q 'module(s) in the fault table' <<<"$fault_lines"; then
    fail "the fault line did not say how many modules the table holds: $(printf '%s\n' "$fault_lines" | tail -1)"
  else
    echo "p0 control stops: the fault table line printed $fault_count time(s), the last being: $(printf '%s\n' "$fault_lines" | tail -1 | cut -c1-200)"
  fi
  if [ "$canary_count" -eq 0 ]; then
    fail "the load completed but printed no canary report line, so the patch report is not reaching the load path"
  else
    echo "p0 control stops: the canary report printed $canary_count line(s), the last being: $(printf '%s\n' "$canary_lines" | tail -1 | cut -c1-200)"
  fi
  if [ "$init_count" -eq 0 ]; then
    fail "the load completed but printed no initialiser line, so the initialiser instrument is not reaching run_init"
  else
    echo "p0 control stops: the initialiser instrument printed $init_count line(s), the last being: $(printf '%s\n' "$init_lines" | tail -1 | cut -c1-200)"
  fi
  if [ "$array_count" -eq 0 ]; then
    fail "the load completed but printed no startup-array line, so the array instrument is not reaching read_startup_arrays"
  else
    echo "p0 control stops: the startup-array instrument printed $array_count line(s), the last being: $(printf '%s\n' "$array_lines" | tail -1 | cut -c1-200)"
  fi
  echo "p0 control stops: $(basename "$object") completes its $own_stages stage(s) on $platform, the last being $own_last, and the trace names $(printf '%s\n' "$trace" | sed -n 's/^p0 load stage: [a-z_]* //p' | sort -u | wc -l | tr -d ' ') module(s)"
fi

# 2. After the modules, before the object is read: the marker, exit 0, and no line that a load prints.
rc=0
out=$(ANYANDROID_CONTROL_STOP=modules "$control" "$object" "$symbol" 1 2>&1) || rc=$?
if [ "$rc" -ne 0 ]; then
  fail "the modules stop exited $rc rather than 0: $out"
elif ! grep -q 'stopped after the modules, before the object is read' <<<"$out"; then
  fail "the modules stop did not print its marker: $out"
elif grep -q 'p0 native object ' <<<"$out"; then
  fail "the modules stop printed a line only the object's load can print, so it stopped after the load: $out"
else
  echo "p0 control stops: the modules stop exits 0 after the modules and before the object is read"
fi

# 3. After the load and the symbol, before the call: the marker, exit 0, and no iteration line.
rc=0
out=$(ANYANDROID_TRACE_CALLS=1 ANYANDROID_TRACE_CALL_ARGS=1 ANYANDROID_CONTROL_STOP=loaded "$control" "$object" "$symbol" 1 2>&1) || rc=$?
if [ "$rc" -ne 0 ]; then
  fail "the loaded stop exited $rc rather than 0: $out"
elif ! grep -q 'stopped after the load and the symbol, before the call' <<<"$out"; then
  fail "the loaded stop did not print its marker: $out"
elif ! grep -q 'p0 native symbol_address 0x' <<<"$out"; then
  fail "the loaded stop did not get as far as the symbol's address: $out"
elif grep -q 'p0 native raw iteration' <<<"$out"; then
  fail "the loaded stop printed an iteration line, so it stopped after the call: $out"
else
  echo "p0 control stops: the loaded stop exits 0 after the symbol and before the call"
fi

# 4. A value that is neither stop stops nothing. The object here cannot be read, so a run that honours an unknown value
#    would exit 0 with a marker; the run that ignores it says the object could not be read, which is the read failing.
rc=0
out=$(ANYANDROID_CONTROL_STOP=modules-please "$control" /nonexistent-object.so "$symbol" 1 2>&1) || rc=$?
if [ "$rc" -eq 0 ]; then
  fail "a value that is neither stop exited 0, so the stop is not one of two named regions: $out"
elif ! grep -q 'could not be read' <<<"$out"; then
  fail "an unknown stop value did not reach the read that fails first: $out"
else
  echo "p0 control stops: a value that is neither stop stops nothing, and the run reaches the read that fails"
fi

# 5. Two malformed objects, made from the object this row just loaded by rewriting one dynamic entry each: an array whose
#    d_ptr is near the top of the address space, and an array whose size is zero. The first has to reach the refusal rather
#    than a wrapped address or an overflow panic, and the second has to print that it holds no elements rather than a last
#    index it does not have - both were sentences this row could print and could not be true (docs/DECISIONS.md entry 766).
if command -v python3 >/dev/null 2>&1; then
  python3 - "$object" "$work" <<'PATCH'
import struct, sys
src, out = sys.argv[1], sys.argv[2]
data = bytearray(open(src, 'rb').read())
if data[:4] != b'\x7fELF' or data[4] != 2:
    sys.exit('not a 64-bit ELF object')
phoff, = struct.unpack_from('<Q', data, 0x20)
phentsize, phnum = struct.unpack_from('<HH', data, 0x36)
dynamic = None
for i in range(phnum):
    at = phoff + i * phentsize
    kind, = struct.unpack_from('<I', data, at)
    if kind == 2:
        dynamic = (struct.unpack_from('<Q', data, at + 8)[0], struct.unpack_from('<Q', data, at + 32)[0])
if dynamic is None:
    sys.exit('no PT_DYNAMIC in this object')
def rewrite(name, tag, value):
    blob = bytearray(data)
    found = False
    for j in range(dynamic[0], dynamic[0] + dynamic[1], 16):
        if struct.unpack_from('<q', blob, j)[0] == tag:
            struct.pack_into('<Q', blob, j + 8, value)
            found = True
    if not found:
        sys.exit('no dynamic entry %d in this object' % tag)
    open('%s/%s' % (out, name), 'wb').write(bytes(blob))
rewrite('array-overflow.so', 25, 0xfffffffffffffff0)
rewrite('array-empty.so', 27, 0)
PATCH
  if [ ! -f "$work/array-overflow.so" ] || [ ! -f "$work/array-empty.so" ]; then
    fail "the two malformed objects were not written, so the refusal and the empty-array sentence were not driven"
  else
    rc=0
    out=$(ANYANDROID_TRACE_RELOC=1 ANYANDROID_TRACE_CALLS=1 ANYANDROID_TRACE_CALL_ARGS=1 ANYANDROID_CONTROL_STOP=loaded "$control" "$work/array-overflow.so" "$symbol" 1 2>&1) || rc=$?
    if [ "$rc" -eq 0 ]; then
      fail "an array whose d_ptr is near the top of the address space loaded, so the range arithmetic wrapped instead of refusing: $out"
    elif ! grep -q 'loader arrays: refusing before the read: .* is not an address this usize can hold' <<<"$out"; then
      fail "an array whose d_ptr is near the top of the address space did not reach the refusal: $(printf '%s' "$out" | tail -3)"
    elif grep -q 'panicked' <<<"$out"; then
      fail "an array whose d_ptr is near the top of the address space panicked instead of refusing: $out"
    else
      echo "p0 control stops: an array whose d_ptr cannot be an address is refused rather than wrapped, and the refusal is reached rather than a panic"
    fi
    rc=0
    out=$(ANYANDROID_TRACE_RELOC=1 ANYANDROID_TRACE_CALLS=1 ANYANDROID_TRACE_CALL_ARGS=1 ANYANDROID_CONTROL_STOP=loaded "$control" "$work/array-empty.so" "$symbol" 1 2>&1) || rc=$?
    if ! grep -q 'loader arrays: DT_INIT_ARRAY holds no elements' <<<"$out"; then
      fail "an array whose size is zero did not print that it holds no elements: $(printf '%s' "$out" | tail -3)"
    elif grep -q 'the last index being 18446744073709551615' <<<"$out"; then
      fail "an array whose size is zero printed a last index, which is the sentence entry 765 could not make true: $out"
    else
      echo "p0 control stops: an array whose size is zero prints that it holds no elements and no last index"
    fi
  fi
else
  echo "p0 control stops: skipped, python3 is not on this host, so the two malformed objects could not be made and neither the refusal nor the empty-array sentence was driven"
fi

if [ "$failures" -ne 0 ]; then
  echo "p0 control stops: $failures case(s) failed" >&2
  exit 1
fi
