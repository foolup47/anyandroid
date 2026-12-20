#!/usr/bin/env bash
# The GL group is declared as traps, and a GL trap says what it is, why it is not implemented, and what would change it.
#
# 76 of the census names are gl*/egl* entry points. They are declared rather than implemented because serving them needs
# a GL implementation this project does not have, and because the measured path - the guest's --version path - does not
# reach them. A declaration is only worth anything if the trap teaches the next reader something, so this row takes a GL
# name from the build's own trap list, calls it, and requires the fuller message: the symbol, that it is a GL entry
# point, that the measured path does not reach it, and that serving it would need a GL implementation
# (docs/DECISIONS.md entry 361).
#
# Linux-guarded: it compiles a C fixture and dlopens the Linux .so.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "shim gl traps" "compiles a C fixture against the shim and dlopens the Linux .so"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash scripts/build-shim.sh > /tmp/shim-gl-build.log 2>&1 || { echo "shim gl traps: the shim did not build"; tail -5 /tmp/shim-gl-build.log; exit 1; }
shim=target/debug/libanyandroid_shim.so
[ -f "$shim" ] || { echo "shim gl traps: no shim at $shim after the build"; exit 1; }

report=$(find target -name exports-report.txt -newermt '-10 minutes' 2>/dev/null | head -1)
[ -n "$report" ] || { echo "shim gl traps: the build wrote no exports-report.txt"; exit 1; }
gl_count=$(grep -c '^trap gl\|^trap egl' "$report")
trap_count=$(grep -c '^trap ' "$report")
echo "shim gl traps: $gl_count of the $trap_count trapped name(s) are GL entry points, declared as a group"

symbol=$(grep -m1 '^trap gl\|^trap egl' "$report" | awk '{print $2}')
[ -n "$symbol" ] || { echo "shim gl traps: no GL name in the trap list"; exit 1; }
echo "shim gl traps: the symbol under test is $symbol"

d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cc -o "$d/fixture" fixtures/shim/trap.c -ldl 2> "$d/cc.log" || { echo "shim gl traps: the fixture did not build"; cat "$d/cc.log"; exit 1; }
set +e
"$d/fixture" "$PWD/$shim" "$symbol" > "$d/out" 2>&1
rc=$?
set -e
[ "$rc" = 134 ] || { echo "shim gl traps: a GL trap did not abort (exit $rc)"; head -5 "$d/out"; exit 1; }
grep -qxF "stub called: $symbol" "$d/out" || { echo "shim gl traps: the trap did not name the symbol"; head -5 "$d/out"; exit 1; }
grep -qF "which is a GL entry point" "$d/out" || { echo "shim gl traps: the trap did not say what the symbol is"; head -5 "$d/out"; exit 1; }
grep -qF "does not reach it" "$d/out" || { echo "shim gl traps: the trap did not say the measured path does not reach it"; head -5 "$d/out"; exit 1; }
grep -qF "would need a GL implementation on the host" "$d/out" || { echo "shim gl traps: the trap did not say what would have to exist"; head -5 "$d/out"; exit 1; }
grep -q '^caller: ' "$d/out" || { echo "shim gl traps: the trap did not name the caller"; head -5 "$d/out"; exit 1; }
echo "shim gl traps: $symbol aborts with its name, what it is, why it is not implemented, and what would change that"

# A non-GL trap must keep the short message: the fuller one belongs to the declared group, not to every trap.
other=$(grep '^trap ' "$report" | awk '{print $2}' | grep -v '^gl' | grep -v '^egl' | head -1)
if [ -n "$other" ]; then
  set +e
  "$d/fixture" "$PWD/$shim" "$other" > "$d/out2" 2>&1
  rc2=$?
  set -e
  [ "$rc2" = 134 ] || { echo "shim gl traps: $other did not abort (exit $rc2)"; head -5 "$d/out2"; exit 1; }
  if grep -qF "which is a GL entry point" "$d/out2"; then
    echo "shim gl traps: $other is not a GL name but its trap carries the GL message"
    exit 1
  fi
  echo "shim gl traps: $other keeps the short trap message, so the GL text belongs to the GL group"
fi
