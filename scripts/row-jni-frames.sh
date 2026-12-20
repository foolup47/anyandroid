#!/bin/bash
# What a native sees at a local reference frame's edges, measured from the native's side: each scenario in
# crates/native/tests/jni_frames.rs runs the test binary as a child, the child calls the environment's entries
# through the table it was handed, and the parent reads the child's exit status and stderr
# (docs/DECISIONS.md entry 367).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
out=$(cargo test -p anyandroid-native --test jni_frames 2>&1)
grep -q 'test result: ok\. 1 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni frames: the native's view of a frame's edges is not what the table says it is"
  exit 1
}
echo "shim jni frames: a reference from a popped frame and a stale handle each stop the native by name, and a carried reference is live in the frame below"
