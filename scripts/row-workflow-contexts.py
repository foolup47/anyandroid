#!/usr/bin/env python3
"""Refuse a workflow context written in a block where GitHub does not provide it (docs/DECISIONS.md entry 796).

The defect: `ANYANDROID_FAULT_LOG: ${{ runner.temp }}/fault.log` was put in a workflow-level `env:` block, GitHub refused both
workflows before it made a job, and the run reported two failures with zero jobs in the same second. Nothing in this gate
asked whether the expression a workflow carries is available where it is written, so a workflow that cannot start read as
green. `runner`, `steps` and `job` belong to a step; `needs`, `strategy` and `matrix` exist from job level down; a
workflow-level `env:` has only `github`, `secrets`, `inputs` and `vars`.

usage: row-workflow-contexts.py [file.yml...]   (default: every workflow in .github/workflows)
"""
import glob
import re
import sys

EXPR = re.compile(r"\$\{\{\s*([A-Za-z_][A-Za-z0-9_]*)")
WORKFLOW = {"github", "secrets", "inputs", "vars"}
JOB = WORKFLOW | {"needs", "strategy", "matrix"}
STEP = JOB | {"runner", "steps", "job", "env"}


def block_of(indent, in_step):
    if indent <= 0:
        return "workflow", WORKFLOW
    if in_step:
        return "step", STEP
    return "job", JOB


def check(path):
    failures = 0
    env_indent = None
    in_step = False
    for number, line in enumerate(open(path, encoding="utf-8").read().splitlines(), 1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip())
        if stripped.startswith("- "):
            in_step = True
            env_indent = None
            continue
        if indent <= 2 and not stripped.startswith("- "):
            if indent == 0 or stripped.startswith("jobs:"):
                in_step = False
            if indent <= 2:
                in_step = False
        if stripped == "env:":
            env_indent = indent
            continue
        if env_indent is not None:
            if indent <= env_indent:
                env_indent = None
            else:
                m = EXPR.search(line)
                if m:
                    name, allowed = block_of(env_indent, in_step)
                    if m.group(1) not in allowed:
                        print("workflow contexts: FAILED: %s:%d writes `%s` in a %s-level `env:` block, where GitHub does not provide it; that block has %s"
                              % (path, number, m.group(1), name, ", ".join(sorted(allowed))))
                        failures += 1
    return failures


def main():
    files = sys.argv[1:] or sorted(glob.glob(".github/workflows/*.yml"))
    if not files:
        print("workflow contexts: no workflow files found, so this row measured nothing")
        return 0
    total = 0
    for path in files:
        total += check(path)
    if total:
        print("workflow contexts: %d expression(s) in a block that does not provide them" % total)
        return 1
    print("workflow contexts: every expression in an `env:` block is provided where it is written, across %d file(s)" % len(files))
    return 0


if __name__ == "__main__":
    sys.exit(main())
