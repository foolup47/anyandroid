#!/usr/bin/env bash
# The pinned object's own value through this tree's own loader, on whatever host this runs on (entry 493).
#
# A5's value is proven on Linux through `dlopen` and a shim shared object, which is a Linux mechanism. The claim A5 makes
# is about Windows, so the same call has to be made through the loader that runs there. `crates/native/examples/luanti_value.rs`
# is the host half: it loads the pinned object with `Image::load_with`, resolves its imports from the shim's tables, and
# calls the object's own SHA-1 over its own `.text` as the loader mapped it.
#
# This row's job today is to measure the frontier and say which side of it the run is on. If the object loads, the digest
# is compared with an oracle computed here from the APK and a mismatch fails. If it does not load, the loader's own refusal
# is printed as the frontier and the row skips with it - a load the tree cannot do yet is not a regression, and a row that
# called it a failure would be red every day until the loader grows the ability, which teaches nobody anything.
#
# What it does now: reaches the comparison. The object loads through this tree's own loader and the digest is compared with
# the oracle computed here from the APK; a mismatch is a failure, and the frontier is printed only when the load is refused
# (docs/DECISIONS.md entries 493 and 506).
set -euo pipefail
. "$(dirname "$0")/platform.sh"
# The row branches on which half it can run and prints which, before it measures anything. The extraction and the oracle are
# portable (python's zipfile and hashlib); what the Windows half still needs is a link line that puts the shim into a PE object
# and the patched-oracle path for the canary rewrite, and this tree has neither yet, so a non-Linux host prints that and stops
# rather than skipping in silence (docs/DECISIONS.md entry 509).
shim_dll=""
if [ "$platform" != "Linux" ]; then
  # The Windows half. PE has no version nodes and no PLT, so the DLL carries the 46 names the crate implements and the 332
  # the ELF aliases forward through the PLT are the loader's to bind against host modules - and the row prints how many it
  # answered and how many it could not, because an answer whose origin is not reported is the structurally-zero defect
  # (docs/DECISIONS.md entry 510).
  echo "luanti value: host $platform, running the Windows half; patch state - off for the first two runs and on for the third; routes - the object's mapped text hashed twice and the oracle applied to the file's own bytes from the loader's own site list; the shim is a PE DLL and the 332 forwarded names are the loader's, not the DLL's"
  # The build's own words, not a paraphrase: the first Windows run reddened here and the log carried only this row's sentence,
  # so the one line that would say whether it was the target, the crate type, the linker or a missing symbol never arrived
  # (docs/DECISIONS.md entry 512).
  # `|| dll_rc=$?` on the same line: a bare `x=$(...)` under `set -e` exits the shell before the status is read, which is the
  # fourth time this shape has bitten this tree (docs/DECISIONS.md entry 512).
  dll_rc=0
  dll_out=$(bash scripts/build-shim-dll.sh 2>&1) || dll_rc=$?
  if [ "$dll_rc" -ne 0 ]; then
    echo "luanti value: the shim DLL could not be built for this host; the build said, in its own words:"
    # The whole capture, not its last twenty lines: with a rendered diagnostic the head of a failed build carries the command
    # header and the "error: linking with link.exe failed" line, while the tail carries the symbols, so a tail kept the wrong
    # end of the note (docs/DECISIONS.md entry 520).
    printf '%s\n' "$dll_out"
    exit 1
  fi
  # The diagnostic prints on success too: the artifact list and the .dll search are what say where the DLL came from, and a
  # capture that prints only on failure hides exactly the success a reader is inspecting (docs/DECISIONS.md entry 515).
  printf '%s\n' "$dll_out"
  shim_dll=$(printf '%s\n' "$dll_out" | tail -1)
  if [ ! -f "$shim_dll" ]; then
    echo "luanti value: the build succeeded and named $shim_dll, which is not a file; the build said:"
    printf '%s\n' "$dll_out"
    exit 1
  fi
  echo "luanti value: the shim DLL is $shim_dll"
  if python3 scripts/pe-exports.py "$shim_dll" crates/shim/implemented.txt | tail -3; then
    echo "luanti value: every name crates/shim/implemented.txt lists is an export of the built DLL, checked against the image and not the crate - that list is the 75 the crate implements, of which the luanti guest requires 46 at LIBC and the loader binds the other 332 forwarded names"
  else
    echo "luanti value: the built DLL does not export every name the crate implements, so the image and the crate disagree"
    exit 1
  fi
fi
echo "luanti value: host $platform, running the Linux half; patch state - off for the first two runs and on for the third; routes - the object's mapped text hashed twice (unpatched, then patched) and the oracle applied to the file's own bytes, rewritten from the loader's own site list; the site counts this row asserts on are printed where they are measured, before any digest is compared"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
failures=0
# fail() records a check and returns, so the row can report every check in one pass. It does not stop the script, and that
# is the contract a call site has to respect: if the code after the call reads a value only a passing path assigns, the call
# site must exit itself. Two sites broke it and were found by someone reading this file rather than by the audit that added
# this comment: the same-words branch, which died on an unbound variable instead of reporting, and the block below it, which
# read `guest_line` from a value assigned much further down and would have died on exactly the host that reaches the loader.
# The rule is the rule; the audit behind it was not complete, and the honest status of the rest is that they have been read
# once, not proved (docs/DECISIONS.md entry 526).
fail() { echo "luanti value: FAILED: $1"; failures=$((failures + 1)); }
work=$(mktemp -d)
# One EXIT trap, not two: a later `trap ... EXIT` replaces an earlier one, which is how a cleanup step was silently
# dropped once (docs/DECISIONS.md entry 576).
trap 'rm -rf "$work"' EXIT

url=${A5_LUANTI_URL:-https://f-droid.org/repo/net.minetest.minetest_5180001.apk}
apk_sha=6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac
luanti_sha=23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2
luanti_size=20555728
cache=${A5_CACHE:-$HOME/.cache/a5}
mkdir -p "$cache"
apk=$cache/net.minetest.minetest_5180001.apk
skip() { echo "luanti value: skipped, $1"; exit 0; }

if [ ! -f "$apk" ]; then
  command -v curl >/dev/null 2>&1 || skip "curl is not on PATH and the APK is not cached at $apk, so nothing was loaded"
  curl -sS -L --max-time 120 -o "$apk.part" "$url" || skip "the APK could not be fetched from $url, so nothing was loaded"
  mv "$apk.part" "$apk"
fi
[ "$(sha256sum "$apk" | cut -d' ' -f1)" = "$apk_sha" ] ||
  { echo "luanti value: the APK at $apk is not the pinned one, so the wrong bytes would have been loaded"; exit 1; }

objdir=$work/obj
mkdir -p "$objdir"
# Every x86_64 object the APK carries rather than two named ones, extracted with the spelling the tree already uses -
# `scripts/android-object.sh` and `scripts/b7-prep.sh` both open the APK with Python's `zipfile` module - rather than `unzip`,
# which the Windows job does not carry. For this APK that is the same two files, so the change buys nothing here and the row
# says how many it found rather than implying it found more (docs/DECISIONS.md entries 506 and 507).
python3 - "$apk" "$objdir" <<'INNER'
import sys, zipfile, os
apk, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk) as archive:
    wanted = [n for n in archive.namelist() if n.startswith("lib/x86_64/") and n.endswith(".so")]
    for name in wanted:
        archive.extract(name, out)
print("luanti value: extracted %d object(s) from the APK with python's zipfile" % len(wanted))
INNER
echo "luanti value: the APK's x86_64 objects, $(ls "$objdir/lib/x86_64"/*.so | wc -l) of them: $(cd "$objdir/lib/x86_64" && ls *.so | tr '\n' ' ')"
luanti=$objdir/lib/x86_64/libluanti.so
[ "$(stat -c%s "$luanti")" = "$luanti_size" ] || { echo "luanti value: libluanti.so is $(stat -c%s "$luanti") bytes, the pin says $luanti_size"; exit 1; }
[ "$(sha256sum "$luanti" | cut -d' ' -f1)" = "$luanti_sha" ] || { echo "luanti value: libluanti.so does not match its pin"; exit 1; }

