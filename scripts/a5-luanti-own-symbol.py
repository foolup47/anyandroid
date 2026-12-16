#!/usr/bin/env python3
"""Which object's definition a name resolves to, for the names a row is about to call.

    LD_LIBRARY_PATH=<soname dir>:<object dir> scripts/a5-luanti-own-symbol.py <object> <name>...
    scripts/a5-luanti-own-symbol.py --st-value <object> <name>...

`--st-value` prints `<name> <hex st_value>` for names the object defines and loads nothing, so a row that needs a
definition's offset - to compute a load address from, say - reads it out of the object rather than typing it
(docs/DECISIONS.md entry 492).

Why: `dlsym` answers "what does this name mean in this handle's scope", which is not the same as "the object's own
definition". A dependency could answer a name the object only imports, and a row that then calls it would be measuring
someone else's code while its log says the app's. So this reads the object's own dynamic symbol table for a *defined*
entry, computes the object's load address from one, and requires `dlsym` to return exactly that definition's address. A
name the object does not define is a failure, and it is printed as one (docs/DECISIONS.md entry 491).
"""
import ctypes
import os
import struct
import sys

SHT_DYNSYM = 11


class DlInfo(ctypes.Structure):
    _fields_ = [
        ("dli_fname", ctypes.c_char_p),
        ("dli_fbase", ctypes.c_void_p),
        ("dli_sname", ctypes.c_char_p),
        ("dli_saddr", ctypes.c_void_p),
    ]


def sections(blob):
    e_shoff = struct.unpack_from("<Q", blob, 0x28)[0]
    e_shentsize = struct.unpack_from("<H", blob, 0x3A)[0]
    e_shnum = struct.unpack_from("<H", blob, 0x3C)[0]
    return [struct.unpack_from("<IIQQQQIIQQ", blob, e_shoff + i * e_shentsize) for i in range(e_shnum)]


def symbols(blob, secs):
    """name -> (st_shndx, st_value, st_info) for every entry in the dynamic symbol table."""
    out = {}
    for name_off, kind, flags, addr, offset, size, link, info, align, entsize in secs:
        if kind != SHT_DYNSYM:
            continue
        strings = blob[secs[link][4]:secs[link][4] + secs[link][5]]
        step = entsize or 24
        for index in range(size // step):
            st_name, st_info, st_other, st_shndx, st_value, st_size = struct.unpack_from("<IBBHQQ", blob, offset + index * step)
            if st_name == 0:
                continue
            end = strings.find(b"\0", st_name)
            out[strings[st_name:end].decode("utf-8", "replace")] = (st_shndx, st_value, st_info)
    return out


def main():
    want_values = sys.argv[1] == "--st-value"
    path = sys.argv[2] if want_values else sys.argv[1]
    wanted = sys.argv[3:] if want_values else sys.argv[2:]
    blob = open(path, "rb").read()
    secs = sections(blob)
    syms = symbols(blob, secs)
    if want_values:
        failures = 0
        for name in wanted:
            entry = syms.get(name)
            if entry is None or entry[0] == 0:
                print("a5 luanti own symbol: %s is not defined in %s" % (name, os.path.basename(path)))
                failures += 1
                continue
            print("%s %#x" % (name, entry[1]))
        return 1 if failures else 0
    try:
        libc = ctypes.CDLL(None)
        dladdr = libc.dladdr
    except AttributeError:
        dladdr = ctypes.CDLL("libdl.so.2").dladdr
    dladdr.argtypes = [ctypes.c_void_p, ctypes.POINTER(DlInfo)]
    dladdr.restype = ctypes.c_int
    handle = ctypes.CDLL(path, mode=os.RTLD_NOW)

    # The load address, from a defined function the object exports: dlsym(handle, name) - st_value.
    base = None
    for name, (shndx, value, info) in syms.items():
        if shndx == 0 or value == 0 or (info & 0xF) != 2:
            continue
        try:
            addr = ctypes.cast(getattr(handle, name), ctypes.c_void_p).value
        except AttributeError:
            continue
        if addr:
            base = addr - value
            break
    if base is None:
        print("a5 luanti own symbol: the load address of %s could not be read" % path)
        return 3

    failures = 0
    for name in wanted:
        entry = syms.get(name)
        if entry is None or entry[0] == 0:
            print("a5 luanti own symbol: %s is not defined in %s, so a call through it would reach another object's code"
                  % (name, os.path.basename(path)))
            failures += 1
            continue
        st_value = entry[1]
        try:
            addr = ctypes.cast(getattr(handle, name), ctypes.c_void_p).value
        except AttributeError:
            print("a5 luanti own symbol: %s is defined at %#x in %s and dlsym did not find it"
                  % (name, st_value, os.path.basename(path)))
            failures += 1
            continue
        info = DlInfo()
        where = "(no library)"
        if addr and dladdr(ctypes.c_void_p(addr), ctypes.byref(info)) and info.dli_fname:
            where = info.dli_fname.decode("utf-8", "replace")
        expected = base + st_value
        if addr == expected and os.path.realpath(where) == os.path.realpath(path):
            print("a5 luanti own symbol: %s is the object's own definition, at %#x = load address %#x + st_value %#x, in %s"
                  % (name, addr, base, st_value, os.path.basename(where)))
        else:
            print("a5 luanti own symbol: %s resolved to %#x in %s, and the object's own definition is at %#x"
                  % (name, addr, where, expected))
            failures += 1
    print("a5 luanti own symbol: %d of %d name(s) are the object's own definitions" % (len(wanted) - failures, len(wanted)))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
