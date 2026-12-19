#!/bin/bash
# The two mutations that prove the column check can fail for the reason it names (docs/DECISIONS.md entry 596).
#
# A check that cannot fail is the defect this repository keeps finding, and the column check had one: a case gutted until
# it wrote nothing at all reached the "declares nothing" branch with its declaration intact and passed, so removing the
# only write from one of these small cases was a green edit. Removing one of two writes did red. Both are asserted here,
# against a copy in a work directory, so the proof is a command rather than a sentence in an entry.
#
#   scripts/arm64-case-columns-mutations.sh    -> exits 0 only if the baseline is green and both mutations red
set -u
cd "$(dirname "$0")/.." || exit 1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=fixtures/arm64/b5a/cases.s
oracle=fixtures/arm64/b5a/prebuilt/oracle.txt
cp "$src" "$work/base.s"
cp "$oracle" "$work/oracle.txt"
cp "$oracle" "$work/ours.txt"

status=0
if python3 scripts/case-columns.py "$work/base.s" "$work/oracle.txt" "$work/ours.txt" >"$work/base.log" 2>&1; then
  echo "mutations: the unmodified fixture is green, as it must be to make the two mutations meaningful"
else
  echo "FAILED: the unmodified fixture is not green, so neither mutation below would mean anything: $(tail -1 "$work/base.log")"
  exit 1
fi

# Mutation one: one write removed from a case that still writes another.
cp "$src" "$work/one.s"
python3 - "$work/one.s" <<'PY'
import sys
p = sys.argv[1]
text = open(p).read()
old = "case_ldst_offset:\n    adr x9, in\n    ldr q0, [x9, #16]\n    adr x10, vec\n    str q0, [x10, #16]\n    ldr x0, [x10, #16]\n"
new = "case_ldst_offset:\n    adr x9, in\n    ldr q0, [x9, #16]\n    adr x10, vec\n    str q0, [x10, #16]\n"
assert old in text
open(p, "w").write(text.replace(old, new, 1))
PY
if python3 scripts/case-columns.py "$work/one.s" "$work/oracle.txt" "$work/ours.txt" >"$work/one.log" 2>&1; then
  echo "FAILED: removing one of two writes from case_ldst_offset did not red, so the missing check is not running"
  status=1
else
  echo "mutations: one write removed from a case that still writes another reds: $(grep -m1 'declares columns' "$work/one.log")"
fi

# Mutation two: the only write removed from a case that writes nothing else.
cp "$src" "$work/only.s"
python3 - "$work/only.s" <<'PY'
import sys
p = sys.argv[1]
text = open(p).read()
i = text.index("case_umov_b:")
j = text.index("case_", i + 1)
segment = text[i:j]
lines = [l for l in segment.split("\n") if not l.strip().startswith("umov")]
open(p, "w").write(text[:i] + "\n".join(lines) + text[j:])
PY
if python3 scripts/case-columns.py "$work/only.s" "$work/oracle.txt" "$work/ours.txt" >"$work/only.log" 2>&1; then
  echo "FAILED: removing the only write from case_umov_b did not red, so a case gutted until it writes nothing passes with its declaration intact"
  status=1
else
  echo "mutations: the only write removed from a case that writes nothing else reds: $(grep -m1 'declares columns' "$work/only.log")"
fi

if [ "$status" -eq 0 ]; then
  echo "mutations: the baseline is green and both mutations red, so the missing check fires on the edit that used to pass"
fi
exit "$status"