# The names the shim load did not resolve, asked of the host directly (docs/DECISIONS.md entry 538). The census above says
# what is unanswered by the shim's surface, the objects and this host; this asks the one question that decides what to do
# about it - would `sys::host_symbol` answer each of them here - and prints the two lists by name, so on the runner the
# answer is the Windows host's and not a table that approximates it.
unresolved_names=$(grep -v '^#' crates/shim/census/windows-unresolved.txt | tr '\n' ' ')
if [ -n "$unresolved_names" ]; then
  export PATH="$HOME/.cargo/bin:$PATH"
  if host_out=$(cargo run -q -p anyandroid-native --example host_symbols -- $unresolved_names 2>&1); then
    printf '%s\n' "$host_out" | sed 's/^/luanti value: /'
  else
    # A green row is a claim, and this claim would be false: the number that decides what happens to these names would be
    # absent from a gate that passed. The reason is printed and the row fails (docs/DECISIONS.md entry 539).
    printf '%s\n' "$host_out" | sed 's/^/  /'
    fail "the host-symbol measurement did not run, so whether this host answers the shim load's unresolved names is unknown"
  fi
fi

# The census, printed as three lists rather than as a number (docs/DECISIONS.md entry 533): the load now reports every name
# it could not resolve, so the reached set comes from a run; this block says which names are unanswered in the first place,
# so a reader can tell "not reached" from "not answered". The three lists are three different problems, not one backlog.
census_rc=0
python3 - "$objdir" <<'INNER' || census_rc=$?
import ctypes, os, subprocess, sys
objdir = sys.argv[1]
objects = sorted(
    os.path.join(objdir, "lib", "x86_64", n)
    for n in os.listdir(os.path.join(objdir, "lib", "x86_64"))
    if n.endswith(".so"))
def undefined(path):
    out = subprocess.run(["nm", "-D", "--undefined-only", path], capture_output=True, text=True)
    if out.returncode != 0:
        raise SystemExit("luanti census: nm could not read %s: %s" % (path, out.stderr.strip()))
    return {line.split()[-1].split("@")[0] for line in out.stdout.splitlines() if line.split()}
names = set()
for path in objects:
    names |= undefined(path)
def listed(path):
    if not os.path.exists(path):
        return set()
    return {l.strip() for l in open(path) if l.strip() and not l.startswith("#")}
implemented = listed("crates/shim/implemented.txt")
guest = listed("crates/shim/census/luanti.guest-provided.txt")
windows = listed("crates/shim/windows-provided.txt")
# The host table, built where the row runs. On Windows the process's own handle is not a C library, so `CDLL(None)` raised
# TypeError and the whole block printed nothing on the platform that matters (docs/DECISIONS.md entry 534): the table is
# asked of every module the process has loaded now, and a failure to build it is printed rather than swallowed.
def host_table():
    if os.name == "nt":
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        psapi.EnumProcessModules.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p), ctypes.c_uint32, ctypes.POINTER(ctypes.c_uint32)]
        process = k32.GetCurrentProcess()
        needed = ctypes.c_uint32(0)
        psapi.EnumProcessModules(process, None, 0, ctypes.byref(needed))
        count = needed.value // ctypes.sizeof(ctypes.c_void_p)
        if count == 0:
            raise OSError("EnumProcessModules reported no modules for this process")
        modules = (ctypes.c_void_p * count)()
        if not psapi.EnumProcessModules(process, modules, needed.value, ctypes.byref(needed)):
            raise OSError("EnumProcessModules failed with %d" % ctypes.get_last_error())
        answered = set()
        for module in modules:
            for name in names:
                if name in answered:
                    continue
                if k32.GetProcAddress(ctypes.c_void_p(module), name.encode()):
                    answered.add(name)
        return answered
    libc = ctypes.CDLL(None)
    answered = set()
    for n in names:
        try:
            getattr(libc, n)
            answered.add(n)
        except AttributeError:
            pass
    return answered

host = None
try:
    host = host_table()
except Exception as why:
    print("luanti census: the host table could not be built here (%s: %s), so the host column is unknown and the lists that need it are left out rather than printed as if it were empty" % (type(why).__name__, why))
print("luanti census: %d undefined name(s) across %d object(s), read with nm -D --undefined-only and stripped of versions" % (len(names), len(objects)))
if host is None:
    print("luanti census: crates/shim/implemented.txt names %d and the objects define %d of them; the host's answer count is unknown on this run" % (len(implemented), len(guest)))
else:
    print("luanti census: crates/shim/implemented.txt names %d, the objects define %d of them, and this host answers %d" % (len(implemented), len(guest), len(host)))
if host is not None:
    unanswered_here = sorted(n for n in names if n not in implemented and n not in guest and n not in host)
    print("luanti census: not answered by the shim, the objects or this host: %d name(s)" % len(unanswered_here))
    for n in unanswered_here:
        print("  %s" % n)
# The file against the run: `crates/shim/windows-provided.txt` is a hand-written list of what the platform provides, and on
# the runner it claimed a name the shim's own unresolved list said nothing answered. Where the host table was measured, the
# disagreement is printed naming both sides rather than left for a reader to notice (docs/DECISIONS.md entry 534).
if host is not None and os.name == "nt":
    claims_unanswered = sorted(n for n in names if n in windows and n not in host)
    answers_unclaimed = sorted(n for n in names if n not in windows and n in host)
    if claims_unanswered or answers_unclaimed:
        print("luanti census: crates/shim/windows-provided.txt and this process's loaded modules disagree: the file claims %d name(s) the loader does not answer, and the loader answers %d the file does not name" % (len(claims_unanswered), len(answers_unclaimed)))
        for n in claims_unanswered:
            print("  the file says the platform has %s, and no loaded module answers it" % n)
        for n in answers_unclaimed:
            print("  a loaded module answers %s, and the file does not name it" % n)
    else:
        print("luanti census: crates/shim/windows-provided.txt and this process's loaded modules agree on every name the objects ask for")
unanswered_windows = sorted(n for n in names if n not in implemented and n not in guest and n not in windows)
print("luanti census: not answered by the shim, the objects or crates/shim/windows-provided.txt: %d name(s)" % len(unanswered_windows))
for n in unanswered_windows:
    print("  %s" % n)
reexport = [] if host is None else sorted(n for n in names if n not in implemented and n not in guest and n in windows and n in host)
if host is None:
    print("luanti census: the re-export class needs the host table, which this run could not build, so it is not printed")
else:
    print("luanti census: the host provides and the shim does not export, so it would have to be re-exported: %d name(s)" % len(reexport))
for n in reexport:
    print("  %s" % n)
INNER
if [ "$census_rc" -ne 0 ]; then
  echo "luanti value: the census could not be computed, so the three lists above are missing; the load's own unresolved list is still the measurement"
fi

read -r text_vaddr text_offset text_size < <(python3 - "$luanti" <<'INNER'
import struct, sys
blob = open(sys.argv[1], "rb").read()
shoff = struct.unpack_from("<Q", blob, 0x28)[0]
shentsize = struct.unpack_from("<H", blob, 0x3A)[0]
shnum = struct.unpack_from("<H", blob, 0x3C)[0]
shstrndx = struct.unpack_from("<H", blob, 0x3E)[0]
sh = lambda i: struct.unpack_from("<IIQQQQIIQQ", blob, shoff + i * shentsize)
names_at = sh(shstrndx)[4]
def name(i):
    at = names_at + sh(i)[0]
    return blob[at:blob.index(b"\0", at)].decode()
for i in range(shnum):
    if name(i) == ".text":
        fields = sh(i)
        print("%#x %#x %d" % (fields[3], fields[4], fields[5]))
        break
INNER
)
# Python on Windows writes CRLF, and `read` strips the newline but not the carriage return: the last field would carry a
# \r that Python tolerates in int() and a strict parse does not, which is what stopped both Windows runs at "the section
# size is not a number". All three fields are stripped, not only the one that showed it - the day the order changes, the
# one that showed it will be first (docs/DECISIONS.md entry 526).
text_vaddr=${text_vaddr%$'\r'}
text_offset=${text_offset%$'\r'}
text_size=${text_size%$'\r'}
[ -n "${text_size:-}" ] || { echo "luanti value: the object has no .text section, so there is nothing to hash"; exit 1; }
oracle=$(python3 - "$luanti" "$text_offset" "$text_size" <<'INNER'
import hashlib, sys
blob = open(sys.argv[1], "rb").read()
offset, size = int(sys.argv[2], 0), int(sys.argv[3], 0)
print(hashlib.sha1(blob[offset:offset + size]).hexdigest())
INNER
)
# Command substitution strips newlines, not carriage returns, so a digest captured from python on Windows ends in \r and the
# comparison this row exists for would fail on a byte the log does not show (docs/DECISIONS.md entry 526).
oracle=${oracle%$'\r'}
echo "luanti value: host $(uname -s), the object's .text is $text_size bytes at $text_vaddr, and the oracle from the APK is $oracle"

