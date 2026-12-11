#!/usr/bin/env python3
"""Find the landing pad a compiled function's own LSDA gives for a program counter, and resolve its action chain.

This reads language-specific data: it says which call site a program counter falls in, where that call site lands,
which type filter the action names and which type that filter resolves to. It does not run a personality routine,
does not search a stack and does not transfer control anywhere.

A type filter of 0 is a catch-all. A positive filter indexes the type table one-based. A negative one names an
exception specification entry, which this does not implement. A reference this cannot follow is reported as
unresolved and never guessed: an indirect reference points at a slot in memory that a file does not hold, and a
filter past the end of the table has no type at all.

usage: arm64-lsda.py <eh_frame> <eh-section-addr> <gcc_except_table> <gct-section-addr> <pc> [<pc> ...]
       arm64-lsda.py --lsda <gcc_except_table> <gct-section-addr> <lsda-offset> [<func-start>]
"""
import importlib.util
import os
import struct
import sys

DW_EH_PE_omit = 0xFF
DW_EH_PE_ABSPTR = 0x00
DW_EH_PE_ULEB128 = 0x01
DW_EH_PE_UDATA4 = 0x03
DW_EH_PE_SDATA4 = 0x0B
DW_EH_PE_SDATA8 = 0x0C
DW_EH_PE_SLEB128 = 0x09
DW_EH_PE_PCREL = 0x10
DW_EH_PE_INDIRECT = 0x80


