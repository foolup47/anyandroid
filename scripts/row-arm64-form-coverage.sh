#!/usr/bin/env bash
# Every form the builder covers is exercised by a committed case whose golden is behind it (docs/DECISIONS.md entry 627).
#
# Why this row: the builder's covered set was disclosed in prose and nothing checked it. Deleting `rbit w5, w0` from the
# fixture would have left the row green with the form proved by nothing, and a form added to the builder without a case
# would have entered with no case behind it at all. This row asks the question from the code's side: the list the builder
# publishes (COVERED, in crates/arm64/src/block.rs) is read here, and every entry must appear in the committed case bytes.
# The list is itself tied to the builder by the unit test `every_covered_form_is_built`, which builds a word for each entry
# and fails if the builder refuses it - so a form cannot enter the list without being covered, and cannot be covered
# without a case exercising it.
#
# Both directions are exercised on every run: blanking every word that matches one form must red naming that form, and
# dropping an entry from the list while the case still exercises it must stay green.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
work=$PWD/target/arm64-form-coverage
mkdir -p "$work"
failures=0
fail() { echo "arm64 form coverage: FAILED: $1"; failures=$((failures + 1)); }
cases=fixtures/arm64/block-b1a/prebuilt
if [ ! -f "$cases/pins.txt" ]; then
  echo "arm64 form coverage: FAILED: $cases has no pins.txt, so nothing says which bytes these are"
  exit 1
fi
(cd "$cases" && sha256sum -c pins.txt > "$work/pins.txt" 2>&1) || { sed 's/^/arm64 form coverage: /' "$work/pins.txt"; exit 1; }

check() {
  # check <block.rs> <case bytes...>: prints one line per covered form and returns non-zero when one has no case word.
  local source=$1; shift
  python3 - "$source" "$@" <<'PY'
import re, struct, sys
source = open(sys.argv[1]).read()
start = source.index("pub const COVERED")
end = source.index("];", start)
# `\(\s*` rather than `\(`: rustfmt splits a row whose name is long across lines, and a parser that needs the name on the
# same line as the bracket silently drops those rows - it counted 99 of the 101 the builder publishes (entry 677).
forms = re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([A-Z_0-9 |]+),?\s*\)', source[start:end])
words = []
for path in sys.argv[2:]:
    data = open(path, 'rb').read()
    words += [struct.unpack_from('<I', data, i)[0] for i in range(0, len(data) - 3, 4)]
missing = []
for name, mask, value, _sp_fields in forms:
    mask, value = int(mask.replace('_', ''), 16), int(value.replace('_', ''), 16)
    hits = sum(1 for w in words if (w & mask) == (value & mask))
    if hits:
        print("arm64 form coverage: %-10s %d word(s) in the committed cases" % (name, hits))
    else:
        missing.append(name)
if missing:
    print("arm64 form coverage: FAILED: the builder covers %s and no committed case executes %s" % (
        ", ".join(missing), "it" if len(missing) == 1 else "them"))
    sys.exit(1)
print("arm64 form coverage: %d covered form(s), every one exercised by a committed case" % len(forms))
PY
}

# A row that parses nothing is green: the parser finds entries with a regex, so a change to the const's shape would make it
# count zero forms and pass. The number it must match comes from the code, not from this file: a unit test prints
# `covered forms: N` from COVERED.len(), and the parsed count has to equal it.
cargo test -q -p anyandroid-arm64 --lib covered_forms_count -- --nocapture > "$work/count.txt" 2>&1 || {
  sed 's/^/arm64 form coverage: /' "$work/count.txt"; fail "the count test did not run, so the parsed count has nothing to match"; }
reported=$(sed -n 's/^covered forms: \([0-9]*\)$/\1/p' "$work/count.txt" | head -1)
if [ -z "$reported" ] || [ "$reported" -eq 0 ]; then
  fail "the code did not report a covered-form count, so the parser's count cannot be checked against it"
fi
# The coverage check runs over every committed case in the tree, not only block-b1a: the cases for the unscaled loads and
# stores live in b5c's `cases.text`, and a row that reads one directory reports a form as unexercised while the case for it
# sits two directories away (docs/DECISIONS.md entry 676). The count under the old single-directory reading is printed
# beside the new one so the change is visible rather than silent.
rm -rf "$work/cases-all" && mkdir -p "$work/cases-all"
n=0
for d in fixtures/arm64/*/prebuilt; do
  for f in "$d"/case*.bin "$d"/cases.text; do
    [ -f "$f" ] || continue
    n=$((n + 1))
    cp "$f" "$work/cases-all/$(basename "$(dirname "$d")")-$(basename "$f")"
  done
done
if [ "$n" -eq 0 ]; then
  fail "no committed case bytes were found under fixtures/arm64/*/prebuilt, so nothing was checked"