# Two runs, because the shim moves the frontier and the entry says so (docs/DECISIONS.md entry 502). The first hands no
# shim over and is the guest alone; the second hands the shim's own shared object over as a module. A row that only ran
# the second leaves the entry's sentence about the guest-alone frontier a sentence about the code rather than a
# measurement, which is what the parent caught on 502's first cut.
#
# The shim is built here rather than assumed, and the row prints the module's own load beside the guest's: one
# implementation of the shim surface registered in the resolution scope, instead of the second registry of entries
# 495-501.
shim=$work/libanyandroid_shim_luanti.so
if [ -n "$shim_dll" ]; then
  # The Windows half built the DLL above; the Linux staticlib-and-version-script route does not exist on PE.
  shim=$shim_dll
else
  SHIM_GUEST=luanti bash scripts/build-shim.sh "$shim" >/dev/null 2>&1 || {
    echo "luanti value: the shim for the luanti census could not be built, so the module path is not measured here"
    exit 1
  }
fi

# The shim's own undefined names, listed in full rather than discovered one refusal at a time: the loader's answer is
# either that it resolved all of them or that it named the ones it could not, and a frontier that arrives one name per
# bundle is the slowest way to learn a list that can be read (docs/DECISIONS.md entry 505).
# The undefined names, with a spelling that exists on both hosts and a line saying which one ran: GNU nm spells it
# `nm -D --undefined-only`, LLVM's does not take -D, and the Windows job carries the LLVM one (docs/DECISIONS.md entry 507).
nm_spelling=""
# Which tool can read this image is decided by the image, not by a tool's exit status: GNU nm on this host exits 0 on a PE
# file and prints nothing, which is the same silent shape that reddened the Windows run - a reader that "succeeded" and
# answered nothing (docs/DECISIONS.md entry 524). A PE image has no symbol table to ask; what it needs the host to answer is
# its import table, and a PE tool reads that.
if [ "$(head -c 2 "$shim" 2>/dev/null)" = "MZ" ]; then
  if command -v llvm-readobj >/dev/null 2>&1 && llvm-readobj --coff-imports "$shim" > "$work/shim-pe.txt" 2>/dev/null; then
    nm_spelling="llvm-readobj --coff-imports"
    sed -n 's/^ *Symbol: \([^ ]*\).*/\1/p' "$work/shim-pe.txt" | sort -u > "$work/shim-undefined.txt"
  elif command -v dumpbin >/dev/null 2>&1 && dumpbin //imports "$shim" > "$work/shim-pe.txt" 2>/dev/null; then
    nm_spelling="dumpbin //imports"
    sed -n 's/^ *[0-9A-Fa-f]* \([A-Za-z_][A-Za-z0-9_@?$]*\)$/\1/p' "$work/shim-pe.txt" | sort -u > "$work/shim-undefined.txt"
  elif command -v llvm-objdump >/dev/null 2>&1 && llvm-objdump -p "$shim" > "$work/shim-pe.txt" 2>/dev/null; then
    nm_spelling="llvm-objdump -p"
    sed -n 's/^ *[0-9a-fA-F]* *[0-9]* *\([A-Za-z_][A-Za-z0-9_@?$]*\)$/\1/p' "$work/shim-pe.txt" | sort -u > "$work/shim-undefined.txt"
  else
    echo "luanti value: FAILED: $shim is a PE image and none of 'llvm-readobj --coff-imports', 'dumpbin //imports' or 'llvm-objdump -p' could read its imports, so this row would not know what the host has to answer"
    exit 1
  fi
elif nm -D --undefined-only "$shim" > "$work/shim-nm.txt" 2>/dev/null; then
  nm_spelling="nm -D --undefined-only"
  awk '{print $NF}' "$work/shim-nm.txt" | sed 's/@.*//' | sort -u > "$work/shim-undefined.txt"
elif llvm-nm --undefined-only "$shim" > "$work/shim-nm.txt" 2>/dev/null; then
  nm_spelling="llvm-nm --undefined-only"
  awk '{print $NF}' "$work/shim-nm.txt" | sed 's/@.*//' | sort -u > "$work/shim-undefined.txt"
else
  echo "luanti value: FAILED: neither 'nm -D --undefined-only' nor 'llvm-nm --undefined-only' read $shim, so the shim's undefined names could not be listed and the host's answers are unknown"
  exit 1
fi
# Which tool read the image is printed before anything is done with what it read: an entry that names a tool is a claim the
# log has to be able to answer for, and this is the line that answers it (docs/DECISIONS.md entry 524).
echo "luanti value: the shim's own undefined names read with $nm_spelling"
shim_undefined=$(wc -l < "$work/shim-undefined.txt")
if [ "$shim_undefined" -eq 0 ]; then
  echo "luanti value: FAILED: the shim's own undefined names could not be read from $shim with $nm_spelling, so this row would not know what the host has to answer"
  exit 1
fi
echo "luanti value: the shim's own undefined names, $shim_undefined of them, the whole list:"
sed 's/^/  /' "$work/shim-undefined.txt"

# The soname map, printed name by name: the guest's DT_NEEDED names the device's sonames, the eight bionic ones are the
# shim, and libz.so is the host's zlib. The same mapping the dlopen path uses (docs/DECISIONS.md entries 489 and 505).
for n in libc libm libdl liblog libandroid libGLESv2 libGLESv1_CM libOpenSLES; do
  echo "luanti value: soname $n.so -> the shim module"
