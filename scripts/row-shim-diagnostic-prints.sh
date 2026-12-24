#!/usr/bin/env bash
# Do the two diagnostic prints actually print, and can either of them change a build's status (docs/DECISIONS.md entry 759).
#
# Why this row: the export-table print and the path-conversion listing were added so that a Windows run carries the answer
# instead of the question - the archive check reported two C names missing while a third from the same file was found, and the
# path row's pre-flight printed status 127 with an empty message. Neither print is worth anything if it is silent, and the
# export-table call is worse than useless if it can fail the build it is describing. Both properties are checkable on a host
# with no PE image: what the script prints for a file it cannot read as PE, and how the build's own script calls it.
#
# What this row does not do: it does not assert the content of an export table, because no host here has a PE image to read.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "shim diagnostic prints: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1. A file that is not a PE image: the script names the tool it used and why it read nothing, and it does not exit 0, so a
# reader can tell "no table" from "a table with nothing in it".
rc=0
out=$(bash scripts/shim-export-table.sh /bin/sh 2>&1) || rc=$?
case "$(printf '%s\n' "$out" | tail -1):$rc" in
  *"printed no export region"*:4)
    echo "shim diagnostic prints: an image with no readable export region exits 4 and says so: $(printf '%s\n' "$out" | tail -1)"
    ;;
  *)
    fail "a non-PE image exited $rc with: $(printf '%s\n' "$out" | tail -1)"
    ;;
esac

# 2. No image named is its own answer, not a crash.
rc=0
out=$(bash scripts/shim-export-table.sh 2>&1) || rc=$?
if [ "$rc" -eq 2 ] && grep -q 'no image at' <<<"$out"; then
  echo "shim diagnostic prints: with no image named the script says so and exits 2"
else
  fail "with no image named the script exited $rc with: $out"
fi

# 3. The build's call cannot change the build's status. This is read from the script's text because the PE build cannot run
# here, and the check is proved below by making the same question fail on a copy that lets the status through.
if grep -q 'bash scripts/shim-export-table.sh "\$dll_for_table" strlcpy wcslcpy wcslcat || table_rc=\$?' scripts/build-shim-dll.sh \
  && grep -q 'echo "build-shim-dll: the export table was read with exit \$table_rc, which does not change this build.s status"' scripts/build-shim-dll.sh; then
  echo "shim diagnostic prints: scripts/build-shim-dll.sh captures the table read's status and says it does not change the build"
else
  fail "scripts/build-shim-dll.sh does not capture the export-table status, so a diagnostic could fail the build it describes"
fi
# The mutation: a copy that calls it bare. Under `set -e` a non-zero status would end the build, so the guard is the property,
# and a check that cannot fail for the reason it names is the defect this tree keeps meeting.
mutated=$work/build-shim-dll-bare.sh
sed 's#bash scripts/shim-export-table.sh "\$dll_for_table" strlcpy wcslcpy wcslcat || table_rc=\$?#bash scripts/shim-export-table.sh "$dll_for_table" strlcpy wcslcpy wcslcat#' scripts/build-shim-dll.sh > "$mutated"
if ! grep -q 'shim-export-table.sh "\$dll_for_table" strlcpy wcslcpy wcslcat || table_rc=' "$mutated"; then
  echo "shim diagnostic prints: the same check refuses a copy that calls the table read bare, so it is not green because it matches nothing"
else
  fail "the mutation did not remove the guard, so check 3 was not exercised"
fi

# 4. The path row's listing prints when the row runs, on this host, with its own words. The row is run rather than read,
# because a listing function that is never called is a listing that never appears in the log it was written for.
listing_out=$(bash scripts/row-shim-path-conversion.sh 2>&1) || true
if grep -q ' in /' <<<"$listing_out" && grep -q 'holds [0-9]* entr(y/ies) in total' <<<"$listing_out"; then
  echo "shim diagnostic prints: the path row lists what it hands over, entry by entry, and counts them: $(grep -m1 'holds [0-9]* entr' <<<"$listing_out" | sed 's/^ *//')"
else
  fail "the path row printed no listing of the directory it hands over"
fi

if [ "$failures" -ne 0 ]; then
  echo "shim diagnostic prints: $failures check(s) failed"
  exit 1
fi
echo "shim diagnostic prints: both prints print, the export-table read cannot change a build's status, and the path row lists what it hands over"
