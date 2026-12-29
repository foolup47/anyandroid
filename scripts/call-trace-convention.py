#!/usr/bin/env python3
"""The call-trace module's machine code is one convention, and every declaration beside it says which.

The defect: the probe is assembly that takes the thunk in rdi and was declared `extern "C"`, which on Windows is the win64
convention and carries the first argument in rcx, so `call rbx` jumped to whatever rbx held - the access violation the
Windows run died of (docs/DECISIONS.md entry 873). The module's own prose mentions the platform convention twice, which is
why a check has to read code and not prose, and a check that matched only `extern "C" {` would pass the spelling a person
actually writes for a foreign function: a bare `extern "C" fn name();`.

What this reads: the file with its comments removed, then `extern` followed by optional whitespace and `"C"`, in any form.
What it does not read: whether the ABI named is the one the assembly uses - that is the assertion, not a measurement.
"""
import re
import sys

COMMENT = re.compile(r'/\*.*?\*/|//[^\n]*', re.S)
BANNED = re.compile(r'extern\s*"C"')
REQUIRED = re.compile(r'extern\s*"sysv64"')


def strip(text):
    return COMMENT.sub('', text)


def check(path):
    text = open(path, encoding='utf-8', errors='replace').read()
    code = strip(text)
    failures = []
    for match in BANNED.finditer(code):
        line = code.count('\n', 0, match.start()) + 1
        failures.append('%s:%d takes the platform convention: %s' % (path, line, match.group(0)))
    if not REQUIRED.search(code):
        failures.append('%s declares no extern "sysv64" block, so nothing states the convention the assembly uses' % path)
    return failures


def main():
    paths = sys.argv[1:]
    if not paths:
        paths = ['crates/native/src/call_trace.rs']
    failures = []
    for path in paths:
        failures.extend(check(path))
    if failures:
        for line in failures:
            print('call trace convention: FAILED: %s' % line)
        return 1
    print('call trace convention: %d file(s) carry no platform-convention declaration and state the guest convention'
          % len(paths))
    return 0


if __name__ == '__main__':
    sys.exit(main())
