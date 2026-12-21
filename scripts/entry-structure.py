#!/usr/bin/env python3
"""Structural checks on a decision entry, so a defect of shape is refused by a row rather than found by a reader.

Four of these were real failures on the evening this was written: a section that skipped a number, a paragraph that
landed in the wrong entry (a stray section 6, three hundred entries from the one being written), a title that went on
asserting a framing the body had retracted, and a closing paragraph that said a figure was unmeasured while the entry
printed it.

What is compared, and why it is not "the newest few entries": the stray paragraph landed in an entry numbered in the
hundreds, so a check narrowed to the newest entries would have been green on the defect it exists for. The paragraph
comparison therefore runs the newest entry against every other entry, and the legitimate repeats - quoted blocks, indented
log lines, anything that is a copy of a row's output - are excluded by what they look like rather than by how far the
check reaches.

    scripts/entry-structure.py docs/DECISIONS.md

Exit 0 when every check passes, 1 with one line per failure.
"""
import re
import sys

HEADING = re.compile(r"^## (\d+)\. (.*)$", re.M)
SECTION = re.compile(r"^\*\*(\d+)\. ", re.M)
CLOSER = re.compile(r"^\*\*What this entry does not establish\.\*\*", re.M)
STOPWORDS = set(
    """the a an and or of to in on for from with without into over under its it is are was were be been being that this
    these those as at by not no than then so such which who whom what when where why how more most less least same other
    each every any all some none one two three four five six seven eight nine ten entry entries row rows""".split()
)


def entries(text):
    marks = list(HEADING.finditer(text))
    out = []
    for i, m in enumerate(marks):
        end = marks[i + 1].start() if i + 1 < len(marks) else len(text)
        out.append({"number": int(m.group(1)), "title": m.group(2), "body": text[m.end():end]})
    return out


def is_quote(block):
    """A block that is a copy of something a row printed, rather than prose the entry wrote."""
    stripped = block.strip()
    if not stripped:
        return True
    # The closing block is written by scripts/entry-append.py into every entry, so it is a template rather than prose a
    # reader would mistake for a second copy of the entry they are reading.
    if stripped.startswith("Executable tree:") or stripped.startswith("Cold gate:"):
        return True
    if stripped.startswith("```") or "```" in stripped:
        return True
    if block.startswith("    ") or block.startswith("\t"):
        return True
    if stripped.startswith("|") or stripped.startswith(">"):
        return True
    return False


def paragraphs(body):
    return [b for b in re.split(r"\n\s*\n", body) if not is_quote(b)]


def normalise(block):
    return re.sub(r"\s+", " ", block).strip()


def check_numbering(entry):
    numbers = [int(n) for n in SECTION.findall(entry["body"])]
    if not numbers:
        return []
    failures = []
    seen = {}
    for n in numbers:
        seen[n] = seen.get(n, 0) + 1
    twice = sorted(n for n, c in seen.items() if c > 1)
    if twice:
        failures.append("entry %d numbers a section twice: %s" % (entry["number"], ", ".join(map(str, twice))))
    expected = 1
    for n in numbers:
        if n > expected and expected not in seen:
            failures.append("entry %d skips from section %d to %d" % (entry["number"], expected - 1, n))
            break
        expected = max(expected, n + 1)
    return failures


def check_title_supported(entry):
    """Every content word of the title has to appear in the body, so a title cannot outlive the framing it names."""
    words = [w for w in re.findall(r"[A-Za-z][A-Za-z'-]+", entry["title"]) if len(w) > 3 and w.lower() not in STOPWORDS]
    body = entry["body"].lower()
    # A stem rather than a whole word: a title may say "exclusions" where the body says "excluded", and the check is
    # about the claim surviving the edit, not about the same inflection being used twice.
    def present(word):
        w = word.lower()
        if w in body:
            return True
        # A shared prefix of five or more characters counts as the same claim in another inflection: "exclusions" in
        # the title and "excluded" in the body are one word for this check.
        return any(w[:n] in body for n in range(min(6, len(w)), 4, -1))

    missing = [w for w in words if not present(w)]
    if missing:
        return ["entry %d has a title word the body never uses: %s" % (entry["number"], ", ".join(missing))]
    return []


def check_closer_against_figures(entry):
    m = CLOSER.search(entry["body"])
    if not m:
        return []
    closer = entry["body"][m.end():]
    closer = closer.split("\n\n**", 1)[0]
    denies = re.search(r"\b(unmeasured|not measured|not recorded|nowhere in this file)\b", closer)
    if not denies:
        return []
    # Any figure of three digits or more, with or without separators: the check is about an entry that prints a number and
    # then says the number is not measured, and a narrow pattern let a closer through on an entry whose figures are
    # nanoseconds rather than instruction rates (docs/DECISIONS.md entry 619).
    printed = re.search(r"\b\d[\d,]{2,}\b", entry["body"])
    if printed:
        return [
            "entry %d closes by calling a figure %s while the entry prints %s"
            % (entry["number"], denies.group(1), printed.group(0))
        ]
    return []


def check_stray_paragraph(entry, others):
    failures = []
    # The generated figures block is machine-written and checked by scripts/row-entry-figures.sh against the log, so two
    # entries whose figures did not move carry the same block. That is the block working, not a paragraph copied by hand,
    # and it is the only paragraph in an entry whose provenance is not the author's (docs/DECISIONS.md entry 681).
    def without_figures(text):
        start = text.find('<!-- entry-figures:')
        if start < 0:
            return text
        end = text.find('<!-- /entry-figures -->', start)
        return text[:start] + text[end + len('<!-- /entry-figures -->'):] if end >= 0 else text[:start]

    mine = [normalise(p) for p in paragraphs(without_figures(entry["body"]))]
    mine = [p for p in mine if len(p) >= 120]
    index = {}
    for other in others:
        for candidate in [normalise(p) for p in paragraphs(without_figures(other["body"]))]:
            index.setdefault(candidate, other["number"])
    for block in mine:
        if block in index:
            failures.append(
                "entry %d repeats a paragraph that is also in entry %d, which is not a quote: %s..."
                % (entry["number"], index[block], block[:60])
            )
    return failures


def main() -> int:
    path = sys.argv[1] if len(sys.argv) > 1 else "docs/DECISIONS.md"
    text = open(path, encoding="utf-8").read()
    found = entries(text)
    if not found:
        print("entry structure: no entries in %s, so nothing is checked" % path)
        return 1
    newest = found[-1]
    others = found[:-1]
    failures = []
    failures += check_numbering(newest)
    failures += check_title_supported(newest)
    failures += check_closer_against_figures(newest)
    failures += check_stray_paragraph(newest, others)
    for f in failures:
        print("entry structure: FAILED: %s" % f)
    print(
        "entry structure: entry %d checked for numbering, a supported title, a closer that agrees with its figures and "
        "a paragraph that also sits in one of the %d earlier entries; %d failure(s)"
        % (newest["number"], len(others), len(failures))
    )
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
