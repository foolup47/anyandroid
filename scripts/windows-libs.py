#!/usr/bin/env python3
"""Every Windows API the C bodies call has an import library, and the library is emitted once from build.rs.

The defect: the static archive does not carry its import libraries to whoever links it, so the crate that links it failed with
LNK2019 unresolved BCryptGenRandom while the DLL link named bcrypt.lib itself. Chasing that one library would have bought one
runner cycle and left the next Windows API to fail the same way, so the class is the whole set: the symbols are read from the
C bodies, the libraries from crates/shim/c/windows-libs.txt, and the two are required to agree (docs/DECISIONS.md entry 872).

What this can and cannot see: it reads the C sources rather than the objects, because no compiler on this host can see
<windows.h>. A Windows API is recognised by its verb - BCrypt, Get, Set, Create, Open, Close, Read, Write, Virtual, Heap,
Interlocked, Tls, Sleep, Output, Query, Initialize, Enter, Leave, Delete, MultiByte, WideChar, Wait, Release, Duplicate, Map,
Unmap, Flush, Rtl, Crypt, Reg, Sys, Load, Format, Compare, Local, Global, System, Process, Thread, File, Module, Console - and
a call to a Windows API outside those verbs is outside this check. That limit is stated in the row's accept line rather than
left for a reader to infer.
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TABLE = os.path.join(ROOT, 'crates', 'shim', 'c', 'windows-libs.txt')
VERBS = (
    'BCrypt', 'Crypt', 'Get', 'Set', 'Create', 'Open', 'Close', 'Read', 'Write', 'Virtual', 'Heap', 'Interlocked', 'Tls',
    'Sleep', 'Output', 'Query', 'Initialize', 'Enter', 'Leave', 'Delete', 'MultiByte', 'WideChar', 'Wait', 'Release',
    'Duplicate', 'Map', 'Unmap', 'Flush', 'Rtl', 'Reg', 'Sys', 'Load', 'Format', 'Compare', 'Local', 'Global', 'System',
    'Process', 'Thread', 'File', 'Module', 'Console',
)
KEYWORDS = {
    'if', 'for', 'while', 'switch', 'return', 'sizeof', 'do', 'else', 'defined', 'va_start', 'va_end', 'va_copy', 'typeof',
    '__attribute__', '__asm__', '__builtin_alloca', 'offsetof', 'alignof', 'static', 'const', 'struct', 'union',
}


def strip(text):
    text = re.sub(r'/\*.*?\*/', ' ', text, flags=re.S)
    text = re.sub(r'//[^\n]*', ' ', text)
    text = re.sub(r'"(?:[^"\\]|\\.)*"', '""', text)
    text = re.sub(r"'(?:[^'\\]|\\.)*'", "''", text)
    return text


def table():
    entries = {}
    with open(TABLE, encoding='utf-8') as handle:
        for number, line in enumerate(handle, 1):
            line = line.strip()
            if not line or line.startswith('#'):
                continue
            parts = line.split()
            if len(parts) != 2:
                raise SystemExit('windows-libs: %s:%d is not `<symbol> <library>`: %r' % (TABLE, number, line))
            entries[parts[0]] = parts[1]
    if not entries:
        raise SystemExit('windows-libs: %s names no library, so an archive would link with nothing' % TABLE)
    return entries


def calls(sources):
    """Every identifier called in the C bodies, with the file that calls it, minus what the same file defines."""
    found = {}
    for path in sorted(sources):
        raw = open(path, encoding='utf-8', errors='replace').read()
        text = strip(raw)
        defined = set()
        for match in re.finditer(r'^[A-Za-z_][A-Za-z0-9_ \t\*]*\b([A-Za-z_][A-Za-z0-9_]*)\s*\([^;{]*\)\s*\{', text, re.M):
            defined.add(match.group(1))
        for match in re.finditer(r'#\s*define\s+([A-Za-z_][A-Za-z0-9_]*)', raw):
            defined.add(match.group(1))
        for match in re.finditer(r'\b([A-Za-z_][A-Za-z0-9_]*)\s*\(', text):
            name = match.group(1)
            if name in defined or name in KEYWORDS:
                continue
            found.setdefault(name, os.path.basename(path))
    return found


def windows_shaped(name):
    return any(name.startswith(verb) for verb in VERBS) and len(name) > 4


def main():
    mode = '--print' if '--print' in sys.argv[1:] else '--check'
    sources = sorted(glob.glob(os.path.join(ROOT, 'crates', 'shim', 'c', '*.c')))
    if '--sources' in sys.argv[1:]:
        directory = sys.argv[sys.argv.index('--sources') + 1]
        sources = sorted(glob.glob(os.path.join(directory, '*.c')))
        if not sources:
            raise SystemExit('windows-libs: %s holds no .c file, so nothing would be read' % directory)
    entries = table()
    called = calls(sources)
    if mode == '--print':
        for library in sorted(set(entries.values())):
            print(library)
        return 0
    failures = []
    for name, where in sorted(called.items()):
        if windows_shaped(name) and name not in entries:
            failures.append('%s calls %s and %s names no library for it' % (where, name, os.path.basename(TABLE)))
    for name in sorted(entries):
        if name not in called:
            failures.append('%s names %s and no C body calls it, so the line is stale' % (os.path.basename(TABLE), name))
    if failures:
        for line in failures:
            print('windows-libs: FAILED: %s' % line)
        return 1
    libraries = sorted(set(entries.values()))
    print('windows-libs: %d Windows API call(s) in the C bodies, each named by %s, and %d library(ies) to emit: %s'
          % (len([n for n in called if windows_shaped(n)]), os.path.basename(TABLE), len(libraries), ', '.join(libraries)))
    return 0


if __name__ == '__main__':
    sys.exit(main())
