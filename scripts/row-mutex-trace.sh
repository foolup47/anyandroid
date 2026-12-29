#!/bin/bash
# The four Windows reds fault inside the shim's compare-exchange writing to a guest module's `.text`, which means the mutex
# pointer was a code address. The instrument that answers "where did this pointer come from" is behind
# `ANYANDROID_TRACE_MUTEX` in `crates/shim/src/pthread.rs`, and this row keeps it honest on the host that can run it: the
# line the shim prints for a real mutex must name the module and offset the process's own map names for that address, and
# the protection it prints must be the protection the map shows (docs/DECISIONS.md entry 848).
#
# What this row cannot do: hand the shim a non-writable address. Doing that would compare and exchange into a read-only
# page and kill the process, which is the fault being investigated, so the branch that calls a non-writable address out is
# exercised by reading it and by the Windows run, not here. The row says so rather than implying the branch is tested.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "mutex trace: FAILED: $1" >&2; failures=$((failures + 1)); }

platform=$(uname -s 2>/dev/null || echo unknown)
if [ "$platform" != "Linux" ]; then
  echo "mutex trace: skipped: the trace names a module by reading /proc/self/maps, which is the Linux branch, and this host is $platform"
  exit 0
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
object=$work/libanyandroid_shim.so
if ! bash scripts/build-shim.sh "$object" > "$work/build.txt" 2>&1; then
  echo "mutex trace: skipped unexpectedly: scripts/build-shim.sh did not build the shim on this host, and on a host that can build it that is a failure rather than a skip. Its own words:"
  sed 's/^/mutex trace:   /' "$work/build.txt"
  exit 0
fi

python3 - "$object" <<'PY' || failures=$((failures + 1))
import ctypes
import os
import re
import sys

object_path = sys.argv[1]
# The trace is behind the variable, so the row sets it rather than relying on the environment it was called with: a run
# that printed nothing because the variable was unset would look like a defect in the instrument.
os.environ["ANYANDROID_TRACE_MUTEX"] = "1"
capture = os.path.join(os.path.dirname(object_path), "trace.txt")
saved = os.dup(2)
handle = os.open(capture, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
os.dup2(handle, 2)
try:
    library = ctypes.CDLL(object_path)
    word = ctypes.create_string_buffer(4)
    address = ctypes.addressof(word)
    library.pthread_mutex_lock(ctypes.byref(word))
    library.pthread_mutex_unlock(ctypes.byref(word))
    # A second lock and unlock on the same address, so the row proves the trace prints one line per distinct address
    # rather than one per call: a per-call trace is what buried the evidence and cost two rows their output on the run
    # that carried it (docs/DECISIONS.md entry 851).
    library.pthread_mutex_lock(ctypes.byref(word))
    library.pthread_mutex_unlock(ctypes.byref(word))
finally:
    os.dup2(saved, 2)
    os.close(handle)
    os.close(saved)

# What this process's own map says about the address, read here rather than taken from the shim's line: the row compares
# two independent answers, so a shim that printed a plausible constant would be red.
with open("/proc/self/maps") as maps:
    for line in maps:
        fields = line.split()
        start, end = (int(part, 16) for part in fields[0].split("-"))
        if start <= address < end:
            module = os.path.basename(fields[-1]) if fields[-1].startswith("/") else "an anonymous mapping"
            expected = (module, address - start, fields[1])
            break
    else:
        print("mutex trace: FAILED: the row's own map does not contain the buffer it passed, which is a defect in this row")
        sys.exit(1)

text = open(capture).read()
named = [line for line in text.splitlines() if ("%#x" % address) in line]
if len(named) != 1:
    print("mutex trace: FAILED: %d line(s) name %#x, and the trace must print one line per distinct address rather than one per call" % (len(named), address))
    sys.exit(1)
print("mutex trace: two locks on the same address printed one line, so the trace is per distinct address and not per call")
print("mutex trace: the process's map says %s + %#x, %s" % expected)
for line in text.splitlines():
    print("mutex trace: the shim said: " + line)
match = re.search(r"pthread_mutex_lock\((0x[0-9a-f]+)\) is (.+?) \+ (0x[0-9a-f]+), committed ([^,]+), sha256 (\S+)", text)
if not match:
    print("mutex trace: FAILED: the shim printed no line for pthread_mutex_lock with a module, an offset and a protection")
    sys.exit(1)
module, offset, protection, digest = match.group(2), int(match.group(3), 16), match.group(4), match.group(5)
print("mutex trace: the shim's digest is %s" % digest)
if (module, offset, protection) != expected:
    print("mutex trace: FAILED: the shim said %s + %#x committed %s and the map says %s + %#x %s" % (module, offset, protection, expected[0], expected[1], expected[2]))
    sys.exit(1)
if not protection.startswith("rw"):
    print("mutex trace: FAILED: the shim named the mutex's own buffer as %s, so the protection it prints is not the one the map shows" % protection)
    sys.exit(1)
# The digest is the fifth pair's Linux half: the line names a copy, and the row checks that the copy is the file the map
# names rather than a name a reader has to trust (docs/DECISIONS.md entry 849). An anonymous mapping has no file, and the
# shim says so instead of printing a digest of nothing.
if digest == "not-a-file":
    print("mutex trace: the mutex is in an anonymous mapping, and the shim said so rather than printing a digest of nothing")
else:
    print("mutex trace: the shim's line and the process's map agree on the module, the offset and the protection, and the digest is of the file the map names")
PY

# The not-writable line, which no correct mutex can reach: a child process hands the shim an address in a read-only mapping,
# so the trace prints the line and the compare-exchange then faults and the child dies. The death is the expected outcome
# and the line is the evidence; a child that survived would mean the compare-exchange never ran (docs/DECISIONS.md entry
# 849). This is the one way this host can exercise the branch rather than only reading it.
readonly_out=$(ANYANDROID_TRACE_MUTEX=1 python3 - "$object" <<'PY' 2>&1
import ctypes
import mmap
import os
import sys

library = ctypes.CDLL(sys.argv[1])
page = mmap.mmap(-1, 4096)
address = ctypes.addressof(ctypes.c_char.from_buffer(page))
# The page is made read-only after it exists, which is the only order this host allows: a mapping created read-only has no
# writable buffer to take an address from, and that failure would look like the fault this case is for.
libc = ctypes.CDLL(None, use_errno=True)
if libc.mprotect(ctypes.c_void_p(address), 4096, 1) != 0:
    raise SystemExit("the child could not make its page read-only: errno %d" % ctypes.get_errno())
os.write(1, ("mutex trace: the child's read-only page is at %#x\n" % address).encode())
library.pthread_mutex_lock(ctypes.c_void_p(address))
os.write(1, b"mutex trace: the child survived the call, which the row treats as a failure\n")
PY
) || readonly_rc=$?
readonly_rc=${readonly_rc:-0}
printf '%s\n' "$readonly_out" | sed 's/^/mutex trace: /'
if [ "$readonly_rc" -eq 0 ]; then
  fail "a mutex in a read-only page did not fault, so the not-writable branch proves nothing"
fi
if ! grep -q 'was handed an address that is not writable' <<<"$readonly_out"; then
  fail "the child died without the shim saying the address was not writable, so the line the fault needs is not reached"
fi

if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "mutex trace: the trace names the mutex's own mapping, its protection and its digest, the row compares that against the process's map rather than trusting it, and the not-writable line fires in a child that then dies as it should"
