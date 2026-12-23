#!/usr/bin/env python3
"""Which of the object's refused words sit in code its start-up path can reach? (docs/DECISIONS.md entry 731)

Why this exists: the coverage figure is counted per distinct word weighted by how often the object uses it, and the
histogram that comes out of it cannot tell a family with 100,000 refused words in code that never runs from one with 2,000
in the start-up path. The instruction the translator refuses costs nothing until something executes it. So the question this
answers is: of the words this object refuses, how much is in functions a direct call or branch chain reaches from the
object's own entry points, and how much is in functions nothing in the object calls.

What it measures, exactly:
  - functions from `.symtab` (STT_FUNC with a size), because the object carries its symbols;
  - edges from the direct branch forms only - B, BL and B.cond with an immediate - resolved inside the object; indirect
    calls through registers are not followed, so this is a lower bound on reachability, and it says so;
  - roots: every function symbol exported from `.dynsym` (global, default visibility) plus every pointer in `.init_array`,
    which is what a loader will call;
  - refused words: the words `crates/arm64/examples/translator_census` refuses, read from its output, intersected with each
    function's own word counts.

usage: scripts/arm64-reachable-words.py <object> <census output>
"""
import collections
import struct
import sys

SHT_SYMTAB = 2
SHT_DYNSYM = 11
SHT_INIT_ARRAY = 14
STT_FUNC = 2
SHF_EXECINSTR = 0x4
STB_GLOBAL = 1
STV_DEFAULT = 0


def sections(data):
    shoff = struct.unpack_from('<Q', data, 0x28)[0]
    shentsize = struct.unpack_from('<H', data, 0x3A)[0]
    shnum = struct.unpack_from('<H', data, 0x3C)[0]
    out = []
    for i in range(shnum):
        base = shoff + i * shentsize
        name, kind, flags, addr, off, size, link, info, align, entsize = struct.unpack_from('<IIQQQQIIQQ', data, base)
        out.append({'name': name, 'type': kind, 'flags': flags, 'addr': addr, 'offset': off, 'size': size,
                    'link': link, 'entsize': entsize})
    return out


def symbol_table(data, sec, shstr):
    """(name, value, size, info, other) for every symbol in a table section."""
    out = []
    if sec['entsize'] == 0:
        return out
    count = sec['size'] // sec['entsize']
    strtab = shstr[sec['link']]
    strings = data[strtab['offset']:strtab['offset'] + strtab['size']]
    for i in range(count):
        base = sec['offset'] + i * sec['entsize']
        name_off, info, other, shndx, value, size = struct.unpack_from('<IBBHQQ', data, base)
        end = strings.find(b'\0', name_off)
        name = strings[name_off:end].decode('utf-8', 'replace') if name_off else ''
        out.append({'name': name, 'value': value, 'size': size, 'info': info, 'other': other, 'shndx': shndx})
    return out


def exec_secs_preview(shstr):
    return [s for s in shstr if s['type'] == 1 and (s['flags'] & SHF_EXECINSTR) and s['size']]


def branch_target(word, addr):
    """The target of a direct B, BL or B.cond, or None. Bionic's object is A64."""
    # B  / BL:  000101 | 001101, imm26 signed, *4
    if (word & 0x7C000000) == 0x14000000:
        imm = word & 0x03FFFFFF
        if imm & 0x02000000:
            imm -= 0x04000000
        return addr + imm * 4
    # B.cond: 0101010 0 imm19
    if (word & 0xFF000010) == 0x54000000:
        imm = (word >> 5) & 0x7FFFF
        if imm & 0x40000:
            imm -= 0x80000
        return addr + imm * 4
    return None


