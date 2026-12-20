#!/usr/bin/env python3
"""Check every sentence that names how many JNI entries this environment answers.

The defect this exists for: the table grew from six answered entries to nine, the assertion and the count moved, and
three sentences still said six - the module doc, a test's name, and a row's comment. A comment that says six while a
test asserts nine reads green and misinforms the next reader (docs/DECISIONS.md entry 370).

So the number is counted from the code and every sentence that names it has to agree. The sentences are found by
pattern in the files this environment's count lives in: `N of them answer`, `answers N`, and `answers_N_entries` in a
test name. A sentence with no number is not checked, and a file with no such sentence is not checked either - this
catches disagreement, not silence.
"""
import re
import sys

ENV = "crates/native/src/jnienv.rs"
FILES = [
    ENV,
    "crates/native/src/shim/jni.rs",
    "crates/native/tests/jni_refusal.rs",
    "crates/native/tests/jni_frames.rs",
    "crates/native/tests/jni_exceptions.rs",
    "crates/native/tests/jni_pending.rs",
    "scripts/row-jni-table.sh",
    "scripts/row-jni-frames.sh",
    "scripts/row-jni-exceptions.sh",
    "scripts/row-jni-pending.sh",
]

WORDS = {
    "one": 1, "two": 2, "three": 3, "four": 4, "five": 5, "six": 6, "seven": 7, "eight": 8, "nine": 9,
    "ten": 10, "eleven": 11, "twelve": 12, "thirteen": 13, "fourteen": 14, "fifteen": 15, "sixteen": 16,
    "seventeen": 17, "eighteen": 18, "nineteen": 19, "twenty": 20,
}

# `t[4] = get_version as ...` is an entry this environment answers; everything else in the table is a generated refusal.
ANSWER = re.compile(r"^\s*t\[(\d+)\] = \w+ as \*const", re.M)

PATTERNS = [
    re.compile(r"([\w-]+) of them answer"),
    re.compile(r"answers (\w+) entries"),
    re.compile(r"answers_(\w+)_entries"),
    re.compile(r"the (\w+) entries this environment answers"),
]


def number(word):
    """A number written as digits, as one word, or hyphenated as English writes twenty-one.

    The hyphen is why this is not a dictionary lookup: `twenty-one of them answer` matched as `one of them answer` and the
    checker reported a disagreement with itself (docs/DECISIONS.md entry 391).
    """
    if word.isdigit():
        return int(word)
    if "-" in word:
        parts = [number(part) for part in word.split("-")]
        return None if any(part is None for part in parts) else sum(parts)
    return WORDS.get(word.lower())


def main():
    # Distinct indices, not assignments: one entry can be assigned under two cfg blocks, and that is still one entry.
    answered = len(set(ANSWER.findall(open(ENV, encoding="utf-8").read())))
    problems = []
    for path in FILES:
        try:
            text = open(path, encoding="utf-8").read()
        except OSError:
            continue
        for pattern in PATTERNS:
            for found in pattern.finditer(text):
                word = found.group(1)
                value = number(word)
                if value is None:
                    problems.append("%s: %r names a number this checker cannot read" % (path, found.group(0)))
                elif value != answered:
                    problems.append(
                        "%s: %r says %d and the table answers %d" % (path, found.group(0), value, answered)
                    )
    if problems:
        for p in problems:
            print("jni-answered: %s" % p)
        print("jni-answered: %d sentence(s) disagree with the %d entries the table answers" % (len(problems), answered))
        return 1
    print("jni-answered: the table answers %d entries and every sentence that names the number says %d" % (answered, answered))
    return 0


if __name__ == "__main__":
    sys.exit(main())
