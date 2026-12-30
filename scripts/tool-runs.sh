#!/usr/bin/env bash
# A tool that is present and a tool that can run are different facts, and a row that asks `command -v` is asking the first
# while behaving as if it had asked the second (docs/DECISIONS.md entry 896).
#
# The failure this exists for: four rows spawn clang or llvm-objdump by bare name, so on a host where the binary is on PATH
# but cannot start - a missing shared library, a toolchain unpacked under a prefix whose loader path is not set - the spawn
# fails, the row takes its "this host has no compiler" branch, and the skip line states something false about the host. The
# measurement is not that the tool is absent; it is that the tool did not run, and those two sentences send a reader to
# different places.
#
# usage: tool_runs <command...>   - zero only when the command starts and exits zero
#        tool_why_not <command...> - the first line the command printed when it did not run, for the skip line
tool_runs() {
  "$@" >/dev/null 2>&1
}

tool_why_not() {
  local out
  out=$("$@" 2>&1 >/dev/null | head -1)
  printf '%s' "${out:-it exited non-zero and printed nothing}"
}
