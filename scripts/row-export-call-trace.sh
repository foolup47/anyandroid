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
out=$(cargo test -q -p anyandroid-native --lib call_trace 2>&1) || { printf '%s\n' "$out"; exit 1; }
grep -q 'test result: ok. 7 passed; 0 failed' <<< "$out" || { printf '%s\n' "$out"; echo "export call trace: the seven tests did not all pass"; exit 1; }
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
