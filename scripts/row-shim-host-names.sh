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
dll=$(ls target/x86_64-pc-windows-msvc/debug/build/anyandroid-shim/*/out/anyandroid_shim-*.dll 2>/dev/null | head -1)
if [ -z "$dll" ]; then
  echo "shim host names: no built DLL in target, so the alias exports are not checked in this pass; the row that builds it reports them"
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
