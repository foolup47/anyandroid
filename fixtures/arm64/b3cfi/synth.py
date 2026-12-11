#!/usr/bin/env python3
"""Write two hand-made .eh_frame tables for the negative and positive checks on FDE pointer encodings.

The CIE says how an FDE's address is encoded. The fixture's own table uses the form this assembler emits
(pcrel|sdata4), so a reader that assumed that form would look correct on it and be wrong on anything else. These
two tables say otherwise: one encodes the FDE address as an absolute udata4, which the reader must read, and one
marks its encoding indirect, which the reader must refuse by name.

usage: synth.py <dir>
"""
import struct
import sys


def table(encoding, initial):
    # CIE: version 1, augmentation "zR", code alignment 1, data alignment -4, return register 30, one byte of
    # augmentation data holding the FDE encoding, then `def_cfa sp, 0`.
    cie_body = struct.pack("<I", 0) + bytes([1]) + b"zR\0" + bytes([1, 0x7C, 30]) + bytes([1, encoding])
    cie_body += bytes([0x0C, 0x1F, 0x00])
    cie = struct.pack("<I", len(cie_body)) + cie_body
    # FDE: the CIE pointer is the distance from the FDE's own id field back to the CIE (the CIE record plus the
    # length field in front of the FDE, which is four bytes), then the encoded address,
    # a range, and instructions that set the rule at +0x10: `def_cfa_offset 16`, `offset r30, -8`.
    fde_body = struct.pack("<I", len(cie) + 4) + struct.pack("<I", initial) + struct.pack("<I", 0x40)
    fde_body += bytes([0x00])   # the CIE is z-augmented, so the FDE carries a length-prefixed augmentation block
    fde_body += bytes([0x50, 0x0E, 0x10, 0x9E, 0x02, 0x00])
    return cie + struct.pack("<I", len(fde_body)) + fde_body + struct.pack("<I", 0)


def state_table():
    """One table whose FDE uses remember_state/restore_state and every location form, with rules that differ.

    The FDE starts at 0x200 and covers 0x60 bytes. Its instructions set cfa = sp + 16 and the return address at
    cfa - 8 by 0x210; remember that state and change it to cfa = x29 + 32 by 0x220; restore it by 0x230, so the
    rule there is the remembered one again; then move with advance_loc2 and advance_loc4, jump with set_loc to
    0x270, and set cfa = sp + 48 there. Every rule is readable off the instructions below, not off the reader.
    """
    cie_body = struct.pack("<I", 0) + bytes([1]) + b"zR\0" + bytes([1, 0x7C, 30]) + bytes([1, 0x03])
    cie_body += bytes([0x0C, 0x1F, 0x00])
    cie = struct.pack("<I", len(cie_body)) + cie_body
    body = struct.pack("<I", len(cie) + 4) + struct.pack("<I", 0x200) + struct.pack("<I", 0x60)
    body += bytes([0x00])   # the CIE is z-augmented, so the FDE carries a length-prefixed augmentation block
    body += bytes([0x50])                      # advance_loc 0x10 -> 0x210
    body += bytes([0x0E, 0x10])                # def_cfa_offset 16
    body += bytes([0x9E, 0x02])                # offset r30, -8
    body += bytes([0x0A])                      # remember_state
    body += bytes([0x50])                      # advance_loc 0x10 -> 0x220
    body += bytes([0x0D, 0x1D])                # def_cfa_register x29
    body += bytes([0x0E, 0x20])                # def_cfa_offset 32
    body += bytes([0x02, 0x10])                # advance_loc1 0x10 -> 0x230
    body += bytes([0x0B])                      # restore_state
    body += bytes([0x03, 0x10, 0x00])          # advance_loc2 0x10 -> 0x240
    body += bytes([0x04, 0x10, 0x00, 0x00, 0x00])  # advance_loc4 0x10 -> 0x250
    body += bytes([0x01]) + struct.pack("<Q", 0x258)  # set_loc 0x258
    body += bytes([0x0E, 0x30])                # def_cfa_offset 48
    body += bytes([0x00])
    return cie + struct.pack("<I", len(body)) + body + struct.pack("<I", 0)


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    out = argv[1]
    open(out + "/synth_abs.bin", "wb").write(table(0x03, 0x100))
    open(out + "/synth_indirect.bin", "wb").write(table(0x9B, 0x100))
    open(out + "/synth_state.bin", "wb").write(state_table())
    print("synth: wrote synth_abs.bin (absolute udata4), synth_indirect.bin (indirect, must be refused) and"
          " synth_state.bin (remember_state, restore_state, advance_loc1/2/4, set_loc)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
