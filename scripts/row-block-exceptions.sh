#!/usr/bin/env bash
# The declared exceptions of the block guard, tested on a tree small enough to read (docs/DECISIONS.md entry 474).
#
# The behaviour this row exists for: a fence may quote a line a later bundle changed, and the guard has to be told which
# line and why - without that becoming a way to silence a quote that is fine. So the row builds a three-entry tree and a
# one-line log, checks that a declared exception turns the failing entries green, and then mutates the exception file
# once per rule the guard states, because a rule with no mutation behind it is a sentence rather than a check
# (docs/DECISIONS.md entry 285 and the entries it names).
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
set -Euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
checks=0
fail() {
  echo "block-exceptions: FAILED: $*"
  failures=$((failures + 1))
}
ok() {
  checks=$((checks + 1))
  echo "block-exceptions: ok: $*"
}

mkdir -p "$work/docs"
cat > "$work/docs/DECISIONS.md" <<'ENTRIES'
## 1. An entry whose fence quotes a line the log no longer prints

```
check: the old name: ok
check: a line that is still printed: ok
```

## 2. An entry whose block is intact

```
check: a line that is still printed: ok
```

## 3. An entry with two lines nothing prints any more

```
check: the old name: ok
check: a line nothing prints any more: ok
```

## 4. An entry above the ceiling

```
check: the old name: ok
```
ENTRIES
printf 'check: a line that is still printed: ok\n' > "$work/log.txt"
printf '# no exceptions at all\nceiling 4\n' > "$work/none.txt"
printf 'ceiling 3\n1\tlog\tcheck: the old name: ok\trenamed by a later bundle\n' > "$work/one.txt"

# Run the guard over the fixture tree with the given exception file and entries; $out holds what it printed, $rc its exit.
out=""
rc=0
strip_cr() {
  tr -d '\r'
}
run() {
  local exceptions=$1
  shift
  # The CR is stripped here because the guard's output arrives with CRLF on a Windows host, and a line compared whole then
  # ends in a byte the expected line does not have - which is how this row printed the right counts and read them as a
  # mismatch on that host (docs/DECISIONS.md entry 476).
  # The supersessions file is the real one by default, and it names entries in the real document: this row runs the guard
  # against a synthetic document, so it passes an empty supersessions file and the ceiling rule is the one under test
  # (docs/DECISIONS.md entry 498).
  : > "$work/no-supersessions.txt"
  out=$(python3 scripts/entry-blocks.py "$work/docs/DECISIONS.md" "$work/log.txt" --kind log --exceptions "$exceptions" --supersessions "$work/no-supersessions.txt" "$@" 2>&1 | strip_cr)
  rc=$?
}

# 1. Without a declaration the entry fails on the line nothing prints, which is the state the guard was in before this
# file existed and the reason the row exists: the exception is what makes it green, not a weaker check.
run "$work/none.txt" --entry 1 --entry 2
if [ "$rc" != 0 ] && [[ "$out" == *"entry block line not in the log: entry 1 of docs/DECISIONS.md"*"check: the old name: ok"* ]]; then
  ok "with no exception declared, entry 1 fails and the failure names the line nothing prints"
else
  fail "an entry quoting a line nothing prints passed with no exception declared: $out"
fi
# 2. With the one declaration the same two entries pass, and the run says which line it excused and why.
run "$work/one.txt" --entry 1 --entry 2
if [ "$rc" = 0 ] && [[ "$out" == *"entry block exceptions applied in entry 1: 1"* ]] && [[ "$out" == *"entry block exception: entry 1, excused: check: the old name: ok (renamed by a later bundle)"* ]]; then
  ok "one declared exception turns entry 1 green and the run prints the line and the reason it excused"
else
  fail "the declared exception did not turn entry 1 green with its reason printed: $out"
fi
# 3. The declaration excuses one line, not the block: entry 3 quotes the same renamed line and one more that nothing
# prints, and it still fails - on the line that is not declared.
printf 'ceiling 3\n1\tlog\tcheck: the old name: ok\trenamed by a later bundle\n3\tlog\tcheck: the old name: ok\trenamed by a later bundle\n' > "$work/three.txt"
run "$work/three.txt" --entry 1 --entry 3
if [ "$rc" != 0 ] && [[ "$out" == *"entry 3 of docs/DECISIONS.md"*"check: a line nothing prints any more: ok"* ]]; then
  ok "an exception excuses its own line only, and entry 3 still fails on the line it does not declare"
