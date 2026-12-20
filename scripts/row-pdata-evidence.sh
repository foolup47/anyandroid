#!/bin/bash
# Does a rejected .pdata entry print the bytes it read, and does this row read them as values?
#
# The evidence line existed and printed nothing on the run it was written for, because its list was cleared at the top of
# the next entry and printed only after the loop, so it survived exactly one entry. Nothing required the line, so the
# regression stayed green (docs/DECISIONS.md entry 448). This row runs the example against synthetic images whose entries
# must be rejected and requires the evidence line to name the code count, the whole slot array and every code it read.
#
# Why it parses instead of matching whole lines: the first form of this row asserted the evidence line as one literal
# string, so a correct change to the emitter's output - the rows in a different order, a CFA stated for a frame that
# allocates - reddened the row even though every value it carried was still right. A row that pins the shape of a
# sentence cannot see a defect in the numbers. So the count, each slot word and each code's offset, operation and info
# are read as numbers and compared as numbers, and the parser itself is checked against a deliberately wrong array and a
# deliberately wrong code, so a row that has stopped comparing anything fails here rather than passing quietly
# (docs/DECISIONS.md entry 460).
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/pdata-evidence
mkdir -p "$out"
failures=0
fail() { echo "pdata evidence: FAILED: $1"; failures=$((failures + 1)); }
python3 scripts/make-pdata-image.py "$out" > /dev/null
run() { cargo run -q -p anyandroid-native --example windows_pdata -- "$out/$1" 2>&1 || true; }
rejected=$(run synthetic-pdata-bad-order.exe)
offset=$(run synthetic-pdata-bad-offset.exe)
printf '%s' "$rejected" > "$out/rejected.txt"
printf '%s' "$offset" > "$out/offset.txt"
# The evidence has to be above the failure it explains, or a reader meets the rule before the bytes.
evidence_line=$(grep -n 'windows-pdata: evidence:' "$out/rejected.txt" | head -1 | cut -d: -f1)
failure_line=$(grep -n 'windows-pdata: FAILED:' "$out/rejected.txt" | head -1 | cut -d: -f1)
if [ -n "$evidence_line" ] && [ -n "$failure_line" ] && [ "$evidence_line" -lt "$failure_line" ]; then
  echo "pdata evidence: the evidence line comes before the failure it explains"
else
  fail "the evidence line does not come before the failure line, or one of them is missing"
fi
# The values, read out of the line the example printed and compared as numbers.
if ! python3 - "$out/rejected.txt" "$out/offset.txt" <<'PY'
import re
import sys

# The evidence line, as the fields it carries rather than as the sentence it is: the entry, the code count, the slot
# array and the codes read. A change to the wording fails the match, and the reader then sees this pattern next to it.
EVIDENCE = re.compile(
    r"^windows-pdata: evidence: entry (?P<entry>\d+): (?P<count>\d+) code\(s\), "
    r"the array is \[(?P<slots>[^\]]*)\], and it read codes \[(?P<codes>[^\]]*)\]$",
    re.M,
)
CODE = re.compile(r"^offset (?P<offset>\d+) op (?P<op>0x[0-9a-f]+) info (?P<info>0x[0-9a-f]+)$")
# The position rule's refusal, as the two numbers it names and the word it uses. A rule that changes its word or its
# numbers is a rule that changed, and this reads the change rather than pinning the sentence around it.
POSITION = re.compile(
    r"the code at offset (?P<offset>\d+) lies past the prologue's (?P<prolog>\d+) byte\(s\)"
)


def read(text, entry=0):
    """The values one evidence line carries, or a reason it could not be read."""
    for match in EVIDENCE.finditer(text):
        if int(match["entry"]) != entry:
            continue
        slots = [int(word, 16) for word in match["slots"].split()]
        codes = []
        for item in match["codes"].split(";"):
            item = item.strip()
            if not item:
                continue
            found = CODE.match(item)
            if found is None:
                return None, "a code read as {!r}, which is not offset/op/info".format(item)
            codes.append((int(found["offset"]), int(found["op"], 16), int(found["info"], 16)))
        return (int(match["count"]), slots, codes), None
    return None, "no evidence line for entry {}".format(entry)


def main():
    rejected = open(sys.argv[1], encoding="utf-8").read()
    position = open(sys.argv[2], encoding="utf-8").read()
    failures = []

    def check(label, got, want):
        if got == want:
            print("pdata evidence: {}".format(label))
        else:
            failures.append("{}: read {!r}, and the image states {!r}".format(label, got, want))

    values, error = read(rejected)
    if values is None:
        failures.append(error)
    else:
        count, slots, codes = values
        check("the code-count image's entry announces 2 codes", count, 2)
        check("the code-count image's slot array is 0x0202 then 0x0203", slots, [0x0202, 0x0203])
        check(
            "the code-count image's one code read is offset 2, operation 0x2, info 0x0",
            codes,
            [(2, 0x2, 0x0)],
        )

    values, error = read(position)
    if values is None:
        failures.append(error)
    else:
        count, slots, codes = values
        check("the position image's entry announces 1 code", count, 1)
        check("the position image's slot array is 0x0230", slots, [0x0230])
        check("the position image's rejection read no code at all", codes, [])
    found = POSITION.search(position)
    if found is None:
        failures.append("the position rule's refusal names no offset and no prologue length")
    else:
        check(
            "the position rule refused offset 48 in a 16-byte prologue, with the word past",
            (int(found["offset"]), int(found["prolog"])),
            (48, 16),
        )

    # The parser's own guard: the same reader, over the same line, with one slot word and one code changed. If either
    # comes back equal to what the image states, this row has stopped comparing anything and says so.
    if values is not None:
        wrong_slot = rejected.replace("0x0202", "0x0203", 1)
        if wrong_slot == rejected:
            failures.append("the slot mutation did not apply, so the parser was not tested")
        else:
            changed, _ = read(wrong_slot)
            if changed is not None and changed[1] == [0x0202, 0x0203]:
                failures.append("the parser read a mutated slot array as the image's own")
            else:
                print("pdata evidence: a mutated slot word is not read as the image's array")
        wrong_code = rejected.replace("offset 2 op", "offset 3 op", 1)
        if wrong_code == rejected:
            failures.append("the code mutation did not apply, so the parser was not tested")
        else:
            changed, _ = read(wrong_code)
            if changed is not None and changed[2] == [(2, 0x2, 0x0)]:
                failures.append("the parser read a mutated code as the code the image states")
            else:
                print("pdata evidence: a mutated code is not read as the code the image states")

    for failure in failures:
        print("pdata evidence: FAILED: {}".format(failure))
    return 1 if failures else 0


sys.exit(main())
PY
then
  fail "the evidence line does not carry the values the image states, listed above"
fi
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "pdata evidence: both rejecting images carry the bytes they read, and this row compares them as values"
