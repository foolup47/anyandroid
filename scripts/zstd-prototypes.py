#!/usr/bin/env python3
"""Checks the shim's four ZSTD_trace_* declarations against the header that declares them.

    scripts/zstd-prototypes.py [--strict]

The four hooks are callbacks: libzstd calls them with the header's argument list, so a declaration whose arity or return
type is wrong corrupts the guest's stack when the call happens. "I know what zstd.h says" is not a check, so the header
is in the tree (fixtures/zstd/zstd_trace.h, pinned in fixtures/zstd/PIN.txt) and this reads both sides: the prototypes
out of the header, the declarations out of crates/shim/src/zstd_trace.rs, and compares return type and argument count.
"""

import re
import sys
from pathlib import Path

HEADER = Path("fixtures/zstd/zstd_trace.h")
SHIM = Path("crates/shim/src/zstd_trace.rs")
NAMES = (
    "ZSTD_trace_compress_begin",
    "ZSTD_trace_compress_end",
    "ZSTD_trace_decompress_begin",
    "ZSTD_trace_decompress_end",
)


def header_prototypes(text):
    """{name: (return type, argument count)} from the C header."""
    found = {}
    for name in NAMES:
        # ZSTD_WEAK_ATTR <ret> NAME( ... );  - the argument list may wrap lines.
        pattern = re.compile(r"ZSTD_WEAK_ATTR\s+([A-Za-z_][A-Za-z0-9_ *]*?)\s*" + name + r"\s*\((.*?)\)\s*;", re.S)
        match = pattern.search(text)
        if not match:
            continue
        returns = " ".join(match.group(1).split())
        arguments = " ".join(match.group(2).split())
        if arguments in ("", "void"):
            count = 0
        else:
            count = arguments.count(",") + 1
        found[name] = (returns, count)
    return found


def shim_declarations(text):
    """{name: (return type, argument count)} from the Rust side."""
    found = {}
    for name in NAMES:
        # The ABI string is read rather than assumed: these hooks are the guest's calls and were changed to the guest's
        # convention, and a pattern that pinned one spelling reported all four as undeclared when they were declared
        # (docs/DECISIONS.md entry 858).
        pattern = re.compile(r'pub extern "[a-z0-9]+" fn ' + name + r"\s*\((.*?)\)\s*(->\s*[^{]+)?\{", re.S)
        match = pattern.search(text)
        if not match:
            continue
        arguments = " ".join(match.group(1).split())
        count = 0 if arguments in ("", ) else arguments.count(",") + 1
        returns = "void" if match.group(2) is None else " ".join(match.group(2).replace("->", "").split())
        found[name] = (returns, count)
    return found


def main():
    strict = "--strict" in sys.argv[1:]
    header = header_prototypes(HEADER.read_text(encoding="utf-8", errors="replace"))
    shim = shim_declarations(SHIM.read_text(encoding="utf-8", errors="replace"))
    defects = []
    for name in NAMES:
        if name not in header:
            defects.append(f"{name} is not declared in {HEADER}")
            continue
        if name not in shim:
            defects.append(f"{name} is not declared in {SHIM}")
            continue
        returns, count = header[name]
        shim_returns, shim_count = shim[name]
        print(f"zstd prototypes: {name}: header {returns}({count} argument(s)), shim {shim_returns}({shim_count})")
        if count != shim_count:
            defects.append(f"{name} takes {count} argument(s) in the header and {shim_count} in the shim")
        # The Rust side has no return type when it returns nothing, which this reads as "void"; `()` is the same thing
        # spelled differently and both mean the C header's void.
        if (returns == "void") != (shim_returns in ("void", "()")):
            defects.append(f"{name} returns {returns} in the header and {shim_returns} in the shim")
    for defect in defects:
        print(f"zstd prototypes: {defect}")
    if defects:
        print(f"zstd prototypes: {len(defects)} declaration(s) disagree with the header")
    else:
        print(f"zstd prototypes: all {len(NAMES)} declaration(s) agree with {HEADER} on return type and arity")
    return 1 if strict and defects else 0


if __name__ == "__main__":
    sys.exit(main())
