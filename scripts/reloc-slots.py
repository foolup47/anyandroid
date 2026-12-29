#!/usr/bin/env python3
"""Read a loader's relocation trace and print the two things that matter: values that land in code, and one destination.

Why this exists: the four Windows reds write to a guest module's `.text`, and the question is whether our resolver put that
address in a relocation slot. The loader already prints every relocation it writes under `ANYANDROID_TRACE_RELOC`, with the
symbol name and the value; what was missing was a reader that says which of those values land in an executable segment and
whether any slot holds the destination the fault record names. The loader is not changed for this: a filter inside the write
path would be a change to the thing being measured, and the reader is the shape that has found things in this tree
(docs/DECISIONS.md entry 850).

usage: reloc-slots.py <trace> [--destination 0xADDR] [--exec-start 0xADDR --exec-end 0xADDR]...
Prints, in this order: the number of relocations read; every relocation whose written value is inside an executable range,
with its symbol; every relocation whose written value equals the destination; and the counts of each.
"""
import re
import sys

# `loader reloc: #12 R_X86_64_GLOB_DAT sym _ZTVN10__cxxabiv117__class_type_infoE writes 0x2291444be00 at 0x2291444c000 = base + 0x1000`
LINE = re.compile(
    r"loader reloc: #(?P<index>\d+) (?P<kind>\S+) sym (?P<symbol>\S+) writes (?P<value>0x[0-9a-fA-F]+) at (?P<address>0x[0-9a-fA-F]+) = base \+ (?P<offset>0x[0-9a-fA-F]+)"
)


def parse(path):
    with open(path, "r", encoding="utf-8", errors="replace") as handle:
        for line in handle:
            match = LINE.search(line)
            if match:
                yield (
                    int(match.group("index")),
                    match.group("kind"),
                    match.group("symbol"),
                    int(match.group("value"), 16),
                    int(match.group("address"), 16),
                )


def main(argv):
    if len(argv) >= 2 and argv[1] == "--self-test":
        return self_test()
    if len(argv) < 2:
        print("usage: reloc-slots.py <trace> [--destination 0xADDR] [--exec-start 0xADDR --exec-end 0xADDR]...", file=sys.stderr)
        return 2
    path = argv[1]
    destination = None
    ranges = []
    index = 2
    while index < len(argv):
        if argv[index] == "--destination":
            destination = int(argv[index + 1], 0)
            index += 2
        elif argv[index] == "--exec-start":
            start = int(argv[index + 1], 0)
            end = int(argv[index + 3], 0)
            ranges.append((start, end))
            index += 4
        else:
            print("reloc-slots: unexpected argument %s" % argv[index], file=sys.stderr)
            return 2
    if not ranges:
        # A range nobody gave is a range this reader cannot check, and answering "no value landed in code" without one would
        # be the false absence this tree keeps removing.
        print("reloc-slots: no executable range was given, so no value can be called code or not code", file=sys.stderr)
        return 2
    total = 0
    in_code = []
    matches = []
    for reloc_index, kind, symbol, value, address in parse(path):
        total += 1
        if any(start <= value < end for start, end in ranges):
            in_code.append((reloc_index, kind, symbol, value, address))
        if destination is not None and value == destination:
            matches.append((reloc_index, kind, symbol, value, address))
    print("reloc-slots: %d relocation(s) read from %s" % (total, path))
    for reloc_index, kind, symbol, value, address in in_code:
        print(
            "reloc-slots: #%d %s %s wrote 0x%x into 0x%x, which is inside an executable range"
            % (reloc_index, kind, symbol, value, address)
        )
    if destination is not None:
        for reloc_index, kind, symbol, value, address in matches:
            print(
                "reloc-slots: #%d %s %s wrote the destination 0x%x into 0x%x, so this slot is the address the fault used"
                % (reloc_index, kind, symbol, value, address)
            )
        if not matches:
            print("reloc-slots: no relocation wrote the destination 0x%x" % destination)
    print(
        "reloc-slots: %d of %d wrote a value inside an executable range, and %d wrote the destination"
        % (len(in_code), total, len(matches))
    )
    return 0


