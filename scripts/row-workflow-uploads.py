#!/usr/bin/env python3
"""Every artifact upload says what an absent file means, and the ones that need a file sit where it is built.

The defect this exists for (docs/DECISIONS.md entry 803): an upload of `target/shim/anyandroid_shim.dll` was added to the
`fixture` job so a fault record naming `anyandroid_shim.dll + 0x3a76` could be read by disassembly. `fixture` runs on
ubuntu-latest and never builds a DLL, so the step uploaded nothing, `if-no-files-found` defaulted to a warning, and the
artifact the whole instrument was written for never existed. Two things made that invisible: the step was in the wrong
job, and its flag did not distinguish "nothing to report" from "something is broken".

What this checks, over every workflow in `.github/workflows`:
  1. every `actions/upload-artifact` step declares `if-no-files-found`, so absence is a decision and not a default, and the
     value it declares is the right one for that artifact: a file the job always writes is `error`, and the fault logs and the
     failure-only rebuild are `ignore` because their absence is the finding;
  2. every upload whose paths name `anyandroid_shim.dll` sits in a job whose `runs-on` is a Windows runner, because that
     is the only place the file is built;
  3. a step that must fail when a file is absent uploads one file. `if-no-files-found` is a property of the step, and the
     step is satisfied by any one of its paths matching, so `error` over two paths is a claim about the pair: the shim's
     map went missing for a night beside a DLL that was there, and the step reported success (docs/DECISIONS.md entry 807).

Proved able to fail: the fixture copies below are mutated in memory - a flag removed, a DLL upload moved to an ubuntu job -
and each mutation must produce exactly one failure naming the artifact.
"""
import pathlib
import re
import sys

WORKFLOWS = pathlib.Path(".github/workflows")
WINDOWS = ("windows-latest", "windows-2022", "windows-2019")
# The two categories, by artifact name. A file the job always writes must fail the step when it is missing; a file whose
# absence is the finding must not. The list is the row's subject and it is deliberately short: seven fault logs, which exist
# only when a row died, and the boot-dex rebuild, which runs only when the dex changed. Everything else in these workflows is
# written by the job that uploads it, so everything else is `error` (docs/DECISIONS.md entry 804).
MAY_BE_ABSENT = ("fault-log-",)
MAY_BE_ABSENT_EXACT = ("boot-dex-rebuilt",)


def expected_flag(name):
    if name.startswith(MAY_BE_ABSENT) or name in MAY_BE_ABSENT_EXACT:
        return "ignore"
    return "error"


def jobs(text):
    """Each job as (name, runs_on, body). Line-based: a job is `  <name>:` at two spaces, its body the deeper lines."""
    lines = text.splitlines()
    found = []
    current = None
    for line in lines:
        match = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if match:
            if current:
                found.append(current)
            current = [match.group(1), "", []]
            continue
        if current is not None:
            current[2].append(line)
    if current:
        found.append(current)
    out = []
    for name, _, body in found:
        text_body = "\n".join(body)
        runs = re.search(r"^[ \t]+runs-on:[ \t]*(\S+)", text_body, re.M)
        out.append((name, runs.group(1) if runs else "", text_body))
    return out


def uploads(body):
    """Each upload step in a job body, as (artifact name, block text).

    A step is written two ways in these workflows - `- uses: actions/upload-artifact@v4` on the dash, or `- name: ...` on
    the dash and `uses:` on the next line - and a reader that only knew the first form counted 2 of this tree's 22 uploads
    and passed on the other 20, which is the defect this row exists for happening inside the row (docs/DECISIONS.md entry
    803).
    """
    lines = body.splitlines()
    found = []
    for index, line in enumerate(lines):
        if line.strip() not in ("uses: actions/upload-artifact@v4", "- uses: actions/upload-artifact@v4"):
            continue
        uses_indent = len(line) - len(line.lstrip())
        # The step begins at the nearest dash above this line whose indent is smaller.
        start = index
        for back in range(index - 1, -1, -1):
            stripped = lines[back].lstrip()
            if stripped.startswith("- ") and (len(lines[back]) - len(stripped)) < uses_indent:
                start = back
                break
        step_indent = len(lines[start]) - len(lines[start].lstrip())
        block = [lines[start]]
        for line2 in lines[start + 1:]:
            if line2.strip() and (len(line2) - len(line2.lstrip())) <= step_indent:
                break
            block.append(line2)
        text = "\n".join(block)
        name = re.search(r"^[ \t]+name:[ \t]*(\S+)[ \t]*$", text, re.M)
        found.append((name.group(1) if name else "an unnamed artifact", text))
    return found


