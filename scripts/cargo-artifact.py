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
    if "--" not in argv:
        raise SystemExit("usage: cargo-artifact.py [filters] -- <cargo command>")
    split = argv.index("--")
    filters, command = argv[1:split], argv[split + 1:]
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
        else:
            raise SystemExit("cargo-artifact.py: unknown option %s" % flag)
    if not command:
        raise SystemExit("cargo-artifact.py: there is no cargo command after --")

    # The flag goes before the command's own `--` separator, or rustc receives it instead of cargo and rejects it: a caller
    # with rustc arguments after `--` is exactly the case this helper has to support (docs/DECISIONS.md entry 513).
    if "--" in command:
        split_at = command.index("--")
        full = command[:split_at] + ["--message-format=json-render-diagnostics"] + command[split_at:]
    else:
        full = command + ["--message-format=json-render-diagnostics"]
    result = subprocess.run(full, capture_output=True, text=True, encoding="utf-8")
    artifacts, out_dirs, success = [], {}, None
    for line in result.stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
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
    if success is False or result.returncode != 0:
        # The whole of what cargo and rustc said, unsliced. This used to print the first 2000 characters, and with
        # `json-render-diagnostics` that cap became the binding constraint: a link note naming a dozen unresolved symbols
        # arrived cut mid-name, one symbol per cycle (docs/DECISIONS.md entry 519). A diagnostic is the only thing a
        # failed build has to say, so nothing of it is dropped here; the runner's log is where its length belongs.
        sys.stderr.write("cargo-artifact.py: the cargo command failed (%d):\n%s\n"
                         % (result.returncode, result.stderr.strip()))
        return 1

    if want_list:
        # Everything cargo reported, in its own words: the diagnostic that tells "the artifact is there and nothing named it"
        # from "the artifact was never produced" (docs/DECISIONS.md entry 514).
        for kind_list, name, executable, filenames in artifacts:
            print("%s %s -> %s" % (",".join(kind_list), name, "; ".join(filenames) or "(no filename reported)"))
        if not artifacts:
            print("cargo reported no artifact at all")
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
