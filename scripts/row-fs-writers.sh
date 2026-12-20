#!/usr/bin/env bash
# Every place in this tree that can write %fs (docs/DECISIONS.md entry 565).
#
# The write trace in `sys::write_fs_base` showed two writes in a whole Windows run and nothing between the second one
# and the fault, so the register was cleared by something that never went through our writer. Before building another
# runtime instrument, enumerate the candidates: the writers in our own code, the calls into them, and the indirect
# paths - a syscall emulation that handles ARCH_SET_FS, or a platform call that sets the thread's context, both of which
# change this register without naming it.
#
# The list is the tool's output and not a memory of one: this script is the record, and it fails when it finds no
# writer at all, because a script that printed nothing would be indistinguishable from a tree with nothing to find.
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.." || exit 1

# Source only: the repository's own code, the fixtures, and the spikes. Build output and the history are not candidates.
paths="crates compat fixtures spike scripts assets tests"

section() { printf '\n== %s ==\n' "$1"; }
found=0

section "1. inline asm that writes the register"
out=$(grep -rn --include='*.rs' --include='*.c' --include='*.h' --include='*.S' --include='*.s' \
        'wrfsbase' $paths 2>/dev/null | grep -v '^\S*:[0-9]*: *//' || true)
printf '%s\n' "${out:-  (none)}"
[ -n "$out" ] && found=$((found + 1))

section "2. calls into the loader's writer"
out=$(grep -rn --include='*.rs' 'write_fs_base' $paths 2>/dev/null || true)
printf '%s\n' "${out:-  (none)}"
[ -n "$out" ] && found=$((found + 1))

section "3. an emulated ARCH_SET_FS, or the platform call that sets a thread's context"
out=$(grep -rn --include='*.rs' --include='*.c' --include='*.h' -E \
        'arch_prctl|ARCH_SET_FS|ARCH_GET_FS|SetThreadContext|Wow64SetThreadContext|NtSetInformationThread|ThreadWow64Context' \
        $paths 2>/dev/null || true)
printf '%s\n' "${out:-  (none)}"
[ -n "$out" ] && found=$((found + 1))

section "4. a syscall table entry for the two calls the guest makes to set its own pointer"
out=$(grep -rn --include='*.rs' -E 'SYS_arch_prctl|__NR_arch_prctl|"arch_prctl"' $paths 2>/dev/null || true)
printf '%s\n' "${out:-  (none)}"
[ -n "$out" ] && found=$((found + 1))

printf '\n'
if [ "$found" -eq 0 ]; then
  echo "fs writers: FAILED - not one writer found, which cannot be true of a tree that writes the register; this script's own patterns are wrong"
  exit 1
fi
echo "fs writers: the four sections above are every candidate this tree holds, by grep over $paths"