else
  fail "an exception excused more than its own line: $out"
fi
# 4. The counts add up: declared, applied, and the ceiling the file states. Compared whole, so a stray byte at the end of
# the line is a difference rather than something a wildcard swallows.
summary=$(grep -m1 '^entry block exceptions: .* ceiling ' <<<"$out" || true)
expected="entry block exceptions: 2 declared in $work/three.txt, 2 applied by the entries this run checked, 0 not reached by them, 0 for another kind, 0 refused, ceiling 3"
# The path is normalised on both sides because the two languages spell it differently on a Windows host: python resolves the
# mktemp path to `C:/Users/RUNNER~1/...` and bash holds the MSYS form, so the counts matched and the line did not
# (docs/DECISIONS.md entry 477).
path_form() {
  sed -E 's#(entry block exceptions: [0-9]+ declared in )[^,]*#\1<path>#'
}
if [ "$(printf '%s' "$summary" | path_form)" = "$(printf '%s' "$expected" | path_form)" ]; then
  ok "the run prints how many exceptions it declared, applied and refused, and the ceiling it read"
else
  fail "the exception counts do not read as declared, applied and refused: $summary"
fi
# And the normalisation is checked with the two spellings the two languages produce, so a path form cannot hide a count
# again: the same summary written two ways has to read the same, and the raw forms have to differ.
posix_form="entry block exceptions: 2 declared in /tmp/tmp.abc/three.txt, 2 applied by the entries this run checked, 0 not reached by them, 0 for another kind, 0 refused, ceiling 3"
windows_form="entry block exceptions: 2 declared in C:/Users/RUNNER~1/Temp/tmp.abc/three.txt, 2 applied by the entries this run checked, 0 not reached by them, 0 for another kind, 0 refused, ceiling 3"
if [ "$(printf '%s' "$posix_form" | path_form)" = "$(printf '%s' "$windows_form" | path_form)" ] && [ "$posix_form" != "$windows_form" ]; then
  ok "the same summary written with a POSIX path and with the form python gives on Windows reads the same, so a path is not read as a count"
else
  fail "the two path forms do not normalise to one reading, so a path form would still be read as a count"
fi
# 5. A line ending is not a difference. The same summary with CRLF has to read the same once the CR is stripped, and has to
# not read the same before - which is what makes the strip the thing that fixes it rather than a wildcard hiding it.
if [ "$(printf '%s\r' "$expected" | strip_cr)" = "$expected" ] && [ "$(printf '%s\r' "$expected")" != "$expected" ]; then
  ok "a CRLF summary reads as the same line once the CR is stripped, and does not before, so the strip is what makes it read"
else
  fail "the CR strip does not change what a CRLF summary reads as, so the line-ending defect would still be here"
fi

# 5. An exception naming an entry the document does not have is refused, so a typo cannot excuse nothing in silence.
printf 'ceiling 9\n9\tlog\tcheck: the old name: ok\tno such entry\n' > "$work/missing-entry.txt"
run "$work/missing-entry.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"docs/DECISIONS.md has no entry 9"* ]]; then
  ok "an exception for an entry the document does not have is refused by name"
else
  fail "an exception naming a missing entry was accepted: $out"
fi
# 6. An exception for a line the log does print is refused: that is the shape that would silence a quote that is fine.
printf 'ceiling 4\n2\tlog\tcheck: a line that is still printed: ok\tthis line is fine\n' > "$work/needed.txt"
run "$work/needed.txt" --entry 2
if [ "$rc" != 0 ] && [[ "$out" == *"the log this run produced prints the line entry 2 is excused"* ]]; then
  ok "an exception for a line the log prints is refused, so the file cannot silence a quote that is fine"
else
  fail "an exception for a line the log prints was accepted: $out"
fi
# 7. An exception with no reason is refused.
printf 'ceiling 4\n1\tlog\tcheck: the old name: ok\t\n' > "$work/no-reason.txt"
run "$work/no-reason.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"carries no reason"* ]]; then
  ok "an exception with no reason is refused"
else
  fail "an exception with no reason was accepted: $out"
fi
# 8. An exception naming a line the entry's fences do not carry is refused, because it would excuse nothing and the
# entry would still be checked against a line nobody wrote.
printf 'ceiling 4\n1\tlog\tcheck: a line nobody wrote: ok\ta typo\n' > "$work/typo.txt"
run "$work/typo.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"no log fence in entry 1 carries the line this exception names"* ]]; then
  ok "an exception naming a line the entry does not carry is refused"
