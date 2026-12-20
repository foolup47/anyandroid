#!/usr/bin/env python3
"""Which exported entry points reach a CallStatic* through the JNI table.

The defect this answers: the guest's JNI call path completed with every entry answered, and the static calls it recorded
were still zero. A completion therefore says nothing about whether the object ever calls back into Java - that depends on
which entry point is driven, not on the environment. So the question is asked of the object's own code: for each
`Java_*` export, does any instruction inside it call through the table at the offset of a `CallStatic*` entry?

A call through the table is `call *0x<offset>(%r<base>)`, and the offset is the entry's index times eight. The
`CallStatic*` family is entries 114 to 143, the typed calls from `CallStaticObjectMethod` to `CallStaticVoidMethodA`, so
the offsets are 0x390 to 0x478.

Usage: scripts/jni-call-paths.py <object> [--disassembly FILE] [--limit N]
The object's exports come from `objdump -T`; the disassembly from `objdump -d --no-show-raw-insn`, read from a file when
one is given so a caller can run objdump once.
"""
import re
import subprocess
import sys

CALL = re.compile(r"call\s+\*0x([0-9a-f]+)\(%r[a-z0-9]+\)")
FIRST, LAST = 114, 143


def exports(path, prefix="Java_"):
    """Every dynamic symbol whose name starts with `prefix`; `prefix=""` answers all of them."""
    out = subprocess.run(["objdump", "-T", path], capture_output=True, text=True, encoding="utf-8", check=True).stdout
    found = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) < 7 or not parts[-1].startswith(prefix):
            continue
        try:
            address = int(parts[0], 16)
            size = int(parts[4], 16)
        except (ValueError, IndexError):
            continue
        found.append((address, size, parts[-1]))
    return sorted(found)


def symbols_with_sizes(path):
    """Every symbol with a size, from `objdump -t`, so an address can be named even when it is not an export."""
    out = subprocess.run(["objdump", "-t", path], capture_output=True, text=True, encoding="utf-8", check=True).stdout
    found = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) < 6 or not re.fullmatch(r"[0-9a-f]+", parts[0]):
            continue
        try:
            address = int(parts[0], 16)
            size = int(parts[4], 16)
        except (ValueError, IndexError):
            continue
        # `objdump -t` writes a static symbol's size without the leading zeros a dynamic one carries, so a size field of
        # "5" is a size and not an index (docs/DECISIONS.md entry 395).
        if size:
            found.append((address, size, parts[-1]))
    return sorted(found)


def disassembly(path, given):
    if given:
        with open(given, encoding="utf-8") as handle:
            return handle.read().splitlines()
    out = subprocess.run(
        ["objdump", "-d", "--no-show-raw-insn", path], capture_output=True, text=True, encoding="utf-8", check=True
    ).stdout
    return out.splitlines()


def main():
    argv = sys.argv[1:]
    if not argv:
        print(__doc__)
        return 2
    path = argv[0]
    given = None
    limit = 10
    if "--disassembly" in argv:
        given = argv[argv.index("--disassembly") + 1]
    if "--limit" in argv:
        limit = int(argv[argv.index("--limit") + 1])
    table = exports(path)
    if not table:
        print("jni-call-paths: the object exports no Java_* symbol, so nothing can be driven")
        return 1
    lines = disassembly(path, given)
    # One pass over the disassembly, bucketed by the export whose range holds the instruction's address.
    starts = [entry[0] for entry in table]
    hits = {entry[2]: [] for entry in table}
    import bisect

    for line in lines:
        match = re.match(r"^\s*([0-9a-f]+):", line)
        if match is None:
            continue
        address = int(match.group(1), 16)
        index = bisect.bisect_right(starts, address) - 1
        if index < 0:
            continue
        start, size, name = table[index]
        if address >= start + size:
            continue
        call = CALL.search(line)
        if call is None:
            continue
        offset = int(call.group(1), 16)
        if offset % 8:
            continue
        entry = offset // 8
        if FIRST <= entry <= LAST:
            hits[name].append(entry)
    reaching = {name: entries for name, entries in hits.items() if entries}
    print(
        "jni-call-paths: %d Java_* export(s) in %s, %d of them reach a CallStatic* entry (entries %d to %d)"
        % (len(table), path, len(reaching), FIRST, LAST)
    )
    for name, entries in sorted(reaching.items(), key=lambda item: (-len(item[1]), item[0]))[:limit]:
        distinct = sorted(set(entries))
        print("jni-call-paths: %s calls %s" % (name, ", ".join("entry %d" % e for e in distinct)))
    if not reaching:
        print("jni-call-paths: no export reaches a CallStatic* through the table")
    if "--all" in argv:
        # Where the family is reached at all, and by which function, named from the object's own symbol table: an export
        # that reaches it and a thunk that does are different answers to "does the object call back into Java"
        # (docs/DECISIONS.md entry 395).
        symbols = symbols_with_sizes(path)
        starts = [entry[0] for entry in symbols]
        everywhere = {}
        for line in lines:
            match = re.match(r"^\s*([0-9a-f]+):", line)
            if match is None:
                continue
            address = int(match.group(1), 16)
            call = CALL.search(line)
            if call is None:
                continue
            offset = int(call.group(1), 16)
            if offset % 8:
                continue
            entry = offset // 8
            if not FIRST <= entry <= LAST:
                continue
            index = bisect.bisect_right(starts, address) - 1
            name = "(no symbol)"
            if index >= 0 and address < symbols[index][0] + symbols[index][1]:
                name = symbols[index][2]
            everywhere.setdefault(name, []).append(entry)
        print(
            "jni-call-paths: %d call site(s) reach the family anywhere in the object, in %d function(s)"
            % (sum(len(v) for v in everywhere.values()), len(everywhere))
        )
        for name, entries in sorted(everywhere.items(), key=lambda item: -len(item[1])):
            print(
                "jni-call-paths: %s: %d site(s), entries %s"
                % (name, len(entries), ", ".join(str(e) for e in sorted(set(entries))))
            )
    if "--entries-of" in argv:
        # Which table entries one function calls, by the same rule: the answer for the function the probe actually drives
        # (docs/DECISIONS.md entry 395).
        wanted = argv[argv.index("--entries-of") + 1]
        found = [entry for entry in table if entry[2] == wanted]
        if not found:
            # `JNI_OnLoad` is a static symbol rather than a dynamic export, so it is found in the symbol table when the
            # export list does not hold it (docs/DECISIONS.md entry 395).
            found = [entry for entry in symbols_with_sizes(path) if entry[2] == wanted]
        if not found:
            found = [entry for entry in exports(path, "") if entry[2] == wanted]
        if not found:
            print("jni-call-paths: %s is not an export of this object" % wanted)
            return 1
        start, size, name = found[0]
        entries = []
        for line in lines:
            match = re.match(r"^\s*([0-9a-f]+):", line)
            if match is None:
                continue
            address = int(match.group(1), 16)
            if not start <= address < start + size:
                continue
            call = CALL.search(line)
            if call is None:
                continue
            offset = int(call.group(1), 16)
            if offset % 8 == 0:
                entries.append(offset // 8)
        print(
            "jni-call-paths: %s at 0x%x, %d byte(s): calls table entries %s"
            % (name, start, size, ", ".join(str(e) for e in sorted(set(entries))) or "none")
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
