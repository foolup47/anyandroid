#!/usr/bin/env python3
"""Do the plan's closure sentences and the plan's own prose agree about every stage?

`docs/PLAN-M6.md` stated A5 twice on 2026-12-22: the closure sentences had it closed on 597, and a paragraph in the schedule
section said it was not closed. A second set of closure sentences, written before the entries were read, called A3 and A4
closed when their own entries say they are not. Both are one defect: one document saying two things about one stage, in two
places a reader reaches separately (docs/DECISIONS.md entry 714).

The row reads the closure bullets, takes each stage's state and the entry it rests on, and compares that with the plan's own
prose, in the singular ("A5 is closed") and in the plural ("A1, A2 and A5 are closed", "A3 and A4 are not closed"), and with
the counts the prose states. Five checks, and each one is proved able to fail on its own. The fifth reads the record: a plan that calls a stage open
while an entry says it closes, or closed while no entry says so, is one document contradicting the other, and the first four
checks cannot see it because they compare the plan only with itself - which is how this plan sat stale against 825 and 829
until the fifth check was written (docs/DECISIONS.md entry 829). The four that follow:  the mutation set flips a bullet while
flipping another back so the counts still add up (only the stage comparison can catch that), flips a plural prose statement,
states a count that does not add up, and removes the bullets altogether. Every mutation is run twice - once with all four
checks, where it must be refused, and once with the check that owns it disabled, where it must not be - so a check that has
stopped working cannot hide behind another one.
"""
import re
import sys

PLAN = "docs/PLAN-M6.md"
RECORD = "docs/DECISIONS.md"
WORDS = {"one": 1, "two": 2, "three": 3, "four": 4, "five": 5}
ALL = ("vacuity", "entries", "stages", "counts", "record")

BULLET_CLOSED = re.compile(r"^- \*\*A(\d) is closed\*\* on entry (\d+)", re.M)
BULLET_OPEN = re.compile(r"^- \*\*A(\d) is not closed\.\*\*", re.M)
# "A1, A2 and A5 are closed" / "A3 and A4 are not closed" / "A5 is closed"
PROSE_STATE = re.compile(r"\b((?:A\d+(?:(?:,| and)\s*)?)+?)\s+(is|are)\s+(not\s+)?closed\b")
COUNT_CLOSED = re.compile(r"\b(one|two|three|four|five) of the five have closure evidence\b")
COUNT_OPEN = re.compile(r"\b(one|two|three|four|five) do not\b")
MET = re.compile(r"\bmet for (one|two|three|four|five) of the five\b")
# The record's own closure sentences: "A1 is closed", "A4 closes on 418's scope", "and that closes A2".
RECORD_CLOSED = re.compile(r"\bA(\d) (?:is closed|closes)\b|\bcloses A(\d)\b")

failures = []


def fail(msg):
    print(f"plan closure: FAILED: {msg}")
    failures.append(msg)


def states(plan_text):
    closed = {int(m.group(1)): int(m.group(2)) for m in BULLET_CLOSED.finditer(plan_text)}
    opened = {int(m.group(1)) for m in BULLET_OPEN.finditer(plan_text)}
    return closed, opened


def closed_in_record(record_text):
    """The stages an entry in the record says it closes, whatever the plan says about them."""
    found = set()
    for m in RECORD_CLOSED.finditer(record_text):
        found.add(int(m.group(1) or m.group(2)))
    return found


def prose(plan_text):
    return "\n".join(line for line in plan_text.splitlines() if not line.startswith("- **A"))


