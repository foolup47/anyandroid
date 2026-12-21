#!/bin/bash
# Is each command the gate depends on the program it thinks it is?
#
# Why this exists: `timeout` was resolved with `command -v`, and on Windows that finds `timeout.exe` - a different program
# with different arguments. The gate believed it had a watchdog and had none, so a row that hung was reported as a job that
# never ended rather than as a row (docs/DECISIONS.md entry 679). That is worse than a missing command: a missing command
# fails at once and names itself.
#
# Why it probes behaviour and not the banner: the first version of this row matched `--version` output against "GNU
# coreutils", and CI reddened on a runner whose `/usr/bin/timeout` works exactly as the gate needs but does not print that
# sentence (docs/DECISIONS.md entry 680). A banner is a claim about the program; the arguments the gate passes are what the
# gate actually depends on. So each command is asked to do the thing the rows ask it to do, and the answer is compared.
#
# What it does not check: tools that are the platform's own (`cl`, `dumpbin`, `vswhere`, `powershell.exe`, `cygpath`), and
# compilers whose absence is already a skip in the rows that need them.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
checked=0
bad=0
# probe <name> <what the gate asks of it> <expected stdout> <shell command that does that, with $W for the scratch dir>
probe() {
  local name=$1 asks=$2 want=$3 cmd=$4 got rc=0
  if ! command -v "$name" >/dev/null 2>&1; then
    echo "shell identity: $name is not on this host, and the rows that need it skip by their own verdicts"
    return 0
  fi
  got=$(W=$work; eval "$cmd" 2>/dev/null) || rc=$?
  if [ "$rc" -ne 0 ] || [ "$got" != "$want" ]; then
    echo "shell identity: FAILED: $name at $(command -v "$name") does not do what the gate asks of it ($asks)"
    echo "  wanted: $want"
    echo "  got:    ${got:-<nothing>} (exit $rc)"
    bad=$((bad + 1))
    return 0
  fi
  checked=$((checked + 1))
}

# The watchdog: a command that fits must be allowed to finish, and one that does not must be stopped with 124. Windows'
# `timeout.exe` counts down and waits for a keypress instead, so it cannot pass either half.
probe timeout "stop a command that outlasts its budget with exit 124" "0 124" \
  'timeout 5 true; a=$?; timeout 1 sleep 5; b=$?; echo "$a $b"'
# The scratch-directory walker: System32's find.exe searches file contents for a string and rejects -maxdepth.
probe find "walk a directory to a depth and match a name" "." \
  'mkdir -p "$W/d"; cd "$W/d"; find . -maxdepth 0 -name .'
# The sorter: System32's sort.exe takes no -k and no -t.
# A numeric key of 9 and 10 sorts the other way round as text, so this tells a keyed numeric sort from a plain one.
probe sort "sort lines by a numeric field key with a separator" "y:9
x:10" \
  'printf "x:10\ny:9\n" | sort -t: -k2,2n'
probe sed "substitute in a stream" "y" \
  'printf "x\n" | sed "s/x/y/"'
probe sha256sum "hash a file to the digest the manifests record" "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855" \
  ': > "$W/empty"; sha256sum "$W/empty" | cut -d" " -f1'
probe cmp "compare two files and stay quiet when they match" "" \
  'printf "same\n" > "$W/a"; cp "$W/a" "$W/b"; cmp -s "$W/a" "$W/b"'
probe tar "write and read back an archive" "one" \
  'mkdir -p "$W/t"; printf "x\n" > "$W/t/one"; tar -cf "$W/t.tar" -C "$W/t" one; tar -tf "$W/t.tar"'

if [ "$bad" -ne 0 ]; then
  echo "shell identity: $bad command(s) do not behave the way the gate calls them"
  exit 1
fi
echo "shell identity: $checked command(s) the gate passes arguments to do what the gate asks of them, probed by running them"
