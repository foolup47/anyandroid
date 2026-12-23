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

# The list and the guard live in one file (docs/DECISIONS.md entry 737).
. scripts/shim-dll-c-sources.sh

# The build compiles only what the list generates: one compile function, one loop over $shim_dll_c_sources, and no compile
# invocation that names a literal C file. Entry 737 checked a count instead, and the verifier broke it twice - an unguarded
# compile line left the row green at "4 compile line(s), 5 guarded", and a guard naming the wrong file left it green at
# "3 compile lines, 6 guards" - because a count cannot say which line is paired with which. There is no pairing now, so
# there is nothing for a wrong guard to name (docs/DECISIONS.md entry 738).
hand_compiles() { # file; prints compile invocations that name a C source by hand
  grep -nE '(MSYS2_ARG_CONV_EXCL|(^|[[:space:]])cc )[[:space:]]*-c .*[A-Za-z0-9_]+\.c' "$1" || true
}
if [ -n "$(hand_compiles scripts/build-shim-dll.sh)" ]; then
  echo "shim crt: FAILED: build-shim-dll.sh compiles a C source written out by hand instead of generated from the list:" >&2
  hand_compiles scripts/build-shim-dll.sh >&2
  failures=$((failures + 1))
fi
if ! grep -q 'for src in \$shim_dll_c_sources' scripts/build-shim-dll.sh; then
  echo "shim crt: FAILED: build-shim-dll.sh has no loop over \$shim_dll_c_sources, so its compiles are not generated from the list" >&2
  failures=$((failures + 1))
fi
if grep -q 'shim_dll_source_ok' scripts/build-shim-dll.sh; then
  echo "shim crt: FAILED: build-shim-dll.sh still pairs a guard with a compile, and a pairing can name the wrong file" >&2
  failures=$((failures + 1))
fi
case " $shim_dll_c_sources " in
  *" crates/shim/c/versions.c "*)
    echo "shim crt: FAILED: the DLL's source list names versions.c, which defines fprintf and would answer C2084 there" >&2
    failures=$((failures + 1))
    ;;
esac
for want in crates/shim/c/windows.c crates/shim/c/strings.c; do
  case " $shim_dll_c_sources " in
    *" $want "*) ;;
    *)
      echo "shim crt: FAILED: the DLL's source list does not name $want" >&2
      failures=$((failures + 1))
      ;;
  esac
done
# And the matcher bites, on the verifier's own two breaks: a compile line added by hand must be named, and a guard put back
# must be caught, so neither check passes by matching nothing.
cp scripts/build-shim-dll.sh "$scratch/build-with-compile.sh"
printf '\ncc -c -o /tmp/anyandroid-unguarded.obj crates/shim/c/versions.c\n' >> "$scratch/build-with-compile.sh"
if [ -z "$(hand_compiles "$scratch/build-with-compile.sh")" ]; then
  echo "shim crt: FAILED: an added unguarded compile line is not caught, so the check cannot fail for the reason it names" >&2
  failures=$((failures + 1))
fi
cp scripts/build-shim-dll.sh "$scratch/build-with-guard.sh"
printf '\nshim_dll_source_ok crates/shim/c/windows.c\n' >> "$scratch/build-with-guard.sh"
if ! grep -q 'shim_dll_source_ok' "$scratch/build-with-guard.sh"; then
  echo "shim crt: FAILED: a guard put back into the build would not be caught by the pairing check" >&2
  failures=$((failures + 1))
fi
if [ "$failures" -eq 0 ]; then
  echo "shim crt: the DLL's compiles are generated from one list, no compile names a source by hand, and no guard pairing is left to name the wrong file"
fi

# The two halves of entry 741's decision, and each is red on its own because either half alone is the mistake: the
# guest-facing vfprintf must stay in the host column, so a guest calling it reaches the shim's forwarder, and windows.c must
# not name vfprintf by that name, because the DLL's static CRT defines it and two definitions collide as LNK2005 - which is
# how the Windows link failed (docs/DECISIONS.md entry 741).
if ! grep -qx '    "vfprintf",' crates/native/src/shim/hostforwards_gen.rs; then
  echo "shim crt: FAILED: vfprintf is gone from crates/native/src/shim/hostforwards_gen.rs, so a guest calling it has no forwarder" >&2
  failures=$((failures + 1))
fi
if grep -qE '(^|[^_A-Za-z0-9])vfprintf[[:space:]]*\(' crates/shim/c/windows.c; then
  echo "shim crt: FAILED: crates/shim/c/windows.c names vfprintf by that name, which the DLL's static CRT also defines, so the link answers LNK2005" >&2
  failures=$((failures + 1))
fi
if [ "$failures" -eq 0 ]; then
  echo "shim crt: the guest's vfprintf is still forwarded and windows.c formats its own log through the CRT's differently-named entry"
fi

if [ "$failures" -ne 0 ]; then
  echo "shim crt: $failures case(s) failed" >&2
  exit 1
fi
echo "shim crt: the C compiler and the CRT are decided together, a mismatch is refused, and the include path is found by reading the layout"