done
# zlib, found with a spelling that exists on both hosts: `ctypes.util.find_library` asks the platform, where `ldconfig -p`
# and two Linux paths ask only Linux (docs/DECISIONS.md entry 507).
# A candidate counts when the host's own loader can load it, not when it is a file: `ctypes.util.find_library` returns a
# soname (`libz.so.1` on Linux, a bare DLL name on Windows) and `os.path.isfile` on that is false, which is why the first
# candidate never matched and the row reported no zlib on a host that has one. The winner is printed as what it is - a path
# or a name the loader resolves - rather than as a description of the strategy (docs/DECISIONS.md entry 508).
zlib=""
zlib_kind=""
host_os=$(uname -s 2>/dev/null || echo unknown)
# On Windows there is no soname to ask for: `ctypes.util.find_library` returns a name the loader will not resolve on its
# own, `ldconfig` does not exist, and the /lib paths cannot exist. So the search is the one a Windows loader does - the
# directories this shell can see it looking in - and every attempt is printed with its outcome, because "no zlib" and "a
# zlib this loader cannot use" are different problems with different fixes (docs/DECISIONS.md entry 525).
find_zlib_windows() {
  local d n cand err dirs
  # Parameter expansion, not `tr`: an instrument that reports what PATH contains must not need a tool that lives on PATH,
  # and with tr absent dirs would be empty and every PATH directory would be skipped without a word (docs/DECISIONS.md
  # entry 525).
  dirs=${PATH//:/ }
  if command -v cc >/dev/null 2>&1; then
    local cc_dir
    cc_dir=$(dirname "$(command -v cc)")
    dirs="$dirs $cc_dir $(dirname "$cc_dir")/bin $(dirname "$cc_dir")/lib"
  fi
  dirs="$dirs /c/Windows/System32 /c/Windows/SysWOW64"
  for d in $dirs; do
    [ -d "$d" ] || continue
    for n in zlib1.dll libz.dll z.dll zlib.dll; do
      cand="$d/$n"
      [ -f "$cand" ] || continue
      if err=$(python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$cand" 2>&1); then
        echo "luanti value: zlib attempt $cand -> loaded"
        zlib=$cand
        zlib_kind="a path this host's loader loaded"
        return 0
      fi
      echo "luanti value: zlib attempt $cand -> the loader said: ${err##*$'\n'}"
    done
  done
  # The loader's own search, by bare name, as a last attempt: that is how Windows resolves a dependency in practice.
  for n in zlib1.dll libz.dll z.dll zlib.dll; do
    if err=$(python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$n" 2>&1); then
      echo "luanti value: zlib attempt $n (bare name, the loader's own search) -> loaded"
      zlib=$n
      zlib_kind="a name the host loader resolves"
      return 0
    fi
    echo "luanti value: zlib attempt $n (bare name, the loader's own search) -> the loader said: ${err##*$'\n'}"
  done
  return 1
}
case "$host_os" in
  MINGW*|MSYS*|CYGWIN*)
    find_zlib_windows || true
    ;;
  *)
    for c in "$(python3 -c 'import ctypes.util; print(ctypes.util.find_library("z") or "")' 2>/dev/null)" \
             "$(ldconfig -p 2>/dev/null | awk '/libz\.so\.1 /{print $NF; exit}')" \
             /lib/x86_64-linux-gnu/libz.so.1 /usr/lib/x86_64-linux-gnu/libz.so.1; do
      [ -n "$c" ] || continue
      if [ -f "$c" ]; then zlib=$c; zlib_kind="a path"; break; fi
      if python3 -c "import ctypes, sys; ctypes.CDLL(sys.argv[1])" "$c" 2>/dev/null; then
        zlib=$c; zlib_kind="a name the host loader resolves"; break
      fi
    done
    ;;
esac
if [ -z "$zlib" ]; then
  echo "luanti value: FAILED: this host has no zlib that its own loader can load, and libluanti.so asks for libz.so, so the load would stop at a dependency this row cannot answer. On a Windows host the attempts above are the whole list it tried; a runner with no zlib at all and a runner with one this loader cannot use both look like this, and the attempts say which."
  exit 1
fi
echo "luanti value: zlib is $zlib, $zlib_kind"
echo "luanti value: soname libz.so -> the host's zlib ($zlib)"
export ANYANDROID_ZLIB=$zlib

# run_example <label> <shim file, empty for none>
# Prints the example's own lines indented and sets $rc, $out, $got and $frontier for the caller. The status is captured
# with `|| rc=$?` so it is this function's value rather than a side effect of a shell option, and a run that neither
# computed a digest nor printed the loader's own words fails here instead of being reported as a frontier.
run_example() {
  local label=$1 shimfile=$2
  rc=0
  if [ -n "$shimfile" ]; then
    out=$(ANYANDROID_SHIM="$shimfile" cargo run -q -p anyandroid-native --example luanti_value -- "$luanti" "$text_vaddr" "$text_size" 2>&1) || rc=$?
  else
    out=$(cargo run -q -p anyandroid-native --example luanti_value -- "$luanti" "$text_vaddr" "$text_size" 2>&1) || rc=$?
  fi
  echo "luanti value: the $label run exited $rc"
  printf '%s\n' "$out" | sed 's/^/  /'
  got=$(sed -n 's/^luanti-value: host [a-z]* computed \([0-9a-f]\{40\}\)$/\1/p' <<<"$out" | tail -1)
  # Stripped like every other value taken from a captured line, though this one comes from the example's own stdout and Rust
  # writes \n without translating: the file should treat one source one way, and an empty `got` here would send the row down
  # the frontier branch and report "the shim did not reach the loader" on the host that is hardest to debug
  # (docs/DECISIONS.md entry 526).
  got=${got%$'\r'}
  frontier=
  if [ "$rc" -ne 0 ] || [ -z "$got" ]; then
    # The frontier, in the loader's own words. Not a failure on its own: a load the tree cannot do yet is not a
    # regression, and a row that called it one would be red every day until the loader grows the ability.
    frontier=$(sed -n 's/^luanti-value: the object did not load: //p' <<<"$out" | tail -1)
    if [ -z "$frontier" ]; then
      frontier=$(sed -n 's/^luanti-value: //p' <<<"$out" | tail -1)
    fi
    if [ -z "$frontier" ]; then
      echo "luanti value: FAILED: the $label run exited $rc and neither computed a digest nor said why"
      exit 1
    fi
  fi
  # A non-zero exit that is not the loader's own 2 is a crash, and a crash is a red rather than a frontier or a skip: the
  # shim run segfaulted after computing the pinned digest once, and folding 139 into the skip branch turned it into a green
  # the gate counted as a pass (docs/DECISIONS.md entry 544). The exit code and the last lines are printed, because the
  # truncated tail is what says where it died.
  # 2 is the loader's own "the object did not load" and is a frontier only when no digest was produced: a run that printed a
  # digest and then exited 2 is a contradiction, and one that printed a digest and exited anything else is a crash after its
  # measurement (docs/DECISIONS.md entry 545).
  # Every run's page-state walk is printed, whatever its verdict: a walk that only appears when a run fails cannot be compared
  # with one that passes, and the comparison is what says whether the patch step covers a hole (docs/DECISIONS.md entry 547).
  walk=$(grep -m1 '^luanti-value: [0-9]* unreadable run(s) in the range' <<<"$out" || true)
  if [ -n "$walk" ]; then
    echo "luanti value: measured: the $label run's page-state walk: ${walk#luanti-value: }"
  else
    echo "luanti value: measured: the $label run's page-state walk printed no summary line, so it cannot be compared"
  fi
  grep '^luanti-value: unreadable run at offset' <<<"$out" | sed 's/^/  /' || true
  # On Windows the unpatched run must die, and it must die at the epilogue canary read with the base read as 0: the
  # platform discards a user-written %fs base across a context switch (docs/DECISIONS.md entries 577 and 582), so a run
  # that survived would mean the canary patch is doing nothing at all. The death is asserted by where it happened and
  # what the handler read, not merely by the process ending: a death anywhere else is a different defect and still reds
  # the row. On Linux, where the base survives, the same run stays asserted as an exit 0 below.
  if [ "$label" = "with the shim" ] && [ -n "$shim_dll" ]; then
    # The unpatched run dies at a known instruction, and the assertion is that address and the base the handler read, not a
    # phrase: the fixture's own phase line only prints where a placement was set, and this example never sets one, so keying
    # on it would have failed every Windows run for a reason the row does not account for (docs/DECISIONS.md entry 583).
    fault_at=$(sed -n 's/.*instruction at 0x\([0-9a-f]*\).*/\1/p' <<<"$out" | tail -1)
    # The base comes from the line the example prints on load - "the object loaded on this host, N bytes, base 0x...,
    # M symbols resolved" - and not from fsguest's placement line, which prints only where set_placement was called and
    # the value example never calls it (docs/DECISIONS.md entries 583 and 584).
    loaded=$(sed -n 's/.*the object loaded on this host, [0-9]* bytes, base 0x\([0-9a-f]*\),.*/\1/p' <<<"$out" | tail -1)
    # text_vaddr carries its own "0x" (the python block prints with %#x), so it is used as it is. And the arithmetic runs in
    # a subshell so a malformed value fails a named check instead of killing the row at a bash token error, which is how
    # this branch died on 584's Windows run before any check of its own ran (docs/DECISIONS.md entry 585).
    text_start=$( ( printf '%x' $(( 0x$loaded + $text_vaddr )) ) 2>/dev/null ) || text_start=""
    if [ -z "$text_start" ]; then
      fail "this row could not compute the text offset from the base it parsed (base ${loaded:-none}, text_vaddr ${text_vaddr:-none}), so the location assertion could not run and this is a failure of the row's own arithmetic rather than a finding about the run"
    fi
    echo "luanti value: measured: the with the shim run's faulting instruction is at 0x${fault_at:-none} and the object's mapped text starts at 0x${text_start:-unknown}"
    if [ "$rc" -eq 0 ]; then
      fail "the with the shim run exited 0 on $platform, so the object's canary read did not fault with the base lost, and the canary patch is not load-bearing here"
    else
      if [ -z "$loaded" ]; then
        fail "this row could not find the example's load line (\"the object loaded on this host, ... bytes, base 0x..., ... symbols resolved\") in the with the shim run's output, so the object's base is unknown and this is a parse failure rather than a death"
      elif [ -z "$fault_at" ]; then
        fail "this row could not find a fault line (\"instruction at 0x...\") in the with the shim run's output, so the run's death is not described by a line this row can read"
      else
        offset=$( ( printf '%d' $(( 0x$fault_at - 0x$text_start )) ) 2>/dev/null ) || offset=""
        if [ -z "$offset" ]; then
          fail "this row could not compute the fault's offset into .text (instruction 0x${fault_at:-none}, text start 0x${text_start:-none}), so the location assertion could not run"
          return 0
        fi
        # What the instruction there is, read out of the object rather than compared with a pinned offset: the bytes at the
        # faulting instruction have to be the canary load itself, `mov %fs:0x28,<reg>` (64 48 8b 04 25 28 00 00 00), so a
        # death anywhere else fails on its own bytes and needs no table (docs/DECISIONS.md entry 583).
        bytes=$(python3 - "$luanti" "$(( $text_vaddr + offset ))" <<'INNER'
import sys
path, at = sys.argv[1], int(sys.argv[2])
with open(path, "rb") as handle:
    handle.seek(at)
    print(handle.read(9).hex())
INNER
)
        echo "luanti value: measured: the fault is 0x$(printf '%x' $offset) into .text, where the object's bytes are $bytes"
        if [ "$bytes" != "64488b042528000000" ]; then
          fail "the with the shim run exited $rc on $platform at 0x$fault_at, which is 0x$(printf '%x' $offset) into .text and not a canary load (its bytes are $bytes), so it died somewhere other than the guard read"
        fi
        case "$out" in
          *"%fs base read inside the handler 0x0"*) ;;
          *) fail "the with the shim run died at a canary load on $platform but the handler did not read %fs as 0, so the base was not what was lost" ;;
        esac
        echo "luanti value: measured: the with the shim run exited $rc on $platform at 0x$fault_at, a canary load 0x$(printf '%x' $offset) into .text, with the base read as 0 inside the handler"
      fi
    fi
    return 0
  fi
  if [ "$rc" -ne 0 ]; then
    if [ "$rc" -eq 2 ] && [ -z "$got" ]; then
      :
    else
      echo "luanti value: FAILED: the $label run exited $rc$( [ -n "$got" ] && printf ' after printing a digest' ) - the last 20 line(s) of its output are:"
      printf '%s\n' "$out" | tail -20 | sed 's/^/  /'
      fail "the $label run exited $rc, so the process did not finish and its measurement is not a pass"
    fi
  fi
}

