#!/bin/bash
# The seam between the environment and an object heap: with no heap `NewString` refuses by name, with a heap it answers
# a reference, and deleting that reference releases the object - because a frame that frees references without
# releasing objects leaks every one of them (docs/DECISIONS.md entry 377).
set -u
out=$(cargo test -p anyandroid-native --test jni_objects 2>&1)
grep -q 'test result: ok\. 2 passed' <<<"$out" || {
  printf '%s\n' "$out" | tail -25
  echo "shim jni objects: the environment's seam to an object heap is not what it has to be"
  exit 1
}
echo "shim jni objects: no heap refuses NewString by name, a heap answers a reference, and deleting it releases the object"
