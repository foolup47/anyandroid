#!/usr/bin/env python3
"""Every job that runs a row through scripts/ci-log.sh has to set GATE_LOG for it.

    scripts/ci-job-logs.py .github/workflows

Why: `scripts/ci-log.sh` refuses to run without `GATE_LOG`, so a row placed in a job that does not set it fails the job for
the wiring rather than for the row - twice in one day, once in `probe-guard` and once in the fixture job's neighbour. A step
can carry its own `GATE_LOG`, which is enough for that step; what this checks is that no step which runs a row is left
without one, at job level or on the step itself.
"""
import re
import sys

JOB = re.compile(r"^  ([a-z0-9-]+):$")


def jobs(lines):
    starts = [(i, m.group(1)) for i, line in enumerate(lines) if (m := JOB.match(line))]
    for index, (at, name) in enumerate(starts):
        end = starts[index + 1][0] if index + 1 < len(starts) else len(lines)
        yield name, lines[at:end]


def main() -> int:
    directory = sys.argv[1]
    import glob
    import os

    failures = 0
    checked = 0
    for path in sorted(glob.glob(os.path.join(directory, "*.yml"))):
        lines = open(path, encoding="utf-8").read().split("\n")
        for name, body in jobs(lines):
            # A job-level env is the lines between `env:` at four spaces and the next key at four spaces or less.
            job_env = False
            in_env = False
            for line in body:
                if re.match(r"^    env:$", line):
                    in_env = True
                    continue
                if in_env:
                    if re.match(r"^    \S", line) or re.match(r"^  \S", line):
                        in_env = False
                    elif "GATE_LOG" in line:
                        job_env = True
            # Each step that runs a row needs the log: at job level, or on the step itself.
            step_lines = []
            current = []
            for line in body:
                if re.match(r"^      - ", line):
                    if current:
                        step_lines.append(current)
                    current = [line]
                elif current:
                    current.append(line)
            if current:
                step_lines.append(current)
            blind = [step for step in step_lines if any("ci-log.sh" in l and not l.lstrip().startswith("#") for l in step)]
            unlogged = [step for step in blind if not job_env and not any("GATE_LOG" in l for l in step)]
            if not blind:
                continue
            checked += 1
            if unlogged:
                names = [step[0].split("- name:")[-1].strip() or "(unnamed step)" for step in unlogged]
                print(
                    f"ci job logs: {os.path.basename(path)} {name}: {len(unlogged)} row step(s) with no GATE_LOG: "
                    + "; ".join(names)
                )
                failures += 1
            else:
                print(
                    f"ci job logs: {os.path.basename(path)} {name}: {len(blind)} row step(s), every one with GATE_LOG "
                    f"({'job level' if job_env else 'on the step'})"
                )
    print(f"ci job logs: {checked} job(s) run rows, {failures} cannot log them")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
