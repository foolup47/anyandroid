#!/usr/bin/env python3
"""Evaluate a fixture's .eh_frame at a program counter and unwind one frame with the rule it finds.

The table is the assembler's, with the link-time relocations already applied by scripts/arm64-ehframe.py. This
reads the CIE and FDEs, finds the FDE covering the program counter, runs its instructions up to that address,
and reports the rule: which register holds the canonical frame address, how far from it, and where the return
address was saved. Then it unwinds one frame with that rule.

Only the forms this fixture uses are implemented, and every other opcode or encoding stops the run and is named:
that is the honest report of what is not supported yet.

usage: arm64-cfi.py <eh_frame> <state: sp,lr,fp> <pc-hex> <base-hex> <run-output>
"""
import os
import re
import struct
import sys

DW_CFA_advance_loc = 0x40
DW_CFA_offset = 0x80
DW_CFA_restore = 0xC0
DW_CFA_nop = 0x00
DW_CFA_set_loc = 0x01
DW_CFA_advance_loc1 = 0x02
DW_CFA_advance_loc2 = 0x03
DW_CFA_advance_loc4 = 0x04
DW_CFA_offset_extended = 0x05
DW_CFA_def_cfa = 0x0C
DW_CFA_def_cfa_register = 0x0D
DW_CFA_def_cfa_offset = 0x0E
DW_CFA_offset_extended_sf = 0x11
DW_CFA_def_cfa_sf = 0x12
DW_CFA_def_cfa_offset_sf = 0x13
DW_CFA_remember_state = 0x0A
DW_CFA_restore_state = 0x0B
DW_CFA_restore_extended = 0x06
DW_CFA_same_value = 0x08
DW_CFA_register = 0x09
SAME_VALUE = "same value"


OPCODE_NAMES = {
    0x01: "set_loc",
    0x02: "advance_loc1",
    0x03: "advance_loc2",
    0x04: "advance_loc4",
    0x05: "offset_extended",
    0x06: "restore_extended",
    0x07: "undefined",
    0x08: "same_value",
    0x09: "register",
    0x0A: "remember_state",
    0x0B: "restore_state",
    0x0F: "def_cfa_expression",
    0x10: "expression",
    0x11: "offset_extended_sf",
    0x12: "def_cfa_sf",
    0x13: "def_cfa_offset_sf",
    0x14: "val_offset",
    0x15: "val_offset_sf",
    0x16: "val_expression",
}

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
    """The size in bytes of a pointer field in this encoding, or None when it is not one this can skip."""
    form = encoding & 0x0F
    return {0x00: 8, 0x02: 2, 0x03: 4, 0x04: 8, 0x0A: 2, 0x0B: 4, 0x0C: 8}.get(form)