def load_cfi():
    here = os.path.dirname(os.path.abspath(__file__))
    spec = importlib.util.spec_from_file_location("arm64_cfi", os.path.join(here, "arm64-cfi.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def uleb(data, at):
    result = 0
    shift = 0
    while True:
        byte = data[at]
        at += 1
        result |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            return result, at


def sleb(data, at):
    result = 0
    shift = 0
    while True:
        byte = data[at]
        at += 1
        result |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            if byte & 0x40:
                result -= 1 << shift
            return result, at


def field_size(encoding):
    return {DW_EH_PE_ABSPTR: 8, 0x02: 2, DW_EH_PE_UDATA4: 4, 0x04: 8, 0x0A: 2, DW_EH_PE_SDATA4: 4,
            DW_EH_PE_SDATA8: 8}.get(encoding & 0x0F)


def encoded(data, at, encoding, base):
    """Read one encoded value. `base` is the address of the field, which is what a pc-relative value is relative to."""
    if encoding == DW_EH_PE_omit:
        return None, at
    form = encoding & 0x0F
    if form == DW_EH_PE_ULEB128:
        value, end = uleb(data, at)
        size = end - at
    elif form == DW_EH_PE_SLEB128:
        value, end = sleb(data, at)
        size = end - at
    else:
        size = field_size(encoding)
        if size is None:
            raise SystemExit("arm64-lsda: encoding 0x%02x has a field form this does not implement" % encoding)
        if size == 2:
            value = struct.unpack_from("<h" if form == 0x0A else "<H", data, at)[0]
        elif size == 4:
            value = struct.unpack_from("<i" if form == DW_EH_PE_SDATA4 else "<I", data, at)[0]
        else:
            value = struct.unpack_from("<q", data, at)[0]
    if encoding & DW_EH_PE_PCREL:
        value += base
    return value, at + size


def resolve_filter(data, type_table, encoding, filter_value):
    """Say what one type filter means, or why it cannot be resolved."""
    if filter_value == 0:
        return ("is a cleanup, which runs the landing pad without matching a type; a catch-all is a positive filter"
                " whose type table entry is null")
    if filter_value < 0:
        return "is an exception specification entry, which this does not implement"
    if type_table is None:
        return "cannot be resolved: the LSDA names no type table"
    size = field_size(encoding) or 8
    at = type_table + (filter_value - 1) * size
    if at < 0 or at + size > len(data):
        return "cannot be resolved: it indexes past the table this file holds"
    value, _ = encoded(data, at, encoding, type_table + at)
    if value == 0:
        return "is a catch-all, because its type table entry is null"
    if encoding & DW_EH_PE_INDIRECT:
        return ("cannot be resolved: it is an indirect reference to the slot at 0x%x, and a file does not hold"
                " what that slot points at" % value)
    return "is the type at 0x%x" % value


def parse_lsda(gct, base, at, func_start):
    """Parse one LSDA at `at`, with `base` as the address the table sits at in the image."""
    start = at
    lpstart_encoding = gct[at]
    at += 1
    lpstart = func_start
    if lpstart_encoding != DW_EH_PE_omit:
        lpstart, at = encoded(gct, at, lpstart_encoding, base + (at - start))
    ttype_encoding = gct[at]
    at += 1
    ttype_offset = 0
    if ttype_encoding != DW_EH_PE_omit:
        ttype_offset, at = uleb(gct, at)
    call_site_encoding = gct[at]
    at += 1
    table_length, at = uleb(gct, at)
    table_at = at
    sites = []
    while at < table_at + table_length:
        site_start, at = encoded(gct, at, call_site_encoding, base + (at - start))
        site_len, at = encoded(gct, at, call_site_encoding, base + (at - start))
        landing, at = encoded(gct, at, call_site_encoding, base + (at - start))
        action, at = encoded(gct, at, call_site_encoding, base + (at - start))
        sites.append((site_start, site_len, landing, action))
    return {
        "address": base + start,
        "lpstart": lpstart,
        "lpstart_encoding": lpstart_encoding,
        "ttype_encoding": ttype_encoding,
        "ttype_offset": ttype_offset,
        "type_table": base + ttype_offset if ttype_encoding != DW_EH_PE_omit else None,
        "call_site_encoding": call_site_encoding,
        "table_at": table_at,
        "table_length": table_length,
        "sites": sites,
    }


def report(header, gct, pcs, func_start):
    print("lsda at 0x%x for the function at 0x%x: lpstart %s ttype %s call site encoding 0x%02x, %d call site(s)"
          % (header["address"], func_start,
             "inherited" if header["lpstart_encoding"] == DW_EH_PE_omit else "0x%x" % header["lpstart"],
             "none" if header["ttype_encoding"] == DW_EH_PE_omit
             else "0x%02x at +0x%x" % (header["ttype_encoding"], header["ttype_offset"]),
             header["call_site_encoding"], len(header["sites"])))
    lpstart = header["lpstart"]
    for site_start, site_len, landing, action in header["sites"]:
        print("call site 0x%x..0x%x landing pad %s action %d"
              % (lpstart + site_start, lpstart + site_start + site_len,
                 "none" if landing == 0 else "0x%x" % (lpstart + landing), action))
    action_table = header["table_at"] + header["table_length"]
    for site_start, site_len, landing, action in header["sites"]:
        if action == 0:
            continue
        at = action_table + action
        seen = set()
        while at not in seen:
            seen.add(at)
            if at >= len(gct):
                print("call site 0x%x action %d: the action table ends before this chain does"
                      % (lpstart + site_start, action))
                break
            filter_value, at = sleb(gct, at)
            next_value, at = sleb(gct, at)
            print("call site 0x%x action %d: filter %d %s"
                  % (lpstart + site_start, action, filter_value,
                     resolve_filter(gct, header["type_table"], header["ttype_encoding"], filter_value)))
            if next_value == 0:
                break
            at = action_table + next_value
    for pc in pcs:
        found = None
        for site_start, site_len, landing, action in header["sites"]:
            if lpstart + site_start <= pc < lpstart + site_start + site_len:
                found = (site_start, site_len, landing, action)
                break
        if found is None:
            print("pc 0x%x: no call site covers it, so a throw there has no handler in this frame" % pc)
        elif found[2] == 0:
            print("pc 0x%x: call site 0x%x..0x%x has no landing pad, so a throw there has no handler in this frame"
                  % (pc, lpstart + found[0], lpstart + found[0] + found[1]))
        else:
            print("pc 0x%x: call site 0x%x..0x%x lands at 0x%x with action %d"
                  % (pc, lpstart + found[0], lpstart + found[0] + found[1], lpstart + found[2], found[3]))
    return 0


def lsda_for(cfi, eh, eh_address, pc):
    cies, fdes = cfi.parse(eh, eh_address)
    for start, rng, instructions, cie_at, aug, aug_at in fdes:
        if start <= pc < start + rng:
            cie = cies[cie_at]
            if not aug:
                raise SystemExit("arm64-lsda: the FDE covering 0x%x carries no language-specific data" % pc)
            if cie["lsda"] is None:
                raise SystemExit("arm64-lsda: the CIE covering 0x%x does not say how its data pointer is encoded" % pc)
            pointer, _ = encoded(aug, 0, cie["lsda"], eh_address + aug_at)
            return start, rng, pointer
    raise SystemExit("arm64-lsda: no FDE covers 0x%x" % pc)


def main(argv):
    if len(argv) >= 5 and argv[1] == "--lsda":
        gct = open(argv[2], "rb").read()
        base = int(argv[3], 16)
        at = int(argv[4], 16)
        func_start = int(argv[5], 16) if len(argv) > 5 else 0
        return report(parse_lsda(gct, base, at, func_start), gct, [], func_start)
    if len(argv) < 6:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    cfi = load_cfi()
    eh = open(argv[1], "rb").read()
    eh_address = int(argv[2], 16)
    gct = open(argv[3], "rb").read()
    gct_address = int(argv[4], 16)
    pcs = [int(v, 16) for v in argv[5:]]
    start, rng, lsda_address = lsda_for(cfi, eh, eh_address, pcs[0])
    at = lsda_address - gct_address
    if at < 0 or at >= len(gct):
        raise SystemExit("arm64-lsda: the LSDA pointer 0x%x is outside the table at 0x%x" % (lsda_address, gct_address))
    return report(parse_lsda(gct, gct_address, at, start), gct, pcs, start)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
