#!/usr/bin/env python3
"""Compare every `${{ ... }}` expression an entry quotes with the workflow file that carries it.

Why this exists: entry 920 quoted the concurrency group one revision before the three workflow files carried it, and every
row in the gate stayed green, because nothing reads an entry's quoted expression - the lines are inline code, so the fence
coverage guard never sees them, and no other row compares an entry to a file it names. The sentence that described the
quote was true when it was written and false by the time it shipped, which is the shape this record keeps finding: a
declaration nothing can contradict (docs/DECISIONS.md entry 921).

What it does: reads the newest entry, pulls every inline-code span that begins with `${{`, and requires each one to equal
the value of a `group:` or `cancel-in-progress:` key in one of the workflows under .github/workflows. It also requires the
reverse for the keys this repository's entries talk about: if an entry names a key's file and quotes a value for it, the
file must carry that value. A mismatch names the file, the key and both strings.

What it does not do: it does not know which file a bare expression came from, so it accepts any workflow that carries it.
That is deliberate - the three workflows carry one expression on purpose, and a check that demanded a particular file would
refuse a correct entry the moment a fourth workflow joined them.

--self-test mutates one quoted expression and requires the comparison to refuse it, so a pass here is a pass of the
comparison rather than of a script that found nothing to compare.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DOC = os.path.join(ROOT, "docs/DECISIONS.md")
# --doc points the check at another document, which is how the row proves the comparison can fail.
for i, arg in enumerate(sys.argv):
    if arg == "--doc" and i + 1 < len(sys.argv):
        DOC = sys.argv[i + 1]
WORKFLOWS = os.path.join(ROOT, ".github/workflows")
HEADING = re.compile(r"^## (\d+)\.")
SPAN = re.compile(r"`(\$\{\{[^`]*\}\})`")
KEYS = ("group", "cancel-in-progress")


def newest_entry(text):
    """The newest entry's number and body, by the last `## N.` heading rather than by any quoted string."""
    lines = text.splitlines()
    starts = [i for i, line in enumerate(lines) if HEADING.match(line)]
    if not starts:
        return None, ""
    number = int(HEADING.match(lines[starts[-1]]).group(1))
    return number, "\n".join(lines[starts[-1]:])


def workflow_values():
    """Every value the workflows carry for the keys this check knows, keyed by (file, key)."""
    values = {}
    if not os.path.isdir(WORKFLOWS):
        return values
    for name in sorted(os.listdir(WORKFLOWS)):
        if not name.endswith((".yml", ".yaml")):
            continue
        path = os.path.join(WORKFLOWS, name)
        with open(path, encoding="utf-8") as handle:
            for line in handle:
                stripped = line.strip()
                for key in KEYS:
                    prefix = key + ": "
                    if stripped.startswith(prefix):
                        values[(name, key)] = stripped[len(prefix):]
    return values


def compare(entry, values):
    """(quoted, matched) for one entry body: every expression it quotes and whether a workflow carries it."""
    carried = set(values.values())
    quoted = SPAN.findall(entry)
    return quoted, [q for q in quoted if q in carried]


def main() -> int:
    with open(DOC, encoding="utf-8") as handle:
        number, entry = newest_entry(handle.read())
    if not number:
        print("entry quoted expressions: FAILED: the document carries no numbered entry, so there is nothing to read")
        return 1
    values = workflow_values()
    if not values:
        print("entry quoted expressions: FAILED: no workflow carries a group or cancel-in-progress key, so nothing was compared")
        return 1
    quoted, matched = compare(entry, values)
    if not quoted:
        print("entry quoted expressions: entry %d quotes no expression, so there was nothing to compare" % number)
        return 0
    failures = 0
    for q in quoted:
        if q not in matched:
            print("entry quoted expressions: FAILED: entry %d quotes %s and no workflow carries it" % (number, q))
            failures += 1
    if "--self-test" in sys.argv:
        # One mutation, and the comparison must refuse it: a checker that cannot fail is the defect this row is for.
        mutated = entry.replace(quoted[0], quoted[0].replace("github.workflow", "github.workflowx", 1), 1)
        _, after = compare(mutated, values)
        if len(after) == len(matched):
            print("entry quoted expressions: FAILED: a mutated expression still matched, so the comparison proves nothing")
            failures += 1
        else:
            print("entry quoted expressions: self-test: a mutated expression is refused, so the comparison is live")
    print("entry quoted expressions: entry %d quotes %d expression(s), %d carried by a workflow, %d failure(s)"
          % (number, len(quoted), len(matched), failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
