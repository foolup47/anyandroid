#!/usr/bin/env bash
# The frame this tree emits for the thunk, decoded by an independent reader (docs/DECISIONS.md entry 468).
#
# Why: a walker aborted asking for a register index above 17, which is what a mis-read frame produces, and this tree's own
# reader agreed with its own writer by construction. So the bytes are handed to `readelf --debug-dump=frames`, which knows
# nothing about this code, and every instruction it decodes is checked: the CIE's rules, the FDE's rules, and the register
# numbers, none of which may exceed the 17 a walker can ask for. The check that this can fail is a mutation: the FDE's CIE
# pointer is set back to zero, which is the value this tree used to write, and readelf then reads the FDE as a CIE.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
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
# The readelf half needs an assembler that writes ELF, and a host whose assembler writes another object format cannot run
# it. That is a property of the host, not of the bytes: on the Windows runner the byte decode above passed and `gcc -c`
# rejected this file's own `.section .eh_frame,"a",@progbits` with `Error: junk at end of line, first unrecognized character
# is ','`, and the four decode expectations then failed in turn against an empty readelf output. A row that reddens for
# the object format its host's assembler speaks is reporting the toolchain, so it says which half ran and skips the other
# (docs/DECISIONS.md entry 475).
assembled=0
if ! gcc -c "$work/frame.s" -o "$work/frame.o" 2>"$work/gcc.err"; then
  echo "thunk-fde: this host's assembler did not assemble the frame, and said: $(head -1 "$work/gcc.err")"
  echo "thunk fde: skipped, the readelf half needs an assembler that assembles ELF and this host's assembler does not, so only the byte decode above ran"
elif ! python3 -c 'import sys; sys.exit(0 if open(sys.argv[1], "rb").read(4) == b"\x7fELF" else 1)' "$work/frame.o"; then
  echo "thunk-fde: the frame assembled, and the object this host's assembler wrote is not ELF"
  echo "thunk fde: skipped, the readelf half needs an ELF object to decode and this host's assembler writes another format, so only the byte decode above ran"
else
  assembled=1
  ok "the emitted bytes assemble into an ELF .eh_frame section"
fi
if [ "$assembled" = 1 ]; then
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
fi
# The skip path, proved able to happen rather than described: the row is run again with an assembler that writes another
# object format, and it has to print the skip line and a verdict that does not claim the cross-check ran. Without this, the
# branch above is a sentence about a host nobody showed it on (docs/DECISIONS.md entry 475).
if [ -z "${THUNK_FDE_SELFTEST:-}" ]; then
  mkdir -p "$work/fakebin"
  cat > "$work/fakebin/gcc" <<'FAKE'
#!/bin/sh
prev=""
out=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then out=$a; fi
  prev=$a
done
case " $* " in
  *" -c "*) printf 'MZ' > "$out"; exit 0;;
esac
exec "$REAL_GCC" "$@"
FAKE
  chmod +x "$work/fakebin/gcc"
  selftest=$(THUNK_FDE_SELFTEST=1 REAL_GCC=$(command -v gcc) PATH="$work/fakebin:$PATH" bash "$0" 2>&1) || true
  if grep -q 'thunk fde: skipped, the readelf half needs an ELF object to decode' <<<"$selftest" \
     && grep -q 'the readelf cross-check is the half this host cannot run' <<<"$selftest"; then
    ok "with an assembler that writes another object format the row skips the readelf half and says so, so the skip path can happen"
  else
    fail "the row did not take its skip path with a non-ELF assembler: $(tail -2 <<<"$selftest" | tr '\n' ' ')"
  fi
fi
if [ "$failures" -ne 0 ]; then
  echo "thunk-fde: verdict - $failures check(s) failed"
  exit 1
fi
if [ "$assembled" = 1 ]; then
  echo "thunk-fde: verdict - the frame this tree emits decodes under readelf as the instructions it meant, and names no register a walker cannot ask for"
else
  echo "thunk-fde: verdict - the frame this tree emits decoded here as the instructions it meant and names no register a walker cannot ask for, and the readelf cross-check is the half this host cannot run"
fi
