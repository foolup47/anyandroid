#!/bin/bash
# Does the sysconf answer test fail when the answer stops reading its arguments? (docs/DECISIONS.md entry 725)
#
# The defect: 724's test was named "the two measured codes answer from the numbers given" and it drove `answer` with 4096 and
# 8 - the values a hardcoded answer would return. An `answer` that ignored both arguments and returned those two constants
# passed all three tests, so the test that exists to prove the values are read could not prove it.
#
# What this row does: patches `answer` to ignore both arguments and return 4096 and 8, runs the crate's winconf tests twice -
# once with the test body 724 shipped, which must stay green, and once with the body this tree ships, which must red - then
# restores the file from a copy taken before the first patch and checks the tests are green again. It reads the counts from
# cargo's own `test result:` line, so the numbers it prints are the ones cargo printed on this host.
#
# It can fail for the reason it names: if the tree's test passes under the hardcode, the second run's expected failure is
# missing and the row exits non-zero naming that; if the restore is wrong, the third run does not print 0 failed.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

# The row writes into a checkout of its own, never into the tree the pass certifies. It used to patch the tracked file and
# restore it in a trap, which is safe until a chunk is killed: KILL runs no trap, so the patched file survives, the next row
# reads it, and every row after it in that tree is a false green. A worktree at HEAD costs a second and leaves the certified
# tree's `git status` empty whatever happens to this row (docs/DECISIONS.md entry 793).
work=$(mktemp -d)
tree="$work/tree"
git worktree add --detach "$tree" HEAD >/dev/null 2>&1 || {
  echo "winconf bites: FAILED: the row could not make a worktree at HEAD, so it has nowhere to write that is not the certified tree" >&2
  rm -rf "$work"; exit 1; }
export CARGO_TARGET_DIR="$work/target"
cd "$tree"
src=crates/native/src/shim/winconf.rs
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

# The hardcode: both parameters are shadowed with the constants 724's test used, so the function's answers no longer depend
# on what it is given.
python3 - "$src" <<'PY'
import sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
old = "pub fn answer(name: i32, page_size: u64, processors: u32) -> Option<i64> {\n    match name {"
new = ("pub fn answer(name: i32, page_size: u64, processors: u32) -> Option<i64> {\n"
       "    let (page_size, processors) = (4096u64, 8u32);\n"
       "    let _ = (&page_size, &processors);\n"
       "    match name {")
if text.count(old) != 1:
    raise SystemExit("winconf bites: the answer function is not the shape this row patches")
open(path, "w", encoding="utf-8").write(text.replace(old, new))
PY

counts() { grep -m1 '^test result:' "$out" | sed -e 's/^test result: [A-Za-z]*\. //' -e 's/; 0 ignored.*//' -e 's/; [0-9]* measured.*//' -e 's/; [0-9]* filtered out.*//'; }
run_tests() { cargo test -p anyandroid-native --lib shim::winconf >"$out" 2>&1 || true; counts; }

# 1. 724's body, on the hardcode: it must pass, which is the defect this entry fixes.
python3 - "$src" <<'PY'
import sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
new_body = text[text.index("        // Deliberately not the plausible constants"):text.index("    }\n\n    #[test]\n    fn a_code_this_platform_does_not_answer")]
old_body = ("        assert_eq!(answer(SC_PAGESIZE, 4096, 8), Some(4096));\n"
            "        assert_eq!(answer(SC_NPROCESSORS_ONLN, 4096, 8), Some(8));\n"
            "        assert_eq!(answer(SC_NPROCESSORS_CONF, 4096, 8), Some(8));\n")
open(path, "w", encoding="utf-8").write(text.replace(new_body, old_body))
PY
first=$(run_tests)
echo "winconf bites: 724's test body against an answer that ignores both arguments: $first"
case "$first" in
    "3 passed; 0 failed") ;;
    *) echo "winconf bites: FAILED: 724's body did not pass on the hardcode ($first), so the defect this row reproduces is not the one described" >&2; exit 1 ;;
esac

# 2. This tree's body, on the same hardcode: it must red on the test that names the values.
cp "$backup" "$src"
python3 - "$src" <<'PY'
import sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
old = "pub fn answer(name: i32, page_size: u64, processors: u32) -> Option<i64> {\n    match name {"
new = ("pub fn answer(name: i32, page_size: u64, processors: u32) -> Option<i64> {\n"
       "    let (page_size, processors) = (4096u64, 8u32);\n"
       "    let _ = (&page_size, &processors);\n"
       "    match name {")
open(path, "w", encoding="utf-8").write(text.replace(old, new))
PY
second=$(run_tests)
echo "winconf bites: this tree's test against the same answer: $second"
case "$second" in
    "2 passed; 1 failed") ;;
    *) echo "winconf bites: FAILED: this tree's test did not red on a hardcoded answer ($second) - it cannot fail on what it is named for" >&2; exit 1 ;;
esac
grep -q 'the_two_measured_codes_answer_from_the_numbers_given' "$out" || {
    echo "winconf bites: FAILED: the test that failed is not the one that names the values" >&2; exit 1; }

# 3. The file is back: the tests must be green on the tree as committed.
cp "$backup" "$src"
third=$(run_tests)
echo "winconf bites: the answer restored, this tree's test: $third"
case "$third" in
    "3 passed; 0 failed") ;;
    *) echo "winconf bites: FAILED: the restored tree does not pass ($third)" >&2; exit 1 ;;
esac