def parse(data, section_address=0):
    """Walk the whole table: every CIE, and every FDE against the CIE its back-pointer names.

    `section_address` is where the table sits in the image, which is what a pc-relative FDE address is relative
    to. The FDE range's width comes from the encoding's own value format, not from an assumption and not from an
    argument.
    """
    at = 0
    cies = {}
    fdes = []
    while at + 4 <= len(data):
        length, = struct.unpack_from("<I", data, at)
        if length == 0:
            break
        body = at + 4
        end = body + length
        idfield, = struct.unpack_from("<I", data, body)
        if idfield == 0:
            version = data[body + 4]
            aug_at = body + 5
            end_aug = data.index(b"\0", aug_at)
            augmentation = data[aug_at:end_aug].decode("ascii")
            at2 = end_aug + 1
            code_align, at2 = uleb(data, at2)
            data_align, at2 = sleb(data, at2)
            return_reg, at2 = uleb(data, at2)
            encoding = None
            personality = None
            lsda = None
            if augmentation.startswith("z"):
                aug_len, at2 = uleb(data, at2)
                aug_end = at2 + aug_len
                # The augmentation data is a sequence of fields in the order the letters name them, so the FDE
                # encoding is the field the R letter names and not simply the first byte. A real compiler emits
                # zPLR, where the first field is the personality routine's own encoding.
                for letter in augmentation[1:]:
                    if letter == "L":
                        lsda = data[at2]
                        at2 += 1
                    elif letter == "R":
                        encoding = data[at2]
                        at2 += 1
                    elif letter == "P":
                        personality = data[at2]
                        at2 += 1
                        size = field_size(personality)
                        if size is None:
                            raise SystemExit("arm64-cfi: the personality routine's encoding 0x%02x at 0x%x is"
                                             " not one this can skip" % (personality, at))
                        at2 += size
                    elif letter == "S":
                        pass
                    else:
                        raise SystemExit("arm64-cfi: the CIE at 0x%x has an augmentation letter %r this does not"
                                         " implement" % (at, letter))
                if at2 != aug_end:
                    raise SystemExit("arm64-cfi: the CIE at 0x%x names %d bytes of augmentation data but its"
                                     " letters account for %d" % (at, aug_len, aug_len - (aug_end - at2)))
            cies[at] = {
                "version": version,
                "augmentation": augmentation,
                "code_align": code_align,
                "data_align": data_align,
                "return_reg": return_reg,
                "encoding": encoding,
                "personality": personality,
                "lsda": lsda,
                "instructions": data[at2:end],
            }
        else:
            # The back-pointer is the distance from the id field to the CIE it names, which is what pairs an FDE
            # with its own CIE rather than with whichever CIE came last in the table.
            cie_at = body - idfield
            if cie_at not in cies:
                raise SystemExit("arm64-cfi: the FDE at 0x%x names a CIE at 0x%x that is not in the table"
                                 % (at, cie_at))
            cie = cies[cie_at]
            encoding = cie["encoding"]
            if encoding is None:
                raise SystemExit("arm64-cfi: the CIE at 0x%x does not say how an FDE's address is encoded" % cie_at)
            start = decode_address(data, body + 4, encoding, section_address)
            form = encoding & 0x0F
            size = 8 if form == DW_EH_PE_ABSPTR else 4
            # The range is written in the encoding's value format, with its application bits ignored: the format
            # the address field uses is the format the range uses, which is why a pcrel|sdata4 table has a
            # four-byte range and not the single byte a LEB128 would take.
            rng_size = field_size(encoding)
            if rng_size is None:
                raise SystemExit("arm64-cfi: FDE encoding 0x%02x has a range field form this does not implement"
                                 % encoding)
            rng = int.from_bytes(data[body + 4 + size:body + 4 + size + rng_size], "little")
            at2 = body + 4 + size + rng_size
            # An FDE of a z-augmented CIE carries its own augmentation data, length-prefixed, and for a CIE with
            # the L letter that data is the LSDA pointer in the LSDA encoding the CIE names.
            aug = b""
            aug_at = 0
            if cie["augmentation"].startswith("z"):
                aug_len, at2 = uleb(data, at2)
                aug = data[at2:at2 + aug_len]
                aug_at = at2
                at2 += aug_len
            fdes.append((start, rng, data[at2:end], cie_at, aug, aug_at))
        at = end
    return cies, fdes


DW_EH_PE_ABSPTR = 0x00
DW_EH_PE_UDATA4 = 0x03
DW_EH_PE_SDATA4 = 0x0B
DW_EH_PE_PCREL = 0x10
DW_EH_PE_INDIRECT = 0x80


