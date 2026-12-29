#!/usr/bin/env python3
"""The set of jobs in every workflow is the set a reader was told about, and a change to it is named in the entry.

The defect this exists for (docs/DECISIONS.md entry 850): a cut removed two artifact steps from `gate-windows` and, as
collateral, the whole `cold-windows` job - header, `needs: fixture`, the guest download, `bash scripts/gate.sh --cold` and
the gate log's retention. The gate ran 225 rows green and the record gate ran 20 rows green over the result, because no row
in either reads the thing that decides whether anything runs at all. A workflow with one job fewer loads, every remaining
row passes, and the nightly job that exists to run the cold build is simply gone.

What this checks, over every workflow in `.github/workflows`:
  1. the job names in each file are exactly the ones recorded in `scripts/workflow-jobs.txt`, one `workflow job` pair per
     line, so a job that disappears or appears is a red rather than a smaller list;
  2. when the set does differ, the newest entry in `docs/DECISIONS.md` names every differing job, so a deliberate change
     lands with the sentence that explains it and an accidental one has nowhere to hide. The recorded file is updated in
     the same commit as the workflow, which is what makes the pair the record.

Proved able to fail: the check is run against a copy of the live sets with one job removed and one added, and each must
produce a failure naming that job; the entry test is then run with a body that does not name it.
"""
import pathlib
import sys

import workflow_load

WORKFLOWS = pathlib.Path(".github/workflows")
RECORD = pathlib.Path("scripts/workflow-jobs.txt")
ENTRY = pathlib.Path("docs/DECISIONS.md")


def live_jobs():
    """Every (workflow, job) pair the workflows declare, in a stable order."""
    pairs = set()
    files, bad = workflow_load.check_dir(str(WORKFLOWS))
    for path in files:
        if any(path == p for p, _ in bad):
            continue
        doc = workflow_load.load(path) or {}
        jobs = doc.get("jobs") or {}
        for name in jobs:
            pairs.add((pathlib.Path(path).name, str(name)))
    return pairs, bad


def recorded_jobs():
    pairs = set()
    for line in RECORD.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        workflow, job = line.split(None, 1)
        pairs.add((workflow, job))
    return pairs


def newest_entry_body():
    """The body of the newest `## NNN.` entry, which is the one a change to this tree is described in."""
    text = ENTRY.read_text(encoding="utf-8")
    starts = [i for i in range(len(text)) if text.startswith("## ", i)]
    if not starts:
        return ""
    return text[starts[-1]:]


def compare(live, recorded, body):
    """Return the failures: a job in one set and not the other, and unnamed by the newest entry."""
    failures = []
    for workflow, job in sorted(live - recorded):
        if job not in body:
            failures.append("%s: job %r is in the workflow and not in the recorded set, and the newest entry does not name it" % (workflow, job))
    for workflow, job in sorted(recorded - live):
        if job not in body:
            failures.append("%s: job %r is in the recorded set and not in the workflow, and the newest entry does not name it" % (workflow, job))
    return failures


def main():
    failures = 0
    live, bad = live_jobs()
    for path, reason in bad:
        print("workflow-jobs: FAILED: %s would be rejected by GitHub, so its jobs are not read: %s" % (path, reason))
        failures += 1
    recorded = recorded_jobs()
    body = newest_entry_body()
    print("workflow-jobs: %d job(s) in %s, %d recorded in %s" % (len(live), WORKFLOWS, len(recorded), RECORD))
    for message in compare(live, recorded, body):
        print("workflow-jobs: FAILED: %s" % message)
        failures += 1

    # Proved able to fail, on the live sets rather than on a fixture: a job the tree has must be caught as extra, a job it
    # does not have as missing, and neither is named by an entry body that says nothing about them.
    sample = sorted(live)[0] if live else ("native-loader.yml", "fixture")
    for mutated, why in [
        (live - {sample}, "a job the workflow has and the record does not"),
        (live | {("native-loader.yml", "a-job-that-does-not-exist")}, "a job the record has and the workflow does not"),
    ]:
        caught = compare(mutated, recorded, "")
        if not caught:
            print("workflow-jobs: FAILED: the comparison did not catch %s, so it cannot see a job appear or disappear" % why)
            failures += 1
    if not failures:
        print("workflow-jobs: every workflow's job set is the recorded one, and the check catches a job added or removed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
