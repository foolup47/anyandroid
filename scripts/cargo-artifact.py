#!/usr/bin/env python3
"""Where cargo put the thing, asked rather than guessed (docs/DECISIONS.md entry 329).

    python3 scripts/cargo-artifact.py [--kind KIND[,KIND]] [--extension EXT] [--executable] -- cargo build -p crate
    python3 scripts/cargo-artifact.py --out-dir PACKAGE -- cargo build -p crate

The script runs the cargo command it is given with `--message-format=json` and prints one path from cargo's own report:
an artifact matching the kind and extension filters, or the build-script output directory of a named package. It exits
non-zero, with what it saw, when there is no match - because the alternative, a glob that matches nothing, reads exactly
like a build that produced nothing, and three scripts in this tree have now spent a run each learning that
(docs/DECISIONS.md entry 329).

Why not a glob: `target/debug/deps/anyandroid_shim-*.exe` was wrong on every host, not only on Windows - the shim's test
harness is written under `target/debug/build/anyandroid-shim/<hash>/out/`, which is a path nobody would guess and cargo
reports for free.

The two modes, and what each guarantees (docs/DECISIONS.md entry 739). A parser with two failure paths and no written
contract is a parser whose next fix breaks the other mode, which is what happened twice:

  command mode (a cargo command after `--`)
    on success: runs the command with `--message-format=json-render-diagnostics`, names one matching artifact, exits 0.
    on failure: exits 1 with the command's own stderr, unsliced, and its exit status. The diagnostic comes from the
      command's stderr because that is where cargo and rustc write it; nothing here slices it.

  --from mode (`--from FILE`, no command)
    on success: parses that file as cargo's JSON messages, names one matching artifact, exits 0.
    on failure: exits 1 and the diagnostic comes from the log itself - its last line, quoted - because there is no exit
      status to report and no stderr to dump. A log carrying no `build-finished` line is refused outright: nothing in it
      says whether the build finished, and reading that as "reported nothing" is how a blank list passed as a result.
"""

import json
import subprocess
import sys


