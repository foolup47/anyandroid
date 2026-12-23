#!/usr/bin/env bash
# The loader runs an object's own start-up code, proved by the ordering rather than by the count (docs/DECISIONS.md
# entry 719).
#
# Why this row exists: `read_startup` read `DT_INIT_ARRAY` and `DT_FINI_ARRAY` before anything was relocated, and a slot
# array holds zeros in the file - the addends live in the relocations - so every real object's array read as empty and its
# constructors never ran. The pinned arm64 object carries 58 such slots, the x86_64 one 56, all zero in the file. The
# loader reported `started true` over an empty list, and a run that called the x86_64 object's `main` died on the first
# static it touched.
#
# What this row asserts is the ordering, not the outcome: the fixture's start-up slot is zero in the file and filled by a
# symbol relocation, so a loader that reads the array before relocation finds nothing and one that reads it afterwards
# finds the entry. The mutation drives the old order through `ANYANDROID_ARRAYS_EARLY` and requires the same fixture to
# come back with an empty array and an unrun constructor - a row that only counted the entries could not tell the two
# apart, because a count is right or wrong for reasons other than where it was taken.
#
# `DT_INIT` is covered too, and it is the control: it is a `d_ptr` address, not a slot, so no relocation writes it and it
# must be called in both orders. The guest's own `my_init` adds 100 to the number the row reads.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "loader init order" "builds ELF fixtures with the host's compiler and loads them in a Linux process"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "loader init order: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/dep.c" <<'C'
int dep_flag = 0;
void dep_ctor(void) { dep_flag |= 1; }
void dep_dtor(void) { dep_flag |= 2; }
int dep_value(void) { return dep_flag; }
C
cat > "$work/guest.c" <<'C'
extern int dep_value(void);
extern void dep_ctor(void);
extern void dep_dtor(void);
int my_init_ran = 0;
void my_init(void) { my_init_ran = 1; }
/* Zero in the file, filled by a relocation: this is the property the defect could not survive. */
__attribute__((section(".init_array"), used)) static void (*ctor_slot)(void) = dep_ctor;
__attribute__((section(".fini_array"), used)) static void (*dtor_slot)(void) = dep_dtor;
int guest_entry(void) { return 42 + 10 * dep_value() + 100 * my_init_ran; }
C

build() { cc -O2 -fPIC -shared -Wl,-soname,"$2" -o "$1" "${@:3}"; }
mkdir -p "$work/ok"
build "$work/ok/libdep.so" libdep.so "$work/dep.c"
build "$work/ok/libguest.so" libguest.so "$work/guest.c" -L"$work/ok" -ldep -Wl,-init,my_init

# The fixture has to carry the property the defect needed, or the row proves nothing: the slot is zero in the file and a
# relocation names the symbol that fills it.
slots=$(python3 - "$work/ok/libguest.so" <<'PY'
import re, struct, sys
path = sys.argv[1]
data = open(path, 'rb').read()
out = []
for section, kind in ((".init_array", "INIT_ARRAY"), (".fini_array", "FINI_ARRAY")):
    shoff = struct.unpack_from('<Q', data, 0x28)[0]
    shentsize = struct.unpack_from('<H', data, 0x3a)[0]
    shnum = struct.unpack_from('<H', data, 0x3c)[0]
    shstrndx = struct.unpack_from('<H', data, 0x3e)[0]
    def header(index):
        return struct.unpack_from('<IIQQQQIIQQ', data, shoff + index * shentsize)
    names_at = header(shstrndx)[4]
    for index in range(shnum):
        fields = header(index)
        start = names_at + fields[0]
        name = data[start:data.index(b'\0', start)].decode()
        if name == section:
            blob = data[fields[4]:fields[4] + fields[5]]
            out.append((section, len(blob) // 8, sum(1 for word in struct.unpack('<%dQ' % (len(blob) // 8), blob) if word == 0)))
print(" ".join("%s:%d slots,%d zero in the file" % row for row in out))
PY
)
echo "loader init order: the fixture's arrays are $slots"
case "$slots" in
  ".init_array:2 slots,1 zero in the file .fini_array:2 slots,1 zero in the file") ;;
  *) fail "the fixture does not carry the property: the compiler's own start-up slot plus the one that needs a relocation, so two slots with one zero in the file, and it read \"$slots\"" ;;
esac

run() { cargo run -q -p anyandroid-native --example dep_call -- "$work/ok/libguest.so" guest_entry 2>&1; }

fixed=$(run || true)
fixed_arrays=$(sed -n "s/^dep-call: the object's start-up array holds \([0-9]*\) entr(ies), its shutdown array \([0-9]*\)$/\1 \2/p" <<<"$fixed" | tail -1)
fixed_value=$(sed -n 's/^dep-call: guest_entry() returned \(-\?[0-9]*\)$/\1/p' <<<"$fixed" | tail -1)
echo "loader init order: read after relocation, the arrays hold ${fixed_arrays:-?} and guest_entry() returned ${fixed_value:-?}"
if [ "$fixed_arrays" != "2 2" ]; then
  fail "read after relocation the start-up and shutdown arrays must hold 2 and 2 entries (the compiler's own slot and the relocated one), and they held \"${fixed_arrays:-nothing printed}\""
fi
if [ "$fixed_value" != "152" ]; then
  fail "the number must be 152 = 42 + 10 x 1 (the dependency's constructor ran) + 100 x 1 (DT_INIT ran), and it was ${fixed_value:-nothing printed}"
fi

early=$(ANYANDROID_ARRAYS_EARLY=1 run || true)
early_arrays=$(sed -n "s/^dep-call: the object's start-up array holds \([0-9]*\) entr(ies), its shutdown array \([0-9]*\)$/\1 \2/p" <<<"$early" | tail -1)
early_value=$(sed -n 's/^dep-call: guest_entry() returned \(-\?[0-9]*\)$/\1/p' <<<"$early" | tail -1)
echo "loader init order: read before relocation, the arrays hold ${early_arrays:-?} and guest_entry() returned ${early_value:-?}"
if [ "$early_arrays" != "1 1" ]; then
  fail "the mutation (ANYANDROID_ARRAYS_EARLY) must leave only the slot the file already holds - one in each array, the relocated one lost - and they held \"${early_arrays:-nothing printed}\"; a check that cannot fail for the reason it names is not a check"
fi
if [ "$early_value" != "142" ]; then
  fail "under the mutation the number must be 142 = 42 + 10 x 0 (the constructor did not run) + 100 x 1 (DT_INIT still runs, because it is a d_ptr and not a slot), and it was ${early_value:-nothing printed}"
fi

if [ "$failures" -ne 0 ]; then
  echo "loader init order: verdict - $failures check(s) failed"
  exit 1
fi
echo "loader init order: verdict - the arrays are read after relocation, the constructors they name run, DT_INIT runs in both orders, and reading the arrays early is what stops them"
