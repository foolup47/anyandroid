#!/usr/bin/env bash
# The shell build.rs runs is resolved, and a System32 bash on PATH is refused by name.
#
# Why a row: on the Windows runner `bash` on PATH is the WSL launcher, which starts, fails in a way that reads like a missing
# compiler, and never runs scripts/windows-cc.sh at all - nine rows reported a cause that was not the cause (docs/DECISIONS.md
# entry 867). The row proves the rejection rather than the find, because the acceptance is what was broken: a System32 bash on
# PATH must be refused, and the refusal must name it.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
out=$(cargo test -q -p anyandroid-shim --lib msys -- --nocapture 2>&1) || {
  printf '%s\n' "$out"; echo "msys bash: the resolver's tests did not all pass"; exit 1; }
grep -q 'test result: ok. 5 passed' <<< "$out" || {
  printf '%s\n' "$out"; echo "msys bash: the resolver's five tests did not all pass"; exit 1; }
grep -q 'msys bash: the refusal reads: no MSYS bash was found' <<< "$out" || {
  printf '%s\n' "$out"; echo "msys bash: the refusal the resolver prints does not name the search, so a builder gets no paths"; exit 1; }
grep -q 'WSL launcher' <<< "$out" || {
  printf '%s\n' "$out"; echo "msys bash: the refusal does not say the System32 bash is the WSL launcher"; exit 1; }
# And build.rs has to be using it: a call site that still says `bash` is the defect this row exists for.
resolve_calls=$(grep -c 'msys::resolve(' crates/shim/build.rs || true)
[ "$resolve_calls" = 1 ] || {
  echo "msys bash: crates/shim/build.rs calls msys::resolve $resolve_calls time(s) and it must call it once"; exit 1; }
bash_literals=$(grep -c 'Command::new("bash")' crates/shim/build.rs || true)
[ "$bash_literals" = 0 ] || {
  echo "msys bash: crates/shim/build.rs still runs a bare bash $bash_literals time(s), which is the WSL launcher on the runner"; exit 1; }
echo "msys bash: a System32 bash on PATH is refused by name as the WSL launcher, a Git installation is found, the environment variable wins, and build.rs runs the resolved shell rather than a bare bash"
