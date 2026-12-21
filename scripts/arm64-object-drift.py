#!/usr/bin/env python3
"""How far the `COVERED` table is from the translator, in words, and which rows carry the difference.

The reconciliation row checks that every arm has a row and every row's name is observed; it cannot see that a row's claim
about a word is not what its arm does with it (docs/DECISIONS.md entry 677). This is that comparison, counted the way the
entries count it: each distinct word of the object, weighted by how often the object carries it, once by the table (mask
and the row's own arm predicate, the same test `row-arm64-object-coverage.sh` runs) and once by the translator.

Over-claim: the table admits a word the translator refuses. Under-claim: the translator accepts a word no row admits. The
two are counted separately because their signs mean opposite things - a table that over-claims certifies coverage the
shipped translator does not have - and the per-row split is printed because a total with no rows is a number nobody can
act on.

usage: scripts/arm64-object-drift.py [--census FILE] [--top N]

`--census` is the translator's per-word census: `accepted <count> 0x<word>` or `refused <count> 0x<word> <reason>` per
line, which is what `crates/arm64/examples/translator_census` writes over the object's flat `.text`. It is not in the tree,
so this row prints that it skipped rather than a number it did not measure.
"""
import argparse
import collections
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def rows():
    """The table, read out of block.rs, with the same arm predicates the coverage row applies."""
    src = open(os.path.join(ROOT, 'crates/arm64/src/block.rs'), encoding='utf-8').read()
    i = src.index('pub const COVERED')
    j = src.index('];', i)
    return [(n, int(m.replace('_', ''), 16), int(v.replace('_', ''), 16))
            for n, m, v, f in re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', src[i:j])]


def accepts(name, w):
    """The checks the arm makes after its mask matches, copied from block.rs. A row not listed here has none."""
    if name in ('add_reg', 'sub_reg', 'and_reg', 'orr_reg', 'eor_reg'):
        return ((w >> 22) & 3) == 0 and ((w >> 10) & 0x3f) == 0
    if name.startswith(('ldr_reg', 'str_reg')):
        return ((w >> 13) & 7) in (0b011, 0b010)
    if name == 'movi':
        return ((w >> 12) & 0xf) != 0xf
    return True


def main():
    ap = argparse.ArgumentParser()
    # No default. A default path is a machine-local file that a host may carry an old copy of, and the failure that
    # matters is not the red one: with a stale copy in place the row would pass while certifying figures from an earlier
    # tree, which is the defect the entries' generated figures exist to stop (docs/DECISIONS.md entry 679). A run that is
    # not told which census to read reports that it measured nothing, and the caller that has one says so.
    ap.add_argument('--census', default=None)
    ap.add_argument('--top', type=int, default=8)
    args = ap.parse_args()
    if not args.census:
        print('object drift: skipped: no --census was given, so nothing was measured')
        return 0
    if not os.path.exists(args.census):
        print('object drift: skipped: %s is not on this host, so nothing was measured' % args.census)
        return 0
    table = rows()
    accepted = covered = over = under = 0
    by_row = collections.Counter()
    for line in open(args.census, encoding='utf-8'):
        fields = line.split()
        if len(fields) < 3 or fields[0] not in ('accepted', 'refused'):
            # The census example prints its own summary line on the same stream ("arm_census: 101 arm(s) observed, 0 ..."),
            # and a parser that reads the first three fields of every line tries to parse "arm(s)" as a word and dies. A
            # summary line is not data, and the fix is to say so here rather than to trust the producer's format
            # (docs/DECISIONS.md entry 678).
            continue
        try:
            kind, count, word = fields[0], int(fields[1]), int(fields[2], 16)
        except ValueError:
            continue
        hit = None
        for n, mask, val in table:
            if word & mask == val & mask and accepts(n, word):
                hit = n
                break
        if hit:
            covered += count
        if kind == 'accepted':
            accepted += count
            if not hit:
                under += count
        elif hit:
            over += count
            by_row[hit] += count
    print('object drift: %d word(s) covered by the table, %d accepted by the translator, %d over-claimed, %d under-claimed, '
          'net %+d' % (covered, accepted, over, under, covered - accepted))
    top = ', '.join('%s %d' % (n, c) for n, c in by_row.most_common(args.top))
    print('object drift: the over-claim by row, largest first: %s, over %d row(s)' % (top, len(by_row)))
    return 0


if __name__ == '__main__':
    sys.exit(main())
