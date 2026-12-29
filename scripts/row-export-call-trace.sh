#!/usr/bin/env bash
# The export-call trace forwards every argument and leaves the return path alone.
#
# Why a row: the trace puts a thunk of this tree's own code in front of every export, so it is the one change in the shim
# that can make every export's return path wrong at once. A thunk that called the export instead of jumping to it, or that
# failed to restore an argument register, still runs and still prints - which is the shape this tree keeps finding
# (docs/DECISIONS.md entry 861). The tests it runs are the proof: a call made from an assembly probe whose marker is the
# instruction after the call, six integer arguments crossing, the return value crossing back, and the caller's own frame
# words identical before and after - and then the instrument's own output, read from a guest that repeats one export sixteen
# times and recurses eight frames deep, because a counter and a ring that are asserted as state pass with their printing
# silenced (docs/DECISIONS.md entry 865).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# A row that can die silently costs a whole run to learn one fact. `--quiet` is gone so libtest prints each case as it starts
# and finishes, and a run that dies writes the fault record the gate looks for: the last case started, the exit code and the
# log the output is in (docs/DECISIONS.md entry 870).
test_log=target/call-trace/tests.log
mkdir -p target/call-trace
fault_log=${ANYANDROID_FAULT_LOG:-target/call-trace/fault.log}
err_trap='echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2'
# The test binary is run itself, not through cargo, because cargo reports its own 101 for a child that died and the number a
# fault record needs is the child's: a signal, or a status the host gave it (docs/DECISIONS.md entry 871). And the trap is
# taken down around the pipeline that is allowed to fail, or the trap fires on the row's own tee and reports a failure the
# row goes on to handle.
trap - ERR
set +e
bin=$(cargo test -p anyandroid-native --lib call_trace --no-run --message-format=json 2>/dev/null \
  | python3 -c 'import json, sys
for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    if message.get("reason") == "compiler-artifact" and message.get("executable") \
            and message.get("target", {}).get("kind") == ["lib"]:
        print(message["executable"])' | tail -1)
set -e
trap "$err_trap" ERR
if [ -z "$bin" ]; then
  printf 'the test binary was not built, so its own status could not be recorded\n' > "$fault_log"
  echo "export call trace: the test binary was not built; see $fault_log"; exit 1
fi
trap - ERR
set +e
"$bin" call_trace --test-threads=1 2>&1 | tee "$test_log"
status=${PIPESTATUS[0]}
set -e
trap "$err_trap" ERR
out=$(cat "$test_log")
record_fault() {
  local status=$1 log=$2 record=$3 started finished why
  # Both facts, because one of them alone was wrong: the record named the last case *started*, and on the runner that was a
  # case that had printed ok four lines earlier, so the field read as informative and pointed at the wrong case. With the
  # cases forced onto one thread the start order is the completion order, so the case that started and never finished is the
  # one that died, and the record states it rather than leaving a reader to subtract two lists (docs/DECISIONS.md entry 871).
  started=$(grep -o '^test [a-zA-Z0-9_:]* \.\.\.' "$log" | sed 's/^test //; s/ \.\.\.$//')
  finished=$(grep -E '^test [a-zA-Z0-9_:]* \.\.\. (ok|FAILED|ignored)' "$log" | sed 's/^test //; s/ \.\.\. .*$//')
  if [ "$status" -gt 128 ]; then why="killed by signal $((status - 128))"; else why="exited with status $status"; fi
  {
    printf 'the export-call trace test binary %s\n' "$why"
    printf 'raw status: %s\n' "$status"
    printf 'last case started: %s\n' "$(printf '%s\n' "$started" | tail -1)"
    printf 'last case finished: %s\n' "$(printf '%s\n' "$finished" | tail -1)"
    printf 'the case that never finished: %s\n' "$(comm -23 <(printf '%s\n' "$started" | sort) <(printf '%s\n' "$finished" | sort) | tail -1)"
    printf 'log: %s\n' "$log"
  } > "$record"
  printf '%s\n' "$why"
}
if [ "$status" -ne 0 ]; then
  why=$(record_fault "$status" "$test_log" "$fault_log")
  echo "export call trace: the test binary $why, and its fault record names the last case started, its own status and the log"
  exit 1
fi
# And the record is written for a child that died of a signal, not only for a child that exits: a writer that has never run is
# a claim. Two cases run in order, the first finishes and the second dies, which is the shape the runner produced - a record
# that named the case before the one that died. The check is that the record names the second and calls the first finished.
probe_dir=target/call-trace/probe
mkdir -p "$probe_dir"
printf 'test a_case_that_finished ... ok\ntest a_case_that_died ... ' > "$probe_dir/tests.log"
trap - ERR
set +e
bash -c 'kill -SEGV $$' 2>/dev/null
probe_status=$?
set -e
trap "$err_trap" ERR
[ "$probe_status" -eq 139 ] || { echo "export call trace: the probe child exited $probe_status and a signal death is expected to read as 139"; exit 1; }
probe_why=$(record_fault "$probe_status" "$probe_dir/tests.log" "$probe_dir/fault.log")
grep -q 'killed by signal 11' <<< "$probe_why" || { cat "$probe_dir/fault.log"; echo "export call trace: the fault record does not name the signal"; exit 1; }
grep -q '^last case finished: a_case_that_finished$' "$probe_dir/fault.log" || { cat "$probe_dir/fault.log"; echo "export call trace: the fault record does not name the last case that finished"; exit 1; }
grep -q '^the case that never finished: a_case_that_died$' "$probe_dir/fault.log" || { cat "$probe_dir/fault.log"; echo "export call trace: the fault record does not name the case that died"; exit 1; }
# The module's declarations, scanned as code rather than prose: the case in the module reads its own source, and this drives
# the same rule over two spellings a person actually writes, each of which must red. A source scan is only worth having if it
# covers the spelling the next edit will use, and the bare foreign declaration is that spelling (docs/DECISIONS.md entry 873).
conv=$(python3 scripts/call-trace-convention.py) || { printf '%s\n' "$conv"; echo "export call trace: the module takes the platform convention"; exit 1; }
printf '%s\n' "$conv"
scratch=target/call-trace/convention
rm -rf "$scratch"
mkdir -p "$scratch"
for form in bare brace; do
  case "$form" in
    bare) line='extern "C" fn an_injected_foreign_function();' ;;
    brace) line='extern "C"' ;;
  esac
  mkdir -p "$scratch/$form"
  cp crates/native/src/call_trace.rs "$scratch/$form/call_trace.rs"
  printf '\n%s\n' "$line" >> "$scratch/$form/call_trace.rs"
  trap - ERR
  set +e
  mutated=$(python3 scripts/call-trace-convention.py "$scratch/$form/call_trace.rs" 2>&1)
  status=$?
  set -e
  trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
  [ "$status" -ne 0 ] || { echo "export call trace: a $form declaration of the platform convention was accepted"; exit 1; }
  grep -q 'takes the platform convention' <<< "$mutated" || { printf '%s\n' "$mutated"; echo "export call trace: the $form refusal does not say what it refused"; exit 1; }
