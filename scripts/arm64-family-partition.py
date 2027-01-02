#!/usr/bin/env python3
"""Does a family's encoding table tile the family's words, or do the encodings overlap and double-count?

A family figure in an entry is a sum over the family's encodings, and a sum is only a count of words when the encodings
partition the family. The mistake this exists for was made twice: entry 931's first figure was 13,658 because the pinned
bits were never in the mask, so each word was counted once per combination, and 932's carry family read 130 against 65 for
the same reason at a smaller size - a set comprehension counting distinct values where the coverage figure counts
occurrences (docs/DECISIONS.md entry 932).

So the unit is named rather than assumed: a family's figure is occurrences of 4-byte words in the object's executable
sections, which is the unit `scripts/row-arm64-object-coverage.sh` counts, and the distinct-value count is printed beside it
so a reader who counts the other way sees why the two differ instead of getting a third number from a second tool.

usage: scripts/arm64-family-partition.py [object] [--family NAME]
"""
import struct
import sys

# Each family is a name, the bits its encodings pin, and the values those encodings take. The mask carries every field the
# encoding fixes, sf, op and S included: leaving one of them out is what turns a partition into a product.
FAMILIES = {
    "extended_register": (
        0xFF20_0000,
        [0x0B20_0000 | (sf << 31) | (op << 30) | (s << 29) for sf in (0, 1) for op in (0, 1) for s in (0, 1)],
    ),
    "carry": (
        0xFFE0_0000,
        [0x1A00_0000 | (sf << 31) | (op << 30) | (s << 29) for sf in (0, 1) for op in (0, 1) for s in (0, 1)],
    ),
}


def executable_words(path):
    """Every 4-byte word in the object's executable sections, in file order, duplicates included."""
    data = open(path, "rb").read()
    shoff = struct.unpack_from("<Q", data, 0x28)[0]
    shent = struct.unpack_from("<H", data, 0x3A)[0]
    shnum = struct.unpack_from("<H", data, 0x3C)[0]
    words = []
    for index in range(shnum):
        header = struct.unpack_from("<IIQQQQIIQQ", data, shoff + index * shent)
        flags, offset, size = header[2], header[4], header[5]
        if not flags & 0x4 or size == 0:
            continue
        words.extend(struct.unpack_from("<%dI" % (size // 4), data[offset:offset + size]))
    return words


def partition(words, mask, encodings, label):
    """Count each encoding's words and refuse a family whose encodings overlap or whose sum is not its union."""
    family = set(encodings)
    buckets = []
    owner = {}
    occurrences = {}
    for value in encodings:
        hits = [w for w in words if (w & mask) == value]
        buckets.append((value, len(hits)))
        for w in hits:
            # A set per value, not a list: the same word can appear in two sections, and the same value twice inside one
            # encoding is a duplicate occurrence rather than a word in two encodings.
            owner.setdefault(w, set()).add(value)
            occurrences[w] = occurrences.get(w, 0) + 1
    total = sum(count for _, count in buckets)
    # The union is counted in the same unit as the sum: every occurrence in the object that any of the family's encodings
    # admits. Counting distinct values here instead would compare a sum of occurrences against a set of values and red a
    # family that tiles perfectly (that comparison is what this script first did).
    union = sum(1 for w in words if (w & mask) in family)
    shared = sorted(w for w, owners in owner.items() if len(owners) > 1)
    distinct = len(owner)
    for value, count in buckets:
        print("%s: %08x %6d" % (label, value, count))
    print(
        "%s: mask %08x, %d encoding(s), %d occurrence(s) over %d distinct value(s), sum %d, union %d"
        % (label, mask, len(encodings), total, distinct, total, union)
    )
    failures = 0
    if shared:
        print(
            "%s: FAILED: %d word(s) sit in more than one encoding, the first %08x in %s, so the sum counts them twice"
            % (label, len(shared), shared[0], ", ".join("%08x" % v for v in sorted(owner[shared[0]])))
        )
        failures += 1
    if total != union:
        print("%s: FAILED: the encodings sum to %d and cover %d, so the family figure is not a count of words" % (label, total, union))
        failures += 1
    return failures, total, distinct


def main(argv):
    path = None
    wanted = None
    rest = argv[1:]
    while rest:
        arg = rest.pop(0)
        if arg == "--family":
            wanted = rest.pop(0)
        else:
            path = arg
    if path is None:
        print("usage: scripts/arm64-family-partition.py <object> [--family NAME]", file=sys.stderr)
        return 2
    words = executable_words(path)
    print("family partition: %d word(s) in %s's executable sections" % (len(words), path))
    failures = 0
    for name, (mask, encodings) in FAMILIES.items():
        if wanted is not None and name != wanted:
            continue
        count, total, distinct = partition(words, mask, encodings, name)
        failures += count
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