def main() -> int:
    if len(sys.argv) < 3:
        print('arm64-reachable-words: usage: scripts/arm64-reachable-words.py <object> <census output> [--list-reached]', file=sys.stderr)
        return 2
    path, census_path = sys.argv[1], sys.argv[2]
    data = open(path, 'rb').read()
    if data[:4] != b'\x7fELF':
        raise SystemExit('arm64-reachable-words: %s is not an ELF object' % path)
    # The wrong-object guard: this instrument exists to measure the ARM64 translator, and it once measured an x86-64 object
    # and reported a confident figure for it. e_machine 183 is AArch64; anything else is refused with what it found, and every
    # run prints the object's digest and size so a figure can be traced to bytes (docs/DECISIONS.md entry 734).
    import hashlib
    machine = struct.unpack_from('<H', data, 0x12)[0]
    if machine != 183:
        raise SystemExit('arm64-reachable-words: %s is e_machine %d, not AArch64 (183), so it is not the object the translator'
                         ' is measured against' % (path, machine))
    print('arm64 reachable words: object %s sha256 %s %d bytes, e_machine %d'
          % (path, hashlib.sha256(data).hexdigest(), len(data), machine))
    shstr = sections(data)
    shstrtab = shstr[struct.unpack_from('<H', data, 0x3E)[0]]
    names = data[shstrtab['offset']:shstrtab['offset'] + shstrtab['size']]

    def sec_name(sec):
        end = names.find(b'\0', sec['name'])
        return names[sec['name']:end].decode('utf-8', 'replace')

    # The census prints `refused <count> 0x<word> <reason>` per line, which is the form translator_census writes.
    refused = {}
    for line in open(census_path, encoding='utf-8'):
        parts = line.split()
        if len(parts) < 3 or parts[0] != 'refused':
            continue
        refused[int(parts[2], 16)] = int(parts[1])

    # The object is stripped of `.symtab`, so function boundaries come from `.dynsym`: every STT_FUNC there is a start, and
    # a function's range runs to the next start in the same executable section. That over-states a range wherever the object
    # has padding or a local function between two exported ones, which is why the figure is reported as a bound rather than as
    # an exact count (docs/DECISIONS.md entry 731).
    funcs = {}
    exported = set()
    for sec in shstr:
        if sec['type'] not in (SHT_SYMTAB, SHT_DYNSYM):
            continue
        for sym in symbol_table(data, sec, shstr):
            if (sym['info'] & 0xF) != STT_FUNC or not sym['value']:
                continue
            funcs.setdefault(sym['value'], {'size': sym['size'], 'name': sym['name']})
            if (sec['type'] == SHT_DYNSYM and (sym['info'] >> 4) == STB_GLOBAL
                    and (sym['other'] & 0x3) == STV_DEFAULT):
                exported.add(sym['value'])
    # Ranges to the next start, for the symbols that carry no size.
    for sec in exec_secs_preview(shstr):
        starts = sorted(a for a in funcs if sec['addr'] <= a < sec['addr'] + sec['size'])
        for i, addr in enumerate(starts):
            end = starts[i + 1] if i + 1 < len(starts) else sec['addr'] + sec['size']
            if funcs[addr]['size'] == 0:
                funcs[addr]['size'] = max(4, end - addr)

    exec_secs = [s for s in shstr if s['type'] == 1 and (s['flags'] & SHF_EXECINSTR) and s['size']]

    def section_of(addr):
        for s in exec_secs:
            if s['addr'] <= addr < s['addr'] + s['size']:
                return s
        return None


    # Per-function word counts, and the direct-branch edges out of each function.
    # Address -> the function that contains it, so a branch into a function's middle lands on that function.
    import bisect
    starts_by_section = {}
    for sec in exec_secs:
        starts_by_section[(sec['addr'], sec['size'])] = sorted(
            a for a in funcs if sec['addr'] <= a < sec['addr'] + sec['size'])
    containing = {}

    def containing_of(addr):
        for sec in exec_secs:
            if sec['addr'] <= addr < sec['addr'] + sec['size']:
                starts = starts_by_section[(sec['addr'], sec['size'])]
                i = bisect.bisect_right(starts, addr) - 1
                return starts[i] if i >= 0 else None
        return None

    edges = collections.defaultdict(set)
    per_func_refused = collections.Counter()
    for start, info in funcs.items():
        sec = section_of(start)
        if sec is None:
            continue
        end = min(start + info['size'], sec['addr'] + sec['size'])
        for addr in range(start, end, 4):
            word = struct.unpack_from('<I', data, sec['offset'] + (addr - sec['addr']))[0]
            if word in refused:
                per_func_refused[start] += 1
            target = branch_target(word, addr)
            if target is None:
                continue
            # The function that CONTAINS the target, not the one that starts at it: a branch into the middle of a function
            # still means that function runs, and requiring an exact match made the closure reach 59 of 15,290 functions -
            # a closure that measured almost nothing while looking like a measurement (docs/DECISIONS.md entry 732).
            owner = containing_of(target)
            if owner is not None:
                edges[start].add(owner)

    # The roots are what a loader calls, not everything the object exports: the ELF entry point, every `.init_array` pointer,
    # and the two names a host calls into a library like this one. Exported symbols are deliberately not roots - treating every
    # export as start-up would mark the whole library reachable and answer a different question (docs/DECISIONS.md entry 731).
    roots = set()
    entry = struct.unpack_from('<Q', data, 0x18)[0]
    if entry in funcs:
        roots.add(entry)
    for name in ('JNI_OnLoad', 'ANativeActivity_onCreate', 'Java_org_luanti_android_LuantiActivity_nativeInit'):
        for addr, info in funcs.items():
            if info['name'] == name:
                roots.add(addr)
    # `.init_array` in a PIE is a table of zeros whose real pointers live in `.rela.dyn` as R_AARCH64_RELATIVE entries, so the
    # table is read through the relocations rather than from its bytes - reading the bytes gives zeros and no roots at all.
    init_ranges = [(s['addr'], s['addr'] + s['size']) for s in shstr if s['type'] == SHT_INIT_ARRAY and s['size']]
    for sec in shstr:
        if sec['type'] != 4 or sec['entsize'] != 24:  # SHT_RELA, Elf64_Rela
            continue
        for i in range(sec['size'] // 24):
            off, info, addend = struct.unpack_from('<QQq', data, sec['offset'] + i * 24)
            # Any relocation whose slot is inside `.init_array` and whose addend lands in executable code is an init pointer.
            # This object uses relocation type 8 for them rather than the 1027 the ABI names for R_AARCH64_RELATIVE, which is
            # why the type is not what decides it: the slot and the target are (docs/DECISIONS.md entry 731).
            for lo, hi in init_ranges:
                if lo <= off < hi and section_of(addend) is not None:
                    if addend in funcs:
                        roots.add(addend)
                    else:
                        # A start that carries no symbol still has to be a root, so it gets one under its own address.
                        funcs[addend] = {'size': 0, 'name': 'init_array_%x' % addend}
                        roots.add(addend)

    seen = set()
    queue = collections.deque(roots)
    while queue:
        node = queue.popleft()
        if node in seen:
            continue
        seen.add(node)
        for nxt in edges.get(node, ()):
            if nxt not in seen:
                queue.append(nxt)

    reachable = sum(per_func_refused[a] for a in seen)
    unreachable = sum(per_func_refused[a] for a in per_func_refused if a not in seen)
    total = reachable + unreachable
    print('arm64 reachable words: %d function(s) from the symbol tables, %d root(s) from e_entry, .init_array and the host entry points' % (len(funcs), len(roots)))
    print('arm64 reachable words: %d reached through direct branches, %d not reached' % (len(seen), len(funcs) - len(seen)))
    print('arm64 reachable words: refused words in reached functions %d, in unreached functions %d, total %d'
          % (reachable, unreachable, total))
    if total:
        print('arm64 reachable words: %.3f%% of the refused weight sits in code the direct-branch closure reaches'
              % (100.0 * reachable / total))
    if '--list-reached' in sys.argv[3:]:
        # The work order: every refused word the reached functions contain, most frequent first, with the functions it blocks.
        per_word = collections.Counter()
        where = collections.defaultdict(collections.Counter)
        for addr in seen:
            info = funcs[addr]
            sec = section_of(addr)
            if sec is None:
                continue
            end = min(addr + info['size'], sec['addr'] + sec['size'])
            for a in range(addr, end, 4):
                word = struct.unpack_from('<I', data, sec['offset'] + (a - sec['addr']))[0]
                if word in refused:
                    per_word[word] += 1
                    where[word][info['name'] or hex(addr)] += 1
        for word, count in per_word.most_common(40):
            names = ', '.join('%s x%d' % (n, c) for n, c in where[word].most_common(3))
            print('arm64 reached refused word 0x%08x x%d  in %s' % (word, count, names))
        print('arm64 reached refused words: %d distinct word(s)' % len(per_word))
    top = collections.Counter()
    for addr in seen:
        top[funcs[addr]['name'] or hex(addr)] += per_func_refused[addr]
    for name, count in top.most_common(10):
        if count:
            print('arm64 reachable words: reached function %s carries %d refused word(s)' % (name, count))
    return 0


if __name__ == '__main__':
    sys.exit(main())
