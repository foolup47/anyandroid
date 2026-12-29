#!/usr/bin/env python3
"""Does the newest entry's file total agree with the files its own sentence lists, and with the diff?

`row-entry-numstat` checks that every file in the diff is stated. Nothing checked that the total agrees with the list, and a
reader trusts the total: entry 875 said "That is all 6 file(s) the cut touches" and then listed five, and it was the second
time in this chain a total disagreed with its own list (docs/DECISIONS.md entry 875). Two numbers that describe one thing
have to be compared, or one of them is decoration.

What this reads: the newest entry's `**N. The diff, as files and line counts.**` paragraph - the `That is all N file(s)`
sentence, the backticked paths before it, and the diff against the commit that paragraph names.
"""
import re
import subprocess
import sys

DOC = 'docs/DECISIONS.md'
TOTAL = re.compile(r'That is all (\d+) file\(s\)')
PATH = re.compile(r'`([^`]*)` (\d+) added, (\d+) deleted')
BASE = re.compile(r'the diff is taken against ([0-9a-f]{40})', re.I)


def newest(text):
    starts = [m.start() for m in re.finditer(r'^## \d+\. ', text, re.M)]
    if not starts:
        raise SystemExit('entry diff total: the document carries no entries')
    end = text.find('\n## ', starts[-1] + 1)
    return text[starts[-1]:(len(text) if end == -1 else end)]


def main():
    text = open(DOC, encoding='utf-8').read()
    entry = newest(text)
    line = None
    for candidate in entry.split('\n'):
        if candidate.startswith('**') and 'The diff, as files and line counts' in candidate:
            line = candidate
    if line is None:
        print('entry diff total: FAILED: the newest entry carries no diff section')
        return 1
    total = TOTAL.search(line)
    if not total:
        print('entry diff total: FAILED: the diff section states no "That is all N file(s)" total, so a reader has no number to trust')
        return 1
    total = int(total.group(1))
    stated = PATH.findall(line)
    if not stated:
        print('entry diff total: FAILED: the diff section lists no file, so there is nothing to compare the total with')
        return 1
    failures = 0
    if total != len(stated):
        print('entry diff total: FAILED: the section says %d file(s) and lists %d: %s'
              % (total, len(stated), ', '.join(name for name, _, _ in stated)))
        failures += 1
    base = BASE.search(line)
    if not base:
        print('entry diff total: FAILED: the section names no base commit, so the diff cannot be counted')
        return 1
    out = subprocess.run(['git', 'diff', '--numstat', base.group(1)], capture_output=True, text=True)
    if out.returncode != 0:
        print('entry diff total: FAILED: the diff against %s could not be read: %s' % (base.group(1), out.stderr.strip()))
        return 1
    counted = [row.split('\t') for row in out.stdout.splitlines() if row.strip()]
    if len(counted) != total:
        print('entry diff total: FAILED: the diff against %s touches %d file(s) and the section says %d'
              % (base.group(1), len(counted), total))
        failures += 1
    if failures:
        return 1
    print('entry diff total: the section says %d file(s), lists %d, and the diff against %s touches %d'
          % (total, len(stated), base.group(1)[:12], len(counted)))
    return 0


if __name__ == '__main__':
    sys.exit(main())
