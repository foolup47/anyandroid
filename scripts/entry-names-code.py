"""Every code path the newest entry names must exist at HEAD (docs/DECISIONS.md entry 755).

Two questions, both mechanical: does each backticked `crates/...` or `scripts/...` path in the newest entry exist in the
commit, and is each `scripts/row-*.sh` it names a file. A row that finds nothing to check is red rather than green, because a
scan that matches nothing passes for the wrong reason - the defect this tree keeps meeting.
"""

import re
import subprocess
import sys

DOC = 'docs/DECISIONS.md'
# A backticked span that is a path claim: one of the two trees, no spaces, no shell metacharacters, no glob.
# No `^` anchor: an entry is prose, so the backticks sit inside a sentence and an anchored pattern matches nothing -
# which is how the first version of this row reported zero crates/scripts claims on an entry that named several.
CLAIM = re.compile(r'`((?:crates|scripts)/[^\s`*$<>|()]+)`')
ROW_NAME = re.compile(r'`?(scripts/row-[A-Za-z0-9_.-]+\.sh)`?')


def newest_entry(text):
    starts = [m.start() for m in re.finditer(r'^## \d+\.', text, re.M)]
    if not starts:
        raise SystemExit('entry-names-code: the document carries no entries')
    return text[starts[-1]:]


def at_head(path):
    out = subprocess.run(['git', 'cat-file', '-e', 'HEAD:' + path], capture_output=True, text=True)
    return out.returncode == 0


def main():
    entry = newest_entry(open(DOC, encoding='utf-8').read())
    claims = sorted(set(m.group(1) for m in CLAIM.finditer(entry)))
    rows = sorted(set(ROW_NAME.findall(entry)))
    # Trailing punctuation is stripped by the pattern; a claim ending in `/` is a directory and is asked as one.
    failures = 0
    checked = 0
    for path in claims:
        kind = 'tree' if path.endswith('/') else 'blob'
        target = 'HEAD:' + path.rstrip('/')
        out = subprocess.run(['git', 'cat-file', '-t', target], capture_output=True, text=True)
        ok = out.returncode == 0 and (out.stdout.strip() == kind or (kind == 'tree' and out.stdout.strip() == 'tree'))
        checked += 1
        if not ok:
            print('entry-names-code: FAILED: the newest entry names `%s` and HEAD does not contain it' % path)
            failures += 1
    for path in rows:
        checked += 1
        if not at_head(path):
            print('entry-names-code: FAILED: the newest entry names the row `%s` and HEAD has no such file' % path)
            failures += 1
    if checked == 0:
        print('entry-names-code: FAILED: the newest entry names no crates/ or scripts/ path at all, so this row checked '
              'nothing and a scan that finds nothing is not a pass')
        return 1
    if failures:
        print('entry-names-code: %d of %d named path(s) are not in HEAD' % (failures, checked))
        return 1
    print('entry-names-code: the newest entry names %d code path(s) and every one of them is in HEAD (%d crates/scripts '
          'path(s), %d row script(s))' % (checked, len(claims), len(rows)))
    return 0


if __name__ == '__main__':
    sys.exit(main())
