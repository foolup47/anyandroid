#!/usr/bin/env python3
"""For every name in the A5 census, what the host's own tables say the name is: a function, a data object, or nothing.

    scripts/a5-data-symbols.py [--census PATH] [--implemented PATH] [--guest PATH] [--lib PATH ...]

The shim's build census (crates/shim/build.rs) counts a name as "left to the host" when the host's nm tables have the
name at all. It does not say what the name is there, and that is the difference between a forward that works and one
that does silent damage: a guest that imports `__sF` and receives the address of a host function reads a FILE object
out of machine code. This reads the host's dynamic symbol tables with `readelf` and reports, per name, whether the host
answers it as a function (FUNC/IFUNC), as a data object (OBJECT), or not at all, so the names that must be implemented
rather than forwarded are visible as a class rather than as a suspicion.

The population is the A5 target - `libluanti.so` and `libc++_shared.so`, the census the shim is built against - and the
row says so in its output. It is not libmain.so's 348 (entry 338) and the two are never added together.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

CENSUS = "crates/shim/census/luanti.symbols.txt"
IMPLEMENTED = "crates/shim/implemented.txt"
GUEST = "crates/shim/census/luanti.guest-provided.txt"

# The host libraries a guest's imports could be answered by on this platform. libc, libm and libdl are the three the
# census says the objects reference through a version node.
HOST_LIBRARIES = ["libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0", "librt.so.1", "libgcc_s.so.1", "libz.so.1"]

# Names the guest may import under a bionic spelling that a host either spells differently or does not have. Forwarding
# one of these by name is the silent-damage case this row exists to count.
ALIASES = {
    "__errno": "__errno_location",
    "__sF": "",
    "strlcpy": "",
    "strlcat": "",
    "arc4random": "",
    "arc4random_buf": "",
    "arc4random_uniform": "",
    "__ctype_get_mb_cur_max": "__ctype_get_mb_cur_max",
    "__cxa_thread_atexit_impl": "__cxa_thread_atexit_impl",
}

# Num: Value Size Type Bind Vis Ndx Name - the Ndx is a section index or UND, and a UND entry is a name the library
# imports rather than one it defines, so it is not an answer to anything.
SYMBOL = re.compile(r"^\s*\d+:\s+[0-9a-fA-F]+\s+\d+\s+(\w+)\s+\w+\s+\w+\s+(\S+)\s+(\S+)")


def names(path):
    found = []
    for line in Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        found.append(line.split()[0])
    return found


def library_path(soname):
    try:
        out = subprocess.run(["ldconfig", "-p"], capture_output=True, text=True, encoding="utf-8", check=True).stdout
    except (OSError, subprocess.CalledProcessError):
        return None
    for line in out.splitlines():
        if soname + " " in line or line.rstrip().endswith(soname):
            path = line.split("=>")[-1].strip()
            if path.endswith(soname):
                return path
    return None


def host_table(libraries):
    """{name: (kind, library)} from the host's own dynamic symbol tables, first library in the list winning."""
    table = {}
    read = []
    for soname in libraries:
        path = library_path(soname)
        if path is None:
            continue
        try:
            out = subprocess.run(["readelf", "--dyn-syms", "-W", path], capture_output=True, text=True, encoding="utf-8", check=True).stdout
        except (OSError, subprocess.CalledProcessError):
            continue
        read.append(f"{soname} {path}")
        for line in out.splitlines():
            match = SYMBOL.match(line)
            if not match:
                continue
            kind, section, name = match.group(1), match.group(2), match.group(3)
            if section == "UND":
                continue
            name = name.split("@")[0]
            if kind in ("FUNC", "IFUNC", "OBJECT") and name not in table:
                table[name] = (kind, soname)
    return table, read


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--census", default=CENSUS)
    parser.add_argument("--implemented", default=IMPLEMENTED)
    parser.add_argument("--guest", default=GUEST)
    parser.add_argument("--lib", action="append", default=None)
    arguments = parser.parse_args()

    population = names(arguments.census)
    ours = set(names(arguments.implemented))
    guest = set(names(arguments.guest))
    table, read = host_table(arguments.lib or HOST_LIBRARIES)

    print(f"a5 data symbols: population {len(population)} name(s), the A5 census ({arguments.census})")
    # Which image answered. The host is the one part of this tree nobody pins, and a row that asserts something about it
    # without saying which host it was reads as wrong on the next image (docs/DECISIONS.md entry 344).
    try:
        version = subprocess.run(["ldd", "--version"], capture_output=True, text=True, encoding="utf-8", check=True).stdout.splitlines()[0].strip()
    except (OSError, subprocess.CalledProcessError, IndexError):
        version = "unknown"
    print(f"a5 data symbols: host C library {version}")
    for line in read:
        print(f"a5 data symbols: host table {line}")

    classes = {"shim": 0, "guest": 0, "host-func": 0, "host-data": 0, "nothing": 0}
    host_data = []
    for name in population:
        if name in ours:
            classes["shim"] += 1
        elif name in guest:
            classes["guest"] += 1
        elif name in table:
            kind = table[name][0]
            if kind == "OBJECT":
                classes["host-data"] += 1
                host_data.append((name, table[name][1]))
            else:
                classes["host-func"] += 1
        else:
            classes["nothing"] += 1

    print(f"a5 data symbols: implemented by the shim {classes['shim']}")
    print(f"a5 data symbols: provided by the guest {classes['guest']}")
    print(f"a5 data symbols: answered by the host as a function {classes['host-func']}")
    print(f"a5 data symbols: answered by the host as a data object {classes['host-data']}")
    print(f"a5 data symbols: answered by nothing {classes['nothing']}")

    # Traps are counted separately from implementations, because a declared trap resolves and a stub does not work:
    # only the implementation count has to shrink (docs/DECISIONS.md entry 344). The GL group is the declared-trap
    # class - 76 names whose answer is a trap that aborts naming the symbol if it is ever entered, rather than a zero a
    # guest could act on - and the rest is the backlog.
    trapped = [name for name in population if name not in ours and name not in guest and name not in table]
    gl_traps = [name for name in trapped if name.startswith(("gl", "egl"))]
    print(f"a5 data symbols: of the {len(trapped)} trapped, {len(gl_traps)} are declared GL traps and {len(trapped) - len(gl_traps)} are the implementation backlog")

    print(f"a5 data symbols: {len(host_data)} name(s) the host answers as data:")
    for name, soname in host_data[:20]:
        print(f"  {name} ({soname})")

    # The alias family, with the shim's own disposition beside the host's answer. The disposition is the first thing
    # a reader needs: three of these are implemented here already, and a line that says "it has to be implemented"
    # without saying whether it is implemented is a line that reads as work to do when there is none
    # (docs/DECISIONS.md entry 343).
    def disposition(name):
        if name in ours:
            return "implemented by the shim"
        if name in guest:
            return "provided by the guest"
        if name in table:
            return "forwarded to the host"
        return "trapped here"

    print("a5 data symbols: the alias family, with the shim's disposition and the host's answer:")
    for name in sorted(ALIASES):
        if name not in population:
            print(f"  {name}: not imported by this population")
            continue
        alias = ALIASES[name]
        where = table.get(name)
        if where:
            answer = f"the host has it as {where[0]} in {where[1]}"
        elif alias and alias in table:
            answer = f"the host's spelling is {alias} (present, as {table[alias][0]})"
        elif alias:
            answer = f"the host's spelling is {alias} (absent)"
        else:
            answer = "the host has no equivalent"
        print(f"  {name}: imported, {disposition(name)}; {answer}")

    total = sum(classes.values())
    print(f"a5 data symbols: {total} name(s) classified, and the classes add up to {total} of {len(population)}")
    if total != len(population):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
