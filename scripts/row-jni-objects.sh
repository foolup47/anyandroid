#!/bin/bash
# The seam between the environment and an object heap: with no heap `NewString` refuses by name, with a heap it answers
# a reference, and deleting that reference releases the object - because a frame that frees references without
# releasing objects leaks every one of them (docs/DECISIONS.md entry 377).
set -Eu
# A row that exits without naming the line it died on is the class this tree keeps meeting: the trap prints the file, the
# line and the command, so a failure on a host nobody can open still names itself (docs/DECISIONS.md entry 648).
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
out=$(cargo test -p anyandroid-native --test jni_objects 2>&1)
grep -q 'test result: ok\. 5 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni objects: the environment's seam to an object heap is not what it has to be"
  exit 1
}
echo "shim jni objects: no heap refuses NewString by name, a heap answers a reference, and deleting it releases the object"
