#!/usr/bin/env bash
# The loader establishes the guest's thread block before it runs an object's start-up code (docs/DECISIONS.md entry 722).
#
# Why this row exists: entry 719 made an object's constructors run, and three Windows rows then died inside them because the
# loader called code that reads `%fs` before anything had given the guest a thread pointer. The examples that used to build
# one did it after the load returned, and two of the three never built one at all. So the step moved into `load_with`, before
# `run_init`, and this row measures that the loader does it - and that withholding it is visible.
#
# What it can prove on which host, said plainly: on Linux `%fs` belongs to the C library, so there is no block to build and
# the row proves the call site and the withholding hook, not the effect of the block. On Windows it proves the effect: a
# constructor that reads `%fs` and returns what it read, run once with the block and once with it withheld.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
. "$(dirname "$0")/platform.sh"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
fail() { echo "loader guest tcb: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/fixture.c" <<'C'
int read_at_start = 0;
/* The constructor reads the thread pointer, which is what a real object's start-up code does: 93 of the measured object's
   102 constructors touch %fs in their first 0x800 bytes. */
__attribute__((constructor)) static void start(void) {
#if defined(__x86_64__)
  __asm__ volatile("movl %%fs:0x28, %0" : "=r"(read_at_start));
#endif
}
int fixture_entry(void) { return read_at_start; }
C
# The fixture is an ELF object, because that is what the loader reads. On a host whose default compiler emits PE the build
# has to name an ELF target, and where no such compiler exists the row says so rather than measuring a fixture the loader
# refuses with "no ELF magic" (docs/DECISIONS.md entry 724).
elfcc=""
for candidate in "cc" "clang --target=x86_64-linux-gnu" "clang"; do
  if $candidate -O2 -fPIC -shared -Wl,-soname,libtcbfixture.so -o "$work/libtcbfixture.so" "$work/fixture.c" 2>/dev/null; then
    magic=$(head -c 4 "$work/libtcbfixture.so" | od -An -tx1 | tr -d ' \n')
    if [ "$magic" = "7f454c46" ]; then
      elfcc=$candidate
      break
    fi
  fi
done
if [ -z "$elfcc" ]; then
  echo "loader guest tcb: skipped: no compiler here emits an ELF shared object, and a PE fixture is refused by the loader before the block is ever reached"
  exit 0
fi
echo "loader guest tcb: the fixture was built with $elfcc"

host=$(uname -s)
case "$host" in
  Linux) platform=linux ;;
  MINGW*|MSYS*|CYGWIN*) platform=windows ;;
  *) platform=other ;;
esac

run() { ANYANDROID_TRACE_TCB=1 cargo run -q -p anyandroid-native --example dep_call -- "$work/libtcbfixture.so" fixture_entry 2>&1; }

plain=$(run || true)
line=$(sed -n 's/^guest tcb: //p' <<<"$plain" | tail -1)
echo "loader guest tcb: on $platform the loader reports: ${line:-nothing}"

if [ "$platform" = linux ]; then
  if [ "$line" != "not this host: the C library owns the thread pointer" ]; then
    fail "on Linux the loader must report that this host owns the thread pointer and write nothing, and it reported \"${line:-nothing}\""
  fi
  # The read is answered here by the C library's own guard, which is the point: on this host the loader must write nothing
  # and the object's thread-local read must still land somewhere real.
  linux_value=$(sed -n 's/^dep-call: fixture_entry() returned //p' <<<"$plain" | tail -1)
  if [ "${linux_value:-0}" = "0" ]; then
    fail "the fixture's constructor read zero from %fs:0x28, so this host's block is not there either and the row proves nothing"
  fi
  echo "loader guest tcb: the constructor read ${linux_value:-nothing} from the C library's own guard, with the loader writing nothing"
  withheld=$(ANYANDROID_NO_GUEST_TCB=1 run || true)
  withheld_line=$(sed -n 's/^guest tcb: //p' <<<"$withheld" | tail -1)
  if [ "$withheld_line" != "withheld by ANYANDROID_NO_GUEST_TCB" ]; then
    fail "with ANYANDROID_NO_GUEST_TCB set the loader must say so, and it said \"${withheld_line:-nothing}\""
  else
    echo "loader guest tcb: with ANYANDROID_NO_GUEST_TCB set the loader reports: $withheld_line"
  fi
  echo "loader guest tcb: this host proves the call site and the hook; the effect of the block is the Windows run's to prove"
else
  if [ -z "$line" ]; then
    fail "the loader printed no guest tcb line, so the step this row is about did not run"
  fi
  if [ "$line" = "not this host: the C library owns the thread pointer" ]; then
    fail "on this host the loader must establish a block, and it reported that the C library owns the pointer"
  fi
  if ! grep -q '^dep-call: fixture_entry() returned ' <<<"$plain"; then
    fail "the fixture did not return a value with the block established: $(tail -1 <<<"$plain")"
  fi
  with_block=$(sed -n 's/^dep-call: fixture_entry() returned //p' <<<"$plain" | tail -1)
  withheld=$(ANYANDROID_NO_GUEST_TCB=1 run || true)
  withheld_line=$(sed -n 's/^guest tcb: //p' <<<"$withheld" | tail -1)
  echo "loader guest tcb: with the block the constructor read $with_block; withheld, the loader reports: ${withheld_line:-nothing}"
  if [ "$withheld_line" != "withheld by ANYANDROID_NO_GUEST_TCB" ]; then
    fail "with ANYANDROID_NO_GUEST_TCB set the loader must say so, and it said \"${withheld_line:-nothing}\""
  fi
  # Silence is not a pass: the withheld run must be visibly different from the run with the block, either by returning a
  # different value or by not returning at all. A check that only looked for a zero would say nothing when both reads were
  # the same non-zero value or when withholding faulted (docs/DECISIONS.md entry 723).
  withheld_value=$(sed -n 's/^dep-call: fixture_entry() returned //p' <<<"$withheld" | tail -1)
  if [ -z "$withheld_value" ]; then
    echo "loader guest tcb: withheld, the fixture did not return a value at all, which is the difference from $with_block"
  elif [ "$withheld_value" = "$with_block" ]; then
    fail "the constructor read $with_block with the block and the same value without it, so this row cannot tell the two cases apart"
  else
    echo "loader guest tcb: with the block the constructor read $with_block and withheld it read $withheld_value"
  fi
fi

if [ "$failures" -ne 0 ]; then
  echo "loader guest tcb: verdict - $failures check(s) failed"
  exit 1
fi
echo "loader guest tcb: verdict - the loader reports what it did with the guest's thread block on $platform, the withholding hook is visible, and the fixture's constructor runs after it"