# The canary patch rewrites guard reads in the text, so the bytes the object hashes would not be the file's. On this host
# `%fs` is kept, so the patch is not needed for the object to run, and the measurement is of the object's own bytes
# (docs/DECISIONS.md entry 505).
export ANYANDROID_NO_CANARY=1

run_example "guest-only" ""
guest_frontier=$frontier
guest_got=$got
run_example "with the shim" "$shim"
shim_frontier=$frontier
shim_got=$got

# The two runs have to be two measurements, not one printed twice. If the shim run stops at the same words as the
# guest-only run, the shim did not reach the loader - the variable is not being handed over, or the module is not in the
# resolution scope - and the row says that rather than reporting the frontier twice as if it had measured two things.
if [ -n "$guest_frontier" ] && [ "$guest_frontier" = "$shim_frontier" ]; then
  fail "the run with the shim stopped at the same words as the run without it ($guest_frontier), so the shim did not reach the loader"
  # Stops here rather than counting and carrying on: everything below reads values only a run that reached the loader
  # assigns, so continuing dies on an unbound variable instead of finishing the checks and reporting (docs/DECISIONS.md
  # entry 526).
  exit 1
fi

if [ -n "$shim_dll" ]; then
  # On Windows the 332 names the ELF aliases forward through the PLT are the loader's to bind against host modules, so the
  # unanswered count is what this half exists to measure: a name the Linux path answers and Windows does not is a red, and
  # both counts are printed whether they are zero or not (docs/DECISIONS.md entry 510).
  # The guest line is captured here, from this run's own output, rather than read from the `guest_line` that the leak check
  # assigns much further down: `shim_dll` is non-empty on Windows on every run, so this block runs on exactly the host that
  # reaches the loader - and it read a variable assigned below it, which under `set -u` is a death before the loader's answer
  # is printed. Linux never enters the block, which is why nothing exercised it (docs/DECISIONS.md entry 526).
  shim_guest_line=$(sed -n "s/.*\(the guest's [0-9]* resolutions:.*\)/\1/p" <<<"$out" | tail -1)
  # A line captured from a Windows log ends in \r, and the field extractions below are anchored on `$`: without this strip
  # `unresolved` comes out empty and the count reads "unknown" on the one host the block exists for (docs/DECISIONS.md
  # entry 526).
  shim_guest_line=${shim_guest_line%$'\r'}
  unresolved=$(sed -n 's/.*, \([0-9]*\) unresolved$/\1/p' <<<"$shim_guest_line" | tail -1)
  host_process=$(sed -n 's/.*, \([0-9]*\) of them from the host process.*/\1/p' <<<"$out" | tail -1)
  echo "luanti value: on $platform the loader answered ${host_process:-no} name(s) from the host process and left ${unresolved:-unknown} unresolved"
  if [ "${unresolved:-0}" != "0" ]; then
    fail "the loader left ${unresolved} name(s) unresolved on $platform, so a name the Linux path answers goes unanswered here"
  fi
fi

# The patched-oracle route, measured here rather than argued: the canary patch applied, every site written out by the loader,
# and the oracle rewritten with the same transform at the same offsets. This is the route Windows will use, and this is the
# only host where it can be measured today (docs/DECISIONS.md entry 509).
sites=$work/patch-sites.txt
patched_rc=0
# ANYANDROID_NO_CANARY is exported above for the unpatched runs; this run is the one that patches, so it is unset for it.
patched_out=$(env -u ANYANDROID_NO_CANARY ANYANDROID_SHIM="$shim" ANYANDROID_ZLIB="$zlib" ANYANDROID_PATCH_SITES_FILE="$sites" \
  cargo run -q -p anyandroid-native --example luanti_value -- "$luanti" "$text_vaddr" "$text_size" 2>&1) || patched_rc=$?
patched_digest=$(sed -n 's/^luanti-value: host [a-z]* computed \([0-9a-f]\{40\}\)$/\1/p' <<<"$patched_out" | tail -1)
# Printed rather than inferred from the absence of a failure: a reader auditing this row should see the status the digest came
# with, not conclude it from what did not happen (docs/DECISIONS.md entry 545).
echo "luanti value: the patched run exited $patched_rc"
# The patched run's page-state walk is printed whatever the verdict: it is the run that does not die, so its walk is the half of
# the comparison that says whether the patch step is covering a hole, and a measurement that only appears when a run fails cannot
# say anything about a run that passes (docs/DECISIONS.md entry 547).
patched_walk=$(grep -m1 '^luanti-value: [0-9]* unreadable run(s) in the range' <<<"$patched_out" || true)
if [ -n "$patched_walk" ]; then
  echo "luanti value: measured: the patched run's page-state walk: ${patched_walk#luanti-value: }"
else
  echo "luanti value: measured: the patched run's page-state walk printed no summary line, so it cannot be compared with the unpatched one"
fi
grep '^luanti-value: unreadable run at offset' <<<"$patched_out" | sed 's/^/  /' || true
# The patched run's exit is required on its own, whether or not it produced a digest: a process that prints the right digest and
# then crashes passed this row once, and this is the route A5 relies on (docs/DECISIONS.md entry 545). Exit 2 is the loader's
# own "the object did not load", which is a frontier on this route too; anything else is a crash.
if [ "$patched_rc" -ne 0 ] && { [ "$patched_rc" -ne 2 ] || [ -n "$patched_digest" ]; }; then
  if [ "$patched_rc" -eq 2 ] && [ -n "$patched_digest" ]; then
    echo "luanti value: FAILED: the patched run printed a digest and exited 2, which is the loader's own 'the object did not load' - a run that refused to load and measured anyway, so one of those two facts is wrong - the last 20 line(s) of its output are:"
  else
    echo "luanti value: FAILED: the patched run exited $patched_rc$( [ -n "$patched_digest" ] && printf ' after printing a digest' ) - the last 20 line(s) of its output are:"
  fi
  printf '%s\n' "$patched_out" | tail -20 | sed 's/^/  /'
  fail "the patched run exited $patched_rc$( [ -n "$patched_digest" ] && printf ' after printing a digest' ), so the route A5 relies on did not finish and a digest it printed is not a pass"
fi
# The tautology this catches: if the patch did not happen, the mapped text and the file's own bytes agree for a reason that has
# nothing to do with the loader. Both counts are printed, and either one being zero - or the two differing - is a failure
# before any digest is compared (docs/DECISIONS.md entry 509).
recorded=0
if [ -f "$sites" ]; then recorded=$(grep -c '^0x' "$sites" || true); fi
patched=$(sed -n 's/^luanti-value: canary patch: [0-9]* sites, \([0-9]*\) patched,.*$/\1/p' <<<"$patched_out" | tail -1)
# Same strip, for the same reason: these are compared with -eq and printed, and a \r inside an integer expression is an
# error the branch treats as false (docs/DECISIONS.md entry 526).
recorded=${recorded%$'\r'}
patched=${patched%$'\r'}
patched_digest=${patched_digest%$'\r'}
echo "luanti value: the patched run recorded $recorded site(s) in its list and reports ${patched:-no} patched"
# The guard's placement is part of what the digest means: the displacement carries k, so the digest is a function of the
# object, the patch rule and k, and two hosts are comparable only as a pair (docs/DECISIONS.md entry 511).
if [ -f "$sites" ]; then
  guard_at=$(sed -n 's/^guard 0x//p' "$sites" | tail -1)
  base_at=$(sed -n 's/^base 0x//p' "$sites" | tail -1)
  # The guard's placement, measured and printed here and compared with its pin at the end of the row (docs/DECISIONS.md
  # entry 531b): a red row that carries the measurement is worth more than a red row that stopped at the first missing pin,
  # and on a host whose placement is not pinned yet the number is the whole reason to run it.
  if [ -n "$guard_at" ] && [ -n "$base_at" ]; then
    guard_measured=$(printf '%x' $((0x$guard_at - 0x$base_at)))
    echo "luanti value: measured: the guard is at 0x$guard_at, base 0x$base_at, which is 0x$guard_measured above the image's base"
  fi
