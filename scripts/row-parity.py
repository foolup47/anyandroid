#!/usr/bin/env python3
"""Every row the gate runs has to be a row a CI job runs, in the same order.

This is an order check between the gate and one job, not a coverage check: it does not say a row is run everywhere it needs
to be, and a job that runs every row through a script of its own - the `gate-linux` job, which runs `scripts/gate-ci.sh` -
satisfies nothing here, because this reads `run:` lines that name a row. Relaxing it would make it check nothing at all
(docs/DECISIONS.md entry 485).

    scripts/row-parity.py [scripts/gate.sh] [.github/workflows/native-loader.yml]

Why: an entry quotes the lines a row printed, and the guard (scripts/entry-blocks.py) checks an entry against
the log of the job it runs in. A row the local gate runs and no job runs prints its lines into a log the guard
never reads, so a bare block quoted from it fails in CI while the gate is green. That is what happened at
c890ef1: the refusal-status row was added to the gate and to the probe job, the entry quoted its unix lines,
the gate passed, and the fixture job's guard could not find the block because that job runs neither the gate
nor the row (docs/DECISIONS.md entry 106).

That check had a hole of its own, and the TLS census row is what walked into it: it compared only commands
that begin `cargo run -p anyandroid-native --example `, so every other row was invisible to it, including
`bash scripts/tls-census.sh`. A row that is invisible to the check is worse than a row that is checked and
wrong, because its position in the two orders is never read at all (docs/DECISIONS.md entry 111).

What counts as a row now: every `step` line in the gate, and every `run:` command in the job, single-line or
a line of a multi-line `run: |` block, because those reach the same log and are quoted the same way. The
`bash scripts/ci-log.sh ` prefix the job wraps its commands in is stripped, and so is the ` 2>&1 | tee -a
"$GATE_LOG"` the one older step still carries, so the two sides compare as the same command. Text parsing
only: no YAML library, so this runs anywhere the rest of the scripts do.

Three things are required, and each is printed with its count so a row that is invisible cannot hide behind a
match:

1. every row of the fixture job appears in the gate, in the job's order;
2. a step of the job that is a setup step rather than a row is declared below, with its reason, and printed;
3. every gate row the job does not run appears in one of the other workflows under .github/workflows/, so a gate
   row that no job runs fails here instead of failing as a guard in CI. The job's own workflow file is not
   searched, because a row that lives only in another job of it (the probe job, say) is not a row the gate
   mirrors.
"""

import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import workflow_load  # noqa: E402 - the path has to be set before the import
from bash_interp import bash_interpreter  # noqa: E402 - the same resolution every row that shells out uses

CI_LOG = "bash scripts/ci-log.sh "
JOB = "fixture"
# Every job in the workflow is read, not only the fixture job. The shim rows went into the probe-guard job and this
# comparator, which looked only at the fixture job, reported them as rows no job runs - a checker that names rows and
# a list that does not look where the rows went, the same defect class as the entry-270 fence
# (docs/DECISIONS.md entry 279). A row added to any job is now covered by construction.
WORKFLOWS = ".github/workflows"

# A job step that is not a row: it prepares the runner and prints no line an entry quotes. Declared here
# rather than skipped silently, so the count on each side adds up and a reader can see what is not compared.
JOB_ONLY = {
    "rustup target add x86_64-pc-windows-msvc": "a setup step: it installs a target and prints no line an entry quotes",
    "sudo apt-get update": "a setup step: it prepares the runner's package list",
    "sudo apt-get install -y llvm": "a setup step: it installs the LLVM tools the setup row reads symbols with",
    'echo "ANYANDROID_FAULT_LOG=$RUNNER_TEMP/fault.log" >> "$GITHUB_ENV"': "a setup step: it sets the fault-record path for the whole job, and every later step inherits it",
}

def job_block_text(path: str, job: str = JOB) -> str:
    """The job's own lines, from its name to the next job: the text a reader of the workflow sees."""
    lines = open(path, encoding="utf-8").read().splitlines()
    start = None
    for index, line in enumerate(lines):
        if line.rstrip() == "  " + job + ":":
            start = index
            break
    if start is None:
        return ""
    block = []
    for line in lines[start + 1 :]:
        if re.match(r"^  [A-Za-z0-9_-]+:\s*$", line):
            break
        block.append(line)
    return "\n".join(block)


