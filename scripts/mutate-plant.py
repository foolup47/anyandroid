#!/usr/bin/env python3
"""Plant a mutation, and fail as a mutation that did not apply if the replacement did not match.

A probe whose replacement string silently misses passes for the wrong reason, and that is not hypothetical: in 928 the
isolation of the tested bit was removed by hand with a string that no longer matched, the test went green, and the probe was
reported as proven until a second attempt with an assertion showed it had never been planted (docs/DECISIONS.md entry 928).
So the assertion lives here rather than in each probe: the find string has to occur exactly once, the file's sha256 is printed
before and after, and a file whose hash did not change is a failure rather than a quiet no-op.

usage: mutate-plant.py --file PATH --find TEXT --replace TEXT [--restore PATH]
       mutate-plant.py --file PATH --restore PATH       (put the saved copy back)

What it does not establish: that the mutation is the defect the probe claims. It proves the bytes changed and names them.
"""
import argparse
import hashlib
import shutil
import sys


def digest(path):
    with open(path, "rb") as handle:
        return hashlib.sha256(handle.read()).hexdigest()


def main(argv):
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--file", required=True)
    parser.add_argument("--find")
    parser.add_argument("--replace")
    parser.add_argument("--restore")
    args = parser.parse_args(argv[1:])
    if args.restore:
        before = digest(args.file)
        shutil.copyfile(args.restore, args.file)
        print("mutate-plant: restored {} from {}: {} -> {}".format(args.file, args.restore, before[:16], digest(args.file)[:16]))
        return 0
    if args.find is None or args.replace is None:
        print("mutate-plant: FAILED: --find and --replace are both needed to plant a mutation")
        return 2
    text = open(args.file, encoding="utf-8").read()
    count = text.count(args.find)
    if count != 1:
        print(
            "mutate-plant: FAILED: the find string occurs {} time(s) in {}, and a mutation that does not apply exactly once "
            "is a mutation that did not apply".format(count, args.file)
        )
        return 1
    before = digest(args.file)
    open(args.file, "w", encoding="utf-8").write(text.replace(args.find, args.replace, 1))
    after = digest(args.file)
    if before == after:
        print("mutate-plant: FAILED: {} has the same sha256 before and after, so nothing was planted".format(args.file))
        return 1
    print("mutate-plant: planted in {}: {} -> {}".format(args.file, before[:16], after[:16]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