else
  fail "an exception naming a line the entry does not carry was accepted: $out"
fi
# 9. An exception above the ceiling is refused, which is what stops this file being the way a new entry's quote is
# silenced instead of fixed.
printf 'ceiling 3\n4\tlog\tcheck: the old name: ok\ta new entry\n' > "$work/above.txt"
run "$work/above.txt" --entry 4
if [ "$rc" != 0 ] && [[ "$out" == *"entry 4 is above this file's ceiling of 3"* ]]; then
  ok "an exception above the ceiling is refused, naming the ceiling"
else
  fail "an exception above the ceiling was accepted: $out"
fi
# 10. A ceiling that is not an entry is refused, so the number the file is closed above is itself a checked value.
printf 'ceiling 12\n' > "$work/bad-ceiling.txt"
run "$work/bad-ceiling.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"ceiling of 12 is not an entry in docs/DECISIONS.md"* ]]; then
  ok "a ceiling that names no entry is refused"
else
  fail "a ceiling that names no entry was accepted: $out"
fi
# 11. A file with no ceiling at all is refused, because it then says nothing about which entries may be listed.
printf '1\tlog\tcheck: the old name: ok\tno ceiling here\n' > "$work/no-ceiling.txt"
run "$work/no-ceiling.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"declares 0 ceiling lines, and it needs exactly one"* ]]; then
  ok "a file with no ceiling is refused"
else
  fail "a file with no ceiling was accepted: $out"
fi
# 12. A record exception is refused here: a record quote is checked against the record, not against a log, so this file
# cannot be the place it is excused.
printf 'ceiling 4\n1\trecord\tcheck: the old name: ok\ta record quote\n' > "$work/record.txt"
run "$work/record.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"the kind is 'record'"* ]]; then
  ok "an exception for a record fence is refused, because this file excuses lines checked against a log"
else
  fail "an exception for a record fence was accepted: $out"
fi
# 13. A line with the wrong number of fields is refused rather than read as the nearest thing.
printf 'ceiling 4\n1\tlog\tcheck: the old name: ok\n' > "$work/three-fields.txt"
run "$work/three-fields.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"four tab-separated fields"* ]]; then
  ok "an exception line with three fields is refused"
else
  fail "an exception line with three fields was accepted: $out"
fi
# 14. A file that cannot be read is refused: a guard that treats a missing declaration file as "nothing declared" would
# fail the fences with no word about the file, which reads as a broken quote rather than a broken declaration.
run "$work/not-there.txt" --entry 1
if [ "$rc" != 0 ] && [[ "$out" == *"cannot be read, so no fence is excused"* ]]; then
  ok "an exception file that cannot be read is refused by name"
else
  fail "a missing exception file was treated as no exceptions: $out"
fi

# 15. The real file, against a log the tree can produce: the two declarations in scripts/entry-block-exceptions.txt are
# the lines entries 102 and 103 quote, so a rename of either the check or the count reddens this check rather than
# passing as a quote that is fine.
python3 - "$work" <<'PY'
import re
import sys

work = sys.argv[1]
text = open("docs/DECISIONS.md", encoding="utf-8").read()
starts = [(m.start(), int(m.group(1))) for m in re.finditer(r"(?m)^## (\d+)\.", text)]
found = {}
for position, (start, number) in enumerate(starts):
    end = starts[position + 1][0] if position + 1 < len(starts) else len(text)
    found[number] = text[start:end]
declared_rows = [
    fields
    for fields in (line.split("\t") for line in open("scripts/entry-block-exceptions.txt", encoding="utf-8"))
    if len(fields) == 4
]
# Every declared line has to be one the entry it names actually quotes, and the entry numbers come from the file rather
# than from a constant here: the file grows as entries are superseded, and a constant would either refuse a legitimate
# addition or, worse, pass while a declared line had drifted away from the block it names.
declared = [fields[2] for fields in declared_rows]
missing = []
for number, line in ((f[0], f[2]) for f in declared_rows):
    quoted = set()
    for m in re.finditer(r"```[^\n]*\n(.*?)```", found.get(int(number), ""), re.S):
        quoted.update(text for text in m.group(1).splitlines() if text.strip())
    if line not in quoted:
        missing.append(line)