def check(plan_text, record_text, label, enabled=ALL):
    closed, opened = states(plan_text)
    if "vacuity" in enabled and not closed and not opened:
        fail(f"{label}: the plan has no closure bullet, so this row would be judging nothing")
        return
    overlap = closed.keys() & opened
    if overlap:
        fail(f"{label}: {sorted(overlap)} are called both closed and not closed in the closure bullets")
    if "entries" in enabled:
        for stage, entry in sorted(closed.items()):
            if not re.search(rf"^## {entry}\.", record_text, re.M):
                fail(f"{label}: A{stage}'s closure names entry {entry}, which {RECORD} does not define")

    body = prose(plan_text)
    if "stages" in enabled:
        for m in PROSE_STATE.finditer(body):
            said_closed = m.group(3) is None
            for stage in (int(n) for n in re.findall(r"A(\d)", m.group(1))):
                if said_closed and stage in opened:
                    fail(f"{label}: the closure bullets say A{stage} is not closed and the prose says it is: {m.group(0)!r}")
                if not said_closed and stage in closed:
                    fail(f"{label}: the closure bullets close A{stage} on entry {closed[stage]} and the prose says it is not: {m.group(0)!r}")
    if "record" in enabled:
        # The blind spot this check exists for: the four checks above compare the plan with itself, so a plan whose every
        # statement agrees with every other statement passes while the whole plan is stale against the record. An entry
        # closing a stage the plan calls open, or a plan closing a stage no entry closes, is one document contradicting the
        # other (docs/DECISIONS.md entry 829).
        in_record = closed_in_record(record_text)
        for stage in sorted(closed):
            if stage not in in_record:
                fail(f"{label}: the plan closes A{stage} on entry {closed[stage]} and no entry in the record says it closes")
        for stage in sorted(opened):
            if stage in in_record:
                fail(f"{label}: the plan calls A{stage} not closed and an entry in the record says it closes")
    if "counts" in enabled:
        for m in COUNT_CLOSED.finditer(body):
            if WORDS[m.group(1)] != len(closed):
                fail(f"{label}: the prose says {m.group(1)} of the five have closure evidence and the bullets close {len(closed)}")
        for m in COUNT_OPEN.finditer(body):
            if WORDS[m.group(1)] != len(opened):
                fail(f"{label}: the prose says {m.group(1)} do not have closure evidence and the bullets leave {len(opened)} open")
        for m in MET.finditer(body):
            if WORDS[m.group(1)] != len(closed):
                fail(f"{label}: the prose says the date was met for {m.group(1)} of the five and the bullets close {len(closed)}")


def strip_bullets_and_counts(text):
    kept = [line for line in text.splitlines() if not line.startswith("- **A")]
    kept = [line for line in kept if "closure evidence" not in line and "of the five" not in line]
    return "\n".join(kept)


def flip_one_each_way(text):
    """A4's bullet to open and the count moved to match: the counts still add up, so only the stage comparison can refuse it."""
    text = text.replace("- **A4 is closed** on entry 825", "- **A4 is not closed.** Was closed on entry 825", 1)
    return text.replace("five of the five have closure evidence", "four of the five have closure evidence", 1)


def main():
    plan = open(PLAN, encoding="utf-8").read()
    record = open(RECORD, encoding="utf-8").read()
    closed, opened = states(plan)
    check(plan, record, "the plan")
    if not failures:
        print(
            "plan closure: the closure bullets close "
            + (", ".join(f"A{s} on entry {e}" for s, e in sorted(closed.items())) or "nothing")
            + " and leave "
            + (", ".join(f"A{s}" for s in sorted(opened)) or "nothing")
            + " open, and the plan's prose agrees with both, in the singular and in the plural, and in its counts"
        )

    mutations = [
        ("a bullet flipped each way so the counts still add up", flip_one_each_way, "stages"),
        ("a plural prose statement flipped", lambda t: t.replace("A3 and A4 are closed", "A3 and A4 are not closed", 1), "stages"),
        ("a count in the prose that does not add up", lambda t: t.replace("five of the five have closure evidence", "three of the five have closure evidence", 1), "counts"),
        ("no closure bullet at all", strip_bullets_and_counts, "vacuity"),
    ]
    # The mutations are about the plan's internal consistency, so the record check is off for all of them: a stale plan
    # refused by the record check would look like the mutation's own check working.
    for description, mutate, owner in mutations:
        mutated = mutate(plan)
        before = len(failures)
        check(mutated, record, "a mutated plan", enabled=tuple(c for c in ALL if c != "record"))
        refused = len(failures) > before
        del failures[before:]
        if not refused:
            fail(f"a plan with {description} was accepted")
        else:
            print(f"plan closure: a plan with {description} is refused")
        before = len(failures)
        check(mutated, record, "a mutated plan", enabled=tuple(c for c in ALL if c not in (owner, "record")))
        refused_without = len(failures) > before
        del failures[before:]
        if refused_without:
            fail(
                f"a plan with {description} was still refused with the {owner} check disabled, so that mutation does not "
                "prove the check it is meant to prove"
            )
        else:
            print(f"plan closure: the same plan is accepted with the {owner} check disabled, so that check is what refuses it")

    if failures:
        print(f"plan closure: {len(failures)} failure(s)")
        return 1
    print("plan closure: each of the four checks refuses the mutation it owns and none of them can hide behind another")
    return 0


if __name__ == "__main__":
    sys.exit(main())
