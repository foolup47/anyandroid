#!/usr/bin/env python3
"""Build the minimal AArch64 shared object the loader rows map, relocate and (later) execute.

There is no AArch64 linker on this host - GNU ld here supports only the x86_64 family and there is no lld - so
this writes the ELF itself. That is the honest way to have a fixture at all, and it is also why the fixture is
small enough to state completely:

    PT_LOAD 0x0     R+X  the code: `answer` returns 42
    PT_LOAD 0x2000  RW   the data the relocations write, then .dynamic, .dynstr, .dynsym, .rela.dyn

The relocations are the kinds the loader maps for AArch64: one R_AARCH64_RELATIVE that must be filled with the
base plus its addend, one R_AARCH64_ABS64 that must be filled with the address of `answer`, and one
R_AARCH64_GLOB_DAT on a symbol this object does not define, which must be reported as needing a symbol rather
than silently skipped.

usage: make.py <out.so> [--shape simple|call|tls]

`--shape call` writes the richer fixture the execution row uses: `entry` calls `answer` through a pointer the
ABS64 relocation fills, adds a value the RELATIVE relocation fills, and returns a number that depends on both
and on the base the image is mapped at; `entry_bad` calls through the slot whose symbol the object does not
define, which is deferred and left zero, so a run that reaches it must fail rather than answer.

"""
import struct
import sys

PAGE = 0x1000
TEXT_VADDR = 0x0
DATA_VADDR = 0x2000
TEXT_SIZE = 0x1000
DATA_SIZE = 0x1000

# `mov w0, #42` then `ret`.
CODE = struct.pack("<II", 0x52800540, 0xD65F03C0)

DT_NULL = 0
DT_NEEDED = 1
DT_STRTAB = 5
DT_SYMTAB = 6
DT_STRSZ = 10
DT_SYMENT = 11
DT_RELA = 7
DT_RELASZ = 8
DT_RELAENT = 9
DT_HASH = 4

R_AARCH64_ABS64 = 257
R_AARCH64_GLOB_DAT = 1025
R_AARCH64_RELATIVE = 1027
R_AARCH64_TLSDESC = 1031


# `entry`: call answer through the ABS64 slot, then add the RELATIVE slot's value. Both references are
# PC-relative (adrp/add), so the code is correct at any base the image is mapped at.
#
#   0x08  adrp x10, slot_fn ; add x10, x10, #:lo12:slot_fn ; ldr x9, [x10] ; blr x9
#   0x18  adrp x11, slot_const ; add x11, x11, #:lo12:slot_const ; ldr x12, [x11] ; add x0, x0, x12 ; ret
# `entry_bad`: call through the deferred slot, which is left zero.
def word(value):
    return struct.pack("<I", value)


def word(value):
    return struct.pack("<I", value)


def call_code():
    """The `call` shape's text: `answer`, then `entry`, then `entry_bad`.

    `entry` calls `answer` through the ABS64 slot and adds the RELATIVE slot's value, so its answer depends on
    both relocations and on the base the image is mapped at. Both references are PC-relative, so the code is
    correct wherever it is mapped. `entry_bad` calls through the deferred slot, which is left zero.
    """
    def adrp(rd, pc, target):
        delta = ((target & ~0xFFF) - (pc & ~0xFFF)) >> 12
        imm = delta & 0x1FFFFF
        return 0x90000000 | ((imm & 3) << 29) | (((imm >> 2) & 0x7FFFF) << 5) | rd

    def add_imm(rd, rn, imm):
        return 0x91000000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd

    entry = 0x08
    entry_bad = 0x20
    code = bytearray(CODE)
    # A real frame: the nested call clobbers the link register, so the entry function saves it first.
    code += word(0xA9BF7BFD)                 # stp x29, x30, [sp, #-16]!
    code += word(0x910003FD)                 # mov x29, sp
    # The function pointer is the ABS64 slot (the second word); the constant is the RELATIVE slot (the first).
    code += word(adrp(10, entry + 0, DATA_VADDR + 8))
    code += word(add_imm(10, 10, (DATA_VADDR + 8) & 0xFFF))
    code += word(0xF9400149)                 # ldr x9, [x10]
    code += word(0xD63F0120)                 # blr x9
    code += word(adrp(11, entry + 0x10, DATA_VADDR + 0))
    code += word(add_imm(11, 11, (DATA_VADDR + 0) & 0xFFF))
    code += word(0xF940016C)                 # ldr x12, [x11]
    code += word(0x8B0C0000)                 # add x0, x0, x12
    code += word(0xA8C17BFD)                 # ldp x29, x30, [sp], #16
    code += word(0xD65F03C0)                 # ret
    code += b"\0" * 4
    code += word(adrp(10, entry_bad + 0, DATA_VADDR + 16))
    code += word(add_imm(10, 10, (DATA_VADDR + 16) & 0xFFF))
    code += word(0xF9400149)                 # ldr x9, [x10]
    code += word(0xD63F0120)                 # blr x9
    code += word(0xD65F03C0)                 # ret
    return bytes(code)


