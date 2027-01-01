#!/bin/bash
# Does a guest run on a Windows host?
#
# A4 is the System V to Windows thunks, and every Windows row in this gate before this one builds or reads: none runs a
# guest. This row builds the guest on the host that runs it, loads it there, calls into it there, and prints which host did
# each of those three things, because that sentence is what a reader needs before believing a Windows claim
# (docs/DECISIONS.md entries 422 and 423).
#
# The guest is an ELF object (fixtures/thunk/windows-guest.c): the loader maps ELF on either host, and the fixture is
# deliberately two integers and a pointer so that what fails, if anything fails, is the boundary rather than the guest.
# It imports `fopen`, `fread` and `fclose` as well, resolved from the shim's own table, because the boundary is not the
# only thing that can be wrong across it: a name the shim implements in C reads the host's registers unless a forward
# carries the guest's, and that defect answers plausibly instead of trapping (docs/DECISIONS.md entries 859 and 860).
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
set -Eeuo pipefail
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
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
subject="$out/windows-guest-subject.txt"
selftest_failures=0

: > "$claims"
claim() { printf '%s\n' "$1" >> "$claims"; }
# A helper that prints a failure and returns success is a row whose red depends on every call site exiting after it: all
# eight here do today, and one edit that dropped an exit would leave a row printing a failure line and exiting 0
# (docs/DECISIONS.md entry 918). The guarantee belongs in the helper.
fail() { echo "windows guest: FAILED: $1"; exit 1; }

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
  # Present is not the same as runs: a clang that cannot start would be chosen here and every build below it would fail for a
  # reason this function had already been given the chance to see (docs/DECISIONS.md entry 896).
  if command -v clang >/dev/null 2>&1 && clang --version >/dev/null 2>&1; then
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
# The guest is built by scripts/build-elf-guest.sh, the one place that knows a host may need --target and a linker that
# can emit ELF (docs/DECISIONS.md entries 423 and 429).
build_guest() {
  local src=$1 dest=$2 message
  if message=$(bash scripts/build-elf-guest.sh "$src" "$obj" "$dest" 2>&1); then
    built_with=$message
    return 0
  fi
  build_error=$message
  return 1
}

probe() {
  local object=$1 rc
  cargo run -q -p anyandroid-native --example windows_guest -- "$object" "$subject" 2>&1 && rc=0 || rc=$?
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
  if ELF_GUEST_CC="$stub" build_guest "$guest_src" "$so"; then
    echo "windows guest selftest: FAILED: a compiler that refuses the target was reported as a successful build"
    selftest_failures=$((selftest_failures + 1))
  else
    claim "the guest could not be built on this host: $(printf '%s' "$build_error" | tr '\n' ' ' | cut -c1-300)"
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
  printf 'abcde' > "$subject"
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
  # Case 4: the import call's own guard. A guest whose fopen asks for a file that is not there returns -1, which is not the
  # length of the row's file, so the probe must refuse it - and on a host where the body reads the wrong registers that is
  # exactly the answer it gets.
  sed 's/fopen(path, "rb")/fopen("no-such-file-here", "rb")/' "$guest_src" > "$out/windows-guest-import-mutated.c"
  if ! grep -q 'no-such-file-here' "$out/windows-guest-import-mutated.c"; then
    echo "windows guest selftest: FAILED: the import mutation did not apply, so the guard was not tested"
    selftest_failures=$((selftest_failures + 1))
    return 1
  fi
  if ! build_guest "$out/windows-guest-import-mutated.c" "$out/windows-guest-import-mutated.so"; then
    echo "windows guest selftest: FAILED: the import-mutated guest did not build: $build_error"
    selftest_failures=$((selftest_failures + 1))
    return 1
  fi
  if probe "$out/windows-guest-import-mutated.so" >/dev/null 2>&1; then
    echo "windows guest selftest: FAILED: the probe accepted a guest whose fopen cannot open anything"
    selftest_failures=$((selftest_failures + 1))
  else
    echo "windows guest selftest: a guest whose fopen opens nothing made the probe fail"
  fi
  : > "$claims"
  if [ "$selftest_failures" -ne 0 ]; then
    claim "the row's selftest failed $selftest_failures of 4 cases on $host, so the Windows claim was not attempted"
    echo "windows guest selftest: $selftest_failures case(s) did not behave"
    return 1
  fi
  claim "this host ran the row's selftest and the guest was built and called here: both returns were what the guest computes, a refused build reached the frontier with the linker's message, a mutated guest made the probe fail, and a guest whose fopen opens nothing did too; the Windows measurement has not run on this host"
  echo "windows guest selftest: 4 of 4 cases behaved"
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
# The subject is written here, on every host, and not only inside the selftest. It used to be written at exactly one place,
# inside the function the non-Windows branch calls, so a Windows run built the guest and went straight to the probe with no
# file to open: `fopen` answered NULL, `guest_c_calls` returned -1, and the row's own verdict blamed a register. Three runs
# were spent on that -1 (docs/DECISIONS.md entry 864).
printf 'abcde' > "$subject"
if [ ! -f "$subject" ]; then
  fail "the subject $subject was not written, so the probe would be measuring a missing file and not the boundary"
  exit 1
fi
echo "windows guest: the subject is $subject, $({ wc -c < "$subject"; } 2>/dev/null || echo '?') byte(s), written and present before the probe"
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
case "$output" in
  *"guest_c_calls("*") returned 5"*) claim "the guest's fopen/fread/fclose on the row's 5-byte file answered 5 on $host" ;;
  *) fail "the guest's import call did not answer the file's length on $host: the file is $subject and it $([ -f "$subject" ] && echo exists || echo does not exist), so this is $( [ -f "$subject" ] && echo 'a body behind the export reading the wrong registers or the wrong bytes' || echo 'a missing input file, not a register defect' )"; exit 1 ;;
esac
echo "windows guest: the guest was built on $host, loaded on $host, both calls returned what the guest computes, and the guest's fopen/fread/fclose answered the row's file"
