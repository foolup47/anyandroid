#!/usr/bin/env python3
"""A5 step 3: load the pinned `libluanti.so` against the shim built for its census, and read what the loader resolved.

    LD_LIBRARY_PATH=<soname dir>:<object dir> scripts/a5-luanti-load.py <libluanti.so> <libc++_shared.so> <census>

Why this reads relocation slots instead of asking `dlsym`: `dlsym` answers a different question and can be wrong in both
directions. It does not see a definition that carries only a non-default version, so a name the shim answers at bionic's
`LIBC` node comes back NULL although the guest's own relocation bound to it; and it happily returns the *host's*
`malloc` for `malloc`, which is not the address the guest's `malloc@LIBC` got. The slot the loader wrote is the fact
itself: for `R_X86_64_GLOB_DAT` and `R_X86_64_JUMP_SLOT` the value written is the resolved address, and for
`R_X86_64_64` it is that address plus the relocation's addend, so subtracting the addend recovers it
(docs/DECISIONS.md entry 488).

A zero in a slot is a name the loader resolved to address zero, which is the one way a name can be present in a census
and still not be there for a caller. This script counts those and prints their names; it does not decide which of them
matter.
"""
import ctypes
import os
import struct
import sys

SHT_DYNSYM = 11
SHT_RELA = 4
R_X86_64_64 = 1
R_X86_64_GLOB_DAT = 6
R_X86_64_JUMP_SLOT = 7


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
    out = []
    for index in range(e_shnum):
        at = e_shoff + index * e_shentsize
        fields = struct.unpack_from("<IIQQQQIIQQ", blob, at)
        out.append(dict(zip(("name", "type", "flags", "addr", "offset", "size", "link", "info", "align", "entsize"), fields)))
    return out


