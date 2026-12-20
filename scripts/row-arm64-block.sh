#!/usr/bin/env bash
# The translated block against the interpreter on the committed cases (docs/DECISIONS.md entry 621).
#
# What this row is for: slice one's bar is that one committed case runs both ways and agrees on every register and on the
# flags. The comparison lives in a test, so the row's job is to make sure the test is the one that ran, that it ran at all,
# and that the bytes it ran on are the committed ones - a renamed or deleted comparison test would otherwise leave a green
# row behind it.
#
# The cases are committed bytes under fixtures/arm64/block-b1a/prebuilt, and nothing here assembles anything: the runner
# needs no AArch64 toolchain, which is what makes the row portable. The .s files beside them record how the bytes were made.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/llvm/usr/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/llvm/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
work=target/arm64-block
mkdir -p "$work"
fail() { echo "arm64 block: FAILED: $1"; failures=$((failures + 1)); }
failures=0

fixture=fixtures/arm64/block-b1a/prebuilt
if [ ! -f "$fixture/pins.txt" ]; then
  fail "$fixture holds no pins.txt, so nothing says which bytes these are"
elif ! (cd "$fixture" && sha256sum -c pins.txt) > "$work/pins.txt" 2>&1; then
  sed 's/^/arm64 block: /' "$work/pins.txt"
  fail "the committed cases do not match their pins"
else
  sed 's/^/arm64 block: /' "$work/pins.txt"
fi

# The bytes are committed, so no assembler may appear in the path the test takes.
if grep -n 'Command::new\|clang' crates/arm64/src/block.rs > "$work/assembler.txt" 2>&1; then
  sed 's/^/arm64 block: /' "$work/assembler.txt"
  fail "the block module starts a program, so the case may be assembled at test time rather than committed"
fi

# The tests by name first: a comparison that was renamed away must not leave this row green.
cargo test -q -p anyandroid-arm64 --lib block:: -- --list > "$work/list.txt" 2>&1
for want in both_committed_cases_agree_with_the_interpreter a_self_modifying_case_invalidates_the_cached_block a_word_outside_the_covered_forms_is_refused_with_its_pc; do
  if grep -q "${want}: test" "$work/list.txt"; then
    echo "arm64 block: the test $want is present"
  else
    fail "the test $want is not in the list, so the row would pass on a suite that no longer compares anything"
  fi
done

if cargo test -q -p anyandroid-arm64 --lib block:: > "$work/test.txt" 2>&1; then
  tail -3 "$work/test.txt" | sed 's/^/arm64 block: /'
  passed=$(grep -o '[0-9]* passed' "$work/test.txt" | tail -1 | cut -d' ' -f1)
  if [ "${passed:-0}" -lt 3 ]; then
    fail "the run reported $passed passing test(s), so the comparison did not run"
  fi
else
  tail -20 "$work/test.txt" | sed 's/^/arm64 block: /'
  fail "the comparison failed"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 block: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 block: the committed cases match their pins and the comparison against the interpreter passed on all three tests it names"
