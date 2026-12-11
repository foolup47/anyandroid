#!/usr/bin/env python3
"""Run a compiled C++ object's own throw and catch in the emulator, with host shims only for what it imports.

The object is loaded at the addresses its own linker gave it, its imports are bound to shim slots this script
writes, and its own __cxa_throw, its own personality routine and its own libunwind do the dispatch. Nothing here
chooses a landing pad: if the catch is reached, the object's runtime reached it.

Every shim is a slot holding a single `ret`, so the emulator stops there and this script does the work in Python.
A call to a shim this script does not implement stops the run and names the name, rather than returning zero.

What this establishes: the object's own runtime, running on an emulated AArch64 core, found a landing pad in the
object's own .eh_frame and .gcc_except_table, the personality routine was entered, __cxa_begin_catch ran, and the
catch block returned the value the fixture's source says it returns. What it does not establish: anything about
this repository's own unwinder, anything about execution on AnyAndroid, or anything about a Windows host. The
imports this script implements are host code standing in for glibc, and the evidence is labelled as such.

usage: arm64-ehdemo.py <object> <entry-symbol> [<argument>] [<expected-sha256>]

The expected digest defaults to the census object in fixtures/arm64/b3. A different object has to be named by
its digest on the command line, so a run cannot quietly measure something other than what it says it measured.
"""
import hashlib
import struct
import sys

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_HOOK_CODE, UcError
from unicorn.arm64_const import (
    UC_ARM64_REG_PC, UC_ARM64_REG_LR, UC_ARM64_REG_SP, UC_ARM64_REG_X0, UC_ARM64_REG_X1, UC_ARM64_REG_X2, UC_ARM64_REG_X8, UC_ARM64_REG_X29,
    UC_ARM64_REG_TPIDR_EL0,
)

PT_LOAD = 1
PT_DYNAMIC = 2
PT_TLS = 7
DT_NULL, DT_NEEDED, DT_PLTRELSZ, DT_HASH, DT_STRTAB, DT_SYMTAB, DT_RELA, DT_RELASZ, DT_STRSZ = 0, 1, 2, 4, 5, 6, 7, 8, 10
DT_JMPREL = 23
R_AARCH64_ABS64, R_AARCH64_GLOB_DAT, R_AARCH64_JUMP_SLOT, R_AARCH64_RELATIVE, R_AARCH64_TLSDESC = 257, 1025, 1026, 1027, 1031
RET = 0xD65F03C0
# the object the census in fixtures/arm64/b3 and docs/DECISIONS.md entry 168 names
OBJECT_SHA256 = "6bba59bf471fbdfb03e2e7a39306bde7ab51d1084160169fe5c0f9da10e2e89e"
# the object's own personality routine, its __cxa_begin_catch, and the landing pad entry 197 read out of b3_catch's LSDA
B3_CATCH_LANDING_PAD = 0x21FF0
# rt_sigprocmask, which libunwind calls while naming a function; a refusal there is a modelled answer, not a zero
SYSCALL_ANSWERS = {135: 0xFFFFFFFFFFFFFFFF}

HEAP = 0x01000000
STACK = 0x02000000
SHIMS = 0x03000000
TLS = 0x04000000
TLS_RESOLVER = SHIMS + 0xFF00


def elf(data):
    phoff, = struct.unpack_from("<Q", data, 0x20)
    phentsize, phnum = struct.unpack_from("<HH", data, 0x36)
    loads, tls, dynamic = [], None, None
    for i in range(phnum):
        base = phoff + i * phentsize
        p_type, p_flags, p_offset, p_vaddr, p_paddr, p_filesz, p_memsz, p_align = struct.unpack_from(
            "<IIQQQQQQ", data, base)
        if p_type == PT_LOAD:
            loads.append((p_offset, p_vaddr, p_filesz, p_memsz))
        elif p_type == PT_TLS:
            tls = (p_vaddr, p_filesz, p_memsz)
        elif p_type == PT_DYNAMIC:
            dynamic = (p_offset, p_filesz)
    return loads, tls, dynamic


def translator(loads):
    def to_offset(vaddr):
        for offset, v, filesz, memsz in loads:
            if v <= vaddr < v + filesz:
                return offset + (vaddr - v)
        raise SystemExit("arm64-ehdemo: 0x%x is not inside a loaded segment" % vaddr)
    return to_offset


