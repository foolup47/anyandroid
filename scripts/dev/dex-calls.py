#!/usr/bin/env python3
"""Which methods does one DEX method call?

A development tool, not part of the runtime (docs/WORKING_RULES.md, "a throwaway tool that answered a
question goes in the repository"). It exists because the editor's word count never arrives and the
question was what the app's own lambdas actually call.

It parses a DEX enough to name classes, methods and their code, then reads each method's instruction
array and reports the methods it invokes. The invoke list is found by scanning the instruction array
for invoke-* instructions and decoding their method index; the instruction array is walked from the
code_item header, so the scan cannot run past the method's own code. It does not decode operands of
anything else, and it does not follow virtual dispatch: an invoke-virtual of
`TextView.setText(CharSequence)` is reported as written, not as whatever override it lands on.

    scripts/dev/dex-calls.py <app.apk|classes.dex> <Lpkg/Class;> [name-substring]
    scripts/dev/dex-calls.py <app.apk|classes.dex> --callers <name-substring>
    scripts/dev/dex-calls.py <app.apk|classes.dex> --strings <Lpkg/Class;>

With no name substring it lists every method of the class. A lambda body lives in the class that
declared it (`lambda$onCreate$0`), and its run/onGlobalLayout trampoline lives in a synthetic class
(`Editor$$ExternalSyntheticLambda13`), so asking for both is how a lambda's body is read.
"""

import struct
import sys
import zipfile

INVOKE = {0x6E, 0x6F, 0x70, 0x71, 0x72, 0x74, 0x75, 0xFC, 0xFD, 0xFE}


def uleb(b, i):
    result = shift = 0
    while True:
        x = b[i]
        i += 1
        result |= (x & 0x7F) << shift
        if not x & 0x80:
            return result, i
        shift += 7


def sleb(b, i):
    result = shift = 0
    while True:
        x = b[i]
        i += 1
        result |= (x & 0x7F) << shift
        shift += 7
        if not x & 0x80:
            if x & 0x40:
                result -= 1 << shift
            return result, i


