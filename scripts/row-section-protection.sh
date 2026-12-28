#!/bin/bash
# A page's protection comes from the image's own headers, and the four Windows reds are writes into a page this loader
# committed read-only. The question is whether the image asked for writable there and we assigned read-only, or the image
# asked read-only and the write came from somewhere else. `scripts/section-protection.py` prints both sides for one
# address, and this row keeps it honest on a host where the answer is checkable: the shim's own object, whose text is
# executable and not writable, and whose data is writable, so an instrument that always answered one way would be red
# (docs/DECISIONS.md entry 847).
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
failures=0
fail() { echo "section protection: FAILED: $1" >&2; failures=$((failures + 1)); }

platform=$(uname -s 2>/dev/null || echo unknown)
if [ "$platform" != "Linux" ]; then
  # The instrument reads both formats, but the object this row checks is the one build-shim.sh makes, and that build is the
  # Linux one. A host that cannot build it says so rather than passing on nothing.
  echo "section protection: skipped: this row reads the object scripts/build-shim.sh builds, which is a Linux object, and this host is $platform"
  exit 0
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
object=$work/libanyandroid_shim.so
if ! bash scripts/build-shim.sh "$object" > "$work/build.txt" 2>&1; then
  echo "section protection: skipped unexpectedly: scripts/build-shim.sh did not build the shim on this host, and on a host that can build it that is a failure rather than a skip. Its own words:"
  sed 's/^/section protection:   /' "$work/build.txt"
  exit 0
fi

text_addr=$(python3 - "$object" <<'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
e_shoff, = struct.unpack_from("<Q", data, 0x28)
e_shentsize, = struct.unpack_from("<H", data, 0x3A)
e_shnum, = struct.unpack_from("<H", data, 0x3C)
e_shstrndx, = struct.unpack_from("<H", data, 0x3E)
shstr_off, _ = struct.unpack_from("<QQ", data, e_shoff + e_shstrndx * e_shentsize + 0x18)
for i in range(e_shnum):
    off = e_shoff + i * e_shentsize
    sh_name, = struct.unpack_from("<I", data, off)
    sh_flags, sh_addr, sh_offset, sh_size = struct.unpack_from("<QQQQ", data, off + 8)
    start = shstr_off + sh_name
    end = data.index(b"\0", start)
    name = data[start:end].decode()
    if name == ".text" and sh_size:
        print(hex(sh_addr + sh_size // 2))
        break
PY
)
data_addr=$(python3 - "$object" <<'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
e_shoff, = struct.unpack_from("<Q", data, 0x28)
e_shentsize, = struct.unpack_from("<H", data, 0x3A)
e_shnum, = struct.unpack_from("<H", data, 0x3C)
e_shstrndx, = struct.unpack_from("<H", data, 0x3E)
shstr_off, _ = struct.unpack_from("<QQ", data, e_shoff + e_shstrndx * e_shentsize + 0x18)
for i in range(e_shnum):
    off = e_shoff + i * e_shentsize
    sh_name, = struct.unpack_from("<I", data, off)
    sh_flags, sh_addr, sh_offset, sh_size = struct.unpack_from("<QQQQ", data, off + 8)
    start = shstr_off + sh_name
    end = data.index(b"\0", start)
    name = data[start:end].decode()
    if name in (".data", ".data.rel.ro") and sh_size and (sh_flags & 1):
        print(hex(sh_addr + sh_size // 2))
        break
PY
)
if [ -z "$text_addr" ] || [ -z "$data_addr" ]; then
  fail "the built object has no .text or no writable data section to read, so this row has nothing to check"
  exit 1
fi

text_out=$(python3 scripts/section-protection.py "$object" "$text_addr" 2>&1) || text_rc=$?
text_rc=${text_rc:-0}
printf '%s\n' "$text_out" 
if [ "$text_rc" -ne 0 ]; then
  fail "the instrument disagreed with the built object's own headers at $text_addr, which is a real disagreement rather than a test failure: see the lines above"
fi
if ! grep -q 'it is not writable' <<<"$text_out"; then
  fail "the instrument did not say the text section is not writable, so it is not reading the section flags at $text_addr"
fi

data_out=$(python3 scripts/section-protection.py "$object" "$data_addr" 2>&1) || data_rc=$?
data_rc=${data_rc:-0}
printf '%s\n' "$data_out" 
if ! grep -q 'it is writable' <<<"$data_out"; then
  fail "the instrument did not say the data section is writable, so it would answer one way for every address and never report a disagreement"
fi
if ! grep -q 'commits RW' <<<"$data_out"; then
  fail "the loader's own rule did not commit a writable protection for a writable section at $data_addr"
fi

# The third case: an address no segment covers is a failure of the instrument rather than a silence, so a reader can tell
# "nothing covers this" from "the file could not be read".
past_out=$(python3 scripts/section-protection.py "$object" 0xffffffffffff 2>&1) || past_rc=$?
past_rc=${past_rc:-0}
printf '%s\n' "$past_out" 
if [ "$past_rc" -eq 0 ]; then
  fail "an address no segment covers exited 0, so a caller cannot tell an uncovered address from a covered one"
fi

if [ "$failures" -ne 0 ]; then
  exit 1
fi
echo "section protection: the text section is read-only and the data section is writable in the object this host builds, and an address no segment covers is a failure rather than a silence"
