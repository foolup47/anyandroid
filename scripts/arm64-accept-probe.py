#!/usr/bin/env python3
"""Probe the arms for what they accept, and write the table the coverage row reads.

Why this exists: the coverage row carried its own copy of the arms' inner checks - `accepts(name, word)` - and a copy is the
thing that goes stale. It counted 2,773 words as covered that the arms refused, and the repair in entry 929 was to make the
copy agree by hand. A hand-agreeing copy is still a copy (docs/DECISIONS.md entries 929 and 930). This asks the arms
instead: for every `COVERED` row and every field its mask leaves free, the free bits of that field are set to each of their
combinations in turn, the word goes to `crates/arm64/examples/accept_probe.rs`, and the verdict is recorded. A field whose
free bits are all accepted does not decide acceptance; a field that refuses some is recorded with the patterns it accepts,
and the coverage row applies that set instead of a predicate somebody wrote.

The fields it probes are the encoding's own field boundaries, cut into pieces no two of which share a bit, and each piece is
enumerated over its free bits: a piece of `add_imm`'s free region is the shift bit on its own, so a refusal that depends on
that bit is found, and a register field is enumerated over its thirty-two values rather than sampled. Nothing here samples a
field it can enumerate, and nothing reads the row's declared fields as a shortcut: the free bits come from the mask, so a
row that pins a field has no line for it and a row that leaves one free cannot be skipped.

The table carries the tree it was probed at, so a reader can see which arms the sets describe. `--check` re-probes at the
tree it runs on and reds on any difference, which is what keeps the table from becoming the sixth hand-kept list: the arms
move, the check reds, and the table is regenerated rather than remembered. A row with a free field this run did not probe is
an error, in the generator and in the check.

usage: arm64-accept-probe.py [--print | --write | --check]
"""
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# The table's path, overridable so the row can prove the check reds on a table that disagrees: a check whose failure is
# only ever seen by accident is a check nobody has tested (docs/DECISIONS.md entry 930).
TABLE = os.environ.get('ARM64_ACCEPTS_TABLE') or os.path.join(ROOT, 'scripts', 'arm64-accepts-table.txt')
BLOCK = os.path.join(ROOT, 'crates', 'arm64', 'src', 'block.rs')
EXAMPLE = 'accept_probe'
BEGIN = '# arm64 accepts table'
ROW = re.compile(r'^([a-z_0-9]+)\t([a-z0-9_]+)\t(\d+)\t(\d+)\t(0x[0-9a-f]+)\t(.+)$')

# The instruction's fields, as bit ranges. This is a description of the encoding rather than a list of what any row needs:
# which bits of them a row leaves free is read off the row's own mask, and a row that pins every bit of a field has no line
# for it. The ranges overlap on purpose - `imm19` covers the register fields and the shift bits - so the probe cuts the bits
# at every boundary these ranges name and works on the pieces, which share no bit with each other. A piece is at most six
# bits wide, which is what makes an enumerated set a set.
FIELDS = [
    ('Rd', 0, 5), ('Rn', 5, 5), ('Ra', 10, 5), ('Rm', 16, 5),
    ('shift', 22, 2), ('imm6', 10, 6), ('option', 13, 3), ('S', 12, 1),
    ('cmode', 12, 4), ('hw', 21, 2), ('scale', 10, 2), ('imm4', 8, 4),
    ('imm5', 16, 5), ('imm7', 15, 7), ('imm9', 12, 9), ('imm12', 10, 12),
    ('imm14', 5, 14), ('imm19', 5, 19), ('imm26', 0, 26), ('immhi', 5, 19),
]
ENUMERATED = 6
SAMPLES = (0, 1, 2, 3, 4, 8, 16, 31)


def rows_of_table(source):
    i = source.index('pub const COVERED')
    j = source.index('];', i)
    return [(n, int(m.replace('_', ''), 16), int(v.replace('_', ''), 16), f.strip())
            for n, m, v, f in re.findall(r'\(\s*"([a-z_0-9]+)",\s*(0x[0-9a-f_]+),\s*(0x[0-9a-f_]+),\s*([^)]*)\)', source[i:j])]


