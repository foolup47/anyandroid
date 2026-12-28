#!/usr/bin/env python3
"""Refuse a workflow context written in a block where GitHub does not provide it (docs/DECISIONS.md entry 796).

The defect: `ANYANDROID_FAULT_LOG: ${{ runner.temp }}/fault.log` was put in a workflow-level `env:` block, GitHub refused both
workflows before it made a job, and the run reported two failures with zero jobs in the same second. Nothing in this gate
asked whether the expression a workflow carries is available where it is written, so a workflow that cannot start read as
green. `runner`, `steps` and `job` belong to a step; `needs`, `strategy` and `matrix` exist from job level down; a
workflow-level `env:` has only `github`, `secrets`, `inputs` and `vars`.

A second check lives here because it is the same question one step along: a workflow that runs one of the two record rows
which compare the record with an earlier state has to map the event's `before` commit into the environment, because GitHub
does not put it there by default. The rows fail by name when no base resolves, so a dropped wire is a red rather than a
silent pass - but it is a red in a job nobody edited, which is the kind of line a later edit removes without noticing. The
check is workflow-scoped rather than job-scoped: it asks that a workflow running either row carries the mapping somewhere,
which is coarse enough to be read in one glance and strict enough that removing the line reds the row.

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


# The two rows whose base is the cut's own, and the mapping a workflow that runs them has to carry. The check is
# job-scoped rather than file-scoped: a mapping somewhere in the file is a green over a job that will red, which is the
# shape this row was written to catch (docs/DECISIONS.md entry 839).
BASE_ROWS = ("row-entry-history.py", "row-entry-newest-block.py")
BASE_KEY = "GITHUB_EVENT_BEFORE"
BASE_WIRE = "GITHUB_EVENT_BEFORE: ${{ github.event.before }}"


def _steps(job):
    return job.get("steps") or []


def _runs_base_row(step):
    text = step.get("run") or ""
    name = step.get("name") or ""
    return any(row in text or row in name for row in BASE_ROWS)


def check_base_wire(path, text):
    """Every job whose steps run a base row maps the event's before commit, or this returns the sentence saying which does not."""
    try:
        import yaml
        loaded = yaml.safe_load(text) or {}
    except Exception as error:  # a workflow that will not parse is another row's finding
        return "%s could not be parsed to check the base wire: %s" % (path, error)
    problems = []
    for job_name, job in (loaded.get("jobs") or {}).items():
        if not isinstance(job, dict):
            continue
        job_env = job.get("env") or {}
        for step in _steps(job):
            if not isinstance(step, dict) or not _runs_base_row(step):
                continue
            step_env = step.get("env") or {}
            if BASE_KEY in step_env or BASE_KEY in job_env:
                continue
            problems.append("%s: job %s runs a base row in step %r and does not map %s, so the row has no base in CI and "
                            "fails by name rather than judging the cut" % (path, job_name, step.get("name") or "unnamed", BASE_KEY))
    return problems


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


SELF_TEST_WORKFLOW = """jobs:
  good:
    env:
      GITHUB_EVENT_BEFORE: ${{ github.event.before }}
    steps:
      - name: history
        run: python3 scripts/row-entry-history.py
  bad:
    steps:
      - name: history
        run: python3 scripts/row-entry-history.py
"""


def self_test():
    """One job with the mapping and one without: the file-scoped version passed this file, the job-scoped one names the job."""
    problems = check_base_wire("self-test.yml", SELF_TEST_WORKFLOW)
    if len(problems) == 1 and "job bad" in problems[0] and "job good" not in problems[0]:
        print("workflow contexts: a job that runs a base row without the mapping is named, and a job that maps it is not")
        return 0
    print("workflow contexts: FAILED: the job-scoped check gave %r" % (problems,))
    return 1


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    # The self-test runs on every pass, not only when asked: a job-scoped check that silently became file-scoped again would
    # pass the real files for as long as nobody removed a mapping (docs/DECISIONS.md entry 839).
    if self_test() != 0:
        return 1
    files = sys.argv[1:] or sorted(glob.glob(".github/workflows/*.yml"))
    if not files:
        print("workflow contexts: no workflow files found, so this row measured nothing")
        return 0
    total = 0
    unwired = 0
    for path in files:
        total += check(path)
        for problem in check_base_wire(path, open(path, encoding="utf-8").read()):
            print("workflow contexts: %s" % problem)
            unwired += 1
    if total:
        print("workflow contexts: %d expression(s) in a block that does not provide them" % total)
        return 1
    if unwired:
        print("workflow contexts: %d workflow(s) run a record row whose base needs the event's before commit, and do not map it" % unwired)
        return 1
    print("workflow contexts: every expression in an `env:` block is provided where it is written, and every job that runs a base-dependent record row maps the event's before commit, across %d file(s)" % len(files))
    return 0


if __name__ == "__main__":
    sys.exit(main())