TRACE = """loader reloc: #1 R_X86_64_GLOB_DAT sym _ZTVN10__cxxabiv117__class_type_infoE writes 0x7ff6c0000100 at 0x7ff6d0000100 = base + 0x100
loader reloc: #2 R_X86_64_GLOB_DAT sym pthread_mutex_lock writes 0x2291444be00 at 0x2291444c100 = base + 0x200
loader reloc: #3 R_X86_64_JUMP_SLOT sym malloc writes 0x7ff6c0000200 at 0x7ff6d0000200 = base + 0x300
loader reloc: not a relocation line at all
"""


def self_test():
    """Two classes, each with one hit, and a line that is not a relocation: the reader has to find both and count both."""
    import tempfile

    failures = 0
    with tempfile.TemporaryDirectory() as directory:
        trace = directory + "/trace.txt"
        with open(trace, "w", encoding="utf-8") as out:
            out.write(TRACE)
        import contextlib
        import io

        buffer = io.StringIO()
        with contextlib.redirect_stdout(buffer):
            code = main([sys.argv[0], trace, "--destination", "0x2291444be00", "--exec-start", "0x22914440000", "--exec-end", "0x22914500000"])
        lines = buffer.getvalue().splitlines()
        if code != 0:
            print("reloc-slots: FAILED: the reader exited %d on a trace with both classes in it" % code)
            failures += 1
        for needle, why in [
            ("3 relocation(s) read", "the count of relocation lines, with the non-relocation line left out"),
            ("#2 R_X86_64_GLOB_DAT pthread_mutex_lock wrote 0x2291444be00", "a value inside the executable range, with its symbol"),
            ("#2 R_X86_64_GLOB_DAT pthread_mutex_lock wrote the destination", "the slot that holds the destination"),
            ("1 of 3 wrote a value inside an executable range, and 1 wrote the destination", "both counts, stated"),
        ]:
            if any(needle in line for line in lines):
                print("reloc-slots: %s: %s" % (why, needle))
            else:
                print("reloc-slots: FAILED: %s: no line held %r; the lines were %r" % (why, needle, lines))
                failures += 1
        # A destination outside the range must still be named: the match line is unconditional, and a self-test whose
        # destination happened to sit inside the range would prove nothing about that (docs/DECISIONS.md entry 850).
        buffer = io.StringIO()
        with contextlib.redirect_stdout(buffer):
            code = main([sys.argv[0], trace, "--destination", "0x7ff6c0000100", "--exec-start", "0x22914440000", "--exec-end", "0x22914500000"])
        outside = buffer.getvalue().splitlines()
        # The needle is the positive line's own words and not a fragment both lines share: "wrote the destination
        # 0x7ff6c0000100" appears in "no relocation wrote the destination 0x7ff6c0000100" as well, so a self-test matching
        # it passed whether or not a match printed, and gating the match left it green (docs/DECISIONS.md entry 850).
        wrote = [line for line in outside if "wrote the destination 0x7ff6c0000100 into" in line]
        denied = [line for line in outside if "no relocation wrote the destination 0x7ff6c0000100" in line]
        if code != 0 or not wrote or denied:
            print(
                "reloc-slots: FAILED: a destination outside the executable range was not named by a match line and only a"
                " match line, or was named as unwritten; the lines were %r" % outside
            )
            failures += 1
        else:
            print("reloc-slots: a destination outside the executable range is named too, so the match line does not depend on the range")
        # A trace with no executable range given is refused rather than answered: the reader cannot say what landed in code
        # without being told where code is.
        buffer = io.StringIO()
        with contextlib.redirect_stderr(buffer):
            code = main([sys.argv[0], trace])
        if code == 0 or "no executable range was given" not in buffer.getvalue():
            print("reloc-slots: FAILED: a call with no executable range was answered instead of refused")
            failures += 1
        else:
            print("reloc-slots: a call with no executable range is refused rather than answering that nothing landed in code")
    if failures:
        return 1
    print("reloc-slots: a value inside an executable range is named with its symbol, a slot holding the destination is named, and a call with no range is refused")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