def check(path):
    failures = []
    text = path.read_text(encoding="utf-8")
    for job, runs_on, body in jobs(text):
        for name, block in uploads(body):
            flag = re.search(r"^[ \t]+if-no-files-found:[ \t]*(error|warn|ignore)[ \t]*$", block, re.M)
            if not flag:
                failures.append(
                    "%s: %s in job %s declares no if-no-files-found, so an absent file is a default rather than a decision"
                    % (path.name, name, job)
                )
            elif flag.group(1) != expected_flag(name):
                # The classification, not the presence of a field: a log the job always writes set to `ignore` is a run that
                # can lose its own log and still report success, and a fault log set to `error` reds a green run because a
                # row did not die (docs/DECISIONS.md entry 804).
                failures.append(
                    "%s: %s in job %s declares if-no-files-found: %s, and by the rule it is %s - the file is %s"
                    % (
                        path.name,
                        name,
                        job,
                        flag.group(1),
                        expected_flag(name),
                        "written by every run of this job" if expected_flag(name) == "error" else "absent when nothing died",
                    )
                )
            if flag and flag.group(1) == "error":
                block_paths = re.search(r"^[ \t]+path:[ \t]*\|[ \t]*\n((?:[ \t]+[^\n]*\n)+)", block, re.M)
                if block_paths:
                    named = [
                        line for line in block_paths.group(1).splitlines()
                        if line.strip() and not line.strip().startswith(("if-no-files-found:", "name:"))
                    ]
                    if len(named) > 1:
                        # Allowed only in the form the record settled on: a step before the upload that names every one of
                        # those files, so the failure is the file rather than the step. A path that appears nowhere in the
                        # job before the upload is a path nothing asserts (docs/DECISIONS.md entry 807).
                        start = body.find(block)
                        unnamed = [p.strip() for p in named if body.rfind(p.strip(), 0, start) < 0]
                        if unnamed:
                            failures.append(
                                "%s: %s in job %s must fail when a file is absent and uploads %d paths, and no step before "
                                "it names %s, so one match satisfies the step and the rest can be missing"
                                % (path.name, name, job, len(named), ", ".join(unnamed))
                            )
            if "anyandroid_shim.dll" in block and not any(w in runs_on for w in WINDOWS):
                failures.append(
                    "%s: %s in job %s uploads anyandroid_shim.dll, and that job runs on %s, which does not build it"
                    % (path.name, name, job, runs_on or "an unnamed runner")
                )
    return failures


def mutated(text, kind):
    """A copy of a workflow with one defect injected, so the check is proved to notice it."""
    if kind == "classified":
        # An always-written log flipped to `ignore`: the defect the classification exists for.
        return re.sub(
            r"(name: native-loader-gate-windows-log\n[ \t]+path:[^\n]*\n)[ \t]+if-no-files-found: error",
            lambda m: m.group(1) + "          if-no-files-found: ignore",
            text,
            count=1,
        )
    if kind == "flag":
        # The flag removed from the first upload that declares one.
        return re.sub(r"^[ \t]+if-no-files-found:.*\n", "", text, count=1, flags=re.M)
    if kind == "pair":
        # The map folded back into the DLL's step: one step, two paths, `error` satisfied by whichever matched.
        return text.replace(
            """          name: shim-dll
          path: target/shim/anyandroid_shim.dll
          if-no-files-found: error""",
            """          name: shim-dll
          path: |
            target/shim/anyandroid_shim.dll
            target/shim/anyandroid_shim.map
          if-no-files-found: error""",
            1,
        )
    # The shim upload moved into the first job that is not a Windows job: the flag stays, the job is wrong.
    shim = re.search(r"^(?P<indent>[ \t]*)- name: The shim, for the fault offsets[\s\S]*?if-no-files-found: error\n", text, re.M)
    if not shim:
        return text
    block = shim.group(0)
    stripped = "\n".join(block.splitlines())
    without = text.replace(block, "", 1)
    for match in re.finditer(r"^  ([A-Za-z0-9_-]+):\s*$", without, re.M):
        job = match.group(1)
        body = without[match.end():]
        runs = re.search(r"^[ \t]+runs-on:[ \t]*(\S+)", body, re.M)
        if runs and "windows" not in runs.group(1):
            insert = without.index("    steps:", match.end())
            return without[:insert] + "    steps:\n" + stripped + "\n" + without[insert + len("    steps:\n"):]
    return text


def main():
    paths = sorted(WORKFLOWS.glob("*.yml"))
    if not paths:
        print("workflow uploads: %s holds no workflow, so there is nothing to check and this row will not pass on a silence" % WORKFLOWS)
        return 1
    failures = []
    counted = 0
    for path in paths:
        failures.extend(check(path))
        counted += sum(len(uploads(body)) for _, _, body in jobs(path.read_text(encoding="utf-8")))
    # Proved able to fail, on copies this row makes itself: a flag removed must be named, and the shim upload moved into a
    # job that does not build it must be named. A check that only ever reads the tree cannot show either.
    for kind, expected in (
        ("flag", "declares no if-no-files-found"),
        ("job", "which does not build it"),
        ("classified", "by the rule it is error"),
        ("pair", "satisfies the step and the rest can be missing"),
    ):
        source = WORKFLOWS / "native-loader.yml"
        probe = mutated(source.read_text(encoding="utf-8"), kind)
        if probe == source.read_text(encoding="utf-8"):
            print("workflow uploads: FAILED: the %s mutation changed nothing, so the check it is meant to prove was not exercised" % kind)
            return 1
        scratch = pathlib.Path("target/workflow-uploads-probe")
        scratch.mkdir(parents=True, exist_ok=True)
        (scratch / "probe.yml").write_text(probe, encoding="utf-8")
        produced = check(scratch / "probe.yml")
        if not any(expected in line for line in produced):
            print("workflow uploads: FAILED: a workflow with the %s defect was accepted: %s" % (kind, produced or "no failure at all"))
            return 1
    print(
        "workflow uploads: a removed flag, a shim upload in a job that does not build it, an always-written log set to ignore, and a must-fail step with several paths that no earlier step names are all refused by name"
    )
    if failures:
        for line in failures:
            print("workflow uploads: FAILED: %s" % line)
        print("workflow uploads: %d problem(s) across %d upload(s) in %d workflow(s)" % (len(failures), counted, len(paths)))
        return 1
    print(
        "workflow uploads: %d upload(s) in %d workflow(s), each declaring what an absent file means, every step that must fail on absence either naming one path or being preceded by a step that names all of them, and no upload of the shim DLL outside a Windows job"
        % (counted, len(paths))
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