def decode_address(data, at, encoding, section_address=0):
    """Read an FDE address in the encoding the CIE names, and refuse one this does not implement."""
    application = encoding & 0x70
    indirect = bool(encoding & DW_EH_PE_INDIRECT)
    if indirect:
        raise SystemExit("arm64-cfi: FDE encoding 0x%02x is indirect, which this does not implement" % encoding)
    if application not in (0, DW_EH_PE_PCREL):
        raise SystemExit("arm64-cfi: FDE encoding 0x%02x applies to a base this does not implement" % encoding)
    form = encoding & 0x0F
    if form == DW_EH_PE_ABSPTR:
        value, size = struct.unpack_from("<q", data, at)[0], 8
    elif form == DW_EH_PE_UDATA4:
        value, size = struct.unpack_from("<I", data, at)[0], 4
    elif form == DW_EH_PE_SDATA4:
        value, size = struct.unpack_from("<i", data, at)[0], 4
    else:
        raise SystemExit("arm64-cfi: FDE encoding 0x%02x has a field form this does not implement" % encoding)
    if application == DW_EH_PE_PCREL:
        value += section_address + at
    return value


def evaluate(cie, instructions, target, start):
    """Run the CIE's and the FDE's instructions up to `target`, returning (cfa_reg, cfa_offset, ra_offset)."""
    cfa_reg = None
    cfa_offset = 0
    offsets = {}
    states = []
    pc = start
    stream = cie["instructions"] + instructions
    at = 0
    in_cie = True
    switch = len(cie["instructions"])
    while at < len(stream):
        if in_cie and at >= switch:
            in_cie = False
        opcode = stream[at]
        at += 1
        if opcode == DW_CFA_nop:
            continue
        high = opcode & 0xC0
        if high == DW_CFA_advance_loc:
            delta = (opcode & 0x3F) * cie["code_align"]
            if pc + delta > target:
                break
            pc += delta
        elif high == DW_CFA_offset:
            reg = opcode & 0x3F
            operand, at = uleb(stream, at)
            offsets[reg] = operand * cie["data_align"]
        elif high == DW_CFA_restore:
            reg = opcode & 0x3F
            offsets.pop(reg, None)
        elif opcode == DW_CFA_def_cfa:
            reg, at = uleb(stream, at)
            off, at = uleb(stream, at)
            cfa_reg, cfa_offset = reg, off
        elif opcode == DW_CFA_def_cfa_register:
            reg, at = uleb(stream, at)
            cfa_reg = reg
        elif opcode == DW_CFA_def_cfa_offset:
            off, at = uleb(stream, at)
            cfa_offset = off
        elif opcode == DW_CFA_remember_state:
            states.append((cfa_reg, cfa_offset, dict(offsets)))
        elif opcode == DW_CFA_restore_state:
            if not states:
                raise SystemExit("arm64-cfi: restore_state at %d has no remember_state to restore" % (at - 1))
            cfa_reg, cfa_offset, offsets = states.pop()
        elif opcode == DW_CFA_set_loc:
            # The operand is a target address in the CIE's address size, NOT a field in the FDE pointer encoding:
            # the encoding byte says how an FDE's own start is written, and using it here would read the wrong
            # width and land the location somewhere else.
            if len(stream) - at < 8:
                raise SystemExit("arm64-cfi: set_loc at %d has %d bytes left of its eight-byte address"
                                 % (at - 1, len(stream) - at))
            pc, = struct.unpack_from("<Q", stream, at)
            at += 8
            if pc > target:
                break
        elif opcode in (DW_CFA_advance_loc1, DW_CFA_advance_loc2, DW_CFA_advance_loc4):
            width = {DW_CFA_advance_loc1: 1, DW_CFA_advance_loc2: 2, DW_CFA_advance_loc4: 4}[opcode]
            if len(stream) - at < width:
                raise SystemExit("arm64-cfi: opcode 0x%02x at %d has %d bytes left of its %d-byte operand"
                                 % (opcode, at - 1, len(stream) - at, width))
            delta = int.from_bytes(stream[at:at + width], "little")
            at += width
            if pc + delta * cie["code_align"] > target:
                break
            pc += delta * cie["code_align"]
        elif opcode == DW_CFA_restore_extended:
            reg, at = uleb(stream, at)
            offsets.pop(reg, None)
        elif opcode == DW_CFA_same_value:
            # The register is unchanged by this function, so there is no saved slot to read it from. Recorded as
            # its own rule kind rather than dropped, because a caller reading it must be told "in the register",
            # not "unknown".
            reg, at = uleb(stream, at)
            offsets[reg] = SAME_VALUE
        elif opcode == DW_CFA_register:
            # The rule for this register is another register, which the recovery path has to follow.
            reg, at = uleb(stream, at)
            other, at = uleb(stream, at)
            offsets[reg] = ("register", other)
        elif opcode == DW_CFA_offset_extended:
            reg, at = uleb(stream, at)
            operand, at = uleb(stream, at)
            offsets[reg] = operand * cie["data_align"]
        elif opcode in (DW_CFA_offset_extended_sf, DW_CFA_def_cfa_sf, DW_CFA_def_cfa_offset_sf):
            raise SystemExit("arm64-cfi: opcode 0x%02x at %d is not implemented here" % (opcode, at - 1))
        else:
            raise SystemExit("arm64-cfi: unknown opcode 0x%02x at %d" % (opcode, at - 1))
    return cfa_reg, cfa_offset, offsets.get(cie["return_reg"]), offsets


