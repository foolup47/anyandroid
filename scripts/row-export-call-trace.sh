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
set +e
cargo test -p anyandroid-native --lib call_trace 2>&1 | tee "$test_log"
status=${PIPESTATUS[0]}
set -e
out=$(cat "$test_log")
if [ "$status" -ne 0 ]; then
  last=$(grep -o '^test [a-zA-Z0-9_:]* \.\.\.' "$test_log" | tail -1)
  {
    printf 'the export-call trace died with exit %s\n' "$status"
    printf 'last case started: %s\n' "${last:-none printed before the death}"
    printf 'log: %s\n' "$test_log"
  } > "${ANYANDROID_FAULT_LOG:-target/call-trace/fault.log}"
  echo "export call trace: the test run died with exit $status, and its fault record names the last case started and the log"
  exit 1
fi
grep -q 'test result: ok. 9 passed; 0 failed' <<< "$out" || { printf '%s\n' "$out"; echo "export call trace: the nine tests did not all pass"; exit 1; }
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
