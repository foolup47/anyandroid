#!/usr/bin/env python3
"""Every distinct 32-bit word in an ELF's executable code, with how often it occurs.

Why this exists: the coverage and drift figures are counted per distinct word weighted by occurrence, and the file they
were counted from was a census somebody generated once and committed to /tmp. That file turned out to be 695 sub-immediate
words and 10,316 add-immediate words short of the object it described, so the figure was a figure about the census rather
than about the object (docs/DECISIONS.md entry 684). This reads the object: the executable `PT_LOAD` segments, four bytes
at a time, in address order, and prints `0x<word> <count>` per distinct word - the format
`crates/arm64/examples/translator_census` takes.

The executable *sections*, not the whole executable segment: the segment also carries read-only data and alignment
padding, and counting that as code would move the denominator for a reason that has nothing to do with instructions. What
the census was missing was narrower than that - it counted `.text` and nothing else, and this object's `.plt` is 34,400
executable words the loader maps and the census never saw. Every executable section is counted here, and the sections it
counted are printed, so the denominator has a scope rather than a size.

usage: scripts/arm64-object-words.py <object>   -> 0x<word> <count> per line, and a summary on stderr
"""
import collections
import struct
import sys

SHF_EXECINSTR = 0x4


def words(path):
    data = open(path, 'rb').read()
    if data[:4] != b'\x7fELF':
        raise SystemExit('arm64-object-words: %s is not an ELF object' % path)
    if data[4] != 2 or data[5] != 1:
        raise SystemExit('arm64-object-words: %s is not a 64-bit little-endian ELF object' % path)
    shoff = struct.unpack_from('<Q', data, 0x28)[0]
    shentsize = struct.unpack_from('<H', data, 0x3a)[0]
    shnum = struct.unpack_from('<H', data, 0x3c)[0]
    shstrndx = struct.unpack_from('<H', data, 0x3e)[0]

    def header(index):
        return struct.unpack_from('<IIQQQQIIQQ', data, shoff + index * shentsize)

    names_at = header(shstrndx)[4]

    def name(index):
        start = names_at + header(index)[0]
        end = data.index(b'\0', start)
        return data[start:end].decode()

    counts = collections.Counter()
    counted = []
    for index in range(shnum):
        kind_flags = header(index)
        flags, offset, size = kind_flags[2], kind_flags[4], kind_flags[5]
        if not (flags & SHF_EXECINSTR) or size == 0:
            continue
        body = data[offset:offset + size]
        counted.append('%s %d' % (name(index), size // 4))
        for at_word in range(0, len(body) - 3, 4):
            counts[struct.unpack_from('<I', body, at_word)[0]] += 1
    if not counted:
        raise SystemExit('arm64-object-words: %s has no executable section' % path)
    return counts, counted


def main():
    if len(sys.argv) != 2:
        raise SystemExit('usage: scripts/arm64-object-words.py <object>')
    counts, counted = words(sys.argv[1])
    for word, count in sorted(counts.items()):
        print('0x%08x %d' % (word, count))
    print('arm64 object words: %d distinct word(s) over the executable sections %s, %d word(s) in all'
          % (len(counts), ', '.join(counted), sum(counts.values())), file=sys.stderr)


if __name__ == '__main__':
    main()
