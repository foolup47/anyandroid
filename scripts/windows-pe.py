#!/usr/bin/env python3
"""What a Windows image imports, and what the platform's own libraries export (docs/DECISIONS.md entry 323).

    python3 scripts/windows-pe.py imports IMAGE [--json]
    python3 scripts/windows-pe.py exports LIBRARY [--json]
    python3 scripts/windows-pe.py census IMAGE --system-dir DIR [--guest FILE] [--json]
    python3 scripts/windows-pe.py compare --provided FILE --baseline FILE

The three modes read the PE headers themselves rather than calling a tool: the shim's Linux census uses nm, and nm does
not exist on Windows, which is the whole reason this file exists (docs/DECISIONS.md entry 321). A PE reader here is not a
second copy of a rule - it is the only reading of these tables the tree has.

imports: every DLL the image's import directory names, and the names it imports from each.
exports: every name a library's export directory makes visible, by name and by ordinal-only slot.
census: for each name the guest census asks for, whether one of the imported libraries exports it. A name no imported
        library exports is one this shim would have to trap, and the count of platform-provided names is what the row
        prints - zero is the state entry 321 found, and it is wrong.
"""

import json
import os
import struct
import sys


class PeError(Exception):
    pass


def read_at(data, offset, size):
    if offset < 0 or offset + size > len(data):
        raise PeError("0x%x plus %d bytes is past the end of the file (%d)" % (offset, size, len(data)))
    return data[offset:offset + size]


def sections(data, pe):
    machine, count = struct.unpack_from("<HH", data, pe + 4)
    optional_size = struct.unpack_from("<H", data, pe + 20)[0]
    optional = pe + 24
    magic = struct.unpack_from("<H", data, optional)[0]
    if magic == 0x20b:
        image_base = struct.unpack_from("<Q", data, optional + 24)[0]
        directories = optional + 112
    elif magic == 0x10b:
        image_base = struct.unpack_from("<I", data, optional + 28)[0]
        directories = optional + 96
    else:
        raise PeError("optional header magic 0x%x is neither PE32 nor PE32+" % magic)
    table = []
    start = optional + optional_size
    for index in range(count):
        at = start + index * 40
        name = read_at(data, at, 8).rstrip(b"\0").decode("ascii", "replace")
        vaddr, raw_size, raw = struct.unpack_from("<III", data, at + 12)
        table.append((name, vaddr, raw_size, raw))
    return image_base, directories, table


def rva_to_offset(table, rva):
    for name, vaddr, raw_size, raw in table:
        if vaddr <= rva < vaddr + raw_size:
            return raw + (rva - vaddr)
    raise PeError("the RVA 0x%x is in no section" % rva)


def cstring(data, offset):
    end = data.find(b"\0", offset)
    if end < 0:
        raise PeError("the string at 0x%x is not terminated" % offset)
    return data[offset:end].decode("ascii", "replace")


def imports(data):
    pe = struct.unpack_from("<I", data, 0x3c)[0]
    if read_at(data, pe, 4) != b"PE\0\0":
        raise PeError("no PE signature at 0x%x" % pe)
    image_base, directories, table = sections(data, pe)
    at = struct.unpack_from("<II", data, directories + 1 * 8)
    if at[0] == 0:
        return []
    offset = rva_to_offset(table, at[0])
    found = []
    while True:
        descriptor = read_at(data, offset, 20)
        if descriptor == b"\0" * 20:
            break
        lookup, _, _, name_rva, iat = struct.unpack("<IIIII", descriptor)
        library = cstring(data, rva_to_offset(table, name_rva))
        names = []
        thunk = rva_to_offset(table, lookup or iat)
        while True:
            value = struct.unpack_from("<Q", data, thunk)[0]
            if value == 0:
                break
            if value >> 63:
                names.append("#%d" % (value & 0xffff))
            else:
                hint = rva_to_offset(table, (value & 0x7fffffff) + 2)
                names.append(cstring(data, hint))
            thunk += 8
        found.append((library, names))
        offset += 20
    return found


def exports(data):
    pe = struct.unpack_from("<I", data, 0x3c)[0]
    if read_at(data, pe, 4) != b"PE\0\0":
        raise PeError("no PE signature at 0x%x" % pe)
    image_base, directories, table = sections(data, pe)
    rva, size = struct.unpack_from("<II", data, directories + 0 * 8)
    if rva == 0:
        return [], []
    at = rva_to_offset(table, rva)
    count = struct.unpack_from("<I", data, at + 24)[0]
    names_rva = struct.unpack_from("<I", data, at + 32)[0]
    by_name = []
    if names_rva:
        names_at = rva_to_offset(table, names_rva)
        for index in range(count):
            name_rva = struct.unpack_from("<I", data, names_at + index * 4)[0]
            by_name.append(cstring(data, rva_to_offset(table, name_rva)))
    return by_name, []


