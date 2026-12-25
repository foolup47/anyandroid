#!/bin/bash
# Do the locale-name tests fail when the answer stops being the C locale's three names? (docs/DECISIONS.md entry 727)
#
# The defect this row exists for: the locale family was bound to a refusal on Windows, so the guest stopped at newlocale. The
# fix answers for the C locale and refuses every other name, and the tests that carry that claim have to fail in both
# directions - a predicate that accepted every name must red, and a predicate that accepted none must red. A test that only
# asserts "C is accepted" passes on the first of those, which is the mistake entry 725 fixed in the sysconf test.
#
# What this row does: patches `accepts` in crates/native/src/shim/winlocale.rs twice, runs the crate's winlocale tests under
# each, and restores the file from a copy taken before the first patch. It reads cargo's own `test result:` line.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

# The row writes in a checkout of its own, never into the tree the pass certifies: it patches a tracked file, and a trap does
# not run when a chunk is killed, so the patched file would survive and every row after it would read a file that is not the
# committed one (docs/DECISIONS.md entry 793). The worktree is at HEAD, and its own target directory keeps cargo out of the
# certified tree's build.
work=$(mktemp -d)
tree="$work/tree"
git worktree add --detach "$tree" HEAD >/dev/null 2>&1 || {
  echo "winlocale names: FAILED: the row could not make a worktree at HEAD, so it has nowhere to write that is not the certified tree" >&2
  rm -rf "$work"; exit 1; }
export CARGO_TARGET_DIR="$work/target"
cd "$tree"
src=crates/native/src/shim/winlocale.rs
backup=$(mktemp)
out=$(mktemp)
cp "$src" "$backup"
cleanup() {
  cp "$backup" "$src" 2>/dev/null || true
  rm -f "$backup" "$out"
  cd "$OLDPWD" 2>/dev/null || cd /
  git -C "$(dirname "$0")/.." worktree remove --force "$tree" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

counts() { grep -m1 '^test result:' "$out" | sed -e 's/^test result: [A-Za-z]*\. //' -e 's/; 0 ignored.*//' -e 's/; [0-9]* measured.*//' -e 's/; [0-9]* filtered out.*//'; }
run_tests() { cargo test -p anyandroid-native --lib winlocale >"$out" 2>&1 || true; counts; }

patch_accepts() { # replacement body
  python3 - "$src" "$1" <<'PY'
import sys
path, body = sys.argv[1], sys.argv[2]
text = open(path, encoding="utf-8").read()
start = text.index("pub fn accepts(name: &[u8]) -> bool {")
end = text.index("\n}\n", start) + len("\n}\n")
new = "pub fn accepts(name: &[u8]) -> bool {\n    let _ = name;\n" + body + "\n}\n"
open(path, "w", encoding="utf-8").write(text[:start] + new + text[end:])
PY
}

# 1. A predicate that accepts every name must red: it is the shim inventing a locale.
patch_accepts "    true"
first=$(run_tests)
echo "winlocale names: a predicate that accepts every name: $first"
case "$first" in
    *"failed") ;;
    *) echo "winlocale names: FAILED: accepting every locale name left the tests green ($first) - they cannot fail on what they are named for" >&2; exit 1 ;;
esac

# 2. A predicate that accepts none must red too: it is the refusal this cut exists to remove.
cp "$backup" "$src"
patch_accepts "    false"
second=$(run_tests)
echo "winlocale names: a predicate that accepts no name: $second"
case "$second" in
    *"failed") ;;
    *) echo "winlocale names: FAILED: refusing every locale name left the tests green ($second)" >&2; exit 1 ;;
esac

# 3. Restored, the tests are green and nothing failed.
cp "$backup" "$src"
third=$(run_tests)
echo "winlocale names: the predicate restored: $third"
case "$third" in
    *"0 failed") ;;
    *) echo "winlocale names: FAILED: the restored tree does not pass ($third)" >&2; exit 1 ;;
esac