# The fixture job builds fixtures and exercises the objects it built; anything that asserts about the record or the
# tree runs in the gate jobs (docs/DECISIONS.md entry 701). What may run there is declared in a file beside the workflow.
# The excluded entries are keyed on the COMMAND a step runs, not on the step's name: a list of names was the third
# attempt and a renamed step walked through it. The gate rows are enforced by this script's own one-for-one, in-order
# comparison below, not by the declaration, so the declaration does not pretend to check them.
FIXTURE_STEPS = ".github/workflows/native-loader-fixture-steps.txt"


def fixture_declaration(path: str) -> tuple:
    builds, excluded = {}, {}
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        kind, subject, reason = [part.strip() for part in line.split("|", 2)]
        if kind == "build":
            builds[subject] = reason
        elif kind == "excluded":
            excluded[normalise(subject)] = reason
    return builds, excluded


def fixture_checks_no_entries(workflow_path: str, declaration_path: str = FIXTURE_STEPS) -> int:
    builds, excluded = fixture_declaration(declaration_path)
    steps = fixture_steps(workflow_path)
    problems = []
    for name, command in steps:
        if command is None:
            continue
        reason = excluded.get(normalise(command))
        if reason is not None:
            problems.append(
                "the {} job runs a step named {}, whose command is {}: {}. It belongs in the gate jobs".format(
                    JOB, name, normalise(command), reason
                )
            )
    present = {name for name, _ in steps}
    for name in builds:
        if name not in present:
            problems.append(
                "the declaration names the build step {} and the {} job does not run it, so the declaration is stale".format(
                    name, JOB
                )
            )
    if problems:
        for problem in problems:
            print("row parity: " + problem)
        return 1
    print(
        "row parity: the {} job runs no excluded command and every declared build is in it: {} build(s) and {} excluded "
        "command(s) declared, and the job's other rows are compared to the gate's one for one".format(
            JOB, len(builds), len(excluded)
        )
    )
    return 0


def fixture_steps(path: str) -> list:
    """Each step of the job as its own name and its own run command, or None when the step has no single-line run."""
    block = job_block_text(path).splitlines()
    steps = []
    name = None
    index = 0
    while index < len(block):
        line = block[index]
        stripped = line.strip()
        if stripped.startswith("- name: "):
            name = stripped[len("- name: ") :].strip()
        elif stripped == "run:" or stripped.startswith("run: |") or stripped.startswith("run: >"):
            steps.append((name, None))
        elif stripped.startswith("run: "):
            steps.append((name, stripped[len("run: ") :]))
        index += 1
    return steps


TEE = re.compile(r'\s*2>&1\s*\|\s*tee -a "\$GATE_LOG"$')


def squeeze(command: str) -> str:
    return " ".join(command.split())


def normalise(command: str) -> str:
    """The same command as the gate writes it, whichever way the job wraps it."""
    command = squeeze(command)
    if command.startswith(CI_LOG):
        command = squeeze(command[len(CI_LOG) :])
    return squeeze(TEE.sub("", command))


def gate_rows(path: str) -> list:
    rows = []
    for line in open(path, encoding="utf-8"):
        command = line.strip()
        # A step that carries a platform condition is the same row: `step_linux "<reason>" <command>` runs the command
        # on Linux and prints the same skip line elsewhere, so the reason argument is stripped and the command compared
        # (docs/DECISIONS.md entry 292). A wrapper the check cannot see is the defect entry 111 is about.
        if command.startswith("step_linux "):
            rest = command[len("step_linux ") :]
            command = "step " + rest.split("\" ", 1)[1] if '\" ' in rest else command
        if not command.startswith("step "):
            continue
        rows.append(normalise(command[len("step ") :]))
    return rows


def job_rows(path: str, job: str = JOB) -> list:
    lines = open(path, encoding="utf-8").read().splitlines()
    start = None
    for index, line in enumerate(lines):
        if line.rstrip() == "  " + job + ":":
            start = index
            break
    if start is None:
        print("row parity: " + path + " has no `" + job + ":` job")
        sys.exit(2)
    block = []
    for line in lines[start + 1 :]:
        # The next job, or any other key at the same indent as the job's own name, ends the block.
        if re.match(r"^  [A-Za-z0-9_-]+:\s*$", line):
            break
        block.append(line)
    rows = []
    index = 0
    while index < len(block):
        line = block[index]
        match = re.match(r"^run:\s*(.*)$", line.strip())
        if match:
            indent = len(line) - len(line.lstrip())
            value = match.group(1).strip()
            if value in ("|", "|-", "|+", ">", ">-", ">+"):
                index += 1
                while index < len(block):
                    body_line = block[index]
                    if body_line.strip() and len(body_line) - len(body_line.lstrip()) <= indent:
                        break
                    rows.append(normalise(body_line))
                    index += 1
                continue
            rows.append(normalise(value))
        index += 1
    return rows