class Dex:
    def __init__(self, data):
        self.d = data
        n = lambda off: struct.unpack_from("<I", data, off)[0]
        (self.string_ids_size, self.string_ids_off, self.type_ids_size, self.type_ids_off,
         self.proto_ids_size, self.proto_ids_off, self.field_ids_size, self.field_ids_off,
         self.method_ids_size, self.method_ids_off, self.class_defs_size,
         self.class_defs_off) = struct.unpack_from("<12I", data, 56)

    def string(self, i):
        off = struct.unpack_from("<I", self.d, self.string_ids_off + 4 * i)[0]
        _, p = uleb(self.d, off)  # utf16 length
        end = self.d.index(b"\x00", p)
        return self.d[p:end].decode("utf-8", "replace")

    def type(self, i):
        return self.string(struct.unpack_from("<I", self.d, self.type_ids_off + 4 * i)[0])

    def proto(self, i):
        shorty, ret, params_off = struct.unpack_from("<3I", self.d, self.proto_ids_off + 12 * i)
        params = ""
        if params_off:
            size = struct.unpack_from("<I", self.d, params_off)[0]
            types = struct.unpack_from("<%dH" % size, self.d, params_off + 4)
            params = "".join(self.type(t) for t in types)
        return "%s(%s)" % (self.type(ret), params)

    def method(self, i):
        cls, proto, name = struct.unpack_from("<3H", self.d, self.method_ids_off + 8 * i)
        return "%s->%s%s" % (self.type(cls), self.string(name), self.proto(proto))

    def class_defs(self):
        for k in range(self.class_defs_size):
            cls, _flags, _super, _ifs, _src, _ann, data_off, _sv = struct.unpack_from(
                "<8I", self.d, self.class_defs_off + 32 * k)
            yield self.type(cls), data_off

    def methods_of(self, data_off):
        """(method_index, code_off) for every method the class declares."""
        if data_off == 0:
            return
        p = data_off
        sf, p = uleb(self.d, p)
        inf, p = uleb(self.d, p)
        dm, p = uleb(self.d, p)
        vm, p = uleb(self.d, p)
        for _ in range(sf + inf):
            _, p = uleb(self.d, p)
            _, p = uleb(self.d, p)
        for count in (dm, vm):
            idx = 0
            for _ in range(count):
                diff, p = uleb(self.d, p)
                idx += diff
                _flags, p = uleb(self.d, p)
                code_off, p = uleb(self.d, p)
                yield idx, code_off

    def insns(self, code_off):
        # code_item: registers_size, ins_size, outs_size, tries_size (u16 each), debug_info_off (u32),
        # insns_size (u32), then insns_size u16 units.
        size = struct.unpack_from("<I", self.d, code_off + 12)[0]
        start = code_off + 16
        return struct.unpack_from("<%dH" % size, self.d, start)

    def strings_in(self, code_off):
        """The const-string / const-string/jumbo literals in a method, in order."""
        units = self.insns(code_off)
        out = []
        for i in range(len(units) - 1):
            op = units[i] & 0xFF
            if op == 0x1A:
                if units[i + 1] < self.string_ids_size:
                    out.append(self.string(units[i + 1]))
            elif op == 0x1B and i + 2 < len(units):
                idx = units[i + 1] | (units[i + 2] << 16)
                if idx < self.string_ids_size:
                    out.append(self.string(idx))
        return out

    def invoked(self, code_off):
        """The methods an instruction array invokes, in the order their instruction appears."""
        units = self.insns(code_off)
        out = []
        i = 0
        while i < len(units):
            op = units[i] & 0xFF
            if op in INVOKE and i + 1 < len(units) and (units[i] >> 12) <= 5:
                if units[i + 1] < self.method_ids_size:
                    out.append(units[i + 1])
                i += 3
            elif op == 0xFA or op == 0xFB:  # invoke-polymorphic / -range
                i += 4
            else:
                i += 1
        return out


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        return 2
    path, want = sys.argv[1], sys.argv[2]
    sub = sys.argv[3] if len(sys.argv) > 3 else ""
    if path.endswith(".apk"):
        with zipfile.ZipFile(path) as z:
            data = z.read("classes.dex")
    else:
        data = open(path, "rb").read()
    dex = Dex(data)
    if want == "--callers":
        # Every method that invokes a method whose signature contains the substring.
        for name, data_off in dex.class_defs():
            for idx, code_off in dex.methods_of(data_off):
                if not code_off:
                    continue
                try:
                    here = dex.method(idx)
                except (struct.error, IndexError, ValueError):
                    continue
                for called in dex.invoked(code_off):
                    try:
                        target = dex.method(called)
                    except (struct.error, IndexError, ValueError):
                        continue
                    if sub in target:
                        print("%s\n    calls %s" % (here, target))
        return 0
    if want == "--strings":
        # Every const-string literal in the named class, method by method.
        for name, data_off in dex.class_defs():
            if name != sub:
                continue
            for idx, code_off in dex.methods_of(data_off):
                if not code_off:
                    continue
                try:
                    here = dex.method(idx)
                except (struct.error, IndexError, ValueError):
                    continue
                print(here)
                for text in dex.strings_in(code_off):
                    print("    string %r" % text)
        return 0
    for name, data_off in dex.class_defs():
        if name != want:
            continue
        for idx, code_off in dex.methods_of(data_off):
            sig = dex.method(idx)
            mname = sig.split("->")[1].split("(")[0]
            if sub and sub not in mname:
                continue
            print("%s%s" % (sig, "" if code_off else "   (no code)"))
            if not code_off:
                continue
            for text in dex.strings_in(code_off):
                print("    string %r" % text)
            for called in dex.invoked(code_off):
                try:
                    print("    calls %s" % dex.method(called))
                except (struct.error, IndexError, ValueError):
                    print("    calls <method index %d, unreadable>" % called)
        return 0
    print("class %s not found" % want)
    return 1


if __name__ == "__main__":
    sys.exit(main())
