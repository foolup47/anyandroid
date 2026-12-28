"""Two paths for one map, compared by identity and digest rather than by their spelling.

The placement prints a path in the shell's own form and `map_for` returns the host's form of the same file, so a row that
compared the two as text reds on Windows while both names point at one map (docs/DECISIONS.md entry 848).
"""
import hashlib
import os
import sys


def identity(path):
    if not path or not os.path.isfile(path):
        return path, "no file", 0
    with open(path, "rb") as handle:
        digest = hashlib.sha256(handle.read()).hexdigest()
    return os.path.realpath(path), digest, os.path.getsize(path)


left = identity(sys.argv[1])
right = identity(sys.argv[2])
print("the placement wrote %s (realpath %s, sha256 %s, %d byte(s))" % (sys.argv[1], left[0], left[1], left[2]))
print("the resolver asks for %s (realpath %s, sha256 %s, %d byte(s))" % (sys.argv[2], right[0], right[1], right[2]))
sys.exit(0 if left[1] != "no file" and left[1] == right[1] else 1)