def dynamic_entries(data, dynamic):
    offset, size = dynamic
    out = {}
    for i in range(size // 16):
        tag, value = struct.unpack_from("<qQ", data, offset + i * 16)
        if tag == DT_NULL:
            break
        out.setdefault(tag, value)
    return out


def symbols(data, dyn, to_offset):
    strtab = to_offset(dyn[DT_STRTAB])
    symtab = to_offset(dyn[DT_SYMTAB])
    strsz = dyn.get(DT_STRSZ, 0)
    count = None
    if DT_HASH in dyn:
        hash_at = to_offset(dyn[DT_HASH])
        _, count = struct.unpack_from("<II", data, hash_at)
    out = []
    index = 0
    while count is None or index < count:
        name, info, other, shndx, value, size = struct.unpack_from("<IBBHQQ", data, symtab + index * 24)
        if name >= strsz:
            break
        end = data.index(b"\0", strtab + name)
        out.append(data[strtab + name:end].decode("ascii", "replace"))
        index += 1
        if index > 4000:
            break
    return out



def local_symbols(data, wanted):
    """Find names in the object's .symtab, which is where its own runtime routines live.

    __gxx_personality_v0 and __cxa_begin_catch are LOCAL and HIDDEN in this object, so they are in .symtab and not
    in .dynsym; the dynamic symbol table the loader reads does not name them at all. A stripped object has no
    .symtab, and this refuses rather than watching an address it guessed.
    """
    shoff, = struct.unpack_from("<Q", data, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    def section(index):
        return struct.unpack_from("<IIQQQQIIQQ", data, shoff + index * shentsize)
    names_at = section(shstrndx)[4]
    found = {}
    for index in range(shnum):
        name_off, sh_type, sh_flags, sh_addr, sh_offset, sh_size, sh_link = section(index)[:7]
        label = data[names_at + name_off:data.index(b"\0", names_at + name_off)].decode()
        if label != ".symtab":
            continue
        strings = section(sh_link)[4]
        for i in range(sh_size // 24):
            st_name, st_info, st_other, st_shndx, st_value, st_size = struct.unpack_from(
                "<IBBHQQ", data, sh_offset + i * 24)
            if st_shndx == 0 or not st_name:
                continue
            end = data.index(b"\0", strings + st_name)
            symbol = data[strings + st_name:end].decode()
            if symbol in wanted:
                found[symbol] = st_value
    return found


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    data = open(argv[1], "rb").read()
    digest = hashlib.sha256(data).hexdigest()
    expected = argv[4] if len(argv) > 4 else OBJECT_SHA256
    if digest != expected:
        print("arm64-ehdemo: %s is sha256 %s, not the %s this run was asked for" % (argv[1], digest, expected),
              file=sys.stderr)
        return 1
    entry_name = argv[2]
    argument = int(argv[3], 0) if len(argv) > 3 else 1
    loads, tls, dynamic = elf(data)
    to_offset = translator(loads)
    dyn = dynamic_entries(data, dynamic)
    names = symbols(data, dyn, to_offset)
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    top = max(vaddr + memsz for _, vaddr, _, memsz in loads)
    uc.mem_map(0, (top + 0xFFF) & ~0xFFF)
    for offset, vaddr, filesz, memsz in loads:
        uc.mem_write(vaddr, data[offset:offset + filesz])
        if memsz > filesz:
            uc.mem_write(vaddr + filesz, b"\0" * (memsz - filesz))
    uc.mem_map(HEAP, 0x100000)
    uc.mem_map(STACK, 0x10000)
    uc.mem_map(SHIMS, 0x10000)
    # the thread pointer points at this block, so it has to be as large as the object's own TLS segment: an -O0
    # build reserves a 0x40028-byte block, and a 0x1000-byte mapping faults on the first large offset
    tls_size = ((tls[2] if tls else 0) + 0xFFF) & ~0xFFF
    uc.mem_map(TLS, max(tls_size, 0x1000))
    # shim slots: one `ret` per imported name, sixteen bytes apart
    slots = {}
    text = bytearray(0x10000)
    for index, name in enumerate(names):
        if not name:
            continue
        slot = SHIMS + index * 16
        struct.pack_into("<I", text, index * 16, RET)
        slots[slot] = name
    struct.pack_into("<I", text, 0xFF00, RET)
    uc.mem_write(SHIMS, bytes(text))
    slots[TLS_RESOLVER] = "__tls_resolver"
    shim_for = {name: addr for addr, name in slots.items()}
    # bind the imports
    census = {}
    bound = 0
    own = 0
    symtab_off = to_offset(dyn[DT_SYMTAB])
    for table, kind_default in ((dyn.get(DT_JMPREL), R_AARCH64_JUMP_SLOT), (dyn.get(DT_RELA), None)):
        if not table:
            continue
        size = dyn.get(DT_PLTRELSZ) if kind_default else dyn.get(DT_RELASZ)
        table_at = to_offset(table)
        for i in range(size // 24):
            offset, info, addend = struct.unpack_from("<QQq", data, table_at + i * 24)
            kind = info & 0xFFFFFFFF
            sym = info >> 32
            if kind in (R_AARCH64_JUMP_SLOT, R_AARCH64_GLOB_DAT) and sym < len(names):
                shndx, = struct.unpack_from("<H", data, symtab_off + sym * 24 + 6)
                value, = struct.unpack_from("<Q", data, symtab_off + sym * 24 + 8)
                if shndx != 0:
                    # a symbol the object defines itself: bind it to its own address, never to a shim
                    uc.mem_write(offset, struct.pack("<Q", value))
                    own += 1
                else:
                    target = shim_for.get(names[sym])
                    if target is None:
                        print("arm64-ehdemo: %s is undefined and has no shim" % names[sym], file=sys.stderr)
                        return 1
                    uc.mem_write(offset, struct.pack("<Q", target))
                    bound += 1
            elif kind == R_AARCH64_RELATIVE:
                uc.mem_write(offset, struct.pack("<Q", addend))
            elif kind == R_AARCH64_TLSDESC:
                uc.mem_write(offset, struct.pack("<QQ", TLS_RESOLVER, addend))
            elif kind == R_AARCH64_ABS64:
                uc.mem_write(offset, struct.pack("<Q", addend))
            else:
                print("arm64-ehdemo: relocation type %d at 0x%x is not one this probe applies" % (kind, offset),
                      file=sys.stderr)
                return 1
            census[kind] = census.get(kind, 0) + 1
    tls_base = TLS
    uc.reg_write(UC_ARM64_REG_TPIDR_EL0, tls_base)
    sp = STACK + 0x8000
    uc.reg_write(UC_ARM64_REG_SP, sp)
    uc.reg_write(UC_ARM64_REG_X29, 0)
    uc.reg_write(UC_ARM64_REG_LR, 0xDEADBEEFDEADBEEF)
    heap = [HEAP]
    log = HEAP + 0x80000
    name_ptr = HEAP + 0x90000
    uc.mem_write(name_ptr, b"\0")
    uc.mem_write(log, struct.pack("<i", 0))
    state = {"stop": None, "phdr_lr": None, "trace": [], "allocs": [], "reasons": [], "syscalls": [],
             "queries": [], "phdr_returns": [], "sects": [], "watch": {}}

    def alloc(size, align=16):
        if align < 16:
            align = 16
        addr = (heap[0] + align - 1) & ~(align - 1)
        size = (size + 15) & ~15
        heap[0] = addr + size
        state["allocs"].append((addr, size))
        return addr

    def read_cstr(uc_, address):
        out = bytearray()
        while True:
            byte = uc_.mem_read(address + len(out), 1)
            if byte == b"\0":
                return bytes(out)
            out += byte

    def hook(uc_, address, size_, user):
        if address == SHIMS + 0xFFF0:
            # the callback dl_iterate_phdr was handed has returned
            result = uc_.reg_read(UC_ARM64_REG_X0)
            state["phdr_returns"].append(result)
            sects, = struct.unpack("<Q", bytes(uc_.mem_read(state["phdr_data"] + 8, 8)))
            if sects:
                state["sects"].append(struct.unpack("<QQ", bytes(uc_.mem_read(sects, 16))))
            uc_.reg_write(UC_ARM64_REG_PC, state["phdr_lr"])
            uc_.reg_write(UC_ARM64_REG_X0, result)
            return
        if address in state["watch"]:
            state["watch"][address] += 1
            if address == state.get("personality_at"):
                # the personality takes (version, actions, class, exception, context); record the first three
                state["reasons"].append((uc_.reg_read(UC_ARM64_REG_X0), uc_.reg_read(UC_ARM64_REG_X1),
                                         uc_.reg_read(UC_ARM64_REG_X2)))
        name = slots.get(address)
        if name is None:
            return
        if state.get("trace") is not None:
            state["trace"].append((name, uc_.reg_read(UC_ARM64_REG_LR)))
        x0 = uc_.reg_read(UC_ARM64_REG_X0)
        x1 = uc_.reg_read(UC_ARM64_REG_X1)
        lr = uc_.reg_read(UC_ARM64_REG_LR)
        if name == "__tls_resolver":
            # the descriptor's argument is the offset of the variable in the thread's block
            # a TLSDESC resolver returns the offset of the variable from the thread pointer; the caller adds
            # tpidr_el0 itself, so returning an absolute address here would double the base
            arg = struct.unpack("<Q", uc_.mem_read(x0 + 8, 8))[0]
            uc_.reg_write(UC_ARM64_REG_X0, arg)
        elif name == "malloc":
            uc_.reg_write(UC_ARM64_REG_X0, alloc(x0))
        elif name == "aligned_alloc":
            # aligned_alloc(alignment, size): the alignment comes first
            uc_.reg_write(UC_ARM64_REG_X0, alloc(x1, x0))
        elif name == "realloc":
            uc_.reg_write(UC_ARM64_REG_X0, alloc(x1))
        elif name == "free":
            uc_.reg_write(UC_ARM64_REG_X0, 0)
        elif name in ("memcpy", "memmove"):
            uc_.mem_write(x0, bytes(uc_.mem_read(x1, uc_.reg_read(UC_ARM64_REG_X2))))
            uc_.reg_write(UC_ARM64_REG_X0, x0)
        elif name.startswith("pthread"):
            uc_.reg_write(UC_ARM64_REG_X0, 0)
        elif name == "memset":
            count = uc_.reg_read(UC_ARM64_REG_X2)
            uc_.mem_write(x0, bytes([x1 & 0xFF]) * count)
            uc_.reg_write(UC_ARM64_REG_X0, x0)
        elif name == "memchr":
            count = uc_.reg_read(UC_ARM64_REG_X2)
            hay = bytes(uc_.mem_read(x0, count))
            at = hay.find(bytes([x1 & 0xFF]))
            uc_.reg_write(UC_ARM64_REG_X0, 0 if at < 0 else x0 + at)
        elif name == "bcmp" or name == "strcmp":
            if name == "bcmp":
                count = uc_.reg_read(UC_ARM64_REG_X2)
                a = bytes(uc_.mem_read(x0, count))
                b = bytes(uc_.mem_read(x1, count))
                uc_.reg_write(UC_ARM64_REG_X0, 0 if a == b else (1 if a > b else -1))
            else:
                a = read_cstr(uc_, x0)
                b = read_cstr(uc_, x1)
                uc_.reg_write(UC_ARM64_REG_X0, 0 if a == b else (1 if a > b else -1))
        elif name == "strlen":
            uc_.reg_write(UC_ARM64_REG_X0, len(read_cstr(uc_, x0)))
        elif name in ("dladdr", "dlsym"):
            uc_.reg_write(UC_ARM64_REG_X0, 0)
        elif name == "dl_iterate_phdr":
            # describe this one object to the callback, then let the guest run it
            phoff, = struct.unpack_from("<Q", data, 0x20)
            phentsize, phnum = struct.unpack_from("<HH", data, 0x36)
            info = alloc(64)
            state["queries"].append(struct.unpack("<Q", bytes(uc_.mem_read(x1 + 16, 8)))[0])
            # dl_phdr_info: address, name, phdr table, count; the callback is then run with (info, size, data)
            uc_.mem_write(info, struct.pack("<QQQH", 0, name_ptr, phoff, phnum) + b"\0" * (32 - 26))
            state["phdr_lr"] = lr
            state["phdr_data"] = x1
            # the callback takes (info, size, data); data arrives in x1 at the import site
            uc_.reg_write(UC_ARM64_REG_X0, info)
            uc_.reg_write(UC_ARM64_REG_X1, 64)
            uc_.reg_write(UC_ARM64_REG_X2, x1)
            uc_.reg_write(UC_ARM64_REG_LR, SHIMS + 0xFFF0)
            uc_.reg_write(UC_ARM64_REG_PC, x0)
            return
        elif name == "syscall":
            # libunwind asks the kernel for a signal mask while naming a function, and a failed call is fine there.
            # Any other number is a call this probe does not model, and it stops rather than answering zero.
            if x0 not in SYSCALL_ANSWERS:
                state["stop"] = "unimplemented syscall %d from 0x%x" % (x0, lr)
                uc_.emu_stop()
                return
            state["syscalls"].append((x0, lr))
            uc_.reg_write(UC_ARM64_REG_X0, SYSCALL_ANSWERS[x0])
        elif name == "abort":
            x8 = uc_.reg_read(UC_ARM64_REG_X8)
            state["stop"] = "the object called %s from 0x%x with x8 %#x x0 %#x x1 %#x x2 %#x" % (
                name, lr, x8, x0, x1, uc_.reg_read(UC_ARM64_REG_X2))
            uc_.emu_stop()
            return
        elif name in ("fprintf", "fwrite", "fputc", "fflush", "snprintf", "vfprintf"):
            uc_.reg_write(UC_ARM64_REG_X0, 0)
        elif name == "__errno_location":
            uc_.reg_write(UC_ARM64_REG_X0, TLS)
        else:
            state["stop"] = "unimplemented import %s" % name
            uc_.emu_stop()
            return
        uc_.reg_write(UC_ARM64_REG_PC, lr)

    uc.hook_add(UC_HOOK_CODE, hook)
    symtab = to_offset(dyn[DT_SYMTAB])
    entry = None
    for index, name in enumerate(names):
        if name == entry_name:
            _, _, _, _, entry, _ = struct.unpack_from("<IBBHQQ", data, symtab + index * 24)
    watched = local_symbols(data, ("__gxx_personality_v0", "__cxa_begin_catch"))
    for symbol, where in (("__gxx_personality_v0", "personality_at"), ("__cxa_begin_catch", "begin_catch_at")):
        if symbol not in watched:
            print("arm64-ehdemo: the object's .symtab does not name %s, so this probe cannot count its entries"
                  % symbol, file=sys.stderr)
            return 1
        state[where] = watched[symbol]
        state["watch"][watched[symbol]] = 0
    if entry is None:
        print("arm64-ehdemo: the object exports no %s" % entry_name, file=sys.stderr)
        return 1
    if entry_name == "b3_catch" and digest == OBJECT_SHA256:
        state["watch"][B3_CATCH_LANDING_PAD] = 0
    uc.reg_write(UC_ARM64_REG_X0, argument)
    uc.reg_write(UC_ARM64_REG_X1, log)
    names_for = {R_AARCH64_ABS64: "ABS64", R_AARCH64_GLOB_DAT: "GLOB_DAT", R_AARCH64_JUMP_SLOT: "JUMP_SLOT",
                 R_AARCH64_RELATIVE: "RELATIVE", R_AARCH64_TLSDESC: "TLSDESC"}
    print("arm64-ehdemo: object sha256 %s, %d imports bound to shims, %d symbols bound to the object's own "
          "address, relocations applied: %s"
          % (digest, bound, own, ", ".join("%s %d" % (names_for.get(k, k), census[k]) for k in sorted(census))))
    try:
        uc.emu_start(entry, 0xDEADBEEFDEADBEEF, count=4000000)
    except UcError as exc:
        print("arm64-ehdemo: the run faulted: %s at pc 0x%x, x0 0x%x x1 0x%x lr 0x%x" % (
            exc, uc.reg_read(UC_ARM64_REG_PC), uc.reg_read(UC_ARM64_REG_X0),
            uc.reg_read(UC_ARM64_REG_X1), uc.reg_read(UC_ARM64_REG_LR)))
        print("arm64-ehdemo: imports called, in order: %s" % " ".join("%s@%#x" % t for t in state["trace"]))
        if state["stop"]:
            print("arm64-ehdemo: %s" % state["stop"])
        return 1
    if state["stop"]:
        print("arm64-ehdemo: stopped: %s" % state["stop"])
        return 1
    found = sum(1 for r in state["phdr_returns"] if r)
    sections = sorted(set(state["sects"]))
    print("arm64-ehdemo: %d program-header queries, %d answered found, section %s"
          % (len(state["queries"]), found,
             " ".join("0x%x..0x%x" % (lo, lo + hi) for lo, hi in sections) if sections else "none"))
    if state["syscalls"]:
        print("arm64-ehdemo: syscalls answered -1: %s"
              % " ".join("%d@0x%x" % call for call in state["syscalls"]))
    landing = state["watch"].get(B3_CATCH_LANDING_PAD, 0)
    print("arm64-ehdemo: %s(%d) returned 0x%x with log %d: personality entered %d times, "
          "__cxa_begin_catch %d times, landing pad 0x21ff0 %d times"
          % (entry_name, argument, uc.reg_read(UC_ARM64_REG_X0),
             struct.unpack("<i", bytes(uc.mem_read(log, 4)))[0],
             state["watch"].get(state.get("personality_at"), 0),
             state["watch"].get(state.get("begin_catch_at"), 0), landing))
    for version, actions, klass in state["reasons"]:
        print("arm64-ehdemo:   personality version %d actions 0x%x class 0x%x" % (version, actions, klass))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