done
echo "export call trace: a bare \`extern \"C\" fn\` declaration and a brace on its own line are both refused, and the module's own prose is not read as a declaration"
echo "export call trace: the cases run on one thread so start order is completion order, and the fault record is written for a child that died of signal 11 and names the last case started, the last case finished, the case that never finished and its own status"
grep -q 'test result: ok. 10 passed; 0 failed' <<< "$out" || { printf '%s\n' "$out"; echo "export call trace: the ten tests did not all pass"; exit 1; }
echo "export call trace: the thunk forwards six integer arguments and their return value, reports the instruction after the guest's call as the caller, leaves the caller's frame words unchanged, and a thunk in front of a bare ret returns"
# And a guest that actually calls exports through the thunk, on this host: the three names it imports are printed with the
# address each call returns to, and the guest still gets the answer it computed. A thunk that forwarded wrongly would print
# a line and hand the export the wrong arguments, which is why the answer is asserted and not only the line.
out_dir=target/call-trace
mkdir -p "$out_dir"
printf 'abcde' > "$out_dir/subject.txt"
bash scripts/build-elf-guest.sh fixtures/thunk/windows-guest.c "$out_dir/guest.o" "$out_dir/guest.so" > "$out_dir/build.log" 2>&1 || {
  cat "$out_dir/build.log"; echo "export call trace: the guest did not build on this host"; exit 1; }
out=$(ANYANDROID_TRACE_CALLS=1 cargo run -q -p anyandroid-native --example windows_guest -- "$out_dir/guest.so" "$out_dir/subject.txt" 2>&1) || {
  printf '%s\n' "$out"; echo "export call trace: the guest run failed"; exit 1; }
for name in fopen fread fclose; do
  grep -q "call trace: the guest called $name and returns to 0x" <<< "$out" || {
    printf '%s\n' "$out"; echo "export call trace: the trace did not name the guest's $name call"; exit 1; }
done
grep -q 'guest_c_calls(.*) returned 5' <<< "$out" || {
  printf '%s\n' "$out"; echo "export call trace: the traced calls did not return what the guest computes"; exit 1; }
# And the instrument's own output, which is what a run that finds an overflow will read. The counter and the ring were
# asserted as state and the tests passed with the printing silenced, so the silence was invisible: the line section 3 of
# entry 865 calls the one that would have named the 99a8d978 overflow in one run was asserted nowhere. Both halves are
# measured through the guest - sixteen calls to one export from one site for the repeat, and a recursion eight frames deep
# for the descent - so neither is a test reading its own variables back (docs/DECISIONS.md entry 865).
grep -q 'call trace: fopen has now been called 8 times in a row from 0x' <<< "$out" || {
  printf '%s\n' "$out"; echo "export call trace: sixteen calls to one export from one site printed no repeat line naming the export, the caller and the count"; exit 1; }
