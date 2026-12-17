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
target=${SHIM_DLL_TARGET:-x86_64-pc-windows-msvc}
guest=${SHIM_GUEST:-luanti}
export SHIM_GUEST="$guest"
# `--` before `--crate-type`: cargo rustc passes only what follows it to rustc, and without the separator cargo reads
# --crate-type as its own flag and refuses (docs/DECISIONS.md entry 511).
# The diagnostic, then the path. Two questions this has to answer on a host that fails: did the override produce a .dll at all,
# and if it did, did cargo's report name it. The manifest declares staticlib, so a command-line `--crate-type cdylib` may produce
# an artifact cargo reports under the manifest's kinds - or produce one it does not report at all (docs/DECISIONS.md entry 514).
# The shim's own portable C, compiled into the DLL. The crate alone cannot carry strlcpy, wcslcpy, wcslcat and the rest, because
# they are C in this tree and not Rust: the export check found 72 of 75 on Windows and named exactly those
# (docs/DECISIONS.md entry 515).
c_obj=""
link_args=""
if [ -f crates/shim/c/strings.c ]; then
  c_obj=${TMPDIR:-/tmp}/anyandroid-shim-strings.obj
  if command -v cc >/dev/null 2>&1; then
    cc -c -o "$c_obj" crates/shim/c/strings.c || { echo "build-shim-dll: strings.c did not compile with cc" >&2; exit 1; }
  elif command -v cl >/dev/null 2>&1; then
    cl /nologo /c "/Fo$c_obj" crates/shim/c/strings.c >/dev/null || { echo "build-shim-dll: strings.c did not compile with cl" >&2; exit 1; }
  else
    echo "build-shim-dll: no C compiler on PATH, so the DLL will lack the shim's own C implementations" >&2
  fi
  if [ -n "$c_obj" ] && [ -f "$c_obj" ]; then
    link_args="-C link-arg=$c_obj"
    echo "build-shim-dll: the shim's C side is compiled into the DLL from crates/shim/c/strings.c ($c_obj)"
  fi
fi

dll_rc=0
# shellcheck disable=SC2086
list=$(python3 scripts/cargo-artifact.py --list -- \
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
dll=$(find "target/$target" -name 'anyandroid_shim*.dll' -type f 2>/dev/null | head -1)
if [ -z "$dll" ]; then
  echo "build-shim-dll: no anyandroid_shim*.dll was produced, so there is nothing to point the row at"
  exit 1
fi
echo "$dll"
