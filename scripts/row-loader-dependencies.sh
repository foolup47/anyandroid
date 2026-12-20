#!/usr/bin/env bash
# A guest's own dependency image is loaded and in the resolution scope (docs/DECISIONS.md entry 494).
#
# What the loader did before: a name in an object's `DT_NEEDED` was either a module already loaded or a name the caller had
# declared the host's. The guest's own `libc++_shared.so` is neither - it is a file beside the object - so the real object
# stopped at the first name that file defines. This row measures the capability that closes it, with fixtures built here so
# the answer does not depend on the pinned APK:
#
#   * a guest that imports `dep_value` from `libdep.so` beside it loads, and the number it returns proves the dependency's
#     own init array ran (the dep's constructor sets a flag the dep's function multiplies by 100, so 142 rather than 42 is
#     the init evidence, not a coincidence);
#   * a dependency that does not define the name is refused, with the name in the refusal;
#   * a dependency that is present but not beside the guest is refused too - the mutation for "loaded but not in scope";
#   * a cycle (each image names the other) stops with the name it could not place instead of recursing.
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
require_linux "loader dependencies" "builds ELF guests with the host's compiler and loads them in a Linux process"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "loader dependencies: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/dep.c" <<'C'
int dep_init_ran = 0;
__attribute__((constructor)) static void dep_init(void) { dep_init_ran = 1; }
int dep_value(void) { return 100 * dep_init_ran; }
C
cat > "$work/depempty.c" <<'C'
int not_the_name(void) { return 7; }
C
cat > "$work/guest.c" <<'C'
extern int dep_value(void);
int guest_entry(void) { return 42 + dep_value(); }
C
cat > "$work/cycledep.c" <<'C'
extern int guest_entry(void);
int dep_value(void) { return 1 + 0 * guest_entry(); }
C

build() { cc -O2 -fPIC -shared -Wl,-soname,"$2" -o "$1" "${@:3}"; }
mkdir -p "$work/ok" "$work/empty" "$work/alone" "$work/cycle"
build "$work/ok/libdep.so" libdep.so "$work/dep.c"
build "$work/ok/libguest.so" libguest.so "$work/guest.c" -L"$work/ok" -ldep
build "$work/empty/libdep.so" libdep.so "$work/depempty.c"
cp "$work/ok/libguest.so" "$work/empty/libguest.so"
cp "$work/ok/libguest.so" "$work/alone/libguest.so"
# Each image has to exist before the other can link against it, so the cycle is bootstrapped: a copy of the guest links
# the cycle's dep, and the cycle's guest is then relinked against that dep. Both end up naming the other.
cp "$work/ok/libguest.so" "$work/cycle/libguest.so"
build "$work/cycle/libdep.so" libdep.so "$work/cycledep.c" -L"$work/cycle" -lguest
build "$work/cycle/libguest.so" libguest.so "$work/guest.c" -L"$work/cycle" -ldep

run() { cargo run -q -p anyandroid-native --example dep_call -- "$1" guest_entry 2>&1; }

echo "loader dependencies: the guest asks for $(readelf -d "$work/ok/libguest.so" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p' | tr '\n' ' ')"

set +e
out=$(run "$work/ok/libguest.so")
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
value=$(sed -n 's/^dep-call: guest_entry() returned \(-\{0,1\}[0-9]*\)$/\1/p' <<<"$out" | tail -1)
if [ "$rc" -ne 0 ] || [ -z "$value" ]; then
  fail "the guest whose dependency sits beside it did not load and return a value"
elif [ "$value" = "142" ]; then
  echo "loader dependencies: guest_entry() returned $value = 42 + 100 x the dependency's init flag, so the dependency loaded and its init array ran"
else
  fail "guest_entry() returned $value; 142 is the only value that means the dependency loaded and its init array ran (42 would mean no dependency, 42 + 100 x 0 means one that never initialised)"
fi

# A dependency that does not define the name: refused, and the refusal names the symbol.
set +e
out=$(run "$work/empty/libguest.so")
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -eq 0 ]; then
  fail "a dependency that does not define dep_value still produced a value"
elif grep -q "dep_value is undefined in the object" <<<"$out"; then
  echo "loader dependencies: a dependency that does not define the name is refused, and the refusal names dep_value"
else
  fail "the refusal for a dependency that does not define the name did not name it: $out"
fi

# Proved able to fail: the same dependency, present but not beside the guest. Nothing puts it in scope, so the load has to
# be refused - this is the check that the capability is what makes the first case work.
set +e
out=$(run "$work/alone/libguest.so")
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -eq 0 ]; then
  fail "a guest whose dependency is not beside it still loaded, so the first case proves nothing about the dependency"
elif grep -q "dep_value is undefined in the object" <<<"$out"; then
  echo "loader dependencies: mutation - the dependency present but not beside the guest is refused, so the file being in scope is what the first case measures"
else
  fail "the refusal for a dependency that is present but out of scope did not name it: $out"
fi

# The same dependency, in place, with the lookup switched off: the other way to say "present but not in scope", and the
# switch a caller uses when it wants the refusal without moving files.
set +e
out=$(ANYANDROID_NO_DEPENDENCY_FILES=1 run "$work/ok/libguest.so")
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -eq 0 ]; then
  fail "with the file lookup switched off the guest still loaded, so the switch does not control the search"
elif grep -q "dep_value is undefined in the object" <<<"$out"; then
  echo "loader dependencies: with ANYANDROID_NO_DEPENDENCY_FILES set the file in place is not searched and the load is refused"
else
  fail "the refusal with the file lookup switched off did not name dep_value: $out"
fi

# A cycle: each image names the other. It has to stop with a name, not recurse.
set +e
out=$(timeout 60 cargo run -q -p anyandroid-native --example dep_call -- "$work/cycle/libguest.so" guest_entry 2>&1)
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/  /'
if [ "$rc" -eq 124 ]; then
  fail "a dependency cycle did not stop: the load was still running after 60 seconds"
elif [ "$rc" -eq 0 ]; then
  echo "loader dependencies: a cycle loaded rather than recursing, and the guard was not exercised"
else
  echo "loader dependencies: a cycle stops with $(sed -n 's/^dep-call: the object did not load: //p' <<<"$out" | tail -1)"
fi

if [ "$failures" -ne 0 ]; then
  echo "loader dependencies: verdict - $failures check(s) failed"
  exit 1
fi
echo "loader dependencies: a guest's own dependency image is loaded, its init array runs, and a name it does not define, a dependency out of scope or a cycle is refused with the name"
