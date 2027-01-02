#!/usr/bin/env python3
"""Ask the arms about the words the accepts table and the masks disagree on, one batch, and answer per word.

Why this exists: the accepts table is measured one free field of a row at a time, so it cannot express a constraint
between two fields. Logical immediates are the family where that shows: `and x1, x8, #0xfffffffffffffffe` is 0x927ff901,
llvm-mc disassembles it, the arm accepts it, the row's mask claims it, and the table refuses it because the probe measured
imms=62 with the row's representative immr, where that imms is not a valid bitmask pattern. A table that refuses valid
words makes every coverage count that replays it pessimistic, and a mask that admits words its arm refuses makes the same
count optimistic; the two classes are different and netting them off would hide both (docs/DECISIONS.md entry 942).

So the disputed set - words some mask claims and the table refuses - is not decided by either reading. It is small: 763
distinct words in a 3,164,528-word object. Those go to `crates/arm64/examples/accept_probe.rs` in one batch, which builds
a one-instruction block from each word and reports the builder's own verdict, and the answer is the arm's.
"""
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXAMPLE = 'accept_probe'
BATCH = os.path.join(ROOT, 'target', 'arm-verdicts-words.txt')


def verdicts(words):
    """{word: True/False} for every word asked, from the arms themselves rather than from the table."""
    words = sorted(set(words))
    if not words:
        return {}
    os.makedirs(os.path.dirname(BATCH), exist_ok=True)
    with open(BATCH, 'w', encoding='utf-8') as handle:
        for w in words:
            handle.write('0x%08x\n' % w)
    env = dict(os.environ)
    out = subprocess.run(['cargo', 'run', '-q', '--release', '--example', EXAMPLE, '--', BATCH],
                         cwd=ROOT, capture_output=True, text=True, env=env)
    if out.returncode != 0:
        raise SystemExit('arm verdicts: the accept probe exited %d, so the disputed words were not measured:\n%s'
                         % (out.returncode, (out.stderr or out.stdout)[-2000:]))
    answer = {}
    for line in out.stdout.splitlines():
        parts = line.split()
        if len(parts) < 2 or not parts[0].startswith('0x'):
            continue
        try:
            word = int(parts[0], 16)
        except ValueError:
            continue
        answer[word] = parts[1] == 'accept'
    missing = [w for w in words if w not in answer]
    if missing:
        raise SystemExit('arm verdicts: the probe answered %d of %d word(s) asked, so %d would be counted by a reading '
                         'nobody measured: %s' % (len(answer), len(words), len(missing),
                                                   ', '.join('0x%08x' % w for w in missing[:8])))
    return answer
