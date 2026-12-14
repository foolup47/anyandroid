#!/bin/bash
# Does a guest run on a Windows host?
#
# A4 is the System V to Windows thunks, and every Windows row in this gate before this one builds or reads: none runs a
# guest. This row builds the guest on the host that runs it, loads it there, calls into it there, and prints which host did
# each of those three things, because that sentence is what a reader needs before believing a Windows claim
# (docs/DECISIONS.md entries 422 and 423).
#
# The guest is an ELF object with no imports (fixtures/thunk/windows-guest.c): the loader maps ELF on either host, and the
# fixture is deliberately two integers and a pointer so that what fails, if anything fails, is the boundary rather than the
# guest.
#
# The build is two steps because on Windows one is not enough: clang there drives mingw's ld, which emits only PE, so the
# object is compiled by the host's compiler and then linked by a linker that can emit ELF - rust-lld, which ships inside
# the Rust toolchain, then clang with -fuse-ld=lld, then clang's default linker for hosts where that already emits ELF
# (docs/DECISIONS.md entry 423). A host where none of the three works is red, with the linker's own message in the
# frontier line.
#
# Where the host cannot run the measurement at all (Linux), the row runs its own selftest first - the frontier text a
# failed build produces, the build itself, and the probe against a mutated guest - and then skips with its reason. The
# selftest is what makes the sentences in this row falsifiable on a host that can run them.
set -euo pipefail
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/thunk
mkdir -p "$out"
host=$(uname -s 2>/dev/null || echo "unknown")
guest_src=fixtures/thunk/windows-guest.c
obj="$out/windows-guest.o"
so="$out/windows-guest.so"
claims="$out/windows-guest-claims.txt"
built_with=""
build_error=""
selftest_failures=0

: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
fail() { echo "windows guest: FAILED: $1"; }

frontier_text() {
  local text
  text=$(awk 'NR > 1 { printf "; " } { printf "%s", $0 }' "$1" 2>/dev/null)
  [ -n "$text" ] || text="nothing was measured"
  printf '%s' "$text"
}

print_frontier() {
  echo "windows guest: frontier on $host - $(frontier_text "$claims")"
}
trap print_frontier EXIT

pick_compiler() {
  if [ -n "${WINDOWS_GUEST_CC:-}" ]; then
    printf '%s' "$WINDOWS_GUEST_CC"
    return 0
  fi
  if command -v clang >/dev/null 2>&1; then
    printf 'clang'
    return 0
  fi
  if command -v cc >/dev/null 2>&1; then
    printf 'cc'
    return 0
  fi
  return 1
}

find_rust_lld() {
  local sysroot candidate
  sysroot=$(rustc --print sysroot 2>/dev/null) || return 1
  for candidate in "$sysroot"/lib/rustlib/*/bin/rust-lld "$sysroot"/lib/rustlib/*/bin/rust-lld.exe; do
    if [ -x "$candidate" ]; then
      printf '%s' "$candidate"
      return 0
    fi
  done
  command -v rust-lld 2>/dev/null
}

one_line() { printf '%s' "$1" | tr '\n' ' ' | cut -c1-400; }

# Compile with the host's compiler, then link with the first linker that can emit an ELF object. Every attempt's own
# message is kept, because the message is what tells a reader which linker refused and why.
# A compiler that knows --target (clang) is told the target explicitly, so the object is ELF whatever the host is; one that
# does not (gcc) builds for the host it runs on, which on a Linux host is the same ELF target and on Windows would not be,
# and the claim says which of the two happened.
target_flags() {
  if "$1" --target=x86_64-unknown-linux-gnu -E -x c /dev/null >/dev/null 2>&1; then
    printf '%s' "--target=x86_64-unknown-linux-gnu"
  fi
}

build_guest() {
  local src=$1 dest=$2 cc msg lld errors="" tflags
  if ! cc=$(pick_compiler); then
    build_error="no compiler on this host: neither clang nor cc is on PATH"
    return 1
  fi
  tflags=$(target_flags "$cc")
  if ! msg=$("$cc" $tflags -nostdlib -fPIC -c -o "$obj" "$src" 2>&1); then
    build_error="$cc could not compile the object: $(one_line "$msg")"
    return 1
  fi
  if lld=$(find_rust_lld); then
    if msg=$("$lld" -flavor gnu -m elf_x86_64 -shared -o "$dest" "$obj" 2>&1); then
      built_with="$cc ${tflags:-(native target)} compiled it and rust-lld linked it ($lld)"
      return 0
    fi
    errors="rust-lld: $(one_line "$msg")"
  else
    errors="rust-lld: not found in the Rust toolchain"
  fi
  if msg=$("$cc" $tflags -nostdlib -fuse-ld=lld -shared -o "$dest" "$obj" 2>&1); then
    built_with="$cc ${tflags:-(native target)} compiled and linked it with -fuse-ld=lld"
    return 0
  fi
  errors="$errors; $cc -fuse-ld=lld: $(one_line "$msg")"
  if msg=$("$cc" $tflags -nostdlib -shared -o "$dest" "$obj" 2>&1); then
    built_with="$cc ${tflags:-(native target)} compiled and linked it with its default linker"
    return 0
  fi
  errors="$errors; $cc default linker: $(one_line "$msg")"
  build_error="$errors"
  return 1
}