def all_jobs(path: str) -> dict:
    """Every job in the workflow file, by name, with the rows each one runs."""
    lines = open(path, encoding="utf-8").read().splitlines()
    names = []
    in_jobs = False
    for line in lines:
        if re.match(r"^jobs:\s*$", line):
            in_jobs = True
            continue
        if in_jobs and re.match(r"^[A-Za-z]", line):
            in_jobs = False
        if not in_jobs:
            continue
        match = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if match:
            names.append(match.group(1))
    jobs = {}
    for name in names:
        jobs[name] = job_rows(path, name)
    return jobs


def other_workflows(job_path: str) -> dict:
    """Every workflow file except the one holding the job, by path, so a gate row can be looked for."""
    found = {}
    for name in sorted(os.listdir(WORKFLOWS)):
        path = os.path.join(WORKFLOWS, name)
        if path == job_path or not os.path.isfile(path):
            continue
        found[path] = open(path, encoding="utf-8").read()
    return found


READS_THE_LOG = "bash scripts/row-entry-figures.sh"


def figure_order(workflow_path: str) -> int:
    """A row that reads the log has to come after the rows that write the lines it reads.

    Presence is not the property that broke: the probe-guard job ran every row the figures block needs and still reddened,
    because scripts/entry-figures.py reads $GATE_LOG now and the figures row sat above the pair row in that job's list, so
    it read a log the pair had not written to. The gate orders it correctly and only the job's list is maintained by hand,
    which is why one was green and the other red on the same tree (docs/DECISIONS.md entry 681).

    What it reads is declared by the reader itself, through `entry-figures.py --needs`, so this check cannot drift from the
    script it is checking. It is an order check and not a generation of the job's list: generating that list from the gate's
    order is the durable answer, and it is named in the entry as the next step rather than pretended here.
    """
    needs = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "entry-figures.py"),
                            "--needs"], capture_output=True, text=True, cwd=os.path.dirname(os.path.dirname(
                                os.path.abspath(__file__))))
    if needs.returncode != 0 or not needs.stdout.strip():
        print("row parity: the figures row could not say which rows it reads: " + (needs.stderr or "no output").strip())
        return 1
    sources = ["bash scripts/" + name for name in needs.stdout.split()]
    failures = 0
    checked = 0
    absent = []
    for job, rows in all_jobs(workflow_path).items():
        if READS_THE_LOG not in rows:
            continue
        at = rows.index(READS_THE_LOG)
        here = 0
        for source in sources:
            if source not in rows:
                # Not a failure on its own: a job that does not run that row has no line for it, and the figures row reports
                # the key as uncompared rather than measuring it again. What must not happen is the reverse - the reader
                # above the row - because then it reads a log that row is about to write to (docs/DECISIONS.md entry 681).
                absent.append(source)
                continue
            if rows.index(source) > at:
                print("row parity: the %s job runs %s at position %d, before %s at position %d, so it reads a log that "
                      "row has not written to yet" % (job, READS_THE_LOG, at, source, rows.index(source)))
                failures += 1
                continue
            here += 1
            checked += 1
        if here == 0:
            # A job whose only figure row reads a log that carries none of the rows it reads is a job where the check passes
            # on nothing: the verifier built one and this returned success with "the 0 row(s) ... run before it"
            # (docs/DECISIONS.md entry 682). A check that passes on zero is the defect class of the day.
            print("row parity: the %s job runs %s and none of the %d row(s) whose lines it reads, so its log cannot carry "
                  "the figures at all: %s" % (job, READS_THE_LOG, len(sources), ", ".join(sources)))
            failures += 1
    if failures:
        return 1
    if checked == 0:
        # Nothing was compared, which is not the same as everything being in order: the verifier's one-job workflow ran the
        # figures row, this function found no source to compare, and it printed "the 0 row(s) ... run before it" and
        # passed. A check that passes on zero is the defect class of the day (docs/DECISIONS.md entry 682).
        print("row parity: no job's rows could be read against the figures row, so the order was never checked: %d row(s) "
              "compared out of %d" % (checked, len(sources)))
        return 1
    print("row parity: the %d row(s) the figures row reads run before it in every job that runs it, and the list comes from "
          "the reader itself%s" % (checked, '' if not absent else
                                   '; %d of them are not run in that job, so their keys are uncompared there: %s'
                                   % (len(set(absent)), ', '.join(sorted(set(absent))))))
    return 0


