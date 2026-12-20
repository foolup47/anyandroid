#!/usr/bin/env bash
# Every public unsafe function documents its safety contract, or is on the checked-in baseline. A ratchet: the row
# fails when the population grows and when a baseline entry has been resolved and not removed, so the count only moves
# one way (docs/DECISIONS.md entry 298).
#
# The comparison is over paths, and a path has more than one spelling: the first Windows run of this row reported 72 new
# findings and 72 resolved entries, the same functions on both sides, because the walk spelled them with backslashes and
# the baseline with forward slashes (docs/DECISIONS.md entry 326). Both sides are normalised now, and the four cases
# below run on every invocation so the row proves which difference it is looking at instead of printing two lists of the
# same names.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

out=$(python3 scripts/unsafe-safety-docs.py .) || {
  echo "unsafe safety docs: the population moved against the baseline"
  echo "$out"
  exit 1
}
echo "$out" | tail -1

baseline=scripts/unsafe-safety-baseline.txt
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
python3 - "$baseline" "$d" <<'PY'
import sys
source, out = sys.argv[1], sys.argv[2]
lines = open(source).read().split("\n")
data = [line for line in lines if line and not line.startswith("#")]


def write(name, body):
    with open("%s/%s" % (out, name), "w") as handle:
        handle.write("\n".join(body) + "\n")


# The Windows shape: every entry written with the other separator.
write("flipped.txt", [line.replace("/", "\\") if line and not line.startswith("#") else line for line in lines])
# The other spelling difference: the same entries with a leading "./".
write("dotted.txt", ["./" + line if line and not line.startswith("#") else line for line in lines])
# A genuine new finding: one entry missing.
write("minus.txt", data[:-1])
# A genuine resolved entry: one entry that is not in the tree.
write("plus.txt", data + ["crates/absent.rs\tabsent_fn"])
PY

# 1. A baseline written with the other separator passes, and says how many entries it normalised.
flipped=$(python3 scripts/unsafe-safety-docs.py . --baseline "$d/flipped.txt") || {
  echo "unsafe safety docs: a baseline written with the other path separator did not pass, so the comparison is still
  reading the separator as a difference"; echo "$flipped"; exit 1; }
grep -q 'baseline entr(ies) were written with a different path separator and were normalised' <<< "$flipped" || {
  echo "unsafe safety docs: the other separator passed without saying it normalised anything, so a reader cannot tell
  the two apart"; echo "$flipped"; exit 1; }

# 2. A spelling difference that is not a separator is named as a comparison, not reported as a finding.
dotted=$(python3 scripts/unsafe-safety-docs.py . --baseline "$d/dotted.txt" || true)
grep -q 'share a file name and a function name, so the two sides may be spelling the same path' <<< "$dotted" || {
  echo "unsafe safety docs: a path spelled with a leading ./ was reported as a finding and not as a spelling"; echo "$dotted"; exit 1; }

# 3. A missing baseline entry fails, and names the finding rather than the comparison.
set +e
minus=$(python3 scripts/unsafe-safety-docs.py . --baseline "$d/minus.txt"); minus_rc=$?
set -e
[ "$minus_rc" = 1 ] || { echo "unsafe safety docs: a baseline missing an entry passed with exit $minus_rc"; exit 1; }
grep -q 'is not on the baseline' <<< "$minus" || { echo "unsafe safety docs: a missing entry did not name the finding"; echo "$minus"; exit 1; }
echo "$minus" | tail -1 | sed 's/^/unsafe safety docs: case missing an entry: /'

# 4. A baseline entry the tree no longer supports fails, and names the entry.
set +e
plus=$(python3 scripts/unsafe-safety-docs.py . --baseline "$d/plus.txt"); plus_rc=$?
set -e
[ "$plus_rc" = 1 ] || { echo "unsafe safety docs: a baseline holding an unsupported entry passed with exit $plus_rc"; exit 1; }
grep -q 'has a contract now and is still on the baseline' <<< "$plus" || {
  echo "unsafe safety docs: an unsupported entry did not name the entry"; echo "$plus"; exit 1; }
echo "$plus" | tail -1 | sed 's/^/unsafe safety docs: case holding an unsupported entry: /'

echo "unsafe safety docs: the ratchet passes, the other separator is normalised and said so, a spelling difference is named as one, and both directions of drift fail"