fi
# The loader's own site list against a pinned one, as file offsets and instruction lengths (docs/DECISIONS.md entry 531).
# Why this is not the same check as the digest comparison below: that one compares the digest with an oracle rewritten from
# the loader's own list, so a moved site moves both and the row still agrees. The pinned list is a property of the object,
# so a site the loader no longer finds, or finds somewhere else, is a red here rather than a rewrite that follows it.
# The loader's own site list, converted to file offsets and instruction lengths and compared with the pinned list at the end
# of the row (docs/DECISIONS.md entry 531b). The conversion is what makes the list a property of the object rather than of
# the run: the loader reports addresses, which move with the load base.
pinned_sites=fixtures/luanti/patch-sites.txt
if [ -f "$sites" ]; then
  if python3 scripts/luanti-patch-sites.py "$luanti" "$text_vaddr" "$text_offset" "$sites" > "$work/sites-offsets.txt" 2> "$work/sites-error.txt"; then
    tail -n +2 "$work/sites-offsets.txt" > "$work/sites-measured.txt"
    sites_count=$(wc -l < "$work/sites-measured.txt")
    echo "luanti value: measured: the loader found $sites_count patch site(s) in the object's .text, written out as file offsets and instruction lengths"
    if [ -f "$pinned_sites" ]; then
      # Compared as parsed (offset, length) tuples rather than as text: the claim is about a multiset of numbers, and a `sed`
      # chain that pads `0x` cannot represent offset 0 without turning a well-formed `0x000` into a bare `0x`, and has to know
      # every spelling a host might write. `scripts/site-tuples.py` parses both sides, so casing, padding, CRLF and spacing are
      # irrelevant by construction, and duplicates stay duplicates because the output is a sorted list
      # (docs/DECISIONS.md entry 545).
      grep -v '^#' "$pinned_sites" > "$work/sites-pinned-raw.txt"
      python3 scripts/site-tuples.py "$work/sites-pinned-raw.txt" > "$work/sites-pinned.txt"
      python3 scripts/site-tuples.py "$work/sites-measured.txt" > "$work/sites-measured-tuples.txt"
      # Both directions, on lists written here: a changed length, a changed offset and a removed duplicate must each come out
      # unequal, and the same list written four ways - plain, CRLF, uppercase and zero padded, tab separated - must come out
      # equal. A test whose mutation mutates nothing proves nothing (docs/DECISIONS.md entry 545).
      printf '0x1000 4\n0x2000 9\n0x2000 9\n' > "$work/selftest-a.txt"
      printf '0x1000 5\n0x2000 9\n0x2000 9\n' > "$work/selftest-len.txt"
      printf '0x1001 4\n0x2000 9\n0x2000 9\n' > "$work/selftest-off.txt"
      printf '0x1000 4\n0x2000 9\n' > "$work/selftest-dup.txt"
      printf '0X1000\t4\r\n0x2000\t9\r\n0x0002000 9\r\n' > "$work/selftest-form.txt"
      python3 scripts/site-tuples.py "$work/selftest-a.txt" > "$work/selftest-a.tuples"
      for pair in "selftest-len:changed length" "selftest-off:changed offset" "selftest-dup:removed duplicate"; do
        file=${pair%%:*}; what=${pair#*:}
        python3 scripts/site-tuples.py "$work/$file.txt" > "$work/selftest-b.tuples"
        if cmp -s "$work/selftest-a.tuples" "$work/selftest-b.tuples"; then
          fail "the site-list comparison did not notice a $what, so a real difference between the loader's list and the pinned one could pass it"
        fi
      done
      # The parser fails closed, and that is tested here too: a row with a non-numeric field, a row with one field and a row with
      # three must each be refused with the line number, because a parser that skips what it cannot read makes the comparison
      # weaker than the text diff it replaced (docs/DECISIONS.md entry 545).
      printf '0x1000 4\n0x2000 invalid\n' > "$work/selftest-bad-value.txt"
      printf '0x1000 4\n0x2000\n' > "$work/selftest-bad-fields.txt"
      printf '0x1000 4 garbage\n' > "$work/selftest-bad-extra.txt"
      # The exact line and text, not merely a numbered diagnostic: a check that accepted any line number would pass if the parser
      # reported the wrong row, which is the information the message exists to carry (docs/DECISIONS.md entry 545).
      check_refusal() {
        local file=$1 line=$2 text=$3
        if python3 scripts/site-tuples.py "$work/$file.txt" > /dev/null 2> "$work/$file.err"; then
          fail "the site-list parser accepted $work/$file.txt, so a row nobody can read would vanish from the comparison"
        elif ! grep -qF ":$line: " "$work/$file.err" || ! grep -qF "'$text'" "$work/$file.err"; then
          fail "the site-list parser refused $work/$file.txt without naming line $line and the row '$text': $(cat "$work/$file.err")"
        fi
      }
      check_refusal selftest-bad-value 2 '0x2000 invalid'
      check_refusal selftest-bad-fields 2 '0x2000'
      check_refusal selftest-bad-extra 1 '0x1000 4 garbage'
      echo "luanti value: the site-list parser refuses a non-numeric field, a missing field and an extra field, each naming the row"
      python3 scripts/site-tuples.py "$work/selftest-form.txt" > "$work/selftest-form.tuples"
      if cmp -s "$work/selftest-a.tuples" "$work/selftest-form.tuples"; then
        echo "luanti value: the site-list comparison parses both sides, so a changed length, a changed offset and a removed duplicate each red while the same list written four ways is equal"
      else
        fail "the site-list comparison treats the same list written four different ways as different, so a formatting difference would be reported as a set mismatch"
      fi
      if diff -u "$work/sites-pinned.txt" "$work/sites-measured-tuples.txt" > "$work/sites-diff.txt"; then
        sites_ok=1
      else
        sites_ok=0
        echo "luanti value: measured: the loader's site list differs from $pinned_sites in $(grep -c '^[+-]0x' "$work/sites-diff.txt") line(s) after both sides were normalised to offsets and lengths, the first is $(grep -m1 '^[+-]0x' "$work/sites-diff.txt")"
      fi
    fi
  else
    # A list that cannot be converted is a list the enforced pin never sees, which is the one way a loader that patched
    # outside the object could leave this row green (docs/DECISIONS.md entry 532). It fails here.
    fail "the loader's site list could not be converted to file offsets, so the pinned list was not compared: $(tail -1 "$work/sites-error.txt")"
  fi
fi

# Two images, two guard pages: each at its own base plus its own span, and the two different. Six identical displacements were
# the same shape of evidence that fooled the pins at 531, so this is checked rather than argued
# (docs/DECISIONS.md entries 532 and 533).
if [ -z "$shim_dll" ]; then
  guest_guard=$(sed -n "s/^luanti-value: the guest's guard is at 0x\([0-9a-f]*\) = base 0x[0-9a-f]* + 0x\([0-9a-f]*\), and its span ends 0x\([0-9a-f]*\) above its base$/\1 \2 \3/p" <<<"$patched_out" | tail -1)
  shim_guard=$(sed -n "s/^luanti-value: the shim's guard is at 0x\([0-9a-f]*\) = base 0x[0-9a-f]* + 0x\([0-9a-f]*\), and its span ends 0x\([0-9a-f]*\) above its base$/\1 \2 \3/p" <<<"$patched_out" | tail -1)
  if [ -z "$guest_guard" ] || [ -z "$shim_guard" ]; then
    fail "the patched run did not print both images' guard pages (guest '${guest_guard:-none}', shim '${shim_guard:-none}'), so each image having its own is asserted rather than measured"
  else
    set -- $guest_guard; guest_at=$1; guest_span=$2; guest_end=$3
    set -- $shim_guard; shim_at=$1; shim_span=$2; shim_end=$3
    # The page is the first one above the span, so the span is rounded up to a page before it is compared: a span that does not
    # end on a page boundary is the common case, and the guard is above it, not inside it.
    guest_end=$(printf '%x' $(( (0x$guest_end + 4095) / 4096 * 4096 )))
    shim_end=$(printf '%x' $(( (0x$shim_end + 4095) / 4096 * 4096 )))
    if [ "$guest_at" = "$shim_at" ]; then
      fail "the guest and the shim have the same guard page 0x$guest_at, so one image is answering for the other"
    elif [ "$guest_span" != "$guest_end" ]; then
      fail "the guest's guard is 0x$guest_span above its base and its span ends 0x$guest_end above its base, so the page is not its own base plus its own span"
    elif [ "$shim_span" != "$shim_end" ]; then
      fail "the shim's guard is 0x$shim_span above its base and its span ends 0x$shim_end above its base, so the page is not its own base plus its own span"
    else
      echo "luanti value: two images, two guard pages - the guest's at 0x$guest_at (its span ends 0x$guest_end above its base) and the shim's at 0x$shim_at (its span ends 0x$shim_end above its base), each its own base plus its own span and the two different"
    fi
  fi
else
  echo "luanti value: the shim is a PE image here, so it has no canary patch of this loader's and only the guest's guard is measured"
fi

if [ -z "$patched_digest" ]; then
  # Not a skip: on this host the patch is on, so a run that computed nothing means the route Windows will use went untested,
  # and a row that passes while saying that is the failure mode this entry is about (docs/DECISIONS.md entry 509).
  # The whole capture, not its last line: a refusal carries its reason on a line of its own, and the tail is the hint Rust
  # prints about RUST_BACKTRACE (docs/DECISIONS.md entry 533).
  printf '%s\n' "$patched_out" | sed 's/^/  /'
  fail "the patched run computed no digest (exit $patched_rc), so the patched-oracle route - the one Windows will use - went untested on this host: $(tail -1 <<<"$patched_out")"
elif [ "${recorded:-0}" -eq 0 ] || [ "${patched:-0}" -eq 0 ]; then
  # The capture, because a refused patch carries its reason on its own line and the counts alone do not say why
  # (docs/DECISIONS.md entry 533).
  printf '%s\n' "$patched_out" | sed 's/^/  /'
  fail "the patched run recorded ${recorded:-0} site(s) and patched ${patched:-0}, so the two digests would agree whether or not the loader patched anything"
elif [ "$recorded" != "$patched" ]; then
  fail "the loader recorded $recorded site(s) and reports $patched patched, so its list does not describe what it did"
else
  echo "luanti value: the loader recorded and patched the same $recorded site(s)"
  patched_oracle=$(python3 - "$luanti" "$text_vaddr" "$text_offset" "$text_size" "$sites" <<'INNER'
import hashlib, struct, sys
obj, vaddr, offset, size, sites = sys.argv[1], int(sys.argv[2], 0), int(sys.argv[3], 0), int(sys.argv[4], 0), sys.argv[5]
blob = bytearray(open(obj, "rb").read())
guard = base = None
sites_at = []
for line in open(sites):
    fields = line.split()
    if fields[0] == "guard":
        guard = int(fields[1], 0)
    elif fields[0] == "base":
        base = int(fields[1], 0)
    else:
        sites_at.append((int(fields[0], 0), int(fields[1])))
if guard is None or base is None:
    sys.exit("the site list carries no guard or no base, so the transform cannot be reproduced")
for at, length in sites_at:
    file_at = offset + (at - base - vaddr)
    b = blob[file_at:file_at + length]
    d = struct.pack("<i", guard - (at + 7))
    if length == 9:
        reg = (b[3] >> 3) & 7
        blob[file_at:file_at + 9] = bytes([b[1], b[2], (reg << 3) | 0x05]) + d + b"\x90\x90"
    else:
        blob[file_at:file_at + 8] = bytes([b[1], b[2], b[3]]) + d + b"\x90"
print(hashlib.sha1(blob[offset:offset + size]).hexdigest())
INNER
)
  patched_oracle=${patched_oracle%$'\r'}
  echo "luanti value: the patched run computed $patched_digest, and the oracle rewritten with the loader's own $recorded site(s) is $patched_oracle"
  if [ "$patched_digest" = "$patched_oracle" ]; then
    echo "luanti value: the patched-oracle route agrees on this host, which is the route Windows will use"
  else
    fail "the patched digest and the oracle rewritten with the same transform disagree, so the route Windows will use is not sound"
  fi
fi

# The leak check's two halves, on the real object (docs/DECISIONS.md entry 505): nothing in the guest's scope comes from
# the host process itself, and a name the shim implements and the host also provides - malloc - is answered by the shim's
# own code rather than by the host's. Both were measured to fail: with the ownership check removed from the mapping,
# malloc resolved as "malloc@LIBC <- the host's libz.so, version not honoured".
# A host that cannot load the object prints no resolution line at all, and under `set -e` an unguarded substitution would
# kill the row before the skip branch below - the same shape as 504's `out=$(...)` lesson. The capture is guarded and the
# absence is reported as the frontier it is (docs/DECISIONS.md entry 506).
# Both statuses are initialised before either is read: `shim_rc` used to be assigned only inside the branch that runs when a
# guest line exists and read in the branch that runs when it does not, which under `set -u` is an unbound variable - so the
# path this block was added for died with "shim_rc: unbound variable" instead of printing the frontier
# (docs/DECISIONS.md entry 508).
guest_rc=0
shim_rc=0
guest_line=$(grep "the guest's .* resolutions:" <<<"$out" | tail -1) || guest_rc=$?
guest_line=${guest_line%$'\r'}
if [ -z "$guest_line" ]; then
  echo "luanti value: the object did not load, so there are no resolution lines to check and the frontier above is the measurement (the guest capture exited $guest_rc, the shim capture $shim_rc)"
elif [ -n "$guest_line" ]; then
  # The fallthrough bucket is named in the summary whether or not it is zero, so a guest answered by the host's CRT is a
  # number in the log rather than a load that quietly succeeded (docs/DECISIONS.md entry 540).
  fallthrough_count=$(sed -n "s/^luanti-value: the guest's answers from the host process as a guest's fallthrough: \([0-9]*\)$/\1/p" <<<"$out" | tail -1)
  if [ -z "$fallthrough_count" ]; then
    fail "the fallthrough line is missing, so a guest answered by the host process would be invisible in the log"
  else
    echo "luanti value: the guest's answers from the host process as a fallthrough: $fallthrough_count"
    echo "luanti value: the disallowed count covers answers from places this row does not allow, and a fallthrough answer is counted in its own bucket - so 0 here does not mean every guest answer came from the shim (docs/DECISIONS.md entry 541)"
  fi
  grep -q "0 from a place this row does not allow" <<<"$guest_line" \
    && echo "luanti value: every guest answer came from a place this row allows: $guest_line" \
    || fail "a guest import was answered from a place this row does not allow, which is the leak: $guest_line"
  # The per-place line and the summary line are two statements about the same run, so they have to agree: a bucket that
  # shadows another makes the sum right and the labels wrong, which is worse than no per-place line
  # (docs/DECISIONS.md entry 508).
  host_image_place=$(sed -n "s/^luanti-value: the guest's answers from a host image: \([0-9]*\)$/\1/p" <<<"$out" | tail -1)
  host_image_place=${host_image_place%$'\r'}
  host_image_summary=$(sed -n "s/.*resolutions: \([0-9]*\) from a host image,.*/\1/p" <<<"$guest_line" | tail -1)
  if [ -z "$host_image_place" ] || [ -z "$host_image_summary" ]; then
    fail "the per-place line or the summary line is missing, so the two cannot be compared: place '$host_image_place' summary '$host_image_summary'"
  elif [ "$host_image_place" != "$host_image_summary" ]; then
    fail "the per-place line says $host_image_place answers from a host image and the summary line says $host_image_summary, so a bucket is shadowing another"
  else
    echo "luanti value: the per-place line and the summary line agree on $host_image_place host-image answers"
  fi
  # Guarded the same way as the guest capture two lines up: an unguarded substitution under `set -euo pipefail` kills the row
  # before the branch below can print why, which is what makes that branch dead code rather than a check
  # (docs/DECISIONS.md entry 507).
  shim_line=$(grep "the shim's own .* resolutions" <<<"$out" | tail -1) || shim_rc=$?
  shim_line=${shim_line%$'\r'}
  if [ -z "$shim_line" ]; then
    fail "the shim's own resolution list was not printed, so the guest's zero is a sentence about code rather than a measurement"
  elif grep -q "bound into the shim module" <<<"$shim_line"; then
    # The PE path: the line is a number of names bound into the shim module, and it says nothing about the host process, so
    # the row asserts only what the line measures rather than borrowing the ELF sentence (docs/DECISIONS.md entry 543).
    echo "luanti value: the shim's own PE resolutions are a number, and how many of the shim's imports the host process answered is not measured on this path: $shim_line"
  elif grep -q ", 0 of them from the host process" <<<"$shim_line"; then
    fail "the shim's own list shows no host-process resolution either, so the marker the guest's zero relies on is unreachable: $shim_line"
  else
    echo "luanti value: the shim's own imports do come from the host process, so the guest's zero is a measurement: $shim_line"
  fi
  malloc_line=$(sed -n 's/^luanti-value: \(malloc@[^ ]* <- .*\)$/\1/p' <<<"$out" | tail -1)
  malloc_line=${malloc_line%$'\r'}
  if [ -z "$malloc_line" ]; then
    fail "the guest imported malloc and no resolution line for it was printed, so the precedence half measured nothing"
  else
    case "$malloc_line" in
      *"<- module "*) echo "luanti value: malloc is answered by the shim's own code: $malloc_line" ;;
      *) fail "malloc was not answered by a module, so the host's own malloc could have reached the guest: $malloc_line" ;;
    esac
  fi