def main(argv):
    kinds = []
    extension = None
    want_executable = False
    want_list = False
    out_dir_for = None
    from_file = None
    if "--" not in argv and "--from" not in argv:
        raise SystemExit("usage: cargo-artifact.py [filters] -- <cargo command>")
    if "--" in argv:
        split = argv.index("--")
        filters, command = argv[1:split], argv[split + 1:]
    else:
        # --from reads a log that has already been produced, so there is no command to run (docs/DECISIONS.md entry 739).
        filters, command = argv[1:], []
    index = 0
    while index < len(filters):
        flag = filters[index]
        if flag == "--kind":
            kinds = [k for k in filters[index + 1].split(",") if k]; index += 2
        elif flag == "--extension":
            extension = filters[index + 1]; index += 2
        elif flag == "--executable":
            want_executable = True; index += 1
        elif flag == "--list":
            want_list = True; index += 1
        elif flag == "--out-dir":
            out_dir_for = filters[index + 1]; index += 2
        elif flag == "--from":
            from_file = filters[index + 1]; index += 2
        else:
            raise SystemExit("cargo-artifact.py: unknown option %s" % flag)
    if not command and from_file is None:
        raise SystemExit("cargo-artifact.py: there is no cargo command after --")
    if from_file is not None and command:
        raise SystemExit("cargo-artifact.py: --from reads a log, so it takes no cargo command after --")

    # The flag goes before the command's own `--` separator, or rustc receives it instead of cargo and rejects it: a caller
    # with rustc arguments after `--` is exactly the case this helper has to support (docs/DECISIONS.md entry 513).
    if "--" in command:
        split_at = command.index("--")
        full = command[:split_at] + ["--message-format=json-render-diagnostics"] + command[split_at:]
    else:
        full = command + ["--message-format=json-render-diagnostics"]
    if from_file is not None:
        # The build's output was captured to a log so the log gets all of it; the parser reads that same log and nothing else
        # runs, so a failure's words are in one place and the parser cannot swallow them (docs/DECISIONS.md entry 739).
        with open(from_file, encoding="utf-8", errors="replace") as handle:
            text = handle.read()
        result = subprocess.CompletedProcess(full, 0, text, "")
    else:
        result = subprocess.run(full, capture_output=True, text=True, encoding="utf-8")
    artifacts, out_dirs, success = [], {}, None
    skipped = []
    non_empty = [line.strip() for line in result.stdout.splitlines() if line.strip()]
    last_line = non_empty[-1][:400] if non_empty else None
    for line in result.stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            if line:
                skipped.append(line)
            continue
        message = json.loads(line)
        reason = message.get("reason")
        if reason == "compiler-artifact":
            target = message.get("target", {})
            artifacts.append((target.get("kind", []), target.get("name"), message.get("executable"),
                              message.get("filenames") or []))
        elif reason == "build-script-executed":
            out_dirs[message.get("package_id", "")] = message.get("out_dir")
        elif reason == "build-finished":
            success = message.get("success")
    # What the parser could not read is said out loud, because a blank artifact list was indistinguishable from a build that
    # said nothing: on the runner the failing link's own words went into the variable the list was captured from, and the log
    # got a blank line where the reason should have been (docs/DECISIONS.md entry 739). The bound's own status line is in the
    # log by design and is not a warning, so it is counted as expected and only the rest is reported: a warning that fires on
    # every successful build stops being a signal (docs/DECISIONS.md entry 739's amendment).
    skipped = [line for line in skipped if not line.startswith("bounded: ")]
    if skipped:
        sys.stderr.write("cargo-artifact.py: %d line(s) of the output were not cargo JSON and were not parsed; the first was: %s\n"
                         % (len(skipped), skipped[0][:400]))
    if from_file is None and result.returncode != 0:
        # Command mode's failure guarantee, and it comes first so that no later branch can take its words away: the whole of
        # what cargo and rustc said, unsliced. This used to print the first 2000 characters, and with
        # `json-render-diagnostics` that cap became the binding constraint: a link note naming a dozen unresolved symbols
        # arrived cut mid-name, one symbol per cycle (docs/DECISIONS.md entry 519). A diagnostic is the only thing a
        # failed build has to say, so nothing of it is dropped here; the runner's log is where its length belongs.
        sys.stderr.write("cargo-artifact.py: the cargo command failed (%d):\n%s\n"
                         % (result.returncode, result.stderr.strip()))
        return 1
    if success is False:
        # --from mode's failure guarantee: there is no status and no stderr, so the log's own last line is the diagnostic.
        # A command-mode run that exits 0 but reports success false also lands here, and its stderr is quoted as well.
        if from_file is None:
            sys.stderr.write("cargo-artifact.py: cargo reported build-finished with success false; what the command said was:\n%s\n"
                             % result.stderr.strip())
        else:
            sys.stderr.write("cargo-artifact.py: the log says the build did not succeed; its last line was: %s\n"
                             % (last_line or "<the log is empty>"))
        return 1
    if from_file is not None and success is None:
        # A log with no `build-finished` line says nothing about whether the build finished: it is what a killed bound or a
        # truncated capture leaves, and reading it as a build that reported nothing is how a blank list passed as a result
        # (docs/DECISIONS.md entry 739's amendment). This is the property every other judgement in this parser rests on.
        sys.stderr.write("cargo-artifact.py: the log at %s carries no cargo build-finished line, so nothing in it says whether "
                         "the build finished; its last line was: %s\n" % (from_file, last_line or "<the log is empty>"))
        return 1

    if want_list:
        # Everything cargo reported, in its own words: the diagnostic that tells "the artifact is there and nothing named it"
        # from "the artifact was never produced" (docs/DECISIONS.md entry 514).
        for kind_list, name, executable, filenames in artifacts:
            print("%s %s -> %s" % (",".join(kind_list), name, "; ".join(filenames) or "(no filename reported)"))
        if not artifacts:
            sys.stderr.write("cargo-artifact.py: cargo finished and reported no artifact at all, so there is nothing to name\n")
            return 1
        return 0

    if out_dir_for is not None:
        for package, path in out_dirs.items():
            if package.split("#")[0].split("/")[-1].endswith(out_dir_for) or out_dir_for in package:
                print(path)
                return 0
        sys.stderr.write("cargo-artifact.py: cargo reported no build-script output directory for %s; it reported %s\n"
                         % (out_dir_for, sorted(out_dirs) or "none"))
        return 1

    for kind_list, name, executable, filenames in reversed(artifacts):
        if kinds and not set(kinds) & set(kind_list):
            continue
        if want_executable:
            if executable:
                print(executable)
                return 0
            continue
        if extension:
            for path in filenames:
                if path.endswith(extension):
                    print(path)
                    return 0
            continue
        if executable:
            print(executable)
            return 0
        if filenames:
            print(filenames[0])
            return 0

    sys.stderr.write("cargo-artifact.py: cargo reported %d artifact(s) and none matched kinds=%s extension=%s "
                     "executable=%s. It reported: %s\n"
                     % (len(artifacts), kinds or "any", extension or "any", want_executable,
                        "; ".join("%s %s -> %s" % (",".join(k), n, e or (f[0] if f else "no path"))
                                  for k, n, e, f in artifacts) or "none"))
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
