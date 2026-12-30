"""Every code path the newest entry names must exist at HEAD (docs/DECISIONS.md entry 755).

Two questions, both mechanical: does each backticked `crates/...` or `scripts/...` path in the newest entry exist in the
commit, and is each `scripts/row-*.sh` it names a file. A row that finds nothing to check is red rather than green, because a
scan that matches nothing passes for the wrong reason - the defect this tree keeps meeting.
"""

import re
import subprocess
import sys

# The document is an argument so the row can prove both directions on fixtures rather than only on the real record.
DOC = sys.argv[1] if len(sys.argv) > 1 else 'docs/DECISIONS.md'
# A path claim: `crates/` or `scripts/` followed by a path character run, wherever it appears - inside backticks, bare in a
# comment, or in the middle of a longer span such as "python3 scripts/entry-tree-recipe.py HEAD". The first version required
# the span to begin with the path, which hid both the bare ones and the ones inside a longer span, so a row that said it
# checked every path an entry names checked some of them (docs/DECISIONS.md entries 755 and 756). The character class keeps
# a placeholder out, since `*`, `<` and `$` are not path characters and a placeholder carries one of them.
CLAIM = re.compile(r'((?:crates|scripts)/[A-Za-z0-9_./-]+)(.)?')
ROW_NAME = re.compile(r'`?(scripts/row-[A-Za-z0-9_.-]+\.sh)`?')


def newest_entry(text):
    starts = [m.start() for m in re.finditer(r'^## \d+\.', text, re.M)]
    if not starts:
        raise SystemExit('entry-names-code: the document carries no entries')
    return text[starts[-1]:]


def at_head(path):
    out = subprocess.run(['git', 'cat-file', '-e', 'HEAD:' + path], capture_output=True, text=True)
    return out.returncode == 0


DIFF_SECTION = re.compile(r"\*\*\d+\. The diff, as files and line counts\.\*\*.*?(?=\n\n|\Z)", re.S)


def deleted_in_diff(entry, path):
    """True when the entry's own diff section lists this path with a non-zero deletion count.

    A record that deletes a script has to name it twice: once in prose, and once in the diff section with its counts. The row
    refused the second mention as a citation of a file that does not exist, which is the opposite of what the entry is saying
    (docs/DECISIONS.md entry 896). The rule is narrow on purpose: the path must be listed as deleted with a count, so a name
    that is absent and not accounted for still reds, and the row keeps its real purpose - an entry must not cite code that
    never existed.
    """
    section = DIFF_SECTION.search(entry)
    if not section:
        return False
    return re.search(r'`' + re.escape(path) + r'`\s+[0-9]+ added,\s+([0-9]+) deleted', section.group(0)) is not None \
        and int(re.search(r'`' + re.escape(path) + r'`\s+[0-9]+ added,\s+([0-9]+) deleted', section.group(0)).group(1)) > 0


def main():
    entry = newest_entry(open(DOC, encoding='utf-8').read())
    # Trailing punctuation is not part of a path: a claim that ends a sentence carries the full stop with it. And a run that
    # stops at a glob character is not a path: `scripts/row-*.sh` yields `scripts/row-`, whose last segment carries no
    # extension, so it is dropped rather than reported as a missing file.
    # What makes a run a glob or a placeholder rather than a path is the character that stopped it: a star, an angle bracket
    # or a dollar. An earlier version dropped a run whose last segment had no dot, which also dropped a real extensionless
    # file - the rule was about the wrong thing (docs/DECISIONS.md entry 757).
    claims = set()
    for m in CLAIM.finditer(entry):
        path, stopped_by = m.group(1), m.group(2) or ''
        if stopped_by in '*<>$':
            continue
        claims.add(path.rstrip('.,;:)'))
    claims = sorted(claims)
    rows = sorted(set(ROW_NAME.findall(entry)))
    # Trailing punctuation is stripped by the pattern, and the kind of object the path names is not asked: `crates/native` is
    # a real directory and asking it as a blob redded a claim that was true, because the first version treated a trailing
    # slash as the only way to name a tree. A directory named in prose is a claim that the directory exists, which is what
    # this row is about, so it asks whether HEAD carries the path at all (docs/DECISIONS.md entry 757).
    failures = 0
    checked = 0
    deletions = 0
    for path in claims:
        target = 'HEAD:' + path.rstrip('/')
        out = subprocess.run(['git', 'cat-file', '-t', target], capture_output=True, text=True)
        ok = out.returncode == 0 and out.stdout.strip() in ('blob', 'tree')
        checked += 1
        if not ok:
            if deleted_in_diff(entry, path):
                # Named in prose and listed as deleted with a count: the entry is saying it is gone, and the diff section is
                # where that claim is checkable (docs/DECISIONS.md entry 896).
                deletions += 1
                continue
            print('entry-names-code: FAILED: the newest entry names `%s` and HEAD does not contain it, and the entry does not list it as deleted' % path)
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
          'path(s), %d row script(s))%s' % (checked, len(claims), len(rows),
          '' if not deletions else ', and %d of them is listed as deleted with a count in the entry\'s own diff section' % deletions))
    return 0


if __name__ == '__main__':
    sys.exit(main())
