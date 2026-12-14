#!/bin/bash
# Does a call cross the System V to Windows thunk with every argument in its own position?
#
# A4's namesake is the thunk, so this row has to show the transition rather than a call that happens to work: the guest
# puts a distinct sentinel in every integer argument position and a distinct value in both float positions, the host
# function on the far side reports what it received in each named parameter, and the probe compares them one by one and
# folds them positionally so a swap changes the return (docs/DECISIONS.md entries 425 and 428).
#
# The row runs on either host and says which one it ran on: on Windows that is the measurement A4 is about, and on Linux
# it is the same thunk with the same mapping, which is what the selftest checks before the guest is built.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
host=$(uname -s 2>/dev/null || echo "unknown")
guest_src=fixtures/thunk/thunk-guest.c
obj="$out/thunk-guest.o"
so="$out/thunk-guest.so"
claims="$out/thunk-claims.txt"
failures=0
: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
fail() { echo "thunk: FAILED: $1"; failures=$((failures + 1)); }
frontier_text() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$1" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  printf '%s' "$text"
}
print_frontier() {
  echo "thunk: frontier on $host - $(frontier_text "$claims")"
}
trap print_frontier EXIT

pick_compiler() {
  if command -v clang >/dev/null 2>&1; then printf 'clang'; return 0; fi
  if command -v cc >/dev/null 2>&1; then printf 'cc'; return 0; fi
  return 1
}

find_rust_lld() {
  local sysroot candidate
  sysroot=$(rustc --print sysroot 2>/dev/null) || return 1
  for candidate in "$sysroot"/lib/rustlib/*/bin/rust-lld "$sysroot"/lib/rustlib/*/bin/rust-lld.exe; do
    if [ -x "$candidate" ]; then printf '%s' "$candidate"; return 0; fi
  done
  command -v rust-lld 2>/dev/null
}

build_guest() {
  local src=$1 dest=$2 cc msg lld
  cc=$(pick_compiler) || { echo "thunk: no compiler on this host"; return 1; }
  "$cc" -nostdlib -fPIC -c -o "$obj" "$src" 2>&1 | sed 's/^/  /'
  lld=$(find_rust_lld) || { echo "thunk: no linker that emits ELF on this host"; return 1; }
  msg=$("$lld" -flavor gnu -m elf_x86_64 -shared -o "$dest" "$obj" 2>&1) || {
    echo "thunk: rust-lld could not link the guest: $msg"
    return 1
  }
  echo "thunk: built $dest on $host with $cc and rust-lld"
}

# The guard, tested: a guest that swaps two sentinels has to make the probe fail, or the probe cannot see a swap.
selftest() {
  local swapped="$out/thunk-guest-swapped.c" rc
  sed 's/0x2222222222222222ULL, 0x3333333333333333ULL/0x3333333333333333ULL, 0x2222222222222222ULL/' "$guest_src" > "$swapped"
  if ! grep -q '0x3333333333333333ULL, 0x2222222222222222ULL' "$swapped"; then
    fail "the swap did not apply, so the guard was not tested"
    return 1
  fi
  if ! build_guest "$swapped" "$out/thunk-guest-swapped.so" >/dev/null 2>&1; then
    fail "the swapped guest did not build, so the guard was not tested"
    return 1
  fi
  if cargo run -q -p anyandroid-native --example thunk_probe -- "$out/thunk-guest-swapped.so" >/dev/null 2>&1; then
    fail "the probe accepted a guest with two sentinels swapped, so its guard cannot see a swap"
    return 1
  fi
  echo "thunk: a guest with two sentinels swapped made the probe fail"
  return 0
}

echo "thunk: this row is running on $host"
if ! selftest; then
  claim "the row's own guard did not fail on a swapped guest on $host"
  exit 1
fi
claim "the guard failed on a guest with two sentinels swapped, on $host"

if ! build_guest "$guest_src" "$so"; then
  claim "the guest could not be built on $host"
  exit 1
fi
claim "the guest was built on $host"

output=$(cargo run -q -p anyandroid-native --example thunk_probe -- "$so" 2>&1) && rc=0 || rc=$?
printf '%s\n' "$output" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  claim "the probe exited $rc on $host, and its output above says where it stopped"
  fail "the probe exited $rc on $host"
  exit 1
fi
case "$output" in
  *"the mapping this thunk relies on"*) claim "the mapping was printed on $host" ;;
  *) fail "the probe printed no mapping on $host" ;;
esac
case "$output" in
  *"host_target received a1..a6 1111111111111111 2222222222222222 3333333333333333 4444444444444444 5555555555555555 6666666666666666"*)
    claim "a1..a6 arrived in their own positions on $host" ;;
  *) fail "the six sentinels did not arrive in their own positions on $host" ;;
esac
case "$output" in
  *"host_target received f1 1.5 f2 2.5"*) claim "f1 and f2 arrived as floats on $host" ;;
  *) fail "the float sentinels did not arrive as floats on $host" ;;
esac
case "$output" in
  *"every sentinel arrived in the parameter position the guest put it in, across the thunk"*)
    claim "every sentinel arrived in its own position across the thunk on $host" ;;
  *) fail "the probe did not confirm the positions on $host" ;;
esac
if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "thunk: every argument crossed the thunk in its own position on $host"