def dynsyms(blob, secs):
    syms = []
    for sec in secs:
        if sec["type"] != SHT_DYNSYM:
            continue
        entsize = sec["entsize"] or 24
        for index in range(sec["size"] // entsize):
            st_name, st_info, st_other, st_shndx, st_value, st_size = struct.unpack_from("<IBBHQQ", blob, sec["offset"] + index * entsize)
            syms.append({"name_off": st_name, "shndx": st_shndx, "value": st_value, "bind": st_info >> 4, "type": st_info & 0xF})
    return syms


def imports(path):
    """Every undefined symbol in `path` with the relocations that name it: {name: [(type, offset, addend)]}."""
    blob = open(path, "rb").read()
    secs = sections(blob)
    syms = dynsyms(blob, secs)
    strings = blob[secs[[s for s in secs if s["type"] == SHT_DYNSYM][0]["link"]]["offset"]:]
    out = {}
    for sec in secs:
        if sec["type"] != SHT_RELA:
            continue
        entsize = sec["entsize"] or 24
        for index in range(sec["size"] // entsize):
            r_offset, r_info, r_addend = struct.unpack_from("<QQq", blob, sec["offset"] + index * entsize)
            sym_index, r_type = r_info >> 32, r_info & 0xFFFFFFFF
            if sym_index == 0:
                continue
            sym = syms[sym_index]
            if sym["shndx"] != 0:
                continue
            end = strings.find(b"\0", sym["name_off"])
            name = strings[sym["name_off"]:end].decode("utf-8", "replace")
            out.setdefault(name, []).append((r_type, r_offset, r_addend))
    return out, syms, blob


def base_of(handle, syms, blob, secs):
    """The load address of the object `handle` opened, from a symbol it defines: dlsym(handle, name) - st_value."""
    strings = blob[secs[[s for s in secs if s["type"] == SHT_DYNSYM][0]["link"]]["offset"]:]
    tried = 0
    for sym in syms:
        if sym["shndx"] == 0 or sym["value"] == 0 or sym["type"] != 2 or sym["bind"] not in (1, 2):
            continue
        end = strings.find(b"\0", sym["name_off"])
        name = strings[sym["name_off"]:end].decode("utf-8", "replace")
        try:
            addr = ctypes.cast(getattr(handle, name), ctypes.c_void_p).value
        except AttributeError:
            tried += 1
            if tried > 200:
                break
            continue
        if addr:
            return addr - sym["value"], name
    return None, None


def which_library(addr, dladdr):
    info = DlInfo()
    if addr and dladdr(ctypes.c_void_p(addr), ctypes.byref(info)) and info.dli_fname:
        return os.path.basename(info.dli_fname.decode("utf-8", "replace"))
    return "(no library)"


def main():
    luanti_path, cxx_path, census_path = sys.argv[1], sys.argv[2], sys.argv[3]
    census = [line.strip() for line in open(census_path, encoding="utf-8") if line.strip() and not line.startswith("#")]

    try:
        libc = ctypes.CDLL(None)
        dladdr = libc.dladdr
    except AttributeError:
        dladdr = ctypes.CDLL("libdl.so.2").dladdr
    dladdr.argtypes = [ctypes.c_void_p, ctypes.POINTER(DlInfo)]
    dladdr.restype = ctypes.c_int

    try:
        handle = ctypes.CDLL(luanti_path, mode=os.RTLD_NOW)
    except OSError as error:
        print("a5 luanti load: the loader refused %s: %s" % (luanti_path, error))
        return 2
    print("a5 luanti load: the loader loaded %s" % luanti_path)

    lib_imports, lib_syms, lib_blob = imports(luanti_path)
    cxx_imports, cxx_syms, cxx_blob = imports(cxx_path)
    lib_secs, cxx_secs = sections(lib_blob), sections(cxx_blob)
    lib_base, lib_name = base_of(handle, lib_syms, lib_blob, lib_secs)
    cxx_handle = ctypes.CDLL(cxx_path, mode=os.RTLD_NOW)
    cxx_base, cxx_name = base_of(cxx_handle, cxx_syms, cxx_blob, cxx_secs)
    if lib_base is None or cxx_base is None:
        print("a5 luanti load: the load address of %s could not be read, so no slot can be read"
              % (luanti_path if lib_base is None else cxx_path))
        return 3
    print("a5 luanti load: load addresses %s %#x (from %s), %s %#x (from %s)"
          % (os.path.basename(luanti_path), lib_base, lib_name, os.path.basename(cxx_path), cxx_base, cxx_name))

    tally = {}
    zeros = []
    unreadable = []
    absent = []
    for name in census:
        relocs = [("lib", r) for r in lib_imports.get(name, [])] + [("cxx", r) for r in cxx_imports.get(name, [])]
        if not relocs:
            absent.append(name)
            continue
        address = None
        for which, (r_type, offset, addend) in relocs:
            base = lib_base if which == "lib" else cxx_base
            slot = ctypes.c_uint64.from_address(base + offset).value
            if r_type in (R_X86_64_GLOB_DAT, R_X86_64_JUMP_SLOT):
                address = slot
            elif r_type == R_X86_64_64:
                address = (slot - addend) & 0xFFFFFFFFFFFFFFFF
            else:
                continue
            if address:
                break
        if address is None:
            unreadable.append(name)
        elif address == 0:
            zeros.append(name)
        else:
            library = which_library(address, dladdr)
            tally[library] = tally.get(library, 0) + 1

    non_zero = sum(tally.values())
    print("a5 luanti load: %d names in the census, %d resolved to a non-zero address, %d to zero, %d with no relocation, %d of a kind this script cannot read"
          % (len(census), non_zero, len(zeros), len(absent), len(unreadable)))
    for library in sorted(tally, key=lambda k: (-tally[k], k)):
        print("a5 luanti load: resolved into %s: %d" % (library, tally[library]))
    for name in zeros:
        print("a5 luanti load: zero: %s" % name)
    for name in absent:
        print("a5 luanti load: no relocation: %s" % name)
    for name in unreadable:
        print("a5 luanti load: unreadable relocation: %s" % name)
    return 1 if (zeros or absent or unreadable) else 0


if __name__ == "__main__":
    sys.exit(main())
