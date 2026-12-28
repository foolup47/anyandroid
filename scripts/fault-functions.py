#!/usr/bin/env python3
"""Name the function behind every `module + 0xoffset` a fault record carries, from the maps the Windows links write.

The fault handler reports the faulting instruction and the words on the stack as `<path> + 0x<offset>`, and on a Linux host
none of those offsets can be turned into a name: the images are built only where the Windows link succeeds. Each link now
writes a symbol map beside its image (`/MAP`), so the map and the image cannot disagree about where a function starts, and
this script reads the record rather than the loader resolving names, because a mistake inside a load can break the load
(docs/DECISIONS.md entry 780).

It differs from `scripts/shim-map-lookup.py` in what it takes: that one is given a map and one offset, and is used by the row
that prints a single fault line. This one is given a whole record, finds every module and offset in it, and resolves each
against the map beside that module. A record whose module has no map is not left as a bare offset and is not silently
skipped: the line says the map was not found, at the path it looked at.

The pattern covers every image a record can name - `.exe`, `.dll`, `.so` and `.dylib` - because a pattern that covered only
the two Windows extensions would drop a `[in libc++_shared.so + 0xfbe00]` pair from the output entirely, and an absent pair
is the one thing this script exists to prevent. Only the harness images and the shim have maps the links write; a shared
object's pair is therefore always reported as unresolved, by name, rather than disappearing.

usage: fault-functions.py <fault log> [--maps DIR]...
Prints one line per module, then one line per offset:
  `fault functions: anyandroid_shim.dll + 0x3a76 is atomic_compare_exchange + 0x6, by the map at <path>`
  `fault functions: the map for p0_control.exe was not found at <path>, so its 2 offset(s) stay offsets: 0xc3214, 0xb8a04`
  `fault functions: the record holds no module and offset pair, so nothing is resolved`
"""
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LOOKUP = os.path.join(HERE, "shim-map-lookup.py")

# A module and an offset, as the handler writes them: a Windows path with either separator, a bare file name, and the
# offset in hex. Both forms in the record match: `which is <path> + 0x...` for the call, `[in <path> + 0x...]` for a word
# on the stack.
PAIR = re.compile(
    r"([A-Za-z]:[\\/][^\s\[\]]+?\.(?:exe|dll|so|dylib)"
    r"|/[^\s\[\]]+?\.(?:exe|dll|so|dylib)"
    r"|[^\s\\/\[\]]+?\.(?:exe|dll|so|dylib)) \+ 0x([0-9a-fA-F]+)"
)


def load_lookup():
    """The one parser of MSVC map rows in this tree, imported rather than copied: a second copy is a second thing to fix."""
    spec = importlib.util.spec_from_file_location("shim_map_lookup", LOOKUP)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# The three kinds of address a record can carry, told apart by the words the handler writes before them. The exception's
# instruction pointer is where the fault happened; the operand address is what the instruction wrote; and a `[in ...]` pair
# is a word on the stack. A stack word that happens to fall inside a module is not a fault function: printing it as one is
# how `luanti_value.exe + 0xc3a74` came to be quoted as the site of a fault when it is a `90 nop` in std's own I/O path
# (docs/DECISIONS.md entry 849).
STACK = re.compile(r"\[in ")
INSTRUCTION = re.compile(r"which is ")
KIND_INSTRUCTION = "the faulting instruction"
KIND_STACK = "a stack word"
KIND_UNKNOWN = "an address whose kind the record does not say"


def kind_of(text, start):
    """Which of the three kinds the pair at `start` is, from the words the handler wrote before it."""
    before = text[max(0, start - 64):start]
    if STACK.search(before):
        return KIND_STACK
    if INSTRUCTION.search(before):
        return KIND_INSTRUCTION
    return KIND_UNKNOWN


def pairs(text):
    """[(module, offset, kind)] in the order the record holds them, one entry per occurrence."""
    found = []
    for match in PAIR.finditer(text):
        found.append((match.group(1), int(match.group(2), 16), kind_of(text, match.start())))
    return found


def map_for(module, extra):
    """The map that belongs to this module, or None. The map the link writes is the image path with `.map` appended, so the
    path the record carries is tested first; the search directories are for a record whose module path is the runner's and
    whose map was downloaded somewhere else."""
    candidates = [module + ".map"]
    base = os.path.basename(module)
    for directory in extra:
        candidates.append(os.path.join(directory, base + ".map"))
    for candidate in candidates:
        if os.path.isfile(candidate):
            return candidate
    return None


