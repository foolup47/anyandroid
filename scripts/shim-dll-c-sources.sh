#!/bin/bash
# The C sources compiled into the Windows DLL, in one place, and a guard that refuses anything else (docs/DECISIONS.md entry 737).
#
# Why this exists: entry 736 deleted windows.c's `fprintf` because ucrt's stdio.h defines it and cl answers C2084. The same
# collision waits one file over, in crates/shim/c/versions.c, which also defines `fprintf` - and nothing stopped that file
# from being compiled into the DLL except that two different scripts build the two sides: build-shim-dll.sh compiles
# windows.c and strings.c, and build-shim.sh compiles versions.c on the ELF path. A fact that holds only because two scripts
# happen not to mention a file is not a fact the tree asserts, so the list is here, the build compiles only what this list
# names, and the guard refuses the rest with the reason.
shim_dll_c_sources="crates/shim/c/windows.c crates/shim/c/strings.c"

# Refuses a source that is not on the list. It is called before every compile the DLL build does, so adding a compile line
# for a file the list does not name stops the build instead of quietly shipping it.
shim_dll_source_ok() { # source path
  case " $shim_dll_c_sources " in
    *" $1 "*)
      return 0
      ;;
  esac
  echo "build-shim-dll: refusing: $1 is not one of the DLL's C sources ($shim_dll_c_sources)" >&2
  case "$1" in
    *versions.c)
      echo "build-shim-dll: versions.c defines fprintf, which ucrt's stdio.h also defines, so a compiler with the real headers answers C2084 there exactly as it did in windows.c (docs/DECISIONS.md entry 736); it is built by scripts/build-shim.sh on the ELF path, not into this DLL" >&2
      ;;
  esac
  return 1
}