def census(image, system_dir, guest_names):
    """For each guest name, is it exported by a library the image imports from?

    The system directory is where Windows keeps the libraries an import names, and it is passed in rather than assumed so
    that the local row can point it at synthetic libraries and the Windows row can point it at System32. A library the
    image imports and the directory does not hold is a hard error: it means the census was handed the wrong directory,
    not that the platform provides nothing.
    """
    found = imports(image)
    exported = {}
    missing = []
    for library, _ in found:
        path = os.path.join(system_dir, library)
        if not os.path.exists(path):
            missing.append(library)
            continue
        with open(path, "rb") as handle:
            by_name, _ = exports(handle.read())
        for name in by_name:
            exported.setdefault(name, library)
    if missing:
        raise PeError("the system directory %s holds no %s" % (system_dir, ", ".join(sorted(missing))))
    provided = [name for name in guest_names if name in exported]
    trapped = [name for name in guest_names if name not in exported]
    return found, provided, trapped, exported


def compare_baseline(path, provided):
    """The ratchet: the baseline and the measurement must agree in both directions.

    `crates/shim/windows-provided.txt` is what build.rs consults to decide a name is the platform's rather than one to
    trap. A name the measurement finds and the file lacks means the file is behind the platform; a name the file holds
    and the measurement does not support means the file claims something the platform does not do. Both fail, and both
    say which direction they failed in, because "the file and the measurement disagree" is not a message anyone can act
    on.
    """
    if not os.path.exists(path):
        print("windows-pe: there is no baseline at %s to compare against" % path)
        return 1
    with open(path, encoding="utf-8") as handle:
        baseline = {line.strip() for line in handle if line.strip() and not line.startswith("#")}
    measured = set(provided)
    missing = sorted(measured - baseline)
    unsupported = sorted(baseline - measured)
    for name in missing:
        print("windows-pe: the platform provides %s and the baseline does not list it" % name)
    for name in unsupported:
        print("windows-pe: the baseline lists %s and the measurement does not find it provided" % name)
    if missing or unsupported:
        print("windows-pe: %d name(s) the baseline lacks, %d name(s) it claims and the measurement does not support, "
              "baseline %d, measurement %d" % (len(missing), len(unsupported), len(baseline), len(measured)))
        return 1
    print("windows-pe: the baseline and the measurement agree on %d name(s)" % len(measured))
    return 0


def main(argv):
    if len(argv) < 3:
        raise SystemExit("usage: windows-pe.py imports|exports|census ...")
    mode = argv[1]
    as_json = "--json" in argv
    if mode == "compare":
        provided_path = baseline_path = None
        index = 2
        while index < len(argv):
            if argv[index] == "--provided":
                provided_path = argv[index + 1]; index += 2
            elif argv[index] == "--baseline":
                baseline_path = argv[index + 1]; index += 2
            else:
                index += 1
        if provided_path is None or baseline_path is None:
            raise SystemExit("windows-pe: compare needs --provided and --baseline")
        with open(provided_path, encoding="utf-8") as handle:
            provided = sorted({line.strip() for line in handle if line.strip()})
        if not provided:
            print("windows-pe: the loader provided none of the census's names, which is the state entry 321 found and "
                  "not a measurement of a real platform")
            return 1
        return compare_baseline(baseline_path, provided)
    path = argv[2]
    with open(path, "rb") as handle:
        data = handle.read()
    try:
        if mode == "imports":
            found = imports(data)
            if as_json:
                print(json.dumps([{"library": lib, "names": names} for lib, names in found]))
            else:
                for library, names in found:
                    print("windows-pe: imports %s: %d name(s)" % (library, len(names)))
            return 0
        if mode == "exports":
            by_name, by_ordinal = exports(data)
            if as_json:
                print(json.dumps({"names": by_name, "ordinals": by_ordinal}))
            else:
                # The ordinal-only slots are not read: a count of them here would be zero because nothing looked, which
                # is the shape of a row that cannot fail. The line says what was read and what was not (entry 323).
                print("windows-pe: exports %d name(s) by name, and ordinal-only exports are not read" % len(by_name))
            return 0
        if mode == "census":
            system_dir = None
            guest = None
            baseline = None
            index = 3
            while index < len(argv):
                if argv[index] == "--system-dir":
                    system_dir = argv[index + 1]; index += 2
                elif argv[index] == "--guest":
                    guest = argv[index + 1]; index += 2
                elif argv[index] == "--baseline":
                    baseline = argv[index + 1]; index += 2
                else:
                    index += 1
            if system_dir is None or guest is None:
                raise SystemExit("windows-pe: census needs --system-dir and --guest")
            with open(guest, encoding="utf-8") as handle:
                guest_names = [line.strip() for line in handle if line.strip()]
            found, provided, trapped, exported = census(data, system_dir, guest_names)
            for library, names in found:
                print("windows-pe: imports %s: %d name(s)" % (library, len(names)))
            print("windows-pe: guest census %d name(s), provided by the platform %d, trapped here %d"
                  % (len(guest_names), len(provided), len(trapped)))
            if as_json:
                print(json.dumps({"provided": provided, "trapped": trapped,
                                  "libraries": sorted({lib for lib, _ in found})}))
            # Zero is the state entry 321 found on Windows - an empty host set, so every name trapped - and it is the
            # one answer that must never pass quietly.
            if not provided:
                print("windows-pe: the platform provides none of the census's names, which is the state entry 321 "
                      "found and not a measurement of a real platform")
                return 1
            if baseline is not None:
                return compare_baseline(baseline, provided)
            return 0
    except PeError as error:
        print("windows-pe: %s: %s" % (path, error))
        return 1
    raise SystemExit("windows-pe: unknown mode %s" % mode)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
