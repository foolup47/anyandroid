#!/usr/bin/env bash
# Build an ELF object from C on whatever host is running, or say exactly why it could not (docs/DECISIONS.md entry 310).
#   scripts/elf-cc.sh OUT SRC [compiler flags...]
#
# Exit 0: OUT exists and starts with the ELF magic. The command that produced it is printed.
# Exit 3: no compiler on this host can produce an ELF at all. The caller should print a named skip, not a failure:
#         nothing was measured, and saying so is honest where measuring a PE as if it were an ELF is not.
# Exit 1: a compiler was there and refused, or produced something that is not an ELF. The compiler's own error is
#         printed, because that error is the fix.
#
# Why it exists: the Windows gate picks up MinGW's cc, builds a PE, and the rows that read the fixture then refuse it
# with "not an ELF file" - a row that had a measurement on Linux and none on Windows for a reason that is not about
# the thing measured. The gate-windows job installs LLVM, so the second candidate is clang with an explicit linux-gnu
# target and lld; that is the one expected to work there, and its exact command line is printed whether it works or not.
set -euo pipefail

if [ $# -lt 2 ]; then
  echo "usage: scripts/elf-cc.sh OUT SRC [compiler flags...]" >&2
  exit 2
fi
out=$1
src=$2
shift 2
flags=("$@")
mkdir -p "$(dirname "$out")"
rm -f "$out"

is_elf() {
  [ -f "$1" ] || return 1
  [ "$(head -c 4 "$1" | od -An -c | tr -d ' \n')" = '177ELF' ]
}

# In order: the host compiler, then clang with an explicit Linux target and lld, then plain clang and gcc as a last
# resort on hosts where the first two are absent. Each candidate is the full command line, printed before it runs.
candidates=(
  "cc"
  "clang --target=x86_64-unknown-linux-gnu -fuse-ld=lld"
  "clang"
  "gcc"
)
tried=()
present=0
last_error=""
for candidate in "${candidates[@]}"; do
  first=${candidate%% *}
  if ! command -v "$first" >/dev/null 2>&1; then
    tried+=("$candidate (not installed)")
    continue
  fi
  present=$((present + 1))
  # shellcheck disable=SC2086
  command_line="$candidate ${flags[*]} -o $out $src"
  echo "elf-cc: trying: $command_line"
  # shellcheck disable=SC2086
  if error=$($candidate "${flags[@]}" -o "$out" "$src" 2>&1); then
    if is_elf "$out"; then
      echo "elf-cc: $out is an ELF, built by: $command_line"
      echo "elf-cc: compiler $("$first" --version 2>/dev/null | head -1)"
      exit 0
    fi
    last_error="elf-cc: $candidate built $out and it starts with $(head -c 4 "$out" | od -An -tx1 | tr -d ' \n'), which is not an ELF"
    echo "$last_error"
  else
    last_error="elf-cc: $candidate failed: $error"
    echo "$last_error"
  fi
done

if [ "$present" -eq 0 ]; then
  echo "elf-cc: skipped, no C compiler on this host can produce an ELF (tried: ${tried[*]})"
  exit 3
fi
echo "elf-cc: no compiler on this host produced an ELF from $src"
printf 'elf-cc: tried: %s\n' "${tried[@]}"
exit 1
