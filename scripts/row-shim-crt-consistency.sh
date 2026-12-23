#!/bin/bash
# Does the shim's C compiler match the CRT the link uses, and does the build refuse when it does not? (docs/DECISIONS.md entry 728)
#
# The defect: on the 9V45 runner cl is installed and rejects the probe with C1034 - no include path - so the build fell back to
# a mingw cc, compiled windows.c and strings.c with mingw, and linked them against the MSVC CRT. The link was clean, the DLL
# loaded, and the rows that call further into the guest faulted. The link succeeding was the only evidence anyone had.
#
# What this row does: drives `shim_crt_choice` through all five inputs it must answer - cl accepted, a non-cl MSVC-compatible
# driver, a mingw driver, no driver, and a nonsense pair - and checks the two refusals happen for the reasons they name. It then
# drives `shim_crt_include` against a fabricated Visual Studio and SDK layout and checks it picks the newest SDK and the three
# directories that matter.
#
# It can fail for the reason it names: if the mingw case stops refusing, the build is back to mixing CRTs and this row says so.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
. scripts/shim-crt.sh

failures=0
expect() { # name expected actual
  if [ "$2" = "$3" ]; then
    echo "shim crt: $1: $3"
  else
    echo "shim crt: FAILED: $1: expected '$2' and got '$3'" >&2
    failures=$((failures + 1))
  fi
}

# The wiring first, because that is where the defect was: the build derived "cl accepted" from "some compiler accepted", so a
# host with no cl was routed to a cl that was not there and the mingw case was routed to cl's C1034 instead of to the refusal
# (docs/DECISIONS.md entry 729). These four cases are the four combinations the probes can produce.
# The label on the first case is the one entry 728 quotes, so the line that entry carries is still a line this row prints.
expect "cl accepted, any cc" "cl msvc" "$(shim_crt_decide cl mingw yes)"
# The label is the one entry 728 quotes: a line an earlier entry carries has to keep being a line this row prints, and the
# detail about the probe verdict lives in the third argument rather than in the label.
expect "no cl, an MSVC-compatible cc" "cc msvc" "$(shim_crt_decide cc msvc yes)"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

if shim_crt_decide cc mingw yes >/dev/null 2>"$scratch/mingw"; then
  echo "shim crt: FAILED: a mingw cc against the MSVC CRT was accepted instead of refused" >&2
  failures=$((failures + 1))
else
  grep -q 'mingw' "$scratch/mingw" && grep -q 'MSVC CRT' "$scratch/mingw" && grep -q 'FILE \*' "$scratch/mingw" || {
    echo "shim crt: FAILED: the mingw refusal does not name the compiler, the CRT and the boundary" >&2; failures=$((failures + 1)); }
  echo "shim crt: a mingw cc against the MSVC CRT is refused, naming the compiler, the CRT and the FILE * boundary"
fi

if shim_crt_decide "" none no >/dev/null 2>"$scratch/none"; then
  echo "shim crt: FAILED: no compiler at all was accepted" >&2
  failures=$((failures + 1))
else
  grep -q 'no C compiler' "$scratch/none" || { echo "shim crt: FAILED: the no-compiler refusal does not say so" >&2; failures=$((failures + 1)); }
  echo "shim crt: no compiler at all is refused"
fi

if shim_crt_choice maybe weird >/dev/null 2>"$scratch/odd"; then
  echo "shim crt: FAILED: a pair this file does not know was answered instead of refused" >&2
  failures=$((failures + 1))
else
  echo "shim crt: a pair this file does not know is refused"
fi

# The route that used to compile with a compiler that had just rejected the probe: no cl, and a cc that is an MSVC driver by
# kind but failed its own probe. It must refuse rather than build windows.c with it (docs/DECISIONS.md entry 731).
if shim_crt_decide "" msvc no >/dev/null 2>"$scratch/rejected"; then
  echo "shim crt: FAILED: a cc that rejected its own probe was chosen to build the C side" >&2
  failures=$((failures + 1))
else
  grep -q 'no C compiler' "$scratch/rejected" || {
    echo "shim crt: FAILED: the rejected-probe refusal does not say there is no usable compiler" >&2; failures=$((failures + 1)); }
  echo "shim crt: a cc that rejected its own probe is refused rather than asked again"
fi

# The include path: a fabricated layout with two SDK versions, so picking the newest is a fact this row can check.
vs="$scratch/vs/VC/Tools/MSVC/14.29.30133"
# 10.0.9 against 10.0.10 on purpose: directory order sorts 10.0.9 above 10.0.10 and version order sorts 10.0.10 above 10.0.9,
# so a fixture that used 10.0.1 could not tell the two orderings apart and would pass on the wrong one (docs/DECISIONS.md
# entry 729).
mkdir -p "$vs/include" "$scratch/kits/10.0.1/ucrt" "$scratch/kits/10.0.1/um" "$scratch/kits/10.0.9/ucrt" "$scratch/kits/10.0.9/um" "$scratch/kits/10.0.9/shared" "$scratch/kits/10.0.10/ucrt" "$scratch/kits/10.0.10/um" "$scratch/kits/10.0.10/shared"
found=$(shim_crt_include "$vs/bin/HostX64/x64/cl.exe" "$scratch/kits")
expect "the MSVC include and the newest SDK's three directories" \
  "$vs/include;$scratch/kits/10.0.10/ucrt;$scratch/kits/10.0.10/um;$scratch/kits/10.0.10/shared" "$found"

