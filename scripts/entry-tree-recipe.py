#!/usr/bin/env python3
"""The tree hash a cut states, computed from the commit rather than from the checkout (docs/DECISIONS.md entry 646).

The recipe this replaces, `git ls-files -z | grep -zv '^docs/DECISIONS.md$' | xargs -0 sha256sum | LC_ALL=C sort -k2 |
sha256sum | cut -c1-16`, hashes the bytes in the working tree. On a Windows checkout, which rewrites line endings, the
same commit computed 416f8658686cf9ed where Linux computed ae6d33ab5d7d6a1d, so every "Executable tree" line in the
record was a statement about one host's checkout while reading as a statement about the tree.

This reads the same bytes the old recipe read, from the commit: `git ls-tree -r <rev>` names every blob, `git cat-file
--batch` supplies its bytes, and each file's sha256 goes into the same "hash  path" line, sorted the same way. On a
checkout whose blobs are LF, every existing value is reproduced exactly - which is the point: the change of source must
not change a single number, or the numbers were wrong before. docs/DECISIONS.md is left out, because the file that
carries the entry cannot certify the hash it states.

usage: entry-tree-recipe.py [<rev>]   -> "<hash> <file count>"
"""
import hashlib
import subprocess
import sys

EXCLUDED = "docs/DECISIONS.md"


def listing(rev: str):
    """(mode, type, object id, path) for every entry of that commit, in git's own order."""
    out = subprocess.run(
        ["git", "ls-tree", "-r", "-z", rev], capture_output=True, check=True
    ).stdout
    entries = []
    for record in out.split(b"\0"):
        if not record:
            continue
        meta, _, path = record.partition(b"\t")
        mode, kind, oid = meta.split(b" ")
        entries.append((mode.decode(), kind.decode(), oid.decode(), path.decode("utf-8", "surrogateescape")))
    return entries


def blob_bytes(object_ids):
    """The bytes of each object, from one `git cat-file --batch` run."""
    if not object_ids:
        return {}
    proc = subprocess.run(
        ["git", "cat-file", "--batch"],
        input="".join(oid + "\n" for oid in object_ids).encode(),
        capture_output=True,
        check=True,
    )
    data = proc.stdout
    out = {}
    at = 0
    for oid in object_ids:
        end = data.index(b"\n", at)
        header = data[at:end].split(b" ")
        if len(header) < 3:
            raise SystemExit("entry-tree-recipe: FAILED: git could not read blob %s" % oid)
        size = int(header[2])
        body = data[end + 1:end + 1 + size]
        out[oid] = body
        at = end + 1 + size + 1  # the batch stream puts one newline after each object's bytes
    return out


def tree_of(rev: str):
    entries = listing(rev)
    wanted = [e for e in entries if e[3] != EXCLUDED]
    if not wanted:
        raise SystemExit("entry-tree-recipe: FAILED: %s lists no files, so there is nothing to hash" % rev)
    bodies = blob_bytes([e[2] for e in wanted])
    lines = []
    for mode, kind, oid, path in wanted:
        if kind != "blob":
            continue  # a submodule has no bytes to hash, and none is committed here
        digest = hashlib.sha256(bodies[oid]).hexdigest()
        lines.append((path, "%s  %s" % (digest, path)))
    # `LC_ALL=C sort -k2` sorts these lines by the path field; sorting the paths bytewise is the same order for every
    # path this tree holds, and the comparison against the committed values is what proves it.
    lines.sort(key=lambda item: item[0].encode("utf-8", "surrogateescape"))
    joined = "\n".join(text for _, text in lines) + "\n"
    return hashlib.sha256(joined.encode("utf-8", "surrogateescape")).hexdigest()[:16], len(lines)


def main(argv) -> int:
    rev = argv[1] if len(argv) > 1 else "HEAD"
    value, count = tree_of(rev)
    print("%s %d" % (value, count))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
