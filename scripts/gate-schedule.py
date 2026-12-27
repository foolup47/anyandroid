#!/usr/bin/env python3
"""The gate's chunk list, derived from measured row times instead of a constant.

Why this exists: three gate runs in a row were lost to the schedule rather than to the tree - a chunk that stopped fitting in
the command limit, then a re-run that overlapped it, then a truncation that removed rows already measured. A fixed list of
chunks is a guess about how long rows take, and the guess was wrong on this host (docs/DECISIONS.md entry 775).

What it does: reads `scripts/gate-row-times.txt` (one `row seconds` line per row measured so far), and prints the chunks that
keep every predicted chunk under the budget. A row whose own time is over the budget is printed alone, in its own chunk, so it
is visible as a finding rather than silently making a chunk impossible. Rows with no measurement yet get `--default` seconds,
and the run says how many of those there are rather than implying the schedule is measured when it is not.

usage:
  gate-schedule.py [--budget 100] [--from 1] [--to 226] [--default 3] [--store PATH] [--print]
  gate-schedule.py --record N SECONDS [--store PATH]
  gate-schedule.py --unmeasured [--from 1] [--to 226] [--store PATH]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bash_interp import bash_interpreter  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
STORE = os.path.join(ROOT, 'target/gate-row-times.txt')
GATE = os.path.join(ROOT, 'scripts/gate.sh')


def row_count():
    """How many rows the gate has, asked of the gate itself: a schedule that hard-codes the count is the same guess as a
    schedule that hard-codes the chunks (docs/DECISIONS.md entry 775)."""
    import re
    import subprocess
    out = subprocess.run([bash_interpreter('gate schedule'), GATE, '--count'], capture_output=True, text=True, cwd=ROOT).stdout
    found = re.search(r'gate: (\d+) rows', out)
    return int(found.group(1)) if found else 0


def read_store(path):
    times = {}
    if not os.path.exists(path):
        return times
    for line in open(path, encoding='utf-8'):
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        parts = line.split()
        if len(parts) != 2:
            continue
        try:
            times[int(parts[0])] = float(parts[1])
        except ValueError:
            continue
    return times


def write_store(path, times):
    header = (
        '# Measured wall time per gate row, in seconds: one `row seconds` line each. Scratch, not tracked: the gate\n'
        '# refuses a worktree that differs from the commit it certifies, so a store inside the tree would make every\n'
        '# chunk after the first fail.\n'
        '# Written by gate-run.sh from what it measured; read by gate-schedule.py to size the chunks.\n'
        '# A chunk\'s time is shared equally across its rows, which converges as the chunks get smaller, and a killed chunk\n'
        '# records the limit as every row in it, an upper bound (docs/DECISIONS.md entry 775).\n'
    )
    with open(path, 'w', encoding='utf-8') as out:
        out.write(header)
        for row in sorted(times):
            out.write('%d %s\n' % (row, _format(times[row])))


def _format(seconds):
    if abs(seconds - round(seconds)) < 1e-9:
        return str(int(round(seconds)))
    return '%.1f' % seconds


def chunks(times, first, last, budget, default):
    """Greedy in order: every chunk stays under the budget, and a row that is over it alone gets a chunk of its own."""
    out = []
    start = None
    total = 0.0
    for row in range(first, last + 1):
        seconds = times.get(row, default)
        if seconds >= budget:
            if start is not None:
                out.append((start, row - 1, total))
                start, total = None, 0.0
            out.append((row, row, seconds))
            continue
        if start is None:
            start, total = row, seconds
        elif total + seconds > budget:
            out.append((start, row - 1, total))
            start, total = row, seconds
        else:
            total += seconds
    if start is not None:
        out.append((start, last, total))
    return out


def main(argv):
    budget, first, last, default, store = 100.0, 1, row_count(), 3.0, STORE
    mode = '--print'
    record = None
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg == '--budget':
            budget = float(argv[i + 1]); i += 2
        elif arg == '--from':
            first = int(argv[i + 1]); i += 2
        elif arg == '--to':
            last = int(argv[i + 1]); i += 2
        elif arg == '--default':
            default = float(argv[i + 1]); i += 2
        elif arg == '--store':
            store = argv[i + 1]; i += 2
        elif arg == '--record':
            record = (int(argv[i + 1]), float(argv[i + 2])); i += 3
        elif arg in ('--print', '--unmeasured'):
            mode = arg; i += 1
        else:
            sys.exit('gate-schedule: unknown argument %r' % arg)
    times = read_store(store)
    if record:
        times[record[0]] = record[1]
        write_store(store, times)
        print('gate-schedule: row %d recorded at %s second(s)' % (record[0], _format(record[1])))
        return 0
    if mode == '--unmeasured':
        missing = [row for row in range(first, last + 1) if row not in times]
        print('gate-schedule: %d row(s) between %d and %d have no measurement, and the schedule uses %s second(s) for each'
              % (len(missing), first, last, _format(default)))
        return 0
    measured = sum(1 for row in range(first, last + 1) if row in times)
    plan = chunks(times, first, last, budget, default)
    for (a, b, predicted) in plan:
        print('%d:%d' % (a, b))
    sys.stderr.write(
        'gate-schedule: %d chunk(s) for rows %d-%d, %d row(s) measured and %d not, every chunk predicted under %s second(s), '
        'the slowest predicted chunk %s second(s)\n'
        % (len(plan), first, last, measured, (last - first + 1) - measured, _format(budget),
           _format(max(p for (_, _, p) in plan) if plan else 0.0)))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
