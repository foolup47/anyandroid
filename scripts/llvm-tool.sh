#!/usr/bin/env bash
# Resolve an LLVM tool and prove it runs, or stop with a setup line instead of a code accusation.
#
#   . scripts/llvm-tool.sh          then:  tool=$(llvm_tool llvm-nm) || exit 1
#
# The reason this exists: on an independent verifier's machine `llvm-nm-14` was on PATH but could not load
# `libLLVM-14.so.1`. `command -v` found it, running it produced no output, and the row that was looking for a
# symbol reported the symbol missing - a tool failure wearing the code's clothes. A tool that cannot run is a
# setup problem, and it must say so and stop before anything is concluded from its silence
# (docs/DECISIONS.md entry 273).
#
# Prints the resolved tool on stdout. On failure prints a line naming the tool, the loader's own message and
# what to install, and returns 1.

llvm_tool() {
  local want=$1 candidate resolved="" out=""
  for candidate in "$want" "$want-14" "$want-15" "$want-16" "$want-17" "$want-18" "$want-19"; do
    if command -v "$candidate" >/dev/null 2>&1; then
      resolved=$candidate
      break
    fi
  done
  if [ -z "$resolved" ]; then
    echo "setup: no $want on PATH (tried $want and $want-14 through $want-19); install the LLVM tools, for example apt install llvm-14" >&2
    return 1
  fi
  if ! out=$("$resolved" --version 2>&1); then
    echo "setup: $resolved does not run, so nothing can be concluded from it. The loader said:" >&2
    printf '%s\n' "$out" | head -3 >&2
    case "$out" in
      *libLLVM*) echo "setup: install the LLVM runtime that provides the shared library above, for example apt install libllvm-14" >&2 ;;
    esac
    return 1
  fi
  echo "$resolved"
}
