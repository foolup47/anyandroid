#!/usr/bin/env bash
# The frame this tree emits for the thunk, decoded by an independent reader (docs/DECISIONS.md entry 468).
#
# Why: a walker aborted asking for a register index above 17, which is what a mis-read frame produces, and this tree's own
# reader agreed with its own writer by construction. So the bytes are handed to `readelf --debug-dump=frames`, which knows
# nothing about this code, and every instruction it decodes is checked: the CIE's rules, the FDE's rules, and the register
# numbers, none of which may exceed the 17 a walker can ask for. The check that this can fail is a mutation: the FDE's CIE
# pointer is set back to zero, which is the value this tree used to write, and readelf then reads the FDE as a CIE.
set -euo pipefail
cd "$(dirname "$0")/.."
# The tools this row needs, declared rather than assumed: it assembles a .s with `as` and decodes it with `readelf`, and a
# host without them cannot run it. A row that reddens the gate for a toolchain it does not have trains people to ignore
# red, so it skips with that reason and the gate counts the skip (docs/DECISIONS.md entry 472).
for tool in as readelf gcc; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "thunk fde: skipped, this row needs $tool to assemble the frame and decode it, and this host has no $tool"
    exit 0
  fi
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
fail() {
  echo "thunk-fde: FAILED: $*"
  failures=$((failures + 1))
}
ok() {
  echo "thunk-fde: ok: $*"
}

cargo run -q -p anyandroid-native --example fde_bytes > "$work/bytes.out" 2>&1 || {
  cat "$work/bytes.out"
  echo "thunk-fde: FAILED: the encoder did not print the frame"
  exit 1
}
sed -n 's/^fde-bytes: /thunk-fde: /p' "$work/bytes.out"

# The register bound, from this tree's own decode, printed by the example and checked here.
if grep -q '^fde-bytes: every register index this frame names is 17 or below$' "$work/bytes.out"; then
  ok "every register index the frame names is 17 or below, which is the bound a walker enforces"
else
  fail "the frame names a register index above 17: $(grep 'highest register' "$work/bytes.out" || echo 'no bound line')"
fi

# The same bytes into a real .eh_frame, assembled, and decoded by readelf.
python3 - "$work" <<'PY'
import re, sys
work = sys.argv[1]
out = open(f"{work}/bytes.out").read()
cie = re.search(r"cie \d+ byte\(s\): ([0-9a-f ]+)", out).group(1).split()
fde = re.search(r"fde \d+ byte\(s\): ([0-9a-f ]+)", out).group(1).split()
open(f"{work}/cie.txt", "w").write(" ".join(cie))
open(f"{work}/fde.txt", "w").write(" ".join(fde))
def write(path, cie, fde):
    with open(path, "w") as f:
        f.write('.section .eh_frame,"a",@progbits\n')
        f.write(".byte " + ",".join("0x" + b for b in cie) + "\n")
        f.write(".byte " + ",".join("0x" + b for b in fde) + "\n")
write(f"{work}/frame.s", cie, fde)
# The mutation: the CIE pointer set back to zero, the value this tree wrote before the fix.
mutant = list(fde)
for i in range(4, 8):
    mutant[i] = "00"
write(f"{work}/frame-zero.s", cie, mutant)
PY
if ! gcc -c "$work/frame.s" -o "$work/frame.o" 2>"$work/gcc.err"; then
  cat "$work/gcc.err"
  fail "the emitted bytes do not assemble into a .eh_frame section"
else
  ok "the emitted bytes assemble into a .eh_frame section"
fi
readelf --debug-dump=frames "$work/frame.o" > "$work/readelf.out" 2>&1 || true
if grep -q 'FDE cie=00000000' "$work/readelf.out"; then
  ok "readelf reads the second record as an FDE and resolves its CIE"
else
  fail "readelf does not read the second record as an FDE: $(grep -E 'CIE|FDE' "$work/readelf.out" | tail -2)"
fi
for instruction in 'DW_CFA_def_cfa: r7 (rsp) ofs 8' 'DW_CFA_offset: r16 (rip) at cfa-8' 'DW_CFA_advance_loc: 4' 'DW_CFA_def_cfa: r7 (rsp) ofs 48'; do
  if grep -qF "$instruction" "$work/readelf.out"; then
    ok "readelf decodes: $instruction"
  else
    fail "readelf does not decode: $instruction"
  fi
done
highest=$(grep -oE 'r[0-9]+' "$work/readelf.out" | tr -d r | sort -n | tail -1)
if [ -n "$highest" ] && [ "$highest" -le 17 ]; then
  ok "readelf's decode names no register above 17 (the highest is r$highest)"
else
  fail "readelf's decode names register r${highest:-none}, which a walker cannot ask for"
fi
# The mutation, so the FDE check above is proved able to fail.
if ! gcc -c "$work/frame-zero.s" -o "$work/frame-zero.o" 2>"$work/gcc-zero.err"; then
  fail "the mutated frame did not assemble, so the check above is not proved able to fail"
else
  readelf --debug-dump=frames "$work/frame-zero.o" > "$work/readelf-zero.out" 2>&1 || true
  if grep -q 'FDE cie=' "$work/readelf-zero.out"; then
    fail "with the CIE pointer set back to zero readelf still reads an FDE, so the check above proves nothing"
  else
    ok "with the CIE pointer set back to zero readelf no longer reads an FDE, so the check above can fail"
  fi
fi
if [ "$failures" -ne 0 ]; then
  echo "thunk-fde: verdict - $failures check(s) failed"
  exit 1
fi
echo "thunk-fde: verdict - the frame this tree emits decodes under readelf as the instructions it meant, and names no register a walker cannot ask for"
