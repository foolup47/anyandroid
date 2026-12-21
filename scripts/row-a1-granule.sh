#!/usr/bin/env bash
# A1's mapping and protection half, measured on the real platform (docs/DECISIONS.md entries 304 and 305).
#
# An ELF states its protections per 4 KB page. Windows reserves at 64 KB, but a protection change is page-granular on
# both hosts (VirtualProtect's own page: lpAddress is "the address of the starting page of the region of pages whose
# access protection attributes are to be changed"), so every page the load names must hold what the ELF asked for.
# This row loads the A1 fixture through the real `Pages`, prints what each page was asked for and what the platform
# reports, and fails on any page where the two differ.
#
# It runs wherever the fixture can be built as an ELF: `cc` on Linux, or a cross compiler in $CC. Where no ELF can be
# produced the row says so and exits zero with the reason, the way scripts/platform.sh's rows do, rather than
# pretending a PE was measured.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

set +e
bash scripts/loader-fixture.sh target/loader-fixture > /tmp/a1-granule-fixture.log 2>&1
rc=$?
set -e
if [ "$rc" = 3 ]; then
  echo "a1 granule: skipped, no C compiler on this host can produce an ELF (the compilers it tried are in the log above)"
  cat /tmp/a1-granule-fixture.log
  exit 0
fi
[ "$rc" = 0 ] || { echo "a1 granule: the fixture was not built; the compiler's own error is above"; cat /tmp/a1-granule-fixture.log; exit 1; }
obj=target/loader-fixture/liba1fixture.so
[ -f "$obj" ] || { echo "a1 granule: the fixture was not built"; exit 1; }
if [ "$(head -c 4 "$obj" | od -An -c | tr -d ' \n')" != '177ELF' ]; then
  echo "a1 granule: skipped, $obj is not an ELF - this host's cc produced $(head -c 4 "$obj" | od -An -tx1 | tr -d ' \n')"
  exit 0
fi

out=$(mktemp); trap 'rm -f "$out"' EXIT
rc=0
# The copy trace is asked for here rather than in the library's default path: the Windows run that reddened on a byte could
# say the contents differed and nothing about which copy wrote them, so the four numbers - file range, destination, page of
# the reservation, and the 4 KB and 64 KB congruences - are printed into this row's log (docs/DECISIONS.md entry 683).
ANYANDROID_TRACE_COPY=1 cargo run -q -p anyandroid-loader --example granule -- "$obj" > "$out" 2>&1 || rc=$?
if [ "$rc" != 0 ]; then
  # The example does two things and this row used to blame the first for a failure of the second: it printed "the loader did
  # not map the fixture" for any non-zero exit, while the Windows log shows the mapping succeeded - base and size on the
  # 64 KB granule, four segments, every segment's first and last page - before the run stopped in the protection loop
  # (docs/DECISIONS.md entry 680). The verdict is read from the example's own output now: a granule base line means the
  # fixture was mapped, and what failed is the protection comparison after it. The numbers platform.rs prints for that
  # comparison, the VirtualQuery byte count and the raw Protect word, are in the lines below.
  if grep -qE '^granule: base ' "$out"; then
    echo "a1 granule: the mapping succeeded and the protection check failed, not the mapping"
    grep 'VirtualQuery' "$out" || true
  else
    echo "a1 granule: the loader did not map the fixture"
  fi
  head -5 "$out"
  exit 1
fi

# The lines this row reads, printed by the probe and echoed here, so the log shows what was measured rather than a
# verdict about it.
grep -E '^granule: (base|page|pages|segment [0-9]+: vaddr|segment [0-9]+: (first|last) page|segment [0-9]+: byte at|segment [0-9]+: first byte|segment [0-9]+: last file byte)' "$out"
# The copy calls, printed by the loader when this row asks for them: the Windows log that reddened on a byte could not say
# which copy wrote it, and these lines carry the four numbers that answer it (docs/DECISIONS.md entry 683).
grep -E '^loader copy:' "$out"
grep -E '^loader reloc:' "$out" | head -20
echo "a1 granule: $(grep -cE '^loader copy:' "$out") copy call(s) and $(grep -cE '^loader reloc:' "$out") relocation(s) printed by the loader"

grep -qE '^granule: base 0x[0-9a-f]+, on the 64 KB granule, size 0x[0-9a-f]+, is a whole number of granules$' "$out" || {
  echo "a1 granule: the reservation is not on the granule, or its size is not a whole number of granules"; head -3 "$out"; exit 1; }

# The bytes have to match the file, not merely be printed: a mismatch is the mapping being off by a page.
python3 - "$out" <<'PY'
import re, sys
text = open(sys.argv[1]).read()
bad = []
seen = 0
# Every segment's byte line is counted, but only the ones that carry a file byte are compared: a relocated slot is
# printed as "(relocated, file 0x..)" and is a byte the loader wrote, not one the mapping got wrong (entry 685).
for m in re.finditer(r'first byte 0x([0-9a-f]{2}) \((?:relocated, )?file 0x([0-9a-f]{2})\), last byte 0x([0-9a-f]{2}) \((?:relocated, )?file 0x([0-9a-f]{2})\)', text):
    seen += 1
    if '(relocated' in m.group(0):
        continue
    got_first, want_first, got_last, want_last = m.groups()
    if got_first != want_first or got_last != want_last:
        bad.append(m.group(0))
skipped = len(re.findall(r'is a relocated slot, so it is not compared', text))
if seen == 0:
    print("a1 granule: no segment's bytes were reported")
    sys.exit(1)
if bad:
    # The comparison is not the suspect: the address printed for each segment is base + p_vaddr and the file byte it is
    # compared with is at p_offset, and those are the same byte by the ELF's definition of a segment. A difference is the
    # mapped contents on this host, which is the loader, and the row says that instead of implying the arithmetic
    # (docs/DECISIONS.md entry 682).
    print("a1 granule: the mapped bytes differ from the file, and the addresses in the lines above are base + p_vaddr "
          "against file[p_offset], so this is the mapped contents and not the comparison: " + "; ".join(bad))
    sys.exit(1)
PY

# Every page the load named, against the platform's own answer. A page whose protection is not the one the ELF asked
# for is named, so a red run says which page and which way it went.
skipped=$(grep -cE 'is a relocated slot, so it is not compared' "$out" || true)
echo "a1 granule: $skipped byte(s) were not compared because a relocation wrote them, so the comparison is over the file's own bytes"
named=$(grep -cE '^granule: page \+0x[0-9a-f]+ intended' "$out")
mismatch=$(grep -cE '^granule: page \+0x[0-9a-f]+ intended .* MISMATCH$' "$out" || true)
echo "a1 granule: $named named page(s), $mismatch where the hardware protection is not the one the ELF asked for"
grep -E '^granule: page \+0x[0-9a-f]+ intended .* MISMATCH$' "$out" || true
if [ "$named" -eq 0 ]; then
  echo "a1 granule: the load named no page, so nothing was measured"; exit 1
fi
grep -qE "^granule: $named named page\(s\), $mismatch where the hardware protection is not the one the ELF asked for\$" "$out" || {
  echo "a1 granule: the probe's own count does not agree with the lines it printed"; exit 1; }
if [ "$mismatch" != 0 ]; then
  echo "a1 granule: $mismatch page(s) hold a protection the ELF did not ask for"
  exit 1
fi
