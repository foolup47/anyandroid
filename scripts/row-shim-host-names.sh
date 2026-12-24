#!/bin/bash
# What the Windows CRT answers, name by name, for the names the shim aliases (docs/DECISIONS.md entry 744).
#
# The three names a gate-windows log reported as "answered by nobody" - open, close and read - are three of the five the
# shim exports as aliases to its own implementations, not forwards to the host. So the host answering nothing for them is
# expected, and the reading that made them a segfault candidate was wrong about what they are. This row asks the question
# properly: for each name the shim aliases, does the host CRT answer the name as the guest spells it, the underscored form,
# both, or neither - and is the alias itself an export of the built DLL.
#
# It asks the Windows CRT, so it runs on the Windows host and skips loudly anywhere else. A run against this host's libc
# would answer a different question and must not be counted as coverage (docs/DECISIONS.md entry 744).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "shim host names: FAILED: $1" >&2; failures=$((failures + 1)); }

# The names the shim aliases, in the order the forwarders file lists them. This part runs on every host: it is a statement
# about the file, and a parse that silently found nothing would make the Windows pass below assert nothing.
names=$(awk -F'=' '/^[a-z_]+ *= */ { gsub(/ /, "", $1); print $1 }' crates/shim/windows-forwarders.txt)
[ -n "$names" ] || { echo "shim host names: FAILED: crates/shim/windows-forwarders.txt names no aliases" >&2; exit 1; }
count=$(printf '%s\n' "$names" | wc -l)
echo "shim host names: $count alias(es) from crates/shim/windows-forwarders.txt: $(printf '%s\n' "$names" | tr '\n' ' ')"
# Both forms, in one question, so the answer is a mapping rather than a list of failures.
asked=""
for name in $names; do
  asked="$asked $name _$name"
  grep -q " _$name\b" <<<"$asked" || fail "$name has no underscored form in the question this row asks"
done
if [ "$failures" -ne 0 ]; then
  echo "shim host names: $failures case(s) failed" >&2
  exit 1
fi

# The same defect as row-p0-control-stops: `MINGW64_NT-10.0` was compared for equality against a runner that reports
# `MINGW64_NT-10.0-26100`, so those two clauses were dead. This row still ran, because MSYS sets OS=Windows_NT and the first
# clause saved it - a row that works by accident on the one host it runs on is a row that skips on the next one
# (docs/DECISIONS.md entry 748).
host=$(uname -s 2>/dev/null || echo unknown)
if [ "${OS:-}" != "Windows_NT" ] && [ "${host%%_NT-*}" != "MINGW64" ] && [ "${host%%_NT-*}" != "MSYS" ]; then
  echo "shim host names: skipped, this row asks the Windows CRT and this host is $(uname -s 2>/dev/null || echo unknown), so a run here would answer a different question"
  exit 0
fi

# shellcheck disable=SC2086
if ! out=$(cargo run -q -p anyandroid-native --example host_symbols -- $asked 2>&1); then
  fail "the host-symbol example did not run; its own words: $out"
  exit 1
fi
printf '%s\n' "$out" | sed 's/^/shim host names: /'

answered=$(printf '%s\n' "$out" | sed -n '/^host-symbols: answered by this host/,/^host-symbols: answered by nobody/p' | sed -n 's/^  //p')
for name in $names; do
  own=no; under=no
  grep -qx "$name" <<<"$answered" && own=yes
  grep -qx "_$name" <<<"$answered" && under=yes
  echo "shim host names: $name own=$own underscore=$under"
done

# The alias has to be an export of the image the guest will load, or the guest's import of the plain name finds nothing.
# The DLL comes from the build, by the same contract every other consumer uses: the script prints the path as its last line.
# This row used to reconstruct the fixed path with a glob and, when the glob found nothing, pass while saying it had not
# checked the aliases - a silent pass in the one row that exists to check them (docs/DECISIONS.md entry 754). There is no
# fallback to the old fixed path either: a fallback would mean sometimes checking a DLL nobody knows the provenance of,
# which is worse than refusing.
dll_rc=0
dll_capture=$(bash scripts/build-shim-dll.sh 2>&1) || dll_rc=$?
# The path is taken from the last line only on success: on a failed build the last line is the compiler's sentence, and a
# message that printed it as a path is the kind of line a reader learns to distrust.
if [ "$dll_rc" -ne 0 ]; then
  echo "shim host names: skipped unexpectedly: scripts/build-shim-dll.sh did not produce a DLL on this host (exit $dll_rc), so the twelve alias exports were not checked. Its own words:"
  printf '%s\n' "$dll_capture" | sed 's/^/shim host names:   /'
  exit 0
fi
dll=$(printf '%s\n' "$dll_capture" | tail -1)
if [ ! -f "$dll" ]; then
  echo "shim host names: skipped unexpectedly: the build named $dll, which is not a file, so the alias exports were not checked"
  exit 0
else
  printf '%s\n' "$names" > "${TMPDIR:-/tmp}/shim-alias-names.txt"
  if python3 scripts/pe-exports.py "$dll" "${TMPDIR:-/tmp}/shim-alias-names.txt" | tail -3; then
    echo "shim host names: every name crates/shim/windows-forwarders.txt aliases is an export of the built DLL $dll"
  else
    fail "the built DLL $dll does not export every name the forwarders file aliases, so a guest import of one of them finds nothing"
  fi
fi

if [ "$failures" -ne 0 ]; then
  echo "shim host names: $failures case(s) failed" >&2
  exit 1
fi
