#!/usr/bin/env python3
"""Check that every compiler identity an entry quotes is one the tree records, or is marked as an experiment.

Why this exists: three bundles in a row (608, 610, 611) carried a sentence about a line the builder had produced itself,
written down as the line it expected rather than the line that was printed. The sharpest was a quoted `NOT RUN` line whose
"came from" identity was not any fixture's recorded compiler, with its explanation inverted. A reader cannot tell such a
line from a log line, and the log that produced it is not in the tree, so "does this quoted line appear in a recorded log"
has no mechanical answer here. What does have one is the class that actually failed: an identity.

Structure, so the next class is a case rather than a rewrite: `attributable` decides one quote against one class of claim,
and `CLASSES` says how to read each class out of a span. Adding "quoted file sizes", "quoted row names" or any other shape
is an entry in that table plus its check, not a new program.

usage: entry-quote-identities.py <decisions> <fixtures-root>
"""
import pathlib
import re
import sys

CLASSES = {
    'compiler identity': {
        'recorded': re.compile(r'came from "(clang version [^"]*)"'),
        'host': re.compile(r'compiler is "(clang version [^"]*)"'),
    },
}


def newest_entry(text):
    starts = [m.start() for m in re.finditer(r'^## \d+\.', text, re.M)]
    if not starts:
        return ""
    return text[starts[-1]:]


def recorded(fixtures):
    """The identities the tree records, one per fixture that carries one."""
    known = set()
    for path in pathlib.Path(fixtures).glob('arm64/*/prebuilt/compiler*.txt'):
        for line in path.read_text().splitlines():
            line = line.strip()
            if line:
                known.add(line)
    return known


def spans(entry):
    """Backtick spans, with the sentence each one sits in.

    The sentence rather than the paragraph: the first version excused every quote in a paragraph that mentioned an
    experiment anywhere, which excused the line the paragraph was there to attribute as well (entry 613).
    """
    for m in re.finditer(r'`([^`\n]+)`', entry):
        para_start = entry.rfind('\n\n', 0, m.start())
        para_end = entry.find('\n\n', m.end())
        para = entry[para_start if para_start >= 0 else 0:para_end if para_end >= 0 else len(entry)]
        at = m.start() - (para_start if para_start >= 0 else 0)
        before = para[:at]
        after = para[at + len(m.group(0)):]
        cut = max(before.rfind('. '), before.rfind('; '))
        sentence = (before[cut + 2:] if cut >= 0 else before) + m.group(0) + after.split('. ')[0]
        yield m.group(1), sentence


def attributable(span, sentence, known, cls='compiler identity'):
    """None where the quote is attributable, or the reason it is not.

    A quote is attributable when the identity it names as recorded is one the tree records. It is excused when the
    sentence carrying it says it is an experiment, and the caller counts excused quotes separately so an entry cannot
    excuse its way to a green without the count showing it.
    """
    rules = CLASSES[cls]
    came = rules['recorded'].search(span)
    host = rules['host'].search(span) if 'host' in rules else None
    if not came and not host:
        return None
    if 'experiment' in sentence.lower():
        return 'EXCUSED'
    from_id = came.group(1) if came else None
    host_id = host.group(1) if host else None
    if from_id and from_id not in known:
        return 'quotes "%s" as the identity the committed bytes came from, and no fixture records it' % from_id
    if host_id and host_id in known and (from_id is None or from_id not in known):
        return 'names "%s" as this host\'s compiler, which is an identity the tree records, so the two halves are the reverse experiment' % host_id
    return None


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    entry = newest_entry(pathlib.Path(argv[1]).read_text())
    known = recorded(argv[2])
    if not entry:
        print("entry-quote-identities: no entry in %s, so nothing was checked" % argv[1], file=sys.stderr)
        return 1
    checked = excused = 0
    problems = []
    for span, sentence in spans(entry):
        verdict = attributable(span, sentence, known)
        if verdict is None:
            if CLASSES['compiler identity']['recorded'].search(span) or CLASSES['compiler identity']['host'].search(span):
                checked += 1
            continue
        checked += 1
        if verdict == 'EXCUSED':
            excused += 1
        else:
            problems.append((span, verdict))
    for span, why in problems:
        print("entry-quote-identities: %s" % why)
        print("entry-quote-identities:   the quoted line is: %s" % span)
    if problems:
        print("entry-quote-identities: %d quoted identit(ies) checked, %d excused as experiments, %d unattributable" % (checked, excused, len(problems)))
        return 1
    if checked == 0:
        print("entry-quote-identities: the newest entry quotes no compiler identity, so there was nothing to attribute")
        return 0
    print("entry-quote-identities: %d quoted identit(ies) checked against %d recorded, %d excused as experiments, 0 unattributable" % (checked, len(known), excused))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
