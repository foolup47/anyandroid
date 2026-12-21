#!/bin/bash
# Is each command the gate depends on the program it thinks it is?
#
# Why this exists: `timeout` was resolved with `command -v`, and on Windows that finds `timeout.exe` - a different program
# with different arguments. The gate believed it had a watchdog and had none, so a row that hung was reported as a job that
# never ended rather than as a row (docs/DECISIONS.md entry 679). That is worse than a missing command: a missing command
# fails at once and names itself.
#
# What it checks: the commands whose *behaviour* the gate depends on, and for which Windows ships a different program under
# the same name. `find` and `sort` are the other two that matter - System32 has both, and neither takes the arguments these
# scripts pass - so a host where System32 wins PATH is red here with the name rather than green and wrong.
#
# What it does not check: tools that are the platform's own (`cl`, `dumpbin`, `vswhere`, `powershell.exe`, `cygpath`), and
# compilers whose absence is already a skip in the rows that need them. A probe on every command is its own maintenance.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
# The name, and a word its version banner has to contain. The banner is the probe because it is the only thing that
# distinguishes GNU's `timeout` from Windows' `timeout.exe` without running a command with a duration.
checked=0
bad=0
while read -r name banner; do
  [ -n "$name" ] || continue
  if ! command -v "$name" >/dev/null 2>&1; then
    echo "shell identity: $name is not on this host, and the rows that need it skip by their own verdicts"
    continue
  fi
  # The banner is read into a variable and matched with a case-insensitive pattern in the shell: a pipe into `grep -q` is
  # the SIGPIPE shape scripts/row-pipe-closure.sh reds (docs/DECISIONS.md entry 679).
  said=""
  said=$("$name" --version 2>/dev/null || true)
  shopt -s nocasematch
  case "$said" in
    *"$banner"*) ;;
    *) shopt -u nocasematch;
    echo "shell identity: FAILED: $name resolves to something that is not $banner: $(command -v "$name")"
    printf '%s\n' "$said" | head -2 | sed 's/^/  /'
    bad=$((bad + 1))
    continue
      ;;
  esac
  shopt -u nocasematch
  checked=$((checked + 1))
done <<'LIST'
timeout GNU coreutils
find GNU findutils
sort GNU coreutils
sed GNU sed
sha256sum GNU coreutils
cmp GNU diffutils
tar GNU tar
LIST
if [ "$bad" -ne 0 ]; then
  echo "shell identity: $bad command(s) resolve to a program that is not the one the gate means"
  exit 1
fi
echo "shell identity: $checked command(s) the gate passes arguments to are the programs it means, probed by their own version banner"