def main() -> int:
    gate_path = sys.argv[1] if len(sys.argv) > 1 else "scripts/gate.sh"
    workflow_path = sys.argv[2] if len(sys.argv) > 2 else os.path.join(WORKFLOWS, "native-loader.yml")
    # A workflow GitHub refuses to load is not a workflow to compare against: with the duplicate collapsed, the
    # textual scan below counts `run:` lines GitHub never runs (docs/DECISIONS.md entries 294 and 295). The loader is
    # scripts/workflow_load.py, the same one the workflow row uses, so the two cannot disagree.
    rejected = workflow_load.check(workflow_path)
    if rejected:
        print("row parity: %s" % rejected)
        print("row parity: GitHub would reject this workflow, so a comparison against it is not about what CI runs")
        return 1
    order = figure_order(workflow_path)
    gate = gate_rows(gate_path)
    # Since the gates split (docs/DECISIONS.md entry 806) the record rows live in `scripts/record-gate.sh`, and CI still runs
    # them as named steps. A row the record gate runs is a row the gates run, so it is accepted here; what keeps it honest is
    # `row-record-gate-split.py`, which refuses a record row that is not in the record gate and a record row that is a step in
    # the code gate. Order is not compared for those rows, because CI interleaves them with code rows by subject.
    record = set()
    try:
        listed = subprocess.run([bash_interpreter("row parity"), "scripts/record-gate.sh", "--list"], capture_output=True, text=True)
        record = set(line.strip() for line in listed.stdout.splitlines() if line.strip())
    except OSError:
        record = set()
    job = job_rows(workflow_path)
    if not gate or not job:
        print(
            "row parity: {} rows in {}, {} in the {} job of {}: one side is empty, so nothing is compared".format(
                len(gate), gate_path, len(job), JOB, workflow_path
            )
        )
        return 2

    compared = [row for row in job if row not in JOB_ONLY]
    declared = [row for row in job if row in JOB_ONLY]

    position = 0
    matched = set()
    for row in compared:
        if row in record:
            continue
        try:
            at = gate.index(row, position)
        except ValueError:
            if row not in gate:
                print(
                    "row parity: the {} job runs a row the gate does not: {}".format(JOB, row)
                )
            else:
                print(
                    "row parity: the same rows in a different order: {} comes after gate row {}, which the job "
                    "runs before it".format(row, position + 1)
                )
            return 1
        matched.add(at)
        position = at + 1

    elsewhere = other_workflows(workflow_path)
    jobs = all_jobs(workflow_path)
    every_job_row = set()
    for name, rows in jobs.items():
        every_job_row.update(rows)
    # A job this comparator cannot see is a failure, not a silence: a job with no rows it can read is either a job
    # that runs no rows (and should be declared) or a shape this parser does not understand.
    for name, rows in jobs.items():
        if not rows:
            print(
                "row parity: the `{}` job of {} runs no rows this comparator can see, so a row in it would be "
                "invisible".format(name, workflow_path)
            )
            return 1
    gate_only = [row for index, row in enumerate(gate) if index not in matched]
    for row in gate_only:
        if row in every_job_row:
            continue
        if not any(row in text for text in elsewhere.values()):
            print("row parity: the gate runs a row no job of any workflow runs: {}".format(row))
            return 1

    print(
        "row parity: rows in {} {}, in the {} job of {} {}, compared one for one {}, declared job-only {}".format(
            gate_path, len(gate), JOB, workflow_path, len(job), len(compared), len(declared)
        )
        + "".join(": {}".format(row) for row in declared)
    )
    print(
        "row parity: the gate's other {} rows are each found in a job of {} or in another workflow, so no row runs "
        "only in the gate".format(len(gate_only), workflow_path)
    )
    print("row parity: the same rows in the same order")
    # The order check's verdict is the last word: it is the one that reads a property nothing else here reads, and a check
    # whose failure does not reach the exit code is a check that prints a complaint and passes (docs/DECISIONS.md entry 681).
    # The job's own responsibility, checked rather than stated: a step that checks the record in the job that builds
    # fixtures skips a Windows gate when it reds, which is not a reason the gate's `needs:` names.
    if fixture_checks_no_entries(workflow_path):
        return 1
    return 1 if order else 0


if __name__ == "__main__":
    sys.exit(main())
