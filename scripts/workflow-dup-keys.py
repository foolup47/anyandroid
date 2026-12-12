#!/usr/bin/env python3
"""Fail on any workflow file GitHub would reject for a repeated key.

    scripts/workflow-dup-keys.py [.github/workflows]

The loader lives in scripts/workflow_load.py so this row and scripts/row-parity.py read a workflow the same way
(docs/DECISIONS.md entry 294, entry 295).
"""
import sys

import workflow_load


def main(argv):
    root = argv[1] if len(argv) > 1 else ".github/workflows"
    files, bad = workflow_load.check_dir(root)
    if not files:
        print("workflow dup keys: no workflow file under %s" % root)
        return 1
    for path, reason in bad:
        print("workflow dup keys: %s" % reason)
    if bad:
        print("workflow dup keys: %d of %d files would be rejected by GitHub" % (len(bad), len(files)))
        return 1
    print("workflow dup keys: %d workflow files load with no duplicate key" % len(files))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
