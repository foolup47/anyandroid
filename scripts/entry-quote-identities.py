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

IDENTITY = re.compile(r'clang version [^"`\n]+')
FIXTURE = re.compile(r'fixtures/arm64/([a-z0-9]+)/')
CLASSES = {
    # One class today: a compiler identity. A span is checked for every identity it quotes, not only the ones a `came from`
    # or `compiler is` phrase introduces, because the most natural way to write one - "the fixture records X" - would
    # otherwise be invisible to this row (entry 614).
    'compiler identity': {},
}


def newest_entry(text):
    starts = [m.start() for m in re.finditer(r'^## \d+\.', text, re.M)]
    if not starts:
        return ""
    return text[starts[-1]:]


def recorded(fixtures):
    """The identity each fixture records, by rung, for every fixture that carries one."""
    known = {}
    for path in pathlib.Path(fixtures).glob('arm64/*/prebuilt/compiler*.txt'):
        rung = path.parent.parent.name
        for line in path.read_text().splitlines():
            line = line.strip()
            if line:
                known.setdefault(rung, set()).add(line)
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

    Three things are asked of a span, and each is the answer to a way an entry has already been wrong. An identity the span
    says the committed bytes came from must be one a fixture records. An identity quoted with neither phrase - "the fixture
    records X" - is a claim about a recorded identity and must be recorded too, which is the widening of entry 614. An
    identity the span names as this host's compiler need not be recorded, but if it is, and the one said to be recorded is
    not, the halves are the reverse experiment and the span is refused unless the sentence calls it one. Where the sentence
    names a fixture directory, that fixture's own record has to be among the identities quoted.
    """
    identities = IDENTITY.findall(span)
    if not identities:
        return None
    if 'experiment' in sentence.lower():
        return 'EXCUSED'
    every = set()
    for ids in known.values():
        every |= ids
    came, host, bare = [], [], []
    for m in IDENTITY.finditer(span):
        before = span[:m.start()]
        if re.search(r'compiler is\s*"?$', before):
            host.append(m.group(0))
        elif re.search(r'came from\s*"?$', before):
            came.append(m.group(0))
        else:
            bare.append(m.group(0))
    for identity in came + bare:
        if identity not in every:
            return 'quotes "%s" as an identity the tree records, and no fixture records it' % identity
    if host and any(h in every for h in host) and not any(c in every for c in came):
        return 'names "%s" as this host\'s compiler, which is an identity the tree records, so the two halves are the reverse experiment' % host[0]
    named = FIXTURE.search(sentence)
    if named:
        rung = named.group(1)
        if rung in known and not (set(identities) & known[rung]):
            return 'names fixtures/arm64/%s, which records %s, and quotes %s instead' % (
                rung, ' and '.join(sorted(known[rung])), ', '.join(identities))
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
            if IDENTITY.findall(span):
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
    print("entry-quote-identities: %d quoted identit(ies) checked against %d fixtures' records, %d excused as experiments, 0 unattributable" % (checked, len(known), excused))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