def census(path, section_address=0):
    """Report the table's shape and, for every FDE, whether this reader can run its CFI program at all."""
    data = open(path, "rb").read()
    cies, fdes = parse(data, section_address)
    for at in sorted(cies):
        cie = cies[at]
        print("cie at 0x%x version %d augmentation %s code_align %d data_align %d return_reg %d fde_encoding %s"
              % (at, cie["version"], cie["augmentation"], cie["code_align"], cie["data_align"],
                 cie["return_reg"], "none" if cie["encoding"] is None else "0x%02x" % cie["encoding"]))
    print("fdes %d" % len(fdes))
    ran = 0
    refusals = {}
    first = None
    for start, rng, instructions, cie_at, aug, aug_at in fdes:
        try:
            evaluate(cies[cie_at], instructions, 1 << 62, start)
            ran += 1
        except SystemExit as exc:
            message = str(exc)
            match = re.search(r"opcode 0x([0-9a-f]{2})", message)
            opcode = int(match.group(1), 16) if match else None
            refusals[opcode] = refusals.get(opcode, 0) + 1
            if first is None:
                first = (start, message)
    print("fdes this reader can run: %d of %d" % (ran, len(fdes)))
    refused = sum(refusals.values())
    print("fdes refused: %d in %d form(s)" % (refused, len(refusals)))
    for opcode, count in sorted(refusals.items(), key=lambda kv: (-kv[1], -1 if kv[0] is None else kv[0])):
        if opcode is None:
            print("refused %d: not an opcode this names" % count)
        else:
            print("refused %d: opcode 0x%02x %s" % (count, opcode, OPCODE_NAMES.get(opcode, "unimplemented")))
    if first is not None:
        print("first refusal at fde 0x%x: %s" % first)
    return 0


def rules(path, pcs, section_address=0):
    """Print the rule this table gives at each program counter, without recovering anything from a stack."""
    data = open(path, "rb").read()
    cies, fdes = parse(data, section_address)
    for pc in pcs:
        chosen = None
        for start, rng, instructions, cie_at, aug, aug_at in fdes:
            if start <= pc < start + rng:
                chosen = (start, rng, instructions, cie_at, aug, aug_at)
                break
        if chosen is None:
            print("arm64-cfi: no FDE covers %#x" % pc, file=sys.stderr)
            return 1
        start, rng, instructions, cie_at, aug, aug_at = chosen
        cfa_reg, cfa_offset, ra_offset, _offsets = evaluate(cies[cie_at], instructions, pc, start)
        names = {31: "sp", 29: "x29"}
        if ra_offset is None:
            print("rule at %#x: cfa = %s + %d, no rule for the return address yet"
                  % (pc, names.get(cfa_reg, "x%d" % cfa_reg), cfa_offset))
        else:
            print("rule at %#x: cfa = %s + %d, return address at cfa %+d"
                  % (pc, names.get(cfa_reg, "x%d" % cfa_reg), cfa_offset, ra_offset))
    return 0


