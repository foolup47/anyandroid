#!/usr/bin/env python3
"""The gap between what the guest needs at LIBC and what the Windows link can supply.

The export list is generated from crates/shim/implemented.txt, so the Windows link asks the image for every one of the
names the shim claims - including the ones implemented in C that no Windows compiler in this tree builds. That is what
LNK2001 reports, one name per run, and the rate is the problem: this script prints the whole gap at once, from the tree
rather than from a hand-written list.

Two facts are read, not assumed:
  * which names the luanti guest requires at LIBC - scripts/shim-versions.py computes this from
    crates/shim/census/<guest>.libc-needs.txt, and its own report says which of them the shim implements;
  * where each implemented name lives in the tree - a Rust #[no_mangle] definition in crates/shim/src, or a C
    definition in crates/shim/c. strings.c is the only C file a Windows compiler in this tree can build; versions.c
    includes it for the Linux link, and fortify.c is separate, and neither of those two is compiled for Windows
    (docs/DECISIONS.md entry 515).

The reduction this prints is not a narrowing of the check: the .def keeps every name implemented.txt claims, and the
question is which of them the guest actually requires, so the work list is what the guest needs and the image cannot
supply (docs/DECISIONS.md entry 519).
"""
import os
import re
import subprocess
import sys

SHIM = "crates/shim"
IMPLEMENTED = os.path.join(SHIM, "implemented.txt")
RUST_SRC = os.path.join(SHIM, "src")
C_DIR = os.path.join(SHIM, "c")
# The C files a Windows compiler in this tree builds. strings.c is the portable half; windows.c is the Windows answers
# for the names versions.c implements and no Windows compiler can build (docs/DECISIONS.md entry 520). versions.c
# includes strings.c for the Linux link, and fortify.c is linked on Linux only.
C_WINDOWS = ("strings.c", "windows.c")
C_LINUX_ONLY = ("versions.c", "fortify.c")

C_DEF = re.compile(r"^[A-Za-z_][A-Za-z0-9_ \t\*]*?\b([A-Za-z_][A-Za-z0-9_]*)\s*\(", re.M)
RUST_FN = re.compile(r"#\[no_mangle\][^\n]*\n(?:[^\n]*\n)?\s*pub\s+(?:unsafe\s+)?(?:extern\s+\"C\"\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)")
RUST_STATIC = re.compile(r"#\[no_mangle\][^\n]*\n\s*pub\s+static\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)")


def c_definitions(path):
    text = open(path, encoding="utf-8", errors="replace").read()
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    names = set()
    for match in C_DEF.finditer(text):
        name = match.group(1)
        if name in ("if", "for", "while", "switch", "return", "sizeof", "else"):
            continue
        names.add(name)
    return names


def rust_definitions(root):
    names = set()
    for base, _dirs, files in os.walk(root):
        for name in files:
            if not name.endswith(".rs"):
                continue
            text = open(os.path.join(base, name), encoding="utf-8", errors="replace").read()
            names.update(RUST_FN.findall(text))
            names.update(RUST_STATIC.findall(text))
    return names


def versions_report(guest):
    """Run scripts/shim-versions.py and read back the classification it wrote, rather than repeating its precedence."""
    # The generator writes into target/shim-build, which a fresh checkout does not have; make it here rather than dying with a
    # traceback that says nothing about what to run (docs/DECISIONS.md entry 520).
    os.makedirs(os.path.join("target", "shim-build"), exist_ok=True)
    run = subprocess.run(
        [sys.executable, "scripts/shim-versions.py"],
        capture_output=True, text=True, encoding="utf-8", env=dict(os.environ, SHIM_GUEST=guest),
    )
    if run.returncode != 0:
        raise SystemExit(
            "shim-windows-gap: scripts/shim-versions.py failed (%d), and its own words are below. It needs nm and the "
            "host libraries it names; run it by itself to see the same failure.\n%s"
            % (run.returncode, (run.stderr or run.stdout).strip())
        )
    report = os.path.join("target", "shim-build", "versions-report.txt")
    if not os.path.exists(report):
        raise SystemExit(
            "shim-windows-gap: scripts/shim-versions.py exited 0 and wrote no %s, so there is nothing to read; run it by "
            "itself and look at what it printed" % report
        )
    implemented, forwarded, trapped = set(), set(), set()
    for line in open(report, encoding="utf-8"):
        parts = line.split()
        if len(parts) != 2:
            continue
        kind, name = parts
        {"implemented": implemented, "forwarded": forwarded, "trapped": trapped}[kind].add(name)
    return implemented, forwarded, trapped


def main():
    guest = os.environ.get("SHIM_GUEST", "luanti")
    claimed = [line.strip() for line in open(IMPLEMENTED, encoding="utf-8") if line.strip()]
    required_implemented, forwarded, trapped = versions_report(guest)

    rust = rust_definitions(RUST_SRC)
    windows_c = set()
    for name in C_WINDOWS:
        windows_c |= c_definitions(os.path.join(C_DIR, name))
    linux_only = {}
    for name in C_LINUX_ONLY:
        for symbol in c_definitions(os.path.join(C_DIR, name)):
            linux_only[symbol] = name

    carried = rust | windows_c
    claimed_set = set(claimed)
    required = required_implemented | forwarded | trapped

    gap = [n for n in claimed if n in required_implemented and n not in carried]
    wait = [n for n in claimed if n not in required_implemented and n not in carried]
    unbuilt_anywhere = [n for n in claimed if n not in carried and n not in linux_only]

    print(
        "shim-windows-gap: %d names in implemented.txt; the %s guest requires %d at LIBC, of which the shim implements %d, "
        "forwards %d and traps %d"
        % (len(claimed), guest, len(required), len(required_implemented), len(forwarded), len(trapped))
    )
    print(
        "shim-windows-gap: the Windows link can carry %d of the %d: %d Rust #[no_mangle] definitions, %d C definitions from %s"
        % (len(claimed_set & carried), len(claimed), len(claimed_set & rust), len(claimed_set & windows_c), ", ".join(C_WINDOWS))
    )
    print(
        "shim-windows-gap: the gap - names the guest requires at LIBC that the Windows link cannot supply: %d"
        % len(gap)
    )
    for name in gap:
        print("  %s: %s" % (name, linux_only.get(name, "no definition in this tree")))
    print(
        "shim-windows-gap: names implemented.txt claims that the guest does not require at LIBC and the Windows link cannot "
        "supply, so they can wait: %d" % len(wait)
    )
    for name in wait:
        print("  %s: %s" % (name, linux_only.get(name, "no definition in this tree")))
    print(
        "shim-windows-gap: claimed names with no definition in this tree at all: %d%s"
        % (len(unbuilt_anywhere), (" (" + ", ".join(sorted(unbuilt_anywhere)) + ")") if unbuilt_anywhere else "")
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
