#!/usr/bin/env bash
# Where the benchmark body's adrp instructions point, by section (docs/DECISIONS.md entries 621 and 622).
#
# Why this row exists: entries 615, 617 and 618 carried the sentence "zero adrp into any data section", written from a
# reading that checked the property that mattered for GOT slots and then stated a wider claim. On the pinned object the
# 48 adrp in the benchmark body all land inside .rodata, so the sentence as written is false and the narrow one - no adrp
# into any writable data section - is what the disassembly supports.
#
# Why it decodes the words itself: the first version of this row parsed `llvm-objdump` text, and a verifier's stand-in
# that printed a real decode in a different format made the parse find nothing, the row print "0 adrp target(s)" and "no
# target lands in a writable section" - true of an empty list - and exit 0. A row that can pass while measuring nothing is
# the defect this tree spent a day removing, so the row now counts what it classified and refuses a count that is not the
# one the histogram prints, and it runs no external disassembler at all: scripts/arm64-adrp-targets.py reads the object's
# section table and decodes the encoding itself, so this runs wherever python3 does, on either host.
#
# Three things it asserts, and the mutation for each:
#   the count is 48, proved by --empty, which decodes nothing and must be refused by the count check;
#   no target lands in a writable section, proved by a synthetic target in .got, refused by name;
#   the object and the range exist at all, since a moved body would otherwise read as an empty classification.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
work=target/arm64-adrp
mkdir -p "$work"
failures=0
fail() { echo "arm64 adrp: FAILED: $1"; failures=$((failures + 1)); }
# The count is an argument, not an environment variable: an override a caller can set to zero would reopen the hole this
# row exists to close, and the row prints the count it was given so a second caller cannot change it quietly.
expected=48
start=0x10b5890
stop=0x10b6378
if [ "${1:-}" = "--expect" ]; then expected=${2:?--expect needs a count}; shift 2; fi
if [ "${1:-}" = "--probe-empty" ]; then empty=--empty; else empty=""; fi
if [ "${1:-}" = "--probe-got" ]; then got_probe=1; else got_probe=0; fi
echo "arm64 adrp: the count this row was given is $expected"

if [ ! -f "$work/libluanti.so" ]; then
  apk_rc=0
  bash scripts/a5-apk.sh > "$work/apk.txt" 2>&1 || apk_rc=$?
  if [ "$apk_rc" -eq 3 ]; then
    echo "arm64 adrp: skipped unexpectedly: the pinned APK could not be fetched, which is an environment:"; tail -3 "$work/apk.txt"; exit 0
  elif [ "$apk_rc" -ne 0 ]; then
    echo "arm64 adrp: FAILED: the pinned APK came back as other bytes (exit $apk_rc), so the pinned input changed under us:"; tail -3 "$work/apk.txt"; exit 1
  fi
  apk=${A5_CACHE:-$HOME/.cache/a5}/net.minetest.minetest_5180001.apk
  python3 - "$apk" "$work" <<'PY'
import sys, zipfile
apk, work = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as z:
    data = z.read('lib/arm64-v8a/libluanti.so')
open(work + '/libluanti.so', 'wb').write(data)
print("arm64 adrp: libluanti.so %d bytes out of the pinned APK" % len(data))
PY
fi

probe_args=()
if [ "$got_probe" = 1 ]; then
  got=$(python3 -c 'import struct,sys
d=open(sys.argv[1],"rb").read()
off,=struct.unpack_from("<Q",d,0x28); es,ns,si=struct.unpack_from("<HHH",d,0x3a)
secs=[struct.unpack_from("<IIQQQQIIQQ",d,off+i*es) for i in range(ns)]
st=secs[si]; names=d[st[4]:]
for s in secs:
    n=names[s[0]:]; n=n[:n.index(b"\0")].decode()
    if n==".got": print("0x%x" % s[3]); break' "$work/libluanti.so")
  if [ -z "$got" ]; then
    fail "the object has no .got section, so the refusal this row is for could not be exercised"
  fi
  probe_args=(--probe-address "$got")
fi

set +e
out=$(python3 scripts/arm64-adrp-targets.py "$work/libluanti.so" "$start" "$stop" $empty "${probe_args[@]}" 2>&1)
status=$?
set -e
printf '%s\n' "$out" | sed '/^arm64 adrp: /!s/^/arm64 adrp: /'

count=$(sed -n 's/^arm64 adrp: \([0-9][0-9]*\) adrp target(s).*/\1/p' <<< "$out" | head -1)
if [ -z "${count:-}" ]; then
  fail "the row printed no target count, so nothing below is measuring anything"
elif [ "$count" -ne "$expected" ]; then
  fail "the row classified $count target(s) where the histogram says $expected: an empty or partial classification is not a pass"
else
  echo "arm64 adrp: the count is the $expected the histogram prints, so the classification is not empty"
fi

if [ "$got_probe" = 1 ]; then
  if [ "$status" -eq 0 ]; then
    fail "a target in .got was accepted, so the check does not refuse writable data"
  elif grep -q 'lands in .got' <<< "$out"; then
    echo "arm64 adrp: a target in .got was refused: $(grep -m1 'FAILED' <<< "$out" | sed 's/^arm64 adrp: FAILED: //')"
  else
    fail "the .got probe was refused without naming .got"
  fi
else
  [ "$status" -eq 0 ] || fail "the classification of the benchmark body's own targets failed"
fi

if [ "$failures" -ne 0 ]; then
  echo "arm64 adrp: verdict - $failures check(s) failed"
  exit 1
fi
if [ "$got_probe" = 1 ] || [ -n "$empty" ]; then
  exit 0
fi

# The two mutations, run by the row itself so the refusals are exercised rather than described.
if bash scripts/row-arm64-adrp-sections.sh --probe-empty > "$work/empty.txt" 2>&1; then
  fail "--probe-empty was accepted, so a row that decoded nothing would pass"
else
  echo "arm64 adrp: --probe-empty was refused: $(grep -m1 'classified 0 target' "$work/empty.txt" | sed 's/^arm64 adrp: FAILED: //')"
fi
if bash scripts/row-arm64-adrp-sections.sh --probe-got > "$work/got.txt" 2>&1; then
  fail "--probe-got was accepted, so a target in writable data would pass"
else
  echo "arm64 adrp: --probe-got was refused: $(grep -m1 'lands in .got' "$work/got.txt" | sed 's/^arm64 adrp: FAILED: //' | sed 's/^arm64 adrp: //')"
fi
if [ "$failures" -ne 0 ]; then
  echo "arm64 adrp: verdict - $failures check(s) failed"
  exit 1
fi
echo "arm64 adrp: the body's 48 targets are outside writable data, and both refusals - an empty classification and a .got target - are exercised by the row itself"