def match_symbols(path, funcs_path, section_address):
    """Check every FDE's start and range against the object's own function symbols.

    The symbols are a source of the same facts that does not come from the CFI: a function's address and size are
    in the object's symbol table. If the FDEs agree with them, the reading of the range field is the producer's,
    not ours.
    """
    data = open(path, "rb").read()
    cies, fdes = parse(data, section_address)
    funcs = {}
    for line in open(funcs_path, encoding="utf-8"):
        parts = line.split()
        if len(parts) == 3:
            funcs[int(parts[0], 16)] = int(parts[1], 16)
    matched = 0
    for start, rng, instructions, cie_at, aug, aug_at in fdes:
        if funcs.get(start) == rng:
            matched += 1
    print("fdes matching a function symbol's start and size: %d of %d" % (matched, len(fdes)))
    return 0 if matched == len(fdes) else 1


def unwind(path, section_address, stack_path, frames_path, limit):
    """Walk a chain of frames, deriving each caller from the frame below it.

    Only the innermost frame's state is given: its program counter, its stack pointer and its frame pointer, which
    is what an interrupted thread hands an unwinder. Everything after that is derived: the next program counter is
    the return address the rule reads, the next stack pointer is the frame address the rule computes, and the next
    frame pointer is the value the rule says was saved in the frame pointer's slot. Nothing is predeclared, so a
    chain that prints is a chain the rules produced.
    """
    data = open(path, "rb").read()
    cies, fdes = parse(data, section_address)
    stack = {}
    for line in open(stack_path, encoding="utf-8"):
        parts = line.split()
        if len(parts) == 3 and parts[0] == "stack":
            stack[int(parts[1], 0)] = int(parts[2], 16)
    first = None
    for line in open(frames_path, encoding="utf-8"):
        parts = line.split()
        if len(parts) == 4 and parts[0] == "frame":
            first = (int(parts[1], 16), int(parts[2], 16), int(parts[3], 16))
    if first is None:
        print("arm64-cfi: the frame list names no frame to start from")
        return 2
    names = {31: "sp", 29: "x29"}
    pc, sp, fp = first
    for index in range(limit):
        chosen = None
        for start, rng, instructions, cie_at, aug, aug_at in fdes:
            if start <= pc < start + rng:
                chosen = (start, rng, instructions, cie_at)
                break
        if chosen is None:
            print("frame %d: no FDE covers %#x, so the walk stops here" % (index, pc))
            return 0
        start, rng, instructions, cie_at = chosen
        cie = cies[cie_at]
        cfa_reg, cfa_offset, ra_offset, offsets = evaluate(cie, instructions, pc, start)
        if cfa_reg is None or ra_offset is None:
            print("frame %d: the rule at %#x does not name both a frame address and a return address" % (index, pc))
            return 1
        cfa = {31: sp, 29: fp}.get(cfa_reg, 0) + cfa_offset
        ra_at = cfa + ra_offset
        ra = stack.get(ra_at)
        if ra is None:
            print("frame %d: the return address slot %#x is not in the stack given" % (index, ra_at))
            return 1
        print("frame %d: pc %#x sp %#x fp %#x rule cfa = %s + %d, return address at cfa %+d -> cfa %#x, slot %#x = %#x"
              % (index, pc, sp, fp, names.get(cfa_reg, "x%d" % cfa_reg), cfa_offset, ra_offset, cfa, ra_at, ra))
        saved_fp = offsets.get(29)
        if saved_fp is None:
            print("frame %d: the rule at %#x has no slot for the frame pointer, so the caller's frame pointer is"
                  " unknown and the walk stops here" % (index, pc))
            return 0
        fp_at = cfa + saved_fp
        next_fp = stack.get(fp_at)
        if next_fp is None:
            print("frame %d: the frame pointer slot %#x is not in the stack given" % (index, fp_at))
            return 1
        print("frame %d: the saved frame pointer is at %#x = %#x, and the caller's stack pointer is the frame"
              " address %#x" % (index, fp_at, next_fp, cfa))
        pc, sp, fp = ra, cfa, next_fp
    print("the walk stopped at the limit of %d frame(s) rather than at a frame it could not read" % limit)
    return 0