fi

echo "luanti value: guest-only frontier: ${guest_frontier:-none, the object loaded}"
echo "luanti value: with the shim, frontier: ${shim_frontier:-none, the object loaded}"

# The runs that can produce a digest differ by platform, and the row's state has to follow that (docs/DECISIONS.md entry
# 588). On Windows neither unpatched run can: the guest-only run stops at the loader's own refusal, and the with-the-shim run
# dies at the canary read because the platform discarded the base, which is what the control above asserts. So on Windows the
# acceptance is the patched route's digest against the oracle rewritten over the loader's own sites, compared below, and this
# row must not skip there - a row that can only skip where the acceptance lives is the same defect as a control that cannot
# fail. On Linux all three runs are available and the unpatched digests are compared as they always were.
if [ -n "$shim_dll" ]; then
  echo "luanti value: on $platform the two unpatched runs cannot compute a digest by design (guest-only stops at the loader's refusal, with-the-shim dies at the canary read), so the acceptance here is the patched route's digest against the oracle, compared below"
else
if [ -z "$guest_got" ] && [ -z "$shim_got" ]; then
    # A row's state is one of pass, fail or skip, not two at once (docs/DECISIONS.md entry 585). With checks already failed
    # this run is red, and the frontiers are context for that red: printing the skip line here made the gate count the same
    # run as skipped and failed, which is why 580-584 reported 100 or 101 skipped rows beside one failed row.
    if [ "$failures" -ne 0 ]; then
      echo "luanti value: the loader refused the pinned object on host $(uname -s) in both runs, so the value was not computed through it - the two frontiers are the measurement, and this run is red rather than skipped because $failures check(s) already failed"
      echo "luanti value: verdict - $failures check(s) failed"
      exit 1
    fi
    echo "luanti value: skipped, the loader refused the pinned object on host $(uname -s) in both runs, so the value was not computed through it - the two frontiers are the measurement"
    exit 0
  fi
  
  # Whichever run computed a digest is compared with the oracle computed here from the APK. Both computing is the case the
  # stage is for; one computing is still a value through this tree's loader and is compared the same way.
  for pair in "guest-only:$guest_got" "with the shim:$shim_got"; do
    label=${pair%%:*}
    value=${pair#*:}
    [ -n "$value" ] || continue
    echo "luanti value: object $value ($label run)"
    echo "luanti value: oracle $oracle"
    if [ "$value" = "$oracle" ]; then
      echo "luanti value: MATCH - host $(uname -s) computed the object's own value through this tree's own loader ($label run)"
    else
      fail "the object's own value through this tree's loader is not the digest computed here from the APK ($label run)"
    fi
  done
fi

# Recipe 1 of entry 532's acceptance test, built in rather than left to verification: a site whose address puts its
# instruction past the end of the object must be refused by name. The address is the object's base plus 0x2000000, which is
# outside a 20555728-byte file, and it is substituted for the first real site in a copy of the list.
if [ -f "$sites" ]; then
  python3 - "$sites" "$work/sites-past-eof.txt" <<'INNER'
import sys
src, dst = sys.argv[1], sys.argv[2]
lines = open(src).read().splitlines()
base = None
out = []
done = False
for line in lines:
    if line.startswith("base 0x"):
        base = int(line.split()[1], 0)
        out.append(line)
        continue
    if line.startswith("guard "):
        out.append(line)
        continue
    if not done and base is not None:
        out.append("0x%x %s" % (base + 0x2000000, line.split()[1]))
        done = True
        continue
    out.append(line)
open(dst, "w").write("\n".join(out) + "\n")
INNER
  if python3 scripts/luanti-patch-sites.py "$luanti" "$text_vaddr" "$text_offset" "$work/sites-past-eof.txt" > "$work/past-eof.txt" 2>&1; then
    fail "a site past the end of the object was converted instead of refused, so a loader that patched outside the file would leave this row green"
  elif grep -q "outside the file" "$work/past-eof.txt"; then
    echo "luanti value: a site past the end of the object is refused by name: $(grep -m1 'outside the file' "$work/past-eof.txt")"
  else
    fail "a site past the end of the object was refused without saying why: $(tail -1 "$work/past-eof.txt")"
  fi
fi

# The pins, after every measurement above has been printed (docs/DECISIONS.md entry 531b). Each one states what was measured
# and what was pinned, and only the site list is enforced as a check: it is a property of the object, so a moved site is a
# defect. The guard's displacement and the digest are printed as measurements with their pins, because on this host the
# placement is not a property of the object - four values have been measured across runs - so enforcing them here would make
# the row red for the machine's address layout. That the route is not reproducible is said in the verdict instead, as a
# number, which is the defect the next bundle is for.
pins=fixtures/luanti/patch-pins.txt
host_class=$(uname -s 2>/dev/null || echo unknown)
# One pin for every host (docs/DECISIONS.md entry 532): the guard is placed at a fixed distance from the image's base, so the
# displacement and the digest are properties of the object and the design. A host that differs has found a defect.
pinned_guard=""
pinned_digest=""
if [ -f "$pins" ]; then
  pinned_guard=$(awk '{ for (i = 1; i < NF; i++) if ($i == "guard-offset") print $(i + 1) }' "$pins" | tail -1)
  pinned_digest=$(awk '{ for (i = 1; i < NF; i++) if ($i == "digest") print $(i + 1) }' "$pins" | tail -1)
fi
reproducible=1
if [ -n "${sites_count:-}" ]; then
  if [ ! -f "$pinned_sites" ]; then
    fail "the loader found $sites_count patch site(s) and the pinned list $pinned_sites is not in the tree, so they were compared with nothing"
  elif [ "${sites_ok:-0}" = 1 ]; then
    echo "luanti value: pin held: the loader's $sites_count patch site(s) are the pinned ones, by file offset and instruction length"
  else
    fail "the loader's $sites_count patch site(s) are not the pinned ones, and the difference is printed above"
  fi
else
  # No list at all is the same gap as a list that will not convert: the pin the route exists for would not run.
  reproducible=0
  fail "no patch site list was produced on this run, so the pinned list was not compared and the patched route measured nothing"
fi
if [ -n "${guard_measured:-}" ]; then
  if [ -z "$pinned_guard" ]; then
    reproducible=0
    fail "the guard is 0x$guard_measured above the image's base and no displacement is pinned in $pins"
  elif [ "$guard_measured" = "${pinned_guard#0x}" ]; then
    echo "luanti value: pin held: the guard's displacement 0x$guard_measured is the pinned one on $host_class"
  else
    reproducible=0
    fail "the guard's displacement is 0x$guard_measured and the pinned one is $pinned_guard, so the placement is not the fixed distance the loader places it at"
  fi
else
  reproducible=0
  fail "the guard's placement was not measured on this run, so the patched route measured nothing about where its guard is"
fi
if [ -n "${patched_digest:-}" ]; then
  if [ -z "$pinned_digest" ]; then
    reproducible=0
    fail "the patched route computed $patched_digest and no digest is pinned in $pins"
  elif [ "$patched_digest" = "$pinned_digest" ]; then
    echo "luanti value: pin held: the patched digest $patched_digest is the pinned one on $host_class"
  else
    reproducible=0
    fail "the patched digest is $patched_digest and the pinned one is $pinned_digest, so either the object, the patch rule or the placement changed"
  fi
else
  reproducible=0
  fail "the patched route computed no digest on this run, so the pinned one was not compared"
fi
echo "luanti value: the pinned route on $host_class: reproducible ${reproducible} (guard displacement ${guard_measured:-unmeasured}, ${sites_count:-0} site(s), digest ${patched_digest:-none}); a 0 here is the placement not being a property of the object, which the verdict below carries as the stage's open defect"

if [ "$failures" -ne 0 ]; then
  echo "luanti value: verdict - $failures check(s) failed"
  exit 1
fi