def pieces():
    """The encoding's bits cut at every field boundary, as (name, shift, width), narrowest first.

    Two fields that overlap - `imm19` and `Rd` - name bits in common, and a probe that walked the fields themselves would
    set the same bit twice and report a refusal for a field it did not vary. Cutting at the boundaries gives pieces that
    partition the word, so a piece's verdict belongs to that piece alone.
    """
    edges = {0, 32}
    for _name, shift, width in FIELDS:
        edges.add(shift)
        edges.add(shift + width)
    order = sorted(edges)
    out = []
    for lo, hi in zip(order, order[1:]):
        out.append(('b%d_%d' % (hi - 1, lo), lo, hi - lo))
    return out


PIECES = pieces()


def free_of(mask, shift, width):
    """The bits of this piece the mask leaves free, as a piece-relative mask."""
    field = (1 << width) - 1
    return field & ~((mask >> shift) & field)


def patterns(free, width):
    """Every free-bit pattern of this piece. A piece is at most six bits wide, so this is a set and not a sample."""
    if free == 0:
        return []
    out = []
    for v in range(1 << width):
        if v & ~free == 0:
            out.append(v)
    return out


def runs_of(mask, limit=8):
    """The contiguous free runs of a row's mask, as (name, shift, width).

    Why runs and not the field pieces: a field the encoding branches on can be split across two pieces, and a restriction
    that holds only for a combination of them is invisible to a probe that varies one piece at a time. `movi` is the case
    that found it - its cmode is bits 15-12, the field cut splits it at 13, and the arm refuses cmode 12 only when bit 15
    and bits 14-13 are set together, so every piece probed alone came back `all` while the arm refused two of the eight
    words the pair can build (docs/DECISIONS.md entry 940). A run is varied as a unit, so a joint restriction is measured.

    A run wider than `limit` is cut into `limit`-wide pieces, narrowest last, because a run of twenty bits is a million
    words and the probe is a program call per word. That cut is a limit of this instrument and not a claim about the arm.
    """
    out = []
    b = 0
    while b < 32:
        if (mask >> b) & 1:
            b += 1
            continue
        start = b
        while b < 32 and not ((mask >> b) & 1):
            b += 1
        lo = start
        while lo < b:
            hi = min(lo + limit, b)
            out.append(('b%d_%d' % (hi - 1, lo), lo, hi - lo))
            lo = hi
    return out


def probe_plan(rows):
    words, index = [], []
    for name, mask, value, _fields in rows:
        for field, shift, width in runs_of(mask):
            free = free_of(mask, shift, width)
            if free == 0:
                continue
            for v in patterns(free, width):
                word = (value & mask) | (v << shift)
                words.append(word)
                index.append((name, field, shift, width, free, v))
    return words, index


def run_probe(words):
    path = os.path.join(ROOT, 'target', 'accept-probe-words.txt')
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w', encoding='utf-8') as handle:
        for w in words:
            handle.write('0x%08x\n' % w)
    env = dict(os.environ)
    env['PATH'] = os.path.expanduser('~/.cargo/bin') + os.pathsep + env.get('PATH', '')
    out = subprocess.run(['cargo', 'run', '-q', '--release', '--example', EXAMPLE, '--', path],
                         cwd=ROOT, capture_output=True, text=True, env=env)
    if out.returncode != 0:
        raise SystemExit('arm64 accept probe: the example exited %d, so no verdict was measured:\n%s'
                         % (out.returncode, (out.stderr or out.stdout)[-2000:]))
    verdicts = []
    for line in out.stdout.splitlines():
        parts = line.split(None, 1)
        if len(parts) != 2 or not parts[0].startswith('0x'):
            continue
        verdicts.append(parts[1].startswith('accept'))
    if len(verdicts) != len(words):
        raise SystemExit('arm64 accept probe: asked about %d word(s) and got %d answer(s), so the table would describe a '
                         'run that did not happen' % (len(words), len(verdicts)))
    return verdicts