grep -q 'call trace: the guest stack fell to 0x' <<< "$out" || {
  printf '%s\n' "$out"; echo "export call trace: a recursion eight frames deep printed no descent line, so the ring's other trigger is not shown to fire"; exit 1; }
grep -qE 'call trace:   \[[0-9]+\] fopen from 0x[0-9a-f]+, guest rsp 0x[0-9a-f]+' <<< "$out" || {
  printf '%s\n' "$out"; echo "export call trace: the ring printed no entry naming the export, the caller and the guest stack pointer"; exit 1; }
grep -q 'guest_repeat(.*) returned 16' <<< "$out" || {
  printf '%s\n' "$out"; echo "export call trace: the guest's sixteen calls did not all return"; exit 1; }
grep -q 'guest_descent(.*) returned 9' <<< "$out" || {
  printf '%s\n' "$out"; echo "export call trace: the guest's recursion did not return nine frames of answers"; exit 1; }
echo "export call trace: the repeat line names the export, the caller and the count at the eighth call, and the descent line prints the sequence that got there, both read from the guest's own run rather than from the module's variables"
echo "export call trace: a guest's fopen, fread and fclose each print the name and the address the call returns to, and the guest's answer through the thunk is the file's length"
echo "export call trace: the switch is ANYANDROID_TRACE_CALLS, and the table is unchanged when it is unset"

# And the state is reachable only through a token: the statics live in `mod state`, a sibling of the test modules, so
# `super::LAST_REPEATS` does not resolve from a case at all - the compiler refuses the read - and every public function
# inside `mod state` takes the token, which is the half the compiler does not check and this row does. The two halves
# together are what section 3 of entry 868 claims, and no more than that (docs/DECISIONS.md entry 868).
runs=$(grep -c 'serial::run(' crates/native/src/call_trace.rs || true)
cases=$(grep -c '#\[test\]' crates/native/src/call_trace.rs || true)
[ "$runs" = "$cases" ] || {
  echo "export call trace: $cases case(s) and $runs serial::run( site(s), so at least one case runs outside the guard"; exit 1; }
tokens=$(grep -c 'Token(' crates/native/src/call_trace.rs || true)
[ "$tokens" = 1 ] || {
  echo "export call trace: the serialization token is constructed $tokens time(s) and it may be constructed only inside serial::run"; exit 1; }
state_fns=$(awk '/^mod state \{/,/^\}/' crates/native/src/call_trace.rs | grep -c '^\s*pub fn ' || true)
state_tokened=$(awk '/^mod state \{/,/^\}/' crates/native/src/call_trace.rs | grep -c '^\s*pub fn .*Token' || true)
[ "$state_fns" = "$state_tokened" ] || {
  echo "export call trace: mod state has $state_fns public function(s) and only $state_tokened take the token, so one of them is a way to the state without the guard"; exit 1; }
thread_local=$(grep -c 'thread_local' crates/native/src/call_trace.rs || true)
[ "$thread_local" = 0 ] || {
  echo "export call trace: call_trace.rs declares thread-local state, which would change what the instrument measures to make a test pass"; exit 1; }
echo "export call trace: the state lives in a module the cases cannot name, every case runs inside one serial::run, every public accessor in that module takes the token, and none of the state was moved per-thread"

# And the pair the trace needs is reserve-then-commit, not reserve-then-protect: on Windows `reserve` commits nothing and
# `VirtualProtect` on an uncommitted page fails with ERROR_INVALID_ADDRESS (487), which is why the trace could not execute
# there at all (docs/DECISIONS.md entry 869). The Windows half cannot be run here, so what this row checks is the call sites
# and that `sys` defines a commit for each platform; the case above is the measurement the Windows run supplies.
commit_calls=$(grep -c 'crate::sys::commit(' crates/native/src/call_trace.rs || true)
[ "$commit_calls" -ge 4 ] || {
  echo "export call trace: call_trace.rs commits $commit_calls time(s) and the page and its names need four"; exit 1; }
protect_calls=$(grep -c 'crate::sys::protect(' crates/native/src/call_trace.rs || true)
[ "$protect_calls" = 0 ] || {
  echo "export call trace: call_trace.rs still calls sys::protect $protect_calls time(s) on a reservation, which fails on Windows with ERROR_INVALID_ADDRESS"; exit 1; }
commit_defs=$(grep -c 'pub fn commit(' crates/native/src/sys.rs || true)
[ "$commit_defs" = 2 ] || {
  echo "export call trace: crates/native/src/sys.rs defines commit $commit_defs time(s) and it needs one per platform"; exit 1; }
echo "export call trace: the page and its names are committed rather than protected, with a commit defined for each platform, and a reservation that is committed can be written and executed"
