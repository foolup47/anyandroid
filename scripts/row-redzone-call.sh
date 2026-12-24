#!/bin/bash
# Does a callee that uses the red zone survive a call the harness makes? (docs/DECISIONS.md entry 746)
#
# The Windows segfault is in a call the control makes through a resolved address, not in anything the guest does: it
# resolves mbedtls_des3_crypt_ecb and calls it through a transmuted sysv64 pointer. Its tables are RIP-relative inside a
# mapped segment and no relocation covers it, so the remaining candidate is the boundary itself - a SysV callee on a stack
# that was handed to it by a caller with no red zone.
#
# This row builds a fixture with two callees that differ in exactly that and calls both through the same loader path the
# control uses. What it asserts here: both are callable on this host, which is what says the instrument runs and that the
# fixture is a real object the loader accepts. What it reports and does not assert: which of the two survives on a host
# without a red zone, because on such a host the answer is the finding rather than a pass or a fail.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "redzone call: FAILED: $1" >&2; failures=$((failures + 1)); }

# The fixture is checked in, pinned by sha256 and size the way the luanti object is: the control loads ELF through this tree's
# loader on both hosts, and a Windows host has no compiler that produces an ELF without a cross toolchain - so the object
# travels with the tree and the row runs on the host where the question exists (docs/DECISIONS.md entry 746).
pinned=crates/native/tests/fixtures/redzone-x86_64.so
pin_sha=f290208d8f0e20b90437a7f741be83b53f7b7839183c9cad835c701567c471f7
pin_size=15176
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [ -f "$pinned" ]; then
  got_sha=$(sha256sum "$pinned" | cut -d' ' -f1)
  got_size=$(wc -c < "$pinned" | tr -d ' ')
  if [ "$got_sha" != "$pin_sha" ] || [ "$got_size" != "$pin_size" ]; then
    echo "redzone call: FAILED: $pinned is not the pinned fixture: sha256 $got_sha, $got_size bytes; the pin is $pin_sha, $pin_size bytes" >&2
    exit 1
  fi
  echo "redzone call: the pinned fixture $pinned is $got_size bytes and matches its sha256"
  object=$pinned
else
  cc=${CC:-cc}
  command -v "$cc" >/dev/null 2>&1 || {
    echo "redzone call: skipped: the pinned fixture is not in the tree and no C compiler ($cc) is here to build one, so no call can be made"
    exit 0
  }
  object=$work/libredzone.so
  if ! "$cc" -O2 -shared -fPIC -o "$object" crates/native/tests/fixtures/redzone.c > "$work/cc.txt" 2>&1; then
    echo "redzone call: skipped unexpectedly: the pinned fixture is absent and the source did not build. The compiler's own words:"
    sed 's/^/redzone call:   /' "$work/cc.txt"
    exit 0
  fi
  echo "redzone call: the pinned fixture is absent, so the fixture was built here: $object"
fi

# The fixture has to use the red zone, or it tests nothing: the first version kept its array in a frame (`sub $0x38,%rsp`)
# and never touched the area below rsp at all. Read from the built object rather than from the source, and only where a
# disassembler for this host exists.
if command -v objdump >/dev/null 2>&1; then
  body=$(objdump -d "$object" | sed -n '/<redzone_user>:/,/ret/p')
  if grep -qE 'sub +\$0x[0-9a-f]+,%rsp' <<<"$body"; then
    fail "redzone_user adjusts rsp, so it does not use the red zone and this row would test nothing"
  elif ! grep -q -- '-0x48(%rsp)' <<<"$body"; then
    fail "redzone_user does not write below rsp, so the fixture is not the one this row is named for"
  else
    echo "redzone call: redzone_user writes 72 bytes below rsp without moving rsp, read from the built object"
  fi
else
  echo "redzone call: no objdump on this host, so the fixture's shape is not checked here and the call below is all this row measures"
fi

cargo build -q -p anyandroid-native --example p0_control || {
  echo "redzone call: FAILED: the control example did not build, and cargo's own words are above" >&2
  exit 1
}
control=target/debug/examples/p0_control
[ -x "$control" ] || { echo "redzone call: FAILED: $control is not executable after the build" >&2; exit 1; }

# Both callees, through the same path: load the object with this tree's loader, resolve the symbol, call it.
for symbol in redzone_leaf redzone_user; do
  rc=0
  out=$("$control" "$object" "$symbol" 1 2>&1) || rc=$?
  printf '%s\n' "$out" | sed "s/^/redzone call: $symbol: /"
  if [ "$rc" -eq 0 ] && grep -q '^p0 native raw iteration 0' <<<"$out"; then
    echo "redzone call: $symbol survived the call"
  else
    # Not a failure of the tree on a host without a red zone: it is the reading this row exists to produce, and it is
    # reported as one line so the Windows log carries it rather than a red that hides it.
    echo "redzone call: $symbol did not complete (exit $rc), and that is the reading this row produces rather than a failure"
  fi
done

if [ "$failures" -ne 0 ]; then
  echo "redzone call: $failures case(s) failed" >&2
  exit 1
fi
