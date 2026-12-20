#!/usr/bin/env bash
# A name the table implements is never answered by a lower rung (docs/DECISIONS.md entry 497).
#
# The table has three rungs - what this slice implements, the trap column, the host's own names - and the first has to win.
# It wins by the exclusion set in `table()`, not by the order entries were added, and this row is what says so: it takes
# every name that sits on the implemented rung and in the generated host column, and requires the table's answer to be the
# implemented one. A name that answered the host's address would be the four reds of entry 496 with a different cause.
#
# Proved able to fail: with the exclusion set removed from `table()`, `malloc` and its neighbours answer the host's address
# and the row says which names were shadowed.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim table precedence" "builds the native crate's examples and reads the host's own addresses with dlsym"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cargo run -q -p anyandroid-native --example shim_table -- > "$work/implemented.txt" 2>/dev/null
sed 's/@.*//' "$work/implemented.txt" | sort -u > "$work/impl.txt"
grep -o '^    "[^"]*"' crates/native/src/shim/hostforwards_gen.rs | tr -d ' "' | sort -u > "$work/host.txt"
comm -12 "$work/impl.txt" "$work/host.txt" > "$work/both.txt"
on_both=$(wc -l < "$work/both.txt")
echo "shim table precedence: $on_both name(s) sit on both the implemented rung and the generated host column"
if [ "$on_both" -eq 0 ]; then
  echo "shim table precedence: FAILED: no name sits on both rungs, so this row would pass without measuring a shadow"
  exit 1
fi

mapfile -t names < "$work/both.txt"
if cargo run -q -p anyandroid-native --example shim_precedence -- "${names[@]}" > "$work/out.txt" 2>&1; then
  grep 'verdict' "$work/out.txt" | sed 's/^/  /'
  echo "shim table precedence: every one of the $on_both names answered by the rung that implements it, and the two names that are the host's and a trap's answered by theirs"
else
  cat "$work/out.txt" | sed 's/^/  /'
  echo "shim table precedence: FAILED: a name this slice implements was answered by a lower rung"
  exit 1
fi

# The two other rungs, named so the row cannot pass by measuring only the first: a host-only name answers the host's
# address and a trapped name answers neither this slice's nor the host's.
cargo run -q -p anyandroid-native --example shim_precedence -- vfprintf glClear > "$work/other.txt" 2>&1
grep -q 'vfprintf: .* the host.s$' "$work/other.txt" || { echo "shim table precedence: FAILED: vfprintf was not answered by the host"; cat "$work/other.txt"; exit 1; }
grep -q 'glClear: .* another rung$' "$work/other.txt" || { echo "shim table precedence: FAILED: glClear was not answered by the trap rung"; cat "$work/other.txt"; exit 1; }
echo "shim table precedence: vfprintf answers the host's own address and glClear answers the trap rung, so all three rungs are exercised"
