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
# A binary file has no lines to add or delete, so a section states it as `` `path` binary, `` and it counts as a file with
# no line counts. Counting it as a missing entry made this row and `row-entry-numstat` unable to agree on any cut that
# touches a fixture, and every SIMD family touches one (docs/DECISIONS.md entry 887).
BINARY = re.compile(r'`([^`]*)` binary,')
BASE = re.compile(r'the diff is taken against ([0-9a-f]{40})', re.I)


def listed(line):
    """The files a diff section states, as (path, added, deleted); a binary file carries no counts."""
    stated = [(name, added, deleted) for name, added, deleted in PATH.findall(line)]
    stated += [(name, None, None) for name in BINARY.findall(line)]
    return stated


def self_test():
    """The case that would have failed tonight: one form both rows read, and one form only one of them reads.

    Before entry 887 the total row could only see `` `path` N added, M deleted``, so a section that stated its binary file
    the way `row-entry-numstat` requires it - `` `path` binary, `` - listed one file fewer than the diff touched, and no cut
    that changed a fixture could be certified. The second half is the other direction: the dash form, which the numstat row
    refuses, must not be counted here either, so the two rows fail on the same file rather than one passing and one failing.
    """
    agreed = '`a.bin` binary, `b.rs` 3 added, 4 deleted.'
    if listed(agreed) != [('b.rs', '3', '4'), ('a.bin', None, None)]:
        print('entry diff total: FAILED: the self-test did not read the agreed binary form: %r' % (listed(agreed),))
        return 1
    dashes = '`a.bin` - added, - deleted.'
    if listed(dashes) != []:
        print('entry diff total: FAILED: the self-test counted a dash form it must not read: %r' % (listed(dashes),))
        return 1
    return 0


def newest(text):
    starts = [m.start() for m in re.finditer(r'^## \d+\. ', text, re.M)]
    if not starts:
        raise SystemExit('entry diff total: the document carries no entries')
    end = text.find('\n## ', starts[-1] + 1)
    return text[starts[-1]:(len(text) if end == -1 else end)]


def main():
    if self_test() != 0:
        return 1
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
    stated = [(name, added, deleted) for name, added, deleted in PATH.findall(line)]
    stated += [(name, None, None) for name in BINARY.findall(line)]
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
