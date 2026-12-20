#!/usr/bin/env python3
"""Write crates/shim/census/<guest>.guest-provided.txt: the census names the guest's own objects define.

A name the guest's own libraries export is neither ours to forward nor ours to trap. It resolves inside the guest's
own set, and a shim that exported it would sit in the guest's own resolution path for its own C++ runtime - the shim
is loaded under nine names (docs/NATIVE_SHIM_PLAN.md, section 6a).

Derived the same way the host set is: `nm -D --defined-only` on the objects, the same parse. The objects are the two
x86_64 libraries of the pinned APK, and they are not committed:

  libluanti.so      23c24e3181557f2281ffeb6e3a83a834fcf46eeb33992cdf16d19da8162d20b2  20555728 bytes
  libc++_shared.so  39faf2d59346e65a18980f207794fab2f1faff8a8de3f087b8319a181fa16fbd   1390752 bytes

Usage: scripts/shim-guest-provided.py libluanti.so libc++_shared.so
"""
import os
import subprocess
import sys


def defined(path):
    run = subprocess.run(["nm", "-D", "--defined-only", path], capture_output=True, text=True, encoding="utf-8")
    if run.returncode != 0:
        raise SystemExit("shim-guest-provided: nm -D --defined-only %s failed (%d): %s" % (path, run.returncode, run.stderr.strip()))
    names = set()
    for line in run.stdout.splitlines():
        f = line.split()
        if len(f) >= 3:
            names.add(f[2].split("@")[0])
    return names


def main(argv):
    if len(argv) < 3:
        raise SystemExit(__doc__.strip().splitlines()[-1])
    guest = set()
    for path in argv[1:]:
        got = defined(path)
        print("shim-guest-provided: %s defines %d names" % (path, len(got)))
        guest |= got
    guest = os.environ.get("SHIM_GUEST", "luanti")
    census = [l.strip() for l in open("crates/shim/census/%s.symbols.txt" % guest, encoding="utf-8")
              if l.strip() and not l.startswith("#")]
    shared = sorted(set(census) & guest)
    # The header travels with the list: this file is a snapshot tied to those two objects, it is committed, and it
    # outlives the context that produced it. A reader should not have to run anything to learn what it came from.
    import hashlib
    header = ["# Derived by scripts/shim-guest-provided.py; do not edit.",
              "# The census names the guest's own objects define, from nm -D --defined-only."]
    for path in argv[1:]:
        b = open(path, "rb").read()
        header.append("# %-16s %s %d bytes" % (os.path.basename(path), hashlib.sha256(b).hexdigest(), len(b)))
    header.append("# %d of %d census names" % (len(shared), len(census)))
    out = "crates/shim/census/%s.guest-provided.txt" % guest
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(header) + "\n" + "\n".join(shared) + "\n")
    print("shim-guest-provided: census %d names, defined by the guest %d, written to %s" % (len(census), len(shared), out))


if __name__ == "__main__":
    main(sys.argv)
