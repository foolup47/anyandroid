#!/usr/bin/env bash
# Build the shim as a PE DLL, and print its path.
#
# Why a cdylib and not the Linux route: on Linux the crate is a staticlib and this tree links it into a shared object with
# `-Wl,--version-script=crates/shim/c/libc.map`, because bionic's `LIBC` node and the C aliases that carry it are ELF
# features. A PE image has no version nodes and no PLT, so on Windows the node is dropped deliberately and the names the
# ELF aliases forward with `jmp name@PLT` are bound by the loader against host modules instead - the DLL carries only the
# names the crate implements (docs/DECISIONS.md entry 510).
#
# The Linux artefact is untouched by this: the crate keeps `staticlib` as its declared type, and `--crate-type cdylib` on
# the command line is a per-invocation override, so no Linux build changes shape because this script exists.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# The path conversion lives in its own file and is sourced before the first call: it used to be defined at line 126 and called
# at line 81, which printed "win_path: command not found" on a host where cl exists and left the linker to answer LNK1104
# (docs/DECISIONS.md entry 726).
. "$(dirname "$0")/shim-path.sh"
. "$(dirname "$0")/shim-crt.sh"
target=${SHIM_DLL_TARGET:-x86_64-pc-windows-msvc}
guest=${SHIM_GUEST:-luanti}
export SHIM_GUEST="$guest"
# Where the linker lives is where its compiler lives: the Windows note prints link.exe under
# `...\VC\Tools\MSVC\<version>\bin\HostX64\x64\`, and cl.exe sits in that same directory. A probe that stops at PATH
# reports "no compiler on this host" on a runner whose linker came out of exactly that directory, so the search asks
# vswhere and then globs the same layout under the two Visual Studio roots before giving up (docs/DECISIONS.md entry 522).
find_cl() {
  if command -v cl >/dev/null 2>&1; then
    command -v cl
    return 0
  fi
  local found root
  if command -v vswhere >/dev/null 2>&1; then
    found=$(vswhere -latest -products '*' -find 'VC\Tools\MSVC\**\bin\HostX64\x64\cl.exe' 2>/dev/null | head -1)
    if [ -n "$found" ] && [ -f "$found" ]; then
      printf '%s' "$found"
      return 0
    fi
  fi
  # The fallback sorts by version, highest first, so it picks the toolset `vswhere -latest` picks: a plain glob returns
  # the lowest-numbered one, and with two toolsets installed that would build the object with an older cl than the one
  # that links it (docs/DECISIONS.md entry 523).
  # SHIM_VS_ROOTS overrides the two standard roots, for a Visual Studio installed somewhere else and so that the sort
  # below can be exercised on a host that has none; the default is the pair the installer uses.
  found=$(
    IFS=:
    for root in ${SHIM_VS_ROOTS:-"/c/Program Files/Microsoft Visual Studio:/c/Program Files (x86)/Microsoft Visual Studio"}; do
      for candidate in "$root"/*/*/VC/Tools/MSVC/*/bin/HostX64/x64/cl.exe; do
        if [ -f "$candidate" ]; then
          printf '%s\n' "$candidate"
        fi
      done
    done | sort -rV | head -1
  )
  if [ -n "$found" ]; then
    printf '%s' "$found"
    return 0
  fi
  return 1
}
cl_path=""
cl_path=$(find_cl) || cl_path=""
# `--` before `--crate-type`: cargo rustc passes only what follows it to rustc, and without the separator cargo reads
# --crate-type as its own flag and refuses (docs/DECISIONS.md entry 511).
# The diagnostic, then the path. Two questions this has to answer on a host that fails: did the override produce a .dll at all,
# and if it did, did cargo's report name it. The manifest declares staticlib, so a command-line `--crate-type cdylib` may produce
# an artifact cargo reports under the manifest's kinds - or produce one it does not report at all (docs/DECISIONS.md entry 514).
# Which compiler can build a Windows object is decided once, here, before anything is handed to one: the probe runs first
# and its verdict - `win_cc` - is what both C files are built with (docs/DECISIONS.md entry 524).
# The C sources this DLL compiles live in one list, and every compile below goes through its guard (entry 737).
. scripts/shim-dll-c-sources.sh
echo "build-shim-dll: the DLL's C side is compiled from: $shim_dll_c_sources"

win_obj=""
probe=${TMPDIR:-/tmp}/anyandroid-shim-winprobe.c
probe_obj=${probe%.c}.obj
printf '#include <windows.h>\n#include <bcrypt.h>\nint main(void) { return 0; }\n' > "$probe"
# cl is asked with the hyphen spellings and with argument conversion switched off, because a leading `/` is what MSYS
# rewrites into a path under its own root - 518 paid for that once with `/DEF:` - and every argument of the slashed form
# begins with one. Each candidate says why it was passed over: a probe that falls back silently leaves the log unable to
# say whether cl was missing or refused, which is the difference between a broken toolchain and a broken invocation
# (docs/DECISIONS.md entry 521).
win_cc=""
if [ -n "$cl_path" ]; then
  if command -v cl >/dev/null 2>&1; then
    echo "build-shim-dll: compiler probe: cl is on PATH at $cl_path"
  else
    echo "build-shim-dll: compiler probe: cl is not on PATH; found it where the linker lives, at $cl_path"
  fi
  probe_out=$(MSYS2_ARG_CONV_EXCL='*' "$cl_path" -nologo -c -Fo"$(shim_win_path "$probe_obj")" "$(shim_win_path "$probe")" 2>&1) || true
  if [ -f "$probe_obj" ]; then
    win_cc=cl
    echo "build-shim-dll: compiler probe: cl at $cl_path accepted a Windows object"
  else
    echo "build-shim-dll: compiler probe: cl at $cl_path was found and rejected the probe; its own words, first five lines:"
    printf '%s\n' "$probe_out" | head -5
  fi
else
  echo "build-shim-dll: compiler probe: cl is not on PATH and no cl.exe was found under the Visual Studio roots"
fi
# C1034 is what cl says when it has no include path, and on the 9V45 runner it said exactly that while the SDK was installed:
# the probe failed for a reason a path can fix. So the include path is built from the directories beside cl and the newest
# Windows SDK, and the probe is asked again before any fallback is considered (docs/DECISIONS.md entry 728).
if [ -z "$win_cc" ] && [ -n "$cl_path" ]; then
  crt_include=$(shim_crt_include "$cl_path" "${SHIM_SDK_INCLUDE_ROOT:-/c/Program Files (x86)/Windows Kits/10/Include}")
  if [ -n "$crt_include" ]; then
    # The value comes from scripts/shim-cl-include.sh, whose standard output is what cl receives: a row can drive that script
    # and compare bytes, which a grep for this variable's name could not do (docs/DECISIONS.md entry 734).
    # The substitution is inside the environment assignment cl is invoked with, not a variable filled earlier: a build that
    # calls the script and then hands cl something else cannot be written this way, which is the hole a grep for the call left
    # open (docs/DECISIONS.md entry 735). The value is echoed first so the log still says what cl was given.
    crt_include_win=$(bash scripts/shim-cl-include.sh "$crt_include") || exit 1
    echo "build-shim-dll: compiler probe: cl was given an include path and asked again: $crt_include_win"
    probe_out=$(MSYS2_ARG_CONV_EXCL='*' INCLUDE="$(bash scripts/shim-cl-include.sh "$crt_include")" "$cl_path" -nologo -c -Fo"$(shim_win_path "$probe_obj")" "$(shim_win_path "$probe")" 2>&1) || true
    if [ -f "$probe_obj" ]; then
      win_cc=cl
      # cl reads INCLUDE as Windows paths: an MSYS list there is C1083 "cannot open windows.h", which is what two runners said
      # after the directories had been derived correctly (docs/DECISIONS.md entry 731).
      export INCLUDE="$crt_include_win"
      echo "build-shim-dll: compiler probe: cl at $cl_path accepted a Windows object once its include path was set"
    else
      echo "build-shim-dll: compiler probe: cl at $cl_path still rejected the probe with an include path set; its own words, first five lines:"
      printf '%s\n' "$probe_out" | head -5
    fi
  else
    echo "build-shim-dll: compiler probe: no MSVC include directory beside cl and no Windows SDK under the usual root, so there was no include path to give cl"
  fi
fi
# Which CRT the cc driver would produce, decided by what it is rather than by what it answers: a driver whose path or version
# names mingw produces mingw objects, and every other non-cl driver on this platform is treated as MSVC-compatible
# (clang-cl, or a cc that points at cl).
cc_kind=none
cc_accepted=no
cc_path=""
if command -v cc >/dev/null 2>&1; then
  cc_path=$(command -v cc)
  # The whole version output, not its first two lines: `head` closes the pipe it reads, and a writer that dies of SIGPIPE
  # under `set -o pipefail` is a failure this script would report as a compiler problem (docs/DECISIONS.md entry 728).
  cc_version=$(cc --version 2>&1 || true)
  # A pattern match rather than a pipe to grep: `grep -q` closes its input as soon as it matches, and under `set -o pipefail`
  # that SIGPIPEs the writer (docs/DECISIONS.md entry 728).
  case "$cc_path $cc_version" in
    *[Mm][Ii][Nn][Gg][Ww]*) cc_kind=mingw ;;
    *) cc_kind=msvc ;;
  esac
fi
if [ -z "$win_cc" ]; then
  if [ "$cc_kind" != none ]; then
    probe_out=$(cc -c -o "$probe_obj" "$probe" 2>&1) || true
    if [ -f "$probe_obj" ]; then
      cc_accepted=yes
      echo "build-shim-dll: compiler probe: cc at $cc_path accepted a Windows object and is a $cc_kind driver"
    else
      # It rejected the probe, so it is not a compiler this build can use: leaving its kind in place routed the build to it
      # anyway and the failure came back as a compile of windows.c rather than as a probe result (docs/DECISIONS.md entry 731).
      cc_accepted=no
      echo "build-shim-dll: compiler probe: cc at $cc_path is on PATH and rejected the probe; its own words, first five lines:"
      printf '%s\n' "$probe_out" | head -5
    fi
  else
    echo "build-shim-dll: compiler probe: cc is not on PATH"
  fi
fi
rm -f "$probe" "$probe_obj"
# The decision, and it refuses rather than falling back: a mingw C side linked against the MSVC CRT is the state that built a
# clean DLL which faulted as soon as a guest called into it (docs/DECISIONS.md entry 728).
# `win_cc` is `cl` only when cl itself accepted the probe. Reading it as "some compiler accepted" routed a host with no cl to a
# cl that was not there, and routed the mingw case to cl's C1034 instead of to the refusal that names the mixture
# (docs/DECISIONS.md entry 729).
choice=$(shim_crt_decide "$win_cc" "$cc_kind" "$cc_accepted") || exit 1
shim_compiler=${choice%% *}
shim_crt=${choice##* }
if [ "$shim_compiler" = cl ]; then win_cc=cl; else win_cc=cc; fi
echo "build-shim-dll: the C side is built by $shim_compiler and the link uses the $shim_crt CRT, so no FILE * crosses a CRT boundary"
if [ -z "$win_cc" ]; then
  echo "build-shim-dll: no C compiler on this host can build a Windows object, so crates/shim/c/windows.c is not compiled here and the link will ask the image for names only that file supplies"
elif [ "$win_cc" = cl ]; then
  win_obj=${TMPDIR:-/tmp}/anyandroid-shim-windows.obj
  shim_dll_source_ok crates/shim/c/windows.c || exit 1
  MSYS2_ARG_CONV_EXCL='*' "$cl_path" -nologo -c -Fo"$(shim_win_path "$win_obj")" "$(shim_win_path crates/shim/c/windows.c)" || { echo "build-shim-dll: crates/shim/c/windows.c did not compile with cl at $cl_path" >&2; exit 1; }
  echo "build-shim-dll: crates/shim/c/windows.c: compiler cl at $cl_path, CRT $shim_crt, so FILE * values cross no boundary"
else
  win_obj=${TMPDIR:-/tmp}/anyandroid-shim-windows.obj
  shim_dll_source_ok crates/shim/c/windows.c || exit 1
  cc -c -o "$win_obj" crates/shim/c/windows.c || { echo "build-shim-dll: crates/shim/c/windows.c did not compile with cc at $cc_path" >&2; exit 1; }
  echo "build-shim-dll: crates/shim/c/windows.c: compiler cc at $cc_path, CRT $shim_crt, so FILE * values cross no boundary"
fi
# The shim's own portable C, compiled into the DLL. The crate alone cannot carry strlcpy, wcslcpy, wcslcat and the rest, because
# they are C in this tree and not Rust: the export check found 72 of 75 on Windows and named exactly those
# (docs/DECISIONS.md entry 515).
# MSYS rewrites an argument that begins with `/` into a path under its own root, and a `;` inside such an argument splits it:
# 516's `/DEF:` reached link.exe as `C:\Program Files\Git\DEF;C:\Users\...\Temp\anyandroid-shim-exports.def` and the
# link died on LNK1104 before it read the list. Two independent defences, because this argument has cost three cycles: the
# hyphen spelling `-DEF:`, which link.exe accepts and which has no leading slash for the rewrite to find, and a Windows path
# from `cygpath -w`, so nothing POSIX is left in the argument for the rewrite to touch (docs/DECISIONS.md entry 518).
# `win_path` was this script's own function and returned its input unchanged when cygpath was absent, which is how a POSIX
# path reached the linker. It is gone: every call site now uses `shim_win_path` from scripts/shim-path.sh, which refuses a
# path it cannot convert instead of passing it on (docs/DECISIONS.md entry 726).
if command -v cygpath >/dev/null 2>&1; then
  echo "build-shim-dll: cygpath is on PATH, so every path handed to the linker is converted to Windows form"
else
  echo "build-shim-dll: no cygpath on PATH, so every path handed to the linker is passed unconverted - a no-op off MSYS, not an assumption that the runner is MSYS"
fi
c_obj=""
link_args=""
if [ -f crates/shim/c/strings.c ]; then
  c_obj=${TMPDIR:-/tmp}/anyandroid-shim-strings.obj
  # The same compiler the probe chooses for windows.c, in the same order: an image holding objects from two compilers is
  # exactly the state the last two cycles worked to leave behind, even when the file in question carries no FILE
  # (docs/DECISIONS.md entry 523).
  # The compiler the probe accepted, not the one find_cl found: a compiler is preferred for its acceptance, not for its
  # path. On a runner where cl is installed but cannot compile from a bash shell - no include path, which is vcvars and not
  # a path bug - gating on the path would hand strings.c to a compiler that cannot build it and lose the C side that
  # already worked (docs/DECISIONS.md entry 524).
  if [ "$win_cc" = cl ]; then
    shim_dll_source_ok crates/shim/c/strings.c || exit 1
    MSYS2_ARG_CONV_EXCL='*' "$cl_path" -nologo -c -Fo"$(shim_win_path "$c_obj")" "$(shim_win_path crates/shim/c/strings.c)" >/dev/null || { echo "build-shim-dll: strings.c did not compile with cl at $cl_path" >&2; exit 1; }
    echo "build-shim-dll: strings.c was compiled by cl at $cl_path"
  elif [ "$win_cc" = cc ]; then
    shim_dll_source_ok crates/shim/c/strings.c || exit 1
    cc -c -o "$c_obj" crates/shim/c/strings.c || { echo "build-shim-dll: strings.c did not compile with cc" >&2; exit 1; }
    echo "build-shim-dll: strings.c was compiled by cc at $(command -v cc)"
  elif command -v cc >/dev/null 2>&1; then
    # No Windows compiler was found at all, so this host will not link a DLL anyway; strings.c is portable C and is built
    # here by whatever cc exists, which keeps the local measurement of the C side meaningful.
    shim_dll_source_ok crates/shim/c/strings.c || exit 1
    cc -c -o "$c_obj" crates/shim/c/strings.c || { echo "build-shim-dll: strings.c did not compile with cc" >&2; exit 1; }
    echo "build-shim-dll: no Windows compiler was found, so strings.c was compiled by cc at $(command -v cc) for this host's own use"
  else
    echo "build-shim-dll: no C compiler on PATH, so the DLL will lack the shim's own C implementations" >&2
  fi
  if [ -n "$c_obj" ] && [ -f "$c_obj" ]; then
    link_args="-C link-arg=$(shim_win_path "$c_obj")"
    echo "build-shim-dll: the shim's C side is compiled into the DLL from crates/shim/c/strings.c ($c_obj)"
  fi
fi

# A PE image's export table is generated by the linker from the crate's own no_mangle exports, so a symbol arriving from a C
# object is linked in and never named in the table - the PE analogue of the version-script problem. The list comes from
# crates/shim/implemented.txt so the image and the check cannot drift, and a name in it that the image cannot supply fails the
# link and says which (docs/DECISIONS.md entry 516).
def_file=${TMPDIR:-/tmp}/anyandroid-shim-exports.def
{
  echo "EXPORTS"
  sed -n 's/^[[:space:]]*\([A-Za-z_][A-Za-z0-9_]*\)[[:space:]]*$/\1/p' crates/shim/implemented.txt
} > "$def_file"
# The names the DLL answers with an alias to a function of ours. They are a file rather than lines in this script so the set
# is reviewable as a set, and a name link.exe cannot alias fails the link and says which (docs/DECISIONS.md entry 540).
aliases=crates/shim/windows-forwarders.txt
if [ -f "$aliases" ]; then
  sed -n 's/^[[:space:]]*\([A-Za-z_][A-Za-z0-9_]*[[:space:]]*=[[:space:]]*[A-Za-z_][A-Za-z0-9_]*\)[[:space:]]*$/\1/p' "$aliases" >> "$def_file"
  echo "build-shim-dll: the export list is $(grep -c . "$def_file") line(s): $(grep -c . crates/shim/implemented.txt) from crates/shim/implemented.txt and $(sed -n 's/^[[:space:]]*\([A-Za-z_][A-Za-z0-9_]*\)[[:space:]]*=.*/\1/p' "$aliases" | tr '\n' ' ')from $aliases, at $def_file"
  echo "build-shim-dll: the aliased export names are: $(sed -n 's/^[[:space:]]*\([A-Za-z_][A-Za-z0-9_]*\)[[:space:]]*=.*/\1/p' "$aliases" | tr '\n' ' ')"
else
  echo "build-shim-dll: $aliases is missing, so a guest asking for open, close or read is answered by the fallthrough or by nothing"
fi
link_args="$link_args -C link-arg=-DEF:$(shim_win_path "$def_file")"
# The 21 names crates/shim/implemented.txt claims that versions.c implements and no Windows compiler in this tree can
# build (dlsym, `.symver`): their Windows answers live in crates/shim/c/windows.c, compiled into this DLL and nowhere
# else, so the .def keeps asking for all 75 and the check needs no reduction (docs/DECISIONS.md entry 520). The file is
# compiled only when a compiler on this host can build a Windows object at all - probed, not assumed, because this host
# has a cc that cannot see <windows.h> and the runner's cl can.
if [ -n "$win_obj" ]; then
  link_args="$link_args -C link-arg=$(shim_win_path "$win_obj")"
  # BCryptGenRandom is where arc4random's randomness comes from, so the link carries the library that has it.
  link_args="$link_args -C link-arg=bcrypt.lib"
  echo "build-shim-dll: the 21 Windows answers are compiled into the DLL from crates/shim/c/windows.c ($win_obj, with $win_cc), and the link carries bcrypt.lib"
fi
# The exact string that goes to cargo, printed so the next run's note can be compared against what this script
# intended rather than reconstructed from link.exe's complaint (docs/DECISIONS.md entry 518).
echo "build-shim-dll: the link arguments handed over, verbatim: $link_args"

dll_rc=0
# shellcheck disable=SC2086
# Bounded, and the bound says what it was waiting for: this step spent a row's whole six-hundred-second budget on a Windows
# host printing nothing, and the rows after it died with it (docs/DECISIONS.md entry 731). `SHIM_BUILD_TIMEOUT` raises or
# lowers the bound without editing the script.
list=$(python3 scripts/cargo-artifact.py --list -- \
  bash scripts/bounded.sh "${SHIM_BUILD_TIMEOUT:-300}" "the shim DLL build and link" \
  cargo rustc -q -p anyandroid-shim --target "$target" -- --crate-type cdylib $link_args) || dll_rc=$?
echo "build-shim-dll: cargo's own artifact list for $target, with the size and mtime of every path it names:"
printf '%s\n' "$list" | python3 -c '
import os, sys, time
for line in sys.stdin:
    line = line.rstrip("\n")
    print(line)
    for path in line.split(" -> ", 1)[-1].split("; "):
        path = path.strip()
        if path and os.path.exists(path):
            st = os.stat(path)
            print("    %s bytes, mtime %s" % (st.st_size, time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(st.st_mtime))))
        elif path:
            print("    not a file on this host")
' 
if [ "$dll_rc" -ne 0 ]; then
  echo "build-shim-dll: the build itself failed (exit $dll_rc)"
  exit 1
fi
echo "build-shim-dll: every .dll under target/$target, with its size and its modification time:"
found=0
while IFS= read -r file; do
  found=1
  printf '  %s %s bytes %s\n' "$file" "$(wc -c < "$file" | tr -d ' ')" "$(date -r "$file" '+%Y-%m-%dT%H:%M:%S' 2>/dev/null || echo 'mtime not readable')"
done < <(find "target/$target" -name '*.dll' -type f 2>/dev/null | head -20)
if [ "$found" -eq 0 ]; then
  echo "  none: no .dll exists anywhere under target/$target, so the override produced nothing"
fi
# "Linked but not exported" and "never linked" look identical in an export table, so the archive is asked separately: the
# names the table lacks are looked for in the .lib, which is where a C object's symbols land (docs/DECISIONS.md entry 516).
lib=$(find "target/$target" -name 'anyandroid_shim*.lib' -type f 2>/dev/null | head -1)
echo "build-shim-dll: the archive is ${lib:-none found}, and these are the names the export table lacked:"
for name in strlcpy wcslcpy wcslcat; do
  if [ -z "$lib" ]; then
    echo "  $name: no .lib to ask"
  elif command -v llvm-nm >/dev/null 2>&1; then
    # The symbol dump is captured and the name tested with a here-string: piping into `grep -q` lets the reader exit early and
    # the writer die of SIGPIPE, which is the shape scripts/row-pipe-closure.sh refuses (docs/DECISIONS.md entry 516).
    syms=$(llvm-nm --defined-only "$lib" 2>/dev/null || true)
    if grep -qw "$name" <<<"$syms"; then echo "  $name: in the .lib"; else echo "  $name: not in the .lib"; fi
  elif command -v dumpbin >/dev/null 2>&1; then
    syms=$(dumpbin //symbols "$lib" 2>/dev/null || true)
    if grep -qw "$name" <<<"$syms"; then echo "  $name: in the .lib"; else echo "  $name: not in the .lib"; fi
  else
    echo "  $name: neither llvm-nm nor dumpbin on PATH, so the archive was not read"
  fi
done

dll=$(find "target/$target" -name 'anyandroid_shim*.dll' -type f 2>/dev/null | head -1)
if [ -z "$dll" ]; then
  echo "build-shim-dll: no anyandroid_shim*.dll was produced, so there is nothing to point the row at"
  exit 1
fi
echo "$dll"