empty=$(shim_crt_include "$scratch/nothing/bin/HostX64/x64/cl.exe" "$scratch/absent")
expect "no layout, no include path" "" "$empty"

# The composition, with the separator shape the runner actually has: cl_path arrives with backslashes, and the strips are
# forward-slash patterns. A list missing the compiler's own include directory reads as complete because the SDK half is there,
# and cl then fails inside windows.h on excpt.h (docs/DECISIONS.md entry 734).
backslash=$(shim_crt_include "$vs\\bin\\HostX64\\x64\\cl.exe" "$scratch/kits")
case "$backslash" in
  "$vs/include;"*) ;;
  *) echo "shim crt: FAILED: a backslash cl_path yields a list without the MSVC include directory: $backslash" >&2; failures=$((failures + 1)) ;;
esac
for part in ucrt um shared; do
  case "$backslash" in
    *"$scratch/kits/10.0.10/$part"*) ;;
    *) echo "shim crt: FAILED: a backslash cl_path yields a list without the SDK's $part directory" >&2; failures=$((failures + 1)) ;;
  esac
done
if [ "$failures" -eq 0 ]; then
  echo "shim crt: a backslash cl_path still yields the MSVC include and all three SDK directories"
fi

# The C side defines no name the CRT now defines inline. `fprintf` was a forwarder to the CRT's `vfprintf` and compiled only
# while the CRT's headers were unreachable; with them reachable, ucrt's stdio.h defines it and cl answers C2084 at that line
# (docs/DECISIONS.md entry 736). The name stays in the export list, so the pair asserted here is that the list still asks for
# it and this file no longer answers it.
defines_fprintf() { grep -q '^int fprintf(FILE' "$1"; }
if defines_fprintf crates/shim/c/windows.c; then
  echo "shim crt: FAILED: crates/shim/c/windows.c defines fprintf, which ucrt's stdio.h also defines, so cl answers C2084" >&2
  failures=$((failures + 1))
fi
if ! grep -qx 'fprintf' crates/shim/implemented.txt; then
  echo "shim crt: FAILED: fprintf is gone from crates/shim/implemented.txt, so the export list stopped asking for a name the CRT can answer" >&2
  failures=$((failures + 1))
fi
# And the check bites: a copy with the definition put back must be caught, or the assertion above is a grep that cannot fail.
printf 'int fprintf(FILE *stream, const char *fmt, ...) { return 0; }\n' > "$scratch/fprintf-back.c"
if ! defines_fprintf "$scratch/fprintf-back.c"; then
  echo "shim crt: FAILED: the fprintf check does not recognise a file that defines fprintf, so it cannot fail for the reason it names" >&2
  failures=$((failures + 1))
fi
if [ "$failures" -eq 0 ]; then
  echo "shim crt: windows.c defines no fprintf and the export list still asks for the name"
fi

# The same collision one file over: crates/shim/c/versions.c also defines fprintf, and nothing but the fact that two different
# scripts build the two sides keeps it out of this DLL - build-shim-dll.sh compiles windows.c and strings.c and never mentions
# versions.c, which scripts/build-shim.sh compiles on the ELF path. A fact that holds because two scripts happen not to name a
# file is not a fact the tree asserts, so the list is one file with a guard and this drives both (docs/DECISIONS.md entry 737).
. scripts/shim-dll-c-sources.sh
for src in crates/shim/c/windows.c crates/shim/c/strings.c; do
  if ! shim_dll_source_ok "$src" 2>/dev/null; then
    echo "shim crt: FAILED: the DLL's source guard refuses $src, which the list names" >&2
    failures=$((failures + 1))
  fi
done
if shim_dll_source_ok crates/shim/c/versions.c 2>"$scratch/versions.why"; then
  echo "shim crt: FAILED: the DLL's source guard accepts versions.c, which defines fprintf and would answer C2084 there" >&2
  failures=$((failures + 1))
elif ! grep -q 'versions.c defines fprintf' "$scratch/versions.why"; then
  echo "shim crt: FAILED: the guard refused versions.c without naming the collision: $(cat "$scratch/versions.why")" >&2
  failures=$((failures + 1))
fi
# Every compile the build does goes through the guard, so a source cannot arrive by being compiled rather than listed.
compiles=$(grep -cE '(MSYS2_ARG_CONV_EXCL|[[:space:]]cc )[[:space:]]*-c .*crates/shim/c/[A-Za-z0-9_]+\.c' scripts/build-shim-dll.sh || true)
guarded=$(grep -cE 'shim_dll_source_ok crates/shim/c/[A-Za-z0-9_]+\.c' scripts/build-shim-dll.sh || true)
if [ "${compiles:-0}" -eq 0 ] || [ "${guarded:-0}" -lt "${compiles:-0}" ]; then
  echo "shim crt: FAILED: build-shim-dll.sh has ${compiles:-0} compile line(s) and ${guarded:-0} guarded, so a source can be compiled without being on the list" >&2
  failures=$((failures + 1))
fi
if [ "$failures" -eq 0 ]; then
  echo "shim crt: the DLL's C source list is asserted, versions.c is refused by name, and every compile goes through the guard (${compiles:-0} compile line(s), ${guarded:-0} guarded)"
fi

if [ "$failures" -ne 0 ]; then
  echo "shim crt: $failures case(s) failed" >&2
  exit 1
fi
echo "shim crt: the C compiler and the CRT are decided together, a mismatch is refused, and the include path is found by reading the layout"