def measure():
    rows = rows_of_table(open(BLOCK, encoding='utf-8').read())
    words, index = probe_plan(rows)
    verdicts = run_probe(words)
    accepted = {}
    for (name, field, shift, width, free, v), ok in zip(index, verdicts):
        accepted.setdefault((name, field, shift, width, free), {})[v] = ok
    lines = []
    deciding = 0
    for (name, field, shift, width, free), verdict in accepted.items():
        plan = patterns(free, width)
        if sorted(verdict) != plan:
            raise SystemExit('arm64 accept probe: %s.%s was probed at %d of the %d pattern(s) this probe planned'
                             % (name, field, len(verdict), len(plan)))
        if all(verdict.values()):
            lines.append((name, field, shift, width, free, 'all'))
            continue
        kept = [v for v in sorted(verdict) if verdict[v]]
        if not kept:
            raise SystemExit('arm64 accept probe: %s.%s refuses every free pattern of the piece, so the row admits words '
                             'its arm cannot accept at all and the row is the defect' % (name, field))
        deciding += 1
        lines.append((name, field, shift, width, free, ' '.join(str(v) for v in kept)))
    # The check that makes the table a measurement rather than a sample: every free field of every row is in it.
    seen = {(name, field) for name, field, _, _, _, _ in lines}
    for name, mask, _value, _fields in rows:
        for field, shift, width in runs_of(mask):
            if free_of(mask, shift, width) and (name, field) not in seen:
                raise SystemExit('arm64 accept probe: row %s leaves %s free and the table has no line for it, so a word '
                                 'this row admits on that field would be counted by a rule nothing measured' % (name, field))
    tree = subprocess.run(['python3', 'scripts/entry-tree-recipe.py', 'HEAD'], cwd=ROOT,
                          capture_output=True, text=True).stdout.split()
    if not tree:
        raise SystemExit('arm64 accept probe: the tree recipe printed nothing, so the table would carry no provenance')
    head = ('%s, generated by scripts/arm64-accept-probe.py --write' % BEGIN,
            '# probed at tree %s over %d row(s), %d free field(s), %d probe word(s)' % (tree[0], len(rows), len(lines), len(words)),
            '# one line per row and free field: <row> <field> <shift> <width> <free bits> <accepted patterns|all>; %d '
            'field(s) decide acceptance and the rest are recorded as all' % deciding)
    return head, lines


def render(head, lines):
    out = list(head)
    for name, field, shift, width, free, kept in lines:
        out.append('%s\t%s\t%d\t%d\t0x%x\t%s' % (name, field, shift, width, free, kept))
    return '\n'.join(out) + '\n'


def committed():
    text = open(TABLE, encoding='utf-8').read()
    head = [line for line in text.splitlines() if line.startswith('#')]
    lines = []
    for line in text.splitlines():
        if not line.strip() or line.startswith('#'):
            continue
        m = ROW.match(line)
        if not m:
            raise SystemExit('arm64 accept probe: %s carries a line this reader cannot parse: %r' % (TABLE, line[:120]))
        lines.append((m.group(1), m.group(2), int(m.group(3)), int(m.group(4)), int(m.group(5), 16), m.group(6)))
    return head, lines


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else '--print'
    head, lines = measure()
    if mode == '--print':
        sys.stdout.write(render(head, lines))
        return 0
    if mode == '--write':
        open(TABLE, 'w', encoding='utf-8').write(render(head, lines))
        print('arm64 accept probe: wrote %s: %d line(s) over %d row(s), probed at tree %s'
              % (os.path.relpath(TABLE, ROOT), len(lines), len({n for n, *_ in lines}), head[1].split()[4]))
        return 0
    if mode != '--check':
        raise SystemExit('usage: arm64-accept-probe.py [--print | --write | --check]')
    old_head, old_lines = committed()
    fresh = {(n, f, s, w, fr): kept for n, f, s, w, fr, kept in lines}
    stated = {(n, f, s, w, fr): kept for n, f, s, w, fr, kept in old_lines}
    failures = 0
    for key in sorted(set(fresh) | set(stated)):
        if key not in stated:
            print('arm64 accept probe: FAILED: the arms at this tree leave %s.%s free and the table has no line for it' % key[:2])
            failures += 1
        elif key not in fresh:
            print('arm64 accept probe: FAILED: the table carries %s.%s and no row at this tree leaves that field free' % key[:2])
            failures += 1
        elif fresh[key] != stated[key]:
            print('arm64 accept probe: FAILED: %s.%s accepts %s at this tree and the table says %s'
                  % (key[0], key[1], fresh[key], stated[key]))
            failures += 1
    if failures:
        print('arm64 accept probe: %d difference(s) between the arms and the table, so the coverage row would count words '
              'by a rule the arms do not follow; regenerate the table with --write' % failures)
        return 1
    print('arm64 accept probe: the table describes the arms at this tree: %d line(s), %d deciding field(s), probed at tree %s'
          % (len(lines), sum(1 for *_, kept in lines if kept != 'all'), head[1].split()[4]))
    return 0


if __name__ == '__main__':
    sys.exit(main())
