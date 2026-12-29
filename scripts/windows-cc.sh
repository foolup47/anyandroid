#!/usr/bin/env bash
# Where the Windows C compiler is, and what include path it needs - in one place, for both the crate and the DLL.
#
# Why one place: `crates/shim/build.rs` compiles `windows.c` into the crate and `scripts/build-shim-dll.sh` compiles it into
# the DLL, and the first version of the build script looked for `cl` on PATH alone. The runner does not have it there; the
# DLL script in the same job found it, because it asks vswhere, then globs the layout beside the linker under the Visual
# Studio roots, then builds an INCLUDE from the SDK and retries. A second copy of that in Rust would have drifted the first
# time the SDK layout moved, which is the shape that produced three name disagreements in one night
# (docs/DECISIONS.md entry 864).
#
# Two ways in, one answer:
#   scripts/windows-cc.sh                 prints `cc=<path>` and `include=<windows include path>` (empty when none)
#   . scripts/windows-cc.sh; win_cc_path  the functions, for build-shim-dll.sh, which probes with its own messages
set -uo pipefail

# Where the linker lives is where its compiler lives: the Windows note prints link.exe under
# `...\VC\Tools\MSVC\<version>\bin\HostX64\x64\`, and cl.exe sits in that same directory. A probe that stops at PATH reports
# "no compiler on this host" on a runner whose linker came out of exactly that directory, so the search asks vswhere and
# then globs the same layout under the two Visual Studio roots before giving up (docs/DECISIONS.md entry 522).
win_cc_path() {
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
  # The fallback sorts by version, highest first, so it picks the toolset `vswhere -latest` picks: a plain glob returns the
  # lowest-numbered one, and with two toolsets installed that would build the object with an older cl than the one that links
  # it (docs/DECISIONS.md entry 523). SHIM_VS_ROOTS overrides the two standard roots, for a Visual Studio installed
  # somewhere else and so that the sort can be exercised on a host that has none.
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

# The include path cl needs, as Windows paths, or nothing when there is no MSVC include directory and no SDK to pair with it.
# The two derivations live in scripts/shim-crt.sh and scripts/shim-cl-include.sh, which the rows drive directly; this
# function is the composition, so the DLL and the build script cannot compose it differently.
# The shell that runs the scripts nested here: the one build.rs passed in ANYANDROID_CC_SHELL, or the shell already running
# this file. Never a bare `bash`, because that is the name entry 867 removed from the build: build.rs refuses System32's WSL
# launcher by name and then this script resolved `bash` again by itself, which is the same defect one layer down
# (docs/DECISIONS.md entry 871).
win_cc_shell() {
  if [ -n "${ANYANDROID_CC_SHELL:-}" ]; then
    printf '%s' "$ANYANDROID_CC_SHELL"
    return 0
  fi
  if [ -n "${BASH:-}" ]; then
    printf '%s' "$BASH"
    return 0
  fi
  echo "windows-cc.sh: no shell to run the nested scripts with: ANYANDROID_CC_SHELL is unset and this file was not started by bash, and resolving \`bash\` through PATH is the name the build stopped using" >&2
  return 1
}

win_cc_include() {
  local cl_path="${1-}" crt_include shell
  . scripts/shim-crt.sh
  crt_include=$(shim_crt_include "$cl_path" "${SHIM_SDK_INCLUDE_ROOT:-/c/Program Files (x86)/Windows Kits/10/Include}") || return 1
  [ -n "$crt_include" ] || return 1
  shell=$(win_cc_shell) || return 1
  "$shell" scripts/shim-cl-include.sh "$crt_include"
}

# The archiver that belongs to the compiler it found, in the same directory: the MSVC toolset ships lib.exe beside cl.exe,
# and a build that asks the host for a bare `lib` gets whatever PATH says, which on the runner is nothing
# (docs/DECISIONS.md entry 871).
win_cc_lib() {
  local cc=$1 dir
  [ -n "$cc" ] || return 1
  dir=$(dirname "$cc")
  if [ -x "$dir/lib.exe" ] || [ -f "$dir/lib.exe" ]; then
    printf '%s\n' "$dir/lib.exe"
    return 0
  fi
  return 1
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  cc=$(win_cc_path) || cc=""
  printf 'cc=%s\n' "$cc"
  include=""
  if [ -n "$cc" ]; then
    include=$(win_cc_include "$cc") || include=""
  fi
  printf 'include=%s\n' "$include"
  lib=""
  if [ -n "$cc" ]; then
    lib=$(win_cc_lib "$cc") || lib=""
  fi
  printf 'lib=%s\n' "$lib"
fi