def main(argv):
    if len(argv) >= 6 and argv[1] == "--unwind":
        return unwind(argv[2], int(argv[3], 16), argv[4], argv[5], int(argv[6]) if len(argv) > 6 else 4)
    if len(argv) >= 5 and argv[1] == "--match-symbols":
        return match_symbols(argv[2], argv[3], int(argv[4], 16))
    if len(argv) >= 4 and argv[1] == "--rules":
        pcs = [int(v, 16) for v in argv[3:] if not v.startswith("--")]
        section = int(os.environ.get("CFI_SECTION_ADDRESS", "0"), 16)
        return rules(argv[2], pcs, section)
    if len(argv) >= 3 and argv[1] == "--census":
        section = int(argv[3], 16) if len(argv) > 3 else 0
        return census(argv[2], section)
    if len(argv) < 6:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    data = open(argv[1], "rb").read()
    sp, lr, fp = [int(v, 0) for v in argv[2].split(",")]
    target = int(argv[3], 16)
    base = int(argv[4], 16)   # where the table sits in the image, which a pc-relative FDE address is relative to
    cies, fdes = parse(data, base)
    if not cies:
        print("arm64-cfi: no CIE", file=sys.stderr)
        return 1
    for at in sorted(cies):
        cie = cies[at]
        print("cie version %d augmentation %s code_align %d data_align %d return_reg %d"
              % (cie["version"], cie["augmentation"], cie["code_align"], cie["data_align"], cie["return_reg"]))
    chosen = None
    for start, rng, instructions, cie_at, aug, aug_at in fdes:
        if start <= target < start + rng:
            chosen = (start, rng, instructions, cie_at, aug, aug_at)
            print("fde covers %#x..%#x (range %d)" % (start, start + rng, rng))
            break
    if chosen is None:
        print("arm64-cfi: no FDE covers %#x" % target, file=sys.stderr)
        return 1
    start, rng, instructions, cie_at, aug, aug_at = chosen
    cie = cies[cie_at]
    cfa_reg, cfa_offset, ra_offset, _offsets = evaluate(cie, instructions, target, start)
    names = {31: "sp", 29: "x29"}
    if ra_offset is None:
        print("rule at %#x: cfa = %s + %d, no rule for the return address yet"
              % (target, names.get(cfa_reg, "x%d" % cfa_reg), cfa_offset))
        print("arm64-cfi: no rule for the return address at %#x, so there is nothing to recover" % target,
              file=sys.stderr)
        return 1
    print("rule at %#x: cfa = %s + %d, return address at cfa %+d"
          % (target, names.get(cfa_reg, "x%d" % cfa_reg), cfa_offset, ra_offset))
    registers = {31: sp, 29: fp}
    cfa = registers.get(cfa_reg, 0) + cfa_offset
    ra_at = cfa + ra_offset
    stack = {}
    for line in open(argv[5], encoding="utf-8"):
        parts = line.split()
        if len(parts) == 3 and parts[0] == "stack":
            stack[int(parts[1], 0)] = int(parts[2], 16)
    ra = stack.get(ra_at)
    if ra is None:
        print("arm64-cfi: the return address slot %#x is outside the stack this run printed" % ra_at,
              file=sys.stderr)
        return 1
    print("recovered cfa %#x return address at %#x = %#x" % (cfa, ra_at, ra))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