probe() {
  local object=$1 rc
  cargo run -q -p anyandroid-native --example windows_guest -- "$object" 2>&1 && rc=0 || rc=$?
  return "$rc"
}

selftest() {
  local text stub rc
  echo "windows guest selftest: this host cannot run the measurement, so the row checks its own claims first"
  # Case 1: a compiler that refuses the target has to reach the frontier as a build failure with its own message, not as
  # "nothing was measured".
  stub="$out/windows-guest-stub-cc.sh"
  cat > "$stub" <<'STUB'
#!/bin/bash
echo "ld: error: unknown target 'i386pep', supported targets: i386pep, i386pe" >&2
exit 1
STUB
  chmod +x "$stub"
  : > "$claims"
  if WINDOWS_GUEST_CC="$stub" build_guest "$guest_src" "$so"; then
    echo "windows guest selftest: FAILED: a compiler that refuses the target was reported as a successful build"
    selftest_failures=$((selftest_failures + 1))
  else
    claim "the guest could not be built on this host: $build_error"
    text=$(frontier_text "$claims")
    case "$text" in
      "the guest could not be built on this host: "*"i386pep"*)
        echo "windows guest selftest: a refused build reaches the frontier with the linker's own message" ;;
      *)
        echo "windows guest selftest: FAILED: the frontier read '$text'"
        selftest_failures=$((selftest_failures + 1)) ;;
    esac
  fi
  # Case 2: the build this row does on this host, and the probe's answer to it.
  : > "$claims"
  if ! build_guest "$guest_src" "$so"; then
    echo "windows guest selftest: FAILED: the guest did not build on this host: $build_error"
    selftest_failures=$((selftest_failures + 1))
    return 1
  fi
  echo "windows guest selftest: the guest built on $host - $built_with"
  if probe "$so"; then
    echo "windows guest selftest: the probe accepted the guest this host built"
  else
    echo "windows guest selftest: FAILED: the probe rejected the guest this host built"
    selftest_failures=$((selftest_failures + 1))
  fi
  # Case 3: the guard itself. A guest that computes something else has to make the probe fail.
  sed 's/return a + b;/return a + b + 1;/' "$guest_src" > "$out/windows-guest-mutated.c"
  if ! grep -q 'return a + b + 1;' "$out/windows-guest-mutated.c"; then
    echo "windows guest selftest: FAILED: the mutation did not apply, so the guard was not tested"
    selftest_failures=$((selftest_failures + 1))
    return 1
  fi
  if ! build_guest "$out/windows-guest-mutated.c" "$out/windows-guest-mutated.so"; then
    echo "windows guest selftest: FAILED: the mutated guest did not build: $build_error"
    selftest_failures=$((selftest_failures + 1))
    return 1
  fi
  if probe "$out/windows-guest-mutated.so" >/dev/null 2>&1; then
    echo "windows guest selftest: FAILED: the probe accepted a mutated source, so its guard cannot fail"
    selftest_failures=$((selftest_failures + 1))
  else
    echo "windows guest selftest: a mutated guest made the probe fail"
  fi
  : > "$claims"
  if [ "$selftest_failures" -ne 0 ]; then
    claim "the row's selftest failed $selftest_failures of 3 cases on $host, so the Windows claim was not attempted"
    echo "windows guest selftest: $selftest_failures case(s) did not behave"
    return 1
  fi
  claim "this host ran the row's selftest and the guest was built and called here: both returns were what the guest computes, a refused build reached the frontier with the linker's message, and a mutated guest made the probe fail; the Windows measurement has not run on this host"
  echo "windows guest selftest: 3 of 3 cases behaved"
  return 0
}

case "$platform" in
  Windows|MINGW*|MSYS*|CYGWIN*) ;;
  *)
    if ! selftest; then
      fail "the row's selftest did not behave on $host, so its claims about a Windows host are not worth trusting"
      exit 1
    fi
    require_windows "windows guest" "builds an ELF guest on this host, loads it and calls into it, which needs a Windows host to be the measurement it claims"
    ;;
esac

echo "windows guest: this row is running on $host, and every step below runs on this host"
if ! build_guest "$guest_src" "$so"; then
  claim "the guest could not be built on this host: $build_error"
  fail "the guest could not be built on this host: $build_error"
  exit 1
fi
claim "the guest was built on $host - $built_with"
echo "windows guest: built $so on $host - $built_with"

output=$(probe "$so") && rc=0 || rc=$?
printf '%s\n' "$output" | sed 's/^/  /'
if [ "$rc" -ne 0 ]; then
  fail "the probe exited with status $rc on $host, and its output above says where it stopped"
  exit 1
fi
case "$output" in
  *"the guest loaded on this host"*) claim "the guest loaded on $host" ;;
  *) fail "the probe did not report a load on $host"; exit 1 ;;
esac
case "$output" in
  *"guest_sum(2, 40) returned 42"*) claim "guest_sum returned 42 on $host" ;;
  *) fail "guest_sum did not return 42 on $host, so the call across the boundary did not carry the arguments or the answer"; exit 1 ;;
esac
case "$output" in
  *"guest_deref(&7) returned 7"*) claim "guest_deref returned 7 on $host" ;;
  *) fail "guest_deref did not return 7 on $host, so a pointer did not survive the boundary"; exit 1 ;;
esac
echo "windows guest: the guest was built on $host, loaded on $host, and both calls returned what the guest computes"