fi
old_count=$(check crates/arm64/src/block.rs "$cases"/case*.bin 2>&1 | tail -1 || true)
echo "arm64 form coverage: the old reading, block-b1a alone: $old_count"
echo "arm64 form coverage: the new reading, $n case file(s) from every fixture"
if ! check crates/arm64/src/block.rs "$work/cases-all"/* > "$work/coverage.txt" 2>&1; then
  sed 's/^/arm64 form coverage: /' "$work/coverage.txt"
  fail "a form the builder covers has no committed case"
else
  tail -2 "$work/coverage.txt"
  parsed=$(sed -n 's/^arm64 form coverage: \([0-9]*\) covered form(s), every one exercised by a committed case$/\1/p' "$work/coverage.txt" | head -1)
  if [ "${parsed:-0}" != "$reported" ]; then
    fail "the parser found ${parsed:-0} covered form(s) and the code holds $reported, so the row is classifying a different list than the builder publishes"
  fi
fi

# The refusals: with every `ret` in every case blanked, the only form that may go missing is `ret`. Blanking one file and
# checking against that file alone named nine forms, which is what a mutation that is not specific to the form it names
# looks like: the row has to be run over the whole case set with the blanked copies among them, or it is measuring the
# absence of a file rather than the absence of a form.
python3 - "$work/cases-all" "$work" <<'PY'
import struct, sys, pathlib
cases, work = sys.argv[1], sys.argv[2]
for path in pathlib.Path(cases).iterdir():
    data = bytearray(path.read_bytes())
    changed = 0
    for i in range(0, len(data) - 3, 4):
        w, = struct.unpack_from("<I", data, i)
        if w == 0xd65f03c0:  # ret
            struct.pack_into("<I", data, i, 0xd503201f)  # nop
            changed += 1
    if changed:
        out = pathlib.Path(work) / ("blanked-" + path.name)
        out.write_bytes(bytes(data))
        print("blanked %s: %d ret word(s)" % (path.name, changed))
PY
blanked=$(ls "$work"/blanked-*.bin 2>/dev/null | wc -l)
if [ "$blanked" -eq 0 ]; then
  fail "the blanking mutation could not be built, so the refusal this row is for was not exercised"
else
  # The blanked copies stand in for their originals, and every other case stays: the row runs over the whole set.
  rm -rf "$work/cases-blanked" && cp -r "$work/cases-all" "$work/cases-blanked" && for f in "$work"/blanked-*; do cp "$f" "$work/cases-blanked/${f##*/blanked-}"; done
  if check crates/arm64/src/block.rs "$work/cases-blanked"/* > "$work/blanked.txt" 2>&1; then
    fail "every ret in every case was blanked and the row was still satisfied, so it does not notice a form losing its only case"
  else
    missing=$(grep -m1 'no committed case' "$work/blanked.txt" | sed 's/^arm64 form coverage: FAILED: the builder covers //; s/ and no committed case executes.*//')
    if [ "$missing" = "ret" ]; then
      echo "arm64 form coverage: blanking every ret in every case reds naming exactly the one form it removed"
    else
      fail "blanking every ret named '$missing' instead of 'ret', so the mutation is not specific to the form it removes"
    fi
  fi
fi

# The new reading has to be able to see the case it was widened for, and the old one has to be shown not to: the coverage
# output names `ldur_x` with a count under the new reading, and the old single-directory reading reds naming it.
if grep -q '^arm64 form coverage: ldur_x *[1-9]' "$work/coverage.txt"; then
  echo "arm64 form coverage: the widened reading sees ldur_x in the committed cases, which block-b1a alone did not carry"
else
  fail "the widened reading does not name ldur_x with a count, so it does not see the case it was widened for"
fi
case "$old_count" in
  *ldur_x*) echo "arm64 form coverage: the old reading reds naming ldur_x, so the two readings really differ" ;;
  *) fail "the old single-directory reading did not name ldur_x, so the before-and-after comparison is not showing the change" ;;
esac

# And the other direction: a form dropped from the list while the case still exercises it stays green, because the row
# asserts coverage of what the builder claims, not the presence of a fixed list.
sed '/("b", 0xfc00_0000, 0x1400_0000, 0),/d' crates/arm64/src/block.rs > "$work/without-b.rs"
if check "$work/without-b.rs" "$work/cases-all"/* > "$work/without-b.txt" 2>&1; then
  echo "arm64 form coverage: a form dropped from the list is accepted, which is right: the row checks what the builder claims"
else
  fail "dropping a form from the list reddened the row, so it is checking a fixed list rather than the builder's own"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 form coverage: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 form coverage: every form the builder covers is exercised by a committed case, and both directions are exercised"