def tls_code():
    """The `tls` shape's text: the access sequence a compiler emits for a thread-local descriptor.

    `adrp` and `add` take the descriptor's address, `ldr x1, [x0, #off]` loads the resolver word, `blr x1` calls
    it, and `mrs x8, tpidr_el0` plus `add x0, x8, x0` turns the offset it returned into an address. That is the
    sequence the object in docs/DECISIONS.md entry 207 carries at 0x22310, written out here so a fixture can run
    it: there is no null check, so the loader has to put a callable resolver in the slot.
    """
    def adrp(rd, pc, target):
        delta = ((target & ~0xFFF) - (pc & ~0xFFF)) >> 12
        imm = delta & 0x1FFFFF
        return 0x90000000 | ((imm & 3) << 29) | (((imm >> 2) & 0x7FFFF) << 5) | rd

    def add_imm(rd, rn, imm):
        return 0x91000000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd

    slot = DATA_VADDR + 24
    start = len(CODE)
    code = bytearray(CODE)
    code += word(0xA9BF7BFD)                       # stp x29, x30, [sp, #-16]!
    code += word(0x910003FD)                       # mov x29, sp
    code += word(adrp(0, start, slot))
    code += word(0xF9400001 | (((slot & 0xFFF) // 8) << 10))   # ldr x1, [x0, #lo12]
    code += word(add_imm(0, 0, slot & 0xFFF))                  # add x0, x0, #lo12
    code += word(0xD63F0020)                       # blr x1
    code += word(0xD53BD048)                       # mrs x8, tpidr_el0
    code += word(0x8B000100)                       # add x0, x8, x0
    code += word(0xA8C17BFD)                       # ldp x29, x30, [sp], #16
    code += word(0xD65F03C0)                       # ret
    return bytes(code)


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    out = argv[1]
    shape = "simple"
    if "--shape" in argv:
        shape = argv[argv.index("--shape") + 1]

    # Data segment layout.
    relative_slot = DATA_VADDR + 0
    absolute_slot = DATA_VADDR + 8
    glob_slot = DATA_VADDR + 16
    dynstr = b"\0answer\0outside\0"
    dynstr_at = DATA_VADDR + 0x100
    dynsym_at = DATA_VADDR + 0x140
    rela_at = DATA_VADDR + 0x200
    dynamic_at = DATA_VADDR + 0x300
    hash_at = DATA_VADDR + 0x400

    # Symbols: index 0 is the null entry; 1 is `answer`, defined in the text segment; 2 is `outside`, undefined.
    def sym(name_at, info, shndx, value, size):
        return struct.pack("<IBBHQQ", name_at, info, 0, shndx, value, size)

    dynsym = b"".join([
        sym(0, 0, 0, 0, 0),
        sym(1, (1 << 4) | 2, 1, TEXT_VADDR, 8),      # STB_GLOBAL | STT_FUNC
        sym(8, (1 << 4) | 2, 0, 0, 0),               # undefined
    ])

    # Relocations: (offset, kind, symbol index, addend).
    relas = [
        (relative_slot, R_AARCH64_RELATIVE, 0, 0x1000),
        (absolute_slot, R_AARCH64_ABS64, 1, 0),
        (glob_slot, R_AARCH64_GLOB_DAT, 2, 0),
    ]
    if shape == "tls":
        # One thread-local-storage descriptor, which is what a linked C++ runtime brings in: the loader has no
        # thread pointer and no DTV at load time, so this is a relocation it has to refuse rather than guess at.
        relas.append((DATA_VADDR + 24, R_AARCH64_TLSDESC, 0, 0x18))
    rela = b"".join(struct.pack("<QQq", at, (index << 32) | kind, addend)
                    for at, kind, index, addend in relas)

    # The System V hash table, which is where this loader reads the symbol count from: one bucket, three chains
    # (the null symbol, `answer`, `outside`).
    hashtab = struct.pack("<II", 1, 3) + struct.pack("<I", 1) + struct.pack("<III", 0, 2, 0)

    dynamic = [
        (DT_HASH, hash_at),
        (DT_STRTAB, dynstr_at),
        (DT_STRSZ, len(dynstr)),
        (DT_SYMTAB, dynsym_at),
        (DT_SYMENT, 24),
        (DT_RELA, rela_at),
        (DT_RELASZ, len(rela)),
        (DT_RELAENT, 24),
        (DT_NULL, 0),
    ]
    dyn = b"".join(struct.pack("<qQ", tag, value) for tag, value in dynamic)

    def offset_of(vaddr):
        return vaddr if vaddr < DATA_VADDR else TEXT_SIZE + (vaddr - DATA_VADDR)

    # The file is the two segments, page aligned.
    text = bytearray(TEXT_SIZE)
    if shape == "call":
        code_bytes = call_code()
    elif shape == "tls":
        code_bytes = tls_code()
    else:
        code_bytes = CODE
    text[0:len(code_bytes)] = code_bytes
    data = bytearray(DATA_SIZE)
    data[dynstr_at - DATA_VADDR:dynstr_at - DATA_VADDR + len(dynstr)] = dynstr
    data[dynsym_at - DATA_VADDR:dynsym_at - DATA_VADDR + len(dynsym)] = dynsym
    data[rela_at - DATA_VADDR:rela_at - DATA_VADDR + len(rela)] = rela
    data[dynamic_at - DATA_VADDR:dynamic_at - DATA_VADDR + len(dyn)] = dyn
    data[hash_at - DATA_VADDR:hash_at - DATA_VADDR + len(hashtab)] = hashtab

    phoff = 64
    phnum = 3
    ehsize = 64
    phentsize = 56
    headers_end = phoff + phnum * phentsize
    file_text = headers_end
    file_data = file_text + TEXT_SIZE
    total = file_data + DATA_SIZE

    def phdr(kind, flags, offset, vaddr, filesz, memsz, align):
        return struct.pack("<IIQQQQQQ", kind, flags, offset, vaddr, vaddr, filesz, memsz, align)

    header = struct.pack(
        "<4sBBBBB7sHHIQQQIHHHHHH",
        b"\x7fELF", 2, 1, 1, 0, 0, b"\0" * 7, 3, 183, 1,
        {"call": 0x08, "tls": len(CODE)}.get(shape, 0), phoff, 0, 0, ehsize, phentsize, phnum, 64, 0, 0,
    )
    phdrs = b"".join([
        phdr(1, 5, file_text, TEXT_VADDR, TEXT_SIZE, TEXT_SIZE, PAGE),      # PT_LOAD R+X
        phdr(1, 6, file_data, DATA_VADDR, DATA_SIZE, DATA_SIZE, PAGE),      # PT_LOAD RW
        phdr(2, 6, file_data + (dynamic_at - DATA_VADDR), dynamic_at, len(dyn), len(dyn), 8),  # PT_DYNAMIC
    ])
    blob = header + phdrs
    blob += b"\0" * (file_text - len(blob))
    blob += bytes(text) + bytes(data)
    assert len(blob) == total, (len(blob), total)
    open(out, "wb").write(blob)
    print("make: %s %d bytes, shape %s, entry 0x%x, text at 0x%x (%d bytes), data at 0x%x, %d relocations"
          % (out, len(blob), shape, {"call": 0x08, "tls": len(CODE)}.get(shape, 0), TEXT_VADDR, TEXT_SIZE, DATA_VADDR, len(relas)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
