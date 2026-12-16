#!/usr/bin/env python3
"""Every row step in a CI job writes the same log, and it is the log the job keeps.

    scripts/ci-job-logs.py .github/workflows

What this does not read: `.github/workflows/ci.yml`, where the `gate-linux` job runs every row through
`scripts/gate-ci.sh` with `GATE_LOG` set at job level. That job has one step and no row steps, so there is nothing here for
this check to attribute; it is outside the rule by name rather than by accident.

Why: `scripts/ci-log.sh` refuses to run without `GATE_LOG`, so a row in a job that does not set it fails for the wiring
rather than for the row - twice in one day. Checking the name is not enough either: a step that overrides `GATE_LOG` to
`/dev/null` inherits the name and loses the line (docs/DECISIONS.md entry 486). So this reads every workflow, every job and
every step, resolves each row step's log path (its own `GATE_LOG` if it sets one, otherwise the job's) and requires them all
to be the same path; and it reports whether the job uploads that path as an artifact, because a log nobody keeps is a run
nobody can read afterwards.
"""
import glob
import os
import re
import sys

JOB = re.compile(r"^  ([a-z0-9-]+):$")
LOG = re.compile(r"^\s+GATE_LOG:\s*(.+?)\s*$")
PATH = re.compile(r"^\s+path:\s*(.+?)\s*$")


def jobs(lines):
    starts = [(i, m.group(1)) for i, line in enumerate(lines) if (m := JOB.match(line))]
    for index, (at, name) in enumerate(starts):
        end = starts[index + 1][0] if index + 1 < len(starts) else len(lines)
        yield name, lines[at:end]


def steps(body):
    current = []
    for line in body:
        if re.match(r"^      - ", line):
            if current:
                yield current
            current = [line]
        elif current:
            current.append(line)
    if current:
        yield current


def job_log(body):
    """The job's own env value, not a step's: reading the first GATE_LOG anywhere made a step-level log look like the job's,
    so a job with one logged step and one unlogged step passed (docs/DECISIONS.md entry 487)."""
    inside = False
    for line in body:
        if re.match(r"^    env:$", line):
            inside = True
            continue
        if inside:
            if re.match(r"^    \S", line) or re.match(r"^  \S", line):
                return None
            m = LOG.match(line)
            if m:
                return m.group(1).strip()
    return None


def artifacts(body):
    paths = []
    for step in steps(body):
        if not any("upload-artifact" in line for line in step):
            continue
        for index, line in enumerate(step):
            m = PATH.match(line)
            if not m:
                continue
            value = m.group(1).strip()
            if value in ("|", ">", "|-", ">-"):
                for follow in step[index + 1 :]:
                    if follow.strip() and not re.match(r"^\s+[a-z-]+:", follow):
                        paths.append(follow.strip())
                    else:
                        break
            else:
                paths.append(value)
            break
    return paths


def main() -> int:
    directory = sys.argv[1]
    failures = 0
    checked = 0
    for path in sorted(glob.glob(os.path.join(directory, "*.yml"))):
        lines = open(path, encoding="utf-8").read().split("\n")
        for name, body in jobs(lines):
            inherited = job_log(body)
            blind = [step for step in steps(body) if any("ci-log.sh" in l and not l.lstrip().startswith("#") for l in step)]
            if not blind:
                continue
            checked += 1
            problems = []
            used = set()
            for step in blind:
                own = None
                for line in step:
                    m = LOG.match(line)
                    if m:
                        own = m.group(1).strip()
                effective = own if own is not None else inherited
                label = step[0].split("- name:")[-1].strip() or "(unnamed step)"
                if effective is None:
                    problems.append(f"{label}: no GATE_LOG at all")
                    continue
                if inherited is not None and effective != inherited:
                    problems.append(f"{label}: overrides the job's log with {effective}")
                used.add(effective)
            kept = [k.rstrip("/") for k in artifacts(body)]
            for target in sorted(used):
                # Exact, not a suffix: `b.log` used to pass against `prefix-b.log`, which is a different file.
                if target.rstrip("/") not in kept:
                    problems.append(f"the log {target} is not uploaded as an artifact")
            if problems:
                print(f"ci job logs: {os.path.basename(path)} {name}: " + "; ".join(problems))
                failures += 1
            else:
                print(f"ci job logs: {os.path.basename(path)} {name}: {len(blind)} row step(s), all writing {sorted(used)[0]}, uploaded")
    print(f"ci job logs: {checked} job(s) run rows, {failures} with a wiring problem")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