open(work + "/real-declared.txt", "w", encoding="utf-8").write("\n".join(declared))
open(work + "/real-missing.txt", "w", encoding="utf-8").write("\n".join(missing))
PY
declared_count=$(grep -c . "$work/real-declared.txt" || true)
missing_count=$(grep -c . "$work/real-missing.txt" || true)
if [ "$declared_count" -ge 2 ] && [ "$missing_count" = "0" ]; then
  ok "all $declared_count lines declared in scripts/entry-block-exceptions.txt are lines the entries they name actually quote"
else
  fail "the declared exceptions are not the lines those entries quote: $declared_count declared, $missing_count of them not quoted by the entry they name"
fi

# Every refusal above is proved able to fail by removing the branch that prints it and running the same invocation: the
# message the check greps for has to disappear. Without that, a check like "an exception above the ceiling is refused"
# reads a message and cannot tell a branch from the shape of the file (docs/DECISIONS.md entry 285).
mutant() {  # mutant <guard> <output path>
  python3 - "$1" "$2" <<'PY'
import sys

name, out = sys.argv[1], sys.argv[2]
source = open("scripts/entry-blocks.py", encoding="utf-8").read()
branches = {
    "entry-exists": "        if entry_number not in found:",
    "above-ceiling": "        if ceiling is not None and entry_number > ceiling:",
    "kind": "        if exception_kind not in EXCEPTION_KINDS:",
    "reason": "        if not reason:",
    "fields": "        if len(fields) != 4:",
    "carried": "        if quoted not in carried:",
    "line-in-log": "        if quoted in present:",
    "one-line-only": "            if excepted and line in excepted:",
    "ceiling-present": "    if len(ceiling_lines) != 1:",
    "ceiling-entry": "    if ceiling is not None and ceiling not in found:",
}
if name == "file-readable":
    old, new = "    except OSError:", "    except ZeroDivisionError:"
elif name == "one-line-only":
    old, new = branches[name], "            if excepted and any(other in excepted for other in block_lines):"
else:
    old = branches[name]
    new = "        if False:" if old.startswith("        ") else "    if False:"
if old not in source:
    print("no such branch in scripts/entry-blocks.py: " + old)
    sys.exit(1)
open(out, "w", encoding="utf-8").write(source.replace(old, new, 1))
PY
}

proves() {  # proves <guard> <the refusal its check greps for> <exceptions file> <entries...>
  local guard=$1 message=$2 exceptions=$3
  shift 3
  if ! mutant "$guard" "$work/mutant-$guard.py"; then
    fail "the $guard mutation could not be built, so the check behind it is not proved able to fail"
    return
  fi
  local mutant_out mutant_rc
  : > "$work/no-supersessions.txt"
  mutant_out=$(python3 "$work/mutant-$guard.py" "$work/docs/DECISIONS.md" "$work/log.txt" --kind log --exceptions "$exceptions" --supersessions "$work/no-supersessions.txt" "$@" 2>&1)
  mutant_rc=$?
  if [[ "$mutant_out" == *"$message"* ]]; then
    fail "with the $guard branch removed the same run still printed that refusal, so the check on it is not proved able to fail"
  else
    ok "with the $guard branch removed the refusal is gone (exit $mutant_rc), so that check can fail"
  fi
}

proves entry-exists "docs/DECISIONS.md has no entry 9" "$work/missing-entry.txt" --entry 1
proves line-in-log "the log this run produced prints the line entry 2 is excused" "$work/needed.txt" --entry 2
proves reason "carries no reason" "$work/no-reason.txt" --entry 1
proves carried "no log fence in entry 1 carries the line this exception names" "$work/typo.txt" --entry 1
proves above-ceiling "is above this file's ceiling of 3" "$work/above.txt" --entry 4
proves ceiling-entry "ceiling of 12 is not an entry in docs/DECISIONS.md" "$work/bad-ceiling.txt" --entry 1
proves ceiling-present "declares 0 ceiling lines" "$work/no-ceiling.txt" --entry 1
proves kind "the kind is 'record'" "$work/record.txt" --entry 1
proves fields "four tab-separated fields" "$work/three-fields.txt" --entry 1
proves file-readable "cannot be read, so no fence is excused" "$work/not-there.txt" --entry 1
proves one-line-only "entry 3 of docs/DECISIONS.md" "$work/three.txt" --entry 1 --entry 3

if [ "$failures" -ne 0 ]; then
  echo "block-exceptions: verdict - $failures of $checks checks failed"
  exit 1
fi
echo "block-exceptions: verdict - $checks checks passed: a declared exception turns a renamed line green and excuses nothing else, and each of the guard's eleven refusals is proved able to fail by a mutation that removes the branch it lives in"