def report(text, extra):
    found = pairs(text)
    if not found:
        print("fault functions: the record holds no module and offset pair, so nothing is resolved")
        return 0
    lookup = load_lookup()
    by_module = {}
    for module, offset, kind in found:
        by_module.setdefault(module, []).append((offset, kind))
    unresolved = 0
    for module in by_module:
        offsets = by_module[module]
        path = map_for(module, extra)
        name = os.path.basename(module)
        if path is None:
            unresolved += len(offsets)
            print(
                "fault functions: the map for {} was not found at {}, so its {} offset(s) stay offsets: {}".format(
                    name, module + ".map", len(offsets), ", ".join("0x{:x}".format(o) for o, _ in offsets)
                )
            )
            continue
        for offset, kind in offsets:
            answer = lookup.lookup(path, offset)
            # The kind leads the line, so the line a reader quotes as the fault site is the one that says it is the faulting
            # instruction, and a stack word says so in the same breath (docs/DECISIONS.md entry 849).
            print(
                "fault functions: {} {} + 0x{:x} is {}, by the map at {}".format(
                    kind, name, offset, answer, path
                )
            )
    if unresolved:
        print("fault functions: {} offset(s) of {} are unresolved because no map was beside the module".format(
            unresolved, len(found)))
    return 0


SELF_TEST_MAP = """ anyandroid_shim

 Preferred load address is 0000000180000000

  Address         Publics by Value              Rva+Base               Lib:Object

 0000:00000000       ___guard_fids_table        0000000000000000     <absolute>
 0001:00001000       _DllMainCRTStartup         0000000180001000 f   libvcruntime:crtexe.obj
 0001:00002000       shim_answer_public         0000000180002000 f   anyandroid_shim:windows.obj
"""


def self_test():
    """A record written here, against a map written here: one module with a map and one without, so both lines are read."""
    import tempfile

    failures = 0
    with tempfile.TemporaryDirectory() as directory:
        shim_map = os.path.join(directory, "anyandroid_shim.dll.map")
        with open(shim_map, "w", encoding="utf-8") as out:
            out.write(SELF_TEST_MAP)
        record = (
            "loader fault: code 0xc0000005, instruction at 0x7ff6, write of address 0x7ff691cb5800, "
            "which is {}/anyandroid_shim.dll + 0x2010\n".format(directory)
            + "loader fault: stack 0x7ff6 [in {}/luanti_value.exe + 0xc3214]\n".format(directory)
            + "loader fault: stack 0x7ff6 [in {}/anyandroid_shim.dll + 0x2010]\n".format(directory)
            + "loader fault: stack 0x7ff6 [in {}/libc++_shared.so + 0xfbe00]\n".format(directory)
        )
        lines = []
        import io
        import contextlib

        buffer = io.StringIO()
        with contextlib.redirect_stdout(buffer):
            report(record, [])
        lines = buffer.getvalue().splitlines()
        wanted = [
            ("the faulting instruction anyandroid_shim.dll + 0x2010 is shim_answer_public + 0x10", "the faulting instruction, labelled as the fault site"),
            ("a stack word anyandroid_shim.dll + 0x2010 is shim_answer_public + 0x10", "a stack word inside a module with a map, labelled as a stack word and not as the fault site"),
            ("the map for luanti_value.exe was not found at", "a module whose map is absent, said by name"),
            ("the map for libc++_shared.so was not found at", "a shared object, whose map will never exist, named rather than dropped"),
            ("2 offset(s) of 4 are unresolved", "the count of offsets the absences leave unresolved"),
        ]
        for needle, why in wanted:
            if any(needle in line for line in lines):
                print("fault functions: {}: {}".format(why, needle))
            else:
                print("fault functions: FAILED: {}: no line held {!r}; the lines were: {}".format(why, needle, lines))
                failures += 1
        buffer = io.StringIO()
        with contextlib.redirect_stdout(buffer):
            report("no module and offset in this line\n", [])
        if "holds no module and offset pair" in buffer.getvalue():
            print("fault functions: a record with no pair says so rather than printing nothing")
        else:
            print("fault functions: FAILED: a record with no pair printed {!r}".format(buffer.getvalue()))
            failures += 1
    if failures:
        print("fault functions: {} case(s) failed".format(failures))
        return 1
    print("fault functions: a record resolves against the map beside its module, an absent map is named, and an empty record says so")
    return 0


def main(argv):
    if len(argv) == 2 and argv[1] == "--self-test":
        return self_test()
    if len(argv) < 2:
        print("usage: fault-functions.py <fault log> [--maps DIR]...", file=sys.stderr)
        return 2
    extra = []
    rest = argv[2:]
    while rest:
        flag = rest.pop(0)
        if flag == "--maps" and rest:
            extra.append(rest.pop(0))
        else:
            print("fault functions: {} is not an option this script takes".format(flag), file=sys.stderr)
            return 2
    path = argv[1]
    try:
        with open(path, encoding="utf-8", errors="replace") as handle:
            text = handle.read()
    except OSError as error:
        print("fault functions: {} could not be read: {}".format(path, error), file=sys.stderr)
        return 2
    return report(text, extra)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
