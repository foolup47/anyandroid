#!/usr/bin/env python3
"""The gate's example rows and the fixture job's have to be the same rows in the same order.

    scripts/row-parity.py [scripts/gate.sh] [.github/workflows/native-loader.yml]

Why: an entry quotes the lines a row printed, and the guard (scripts/entry-blocks.py) checks the newest entry
against the log of the job it runs in. A row the local gate runs and the fixture job does not prints its lines
into a log the guard never reads, so a bare block quoted from it fails in CI while the gate is green. That is
what happened at c890ef1: the refusal-status row was added to the gate and to the probe job, the entry quoted
its unix lines, the gate passed, and the fixture job's guard could not find the block because that job runs
neither the gate nor the row (docs/DECISIONS.md entry 106). The two lists were meant to hold the same rows and
nothing compared them, so this compares them.

What counts as a row: a command that begins `cargo run -p anyandroid-native --example `. On the gate's side that
is the rest of a `step` line. On the workflow's side it is a `run:` command after the `bash scripts/ci-log.sh `
prefix is stripped, and also a `bash scripts/ci-log.sh cargo run ... --example ...` line inside a multi-line
`run: |` block, because those lines reach the same log and are quoted the same way: the android row has lived
inside such a block since entry 94, and a check that read only single-line `run:` commands would report it
missing when it is there. Any other line of a block body is shell, not a row, and is not compared.

Text parsing only: no YAML library, so this runs anywhere the rest of the scripts do.
"""

import re
import sys

EXAMPLE = "cargo run -p anyandroid-native --example "
CI_LOG = "bash scripts/ci-log.sh "
JOB = "fixture"


def squeeze(command: str) -> str:
    return " ".join(command.split())


def gate_rows(path: str) -> list:
    rows = []
    for line in open(path, encoding="utf-8"):
        command = line.strip()
        if not command.startswith("step "):
            continue
        command = squeeze(command[len("step ") :])
        if command.startswith(EXAMPLE):
            rows.append(command)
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
                body = []
                while index < len(block):
                    body_line = block[index]
                    if body_line.strip() and len(body_line) - len(body_line.lstrip()) <= indent:
                        break
                    body.append(body_line.strip())
                    index += 1
                for body_line in body:
                    command = body_line
                    if command.startswith(CI_LOG):
                        command = squeeze(command[len(CI_LOG) :])
                    if command.startswith(EXAMPLE):
                        rows.append(command)
                continue
            command = value
            if command.startswith(CI_LOG):
                command = squeeze(command[len(CI_LOG) :])
            if command.startswith(EXAMPLE):
                rows.append(command)
        index += 1
    return rows


def main() -> int:
    gate_path = sys.argv[1] if len(sys.argv) > 1 else "scripts/gate.sh"
    workflow_path = sys.argv[2] if len(sys.argv) > 2 else ".github/workflows/native-loader.yml"
    gate = gate_rows(gate_path)
    job = job_rows(workflow_path)
    if not gate or not job:
        print(
            "row parity: {} example rows in {}, {} in the {} job of {}: one side is empty, so nothing is compared"
            .format(len(gate), gate_path, len(job), JOB, workflow_path)
        )
        return 2
    for position in range(max(len(gate), len(job))):
        if position >= len(gate):
            print(
                "row parity: the {} job runs a row the gate does not, at job position {}: {}".format(
                    JOB, position + 1, job[position]
                )
            )
            return 1
        if position >= len(job):
            print(
                "row parity: the gate runs a row the {} job does not, at gate position {}: {}".format(
                    JOB, position + 1, gate[position]
                )
            )
            return 1
        if gate[position] == job[position]:
            continue
        if gate[position] not in job:
            print(
                "row parity: the gate runs a row the {} job does not, at gate position {}: {}".format(
                    JOB, position + 1, gate[position]
                )
            )
            return 1
        if job[position] not in gate:
            print(
                "row parity: the {} job runs a row the gate does not, at job position {}: {}".format(
                    JOB, position + 1, job[position]
                )
            )
            return 1
        print(
            "row parity: the same rows in a different order, first at position {}: the gate has {}, the {} job has {}"
            .format(position + 1, gate[position], JOB, job[position])
        )
        return 1
    print(
        "row parity: {} example rows in {}, {} in the {} job of {}, the same commands in the same order".format(
            len(gate), gate_path, len(job), JOB, workflow_path
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
