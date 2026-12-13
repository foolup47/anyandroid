#!/usr/bin/env python3
"""Which `extern "C"` declarations name a POSIX-only symbol without a `#[cfg]` that keeps them off Windows.

    scripts/extern-declarations.py [--strict]

An example is compiled on every host the gate builds on, whether or not its row runs there: `cargo test --all` links
examples, so a declaration of a symbol Windows does not have fails the Windows build from a file whose row skips there.
That is what happened on 2026-12-13 - `crates/loader/examples/resolve_real.rs` declared `dlsym` with no cfg, and both
workflows went red at the build, twelve rows before the row that file belongs to (docs/DECISIONS.md entry 339).

So each `extern "C"` block is read, the names it declares are taken, and a block that declares a name from the
POSIX-only list below is reported unless a `#[cfg(...)]` sits within the eight lines before it. The eight lines are a
lookback rather than a parse: a cfg on the enclosing module further up is missed, which is why a reported block can be
declared in scripts/extern-declarations-exceptions.txt with the reason instead of being rewritten to satisfy a script.

--strict exits 1 when anything is reported, which is what makes this a gate row rather than a report.
"""

import re
import sys
from pathlib import Path

CRATES = Path("crates")
EXCEPTIONS = Path("scripts/extern-declarations-exceptions.txt")
LOOKBACK = 8

# Symbols that exist on unix and not on Windows, by the header that declares them. A name here is not wrong to
# declare; it is wrong to declare without a cfg, because the Windows build then fails at link.
POSIX_ONLY = {
    # <dlfcn.h>
    "dlsym": "<dlfcn.h>", "dlopen": "<dlfcn.h>", "dlclose": "<dlfcn.h>", "dlerror": "<dlfcn.h>",
    "dladdr": "<dlfcn.h>", "dlinfo": "<dlfcn.h>",
    # <sys/mman.h>
    "mmap": "<sys/mman.h>", "munmap": "<sys/mman.h>", "mprotect": "<sys/mman.h>", "msync": "<sys/mman.h>",
    "madvise": "<sys/mman.h>",
    # <pthread.h>
    "pthread_create": "<pthread.h>", "pthread_join": "<pthread.h>", "pthread_mutex_init": "<pthread.h>",
    "pthread_mutex_lock": "<pthread.h>", "pthread_mutex_unlock": "<pthread.h>", "pthread_cond_wait": "<pthread.h>",
    "pthread_cond_signal": "<pthread.h>", "pthread_self": "<pthread.h>", "pthread_key_create": "<pthread.h>",
    "pthread_setspecific": "<pthread.h>", "pthread_getspecific": "<pthread.h>", "pthread_once": "<pthread.h>",
    # <signal.h>
    "sigaction": "<signal.h>", "sigemptyset": "<signal.h>", "sigprocmask": "<signal.h>", "sigaltstack": "<signal.h>",
    # <unistd.h>
    "fork": "<unistd.h>", "pipe": "<unistd.h>", "dup2": "<unistd.h>", "getpid": "<unistd.h>",
    "getuid": "<unistd.h>", "sysconf": "<unistd.h>", "readlink": "<unistd.h>", "unlink": "<unistd.h>",
    "sched_yield": "<sched.h>", "clock_gettime": "<time.h>", "gettimeofday": "<sys/time.h>",
    "uname": "<sys/utsname.h>", "getrandom": "<sys/random.h>", "madvise": "<sys/mman.h>",
}

DECLARATION = re.compile(r"^\s*(?:pub\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(")


def key_of(path) -> str:
    """The one spelling of a path this audit uses: forward slashes, whatever host built it.

    `str(Path)` is a backslash form on Windows, and a key built that way never matches a POSIX line in the exception
    file: the same declaration was allowed on Linux and reported on Windows with no code change between them
    (docs/DECISIONS.md entry 341). Every key, from the tree and from the exception file, goes through here.
    """
    return str(path).replace("\\", "/")
BLOCK_OPEN = re.compile(r'^\s*(?:pub\s+)?extern\s+"(?:C|system)"\s*\{')


def blocks_in(path):
    """[(line number of the opening line, the declared names)] for every extern block in this file."""
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    found = []
    index = 0
    while index < len(lines):
        if not BLOCK_OPEN.match(lines[index]):
            index += 1
            continue
        names = []
        cursor = index + 1
        while cursor < len(lines) and not lines[cursor].lstrip().startswith("}"):
            match = DECLARATION.match(lines[cursor])
            if match:
                names.append((cursor + 1, match.group(1)))
            cursor += 1
        found.append((index + 1, names))
        index = cursor + 1
    return found


def guarded(path, line_number):
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    start = max(0, line_number - 1 - LOOKBACK)
    window = lines[start:line_number - 1]
    return any(re.match(r"\s*#\[cfg\(", line) for line in window)


def exceptions():
    """{key: reason}, with every key in this audit's own spelling."""
    declared = {}
    if not EXCEPTIONS.exists():
        return declared
    for line in EXCEPTIONS.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        parts = stripped.split(None, 1)
        if len(parts) == 2:
            declared[key_of(parts[0])] = parts[1]
    return declared


def self_test():
    """The key is the same on every host, and an exception written with the other separator still matches."""
    defects = []
    if key_of("crates\\shim\\src\\forward.rs") != "crates/shim/src/forward.rs":
        defects.append("a backslash path does not normalise to the forward-slash key")
    if key_of("crates/shim/src/forward.rs") != "crates/shim/src/forward.rs":
        defects.append("a forward-slash path does not keep its key")
    if key_of("crates/shim/src/forward.rs:11") != key_of("crates\\shim\\src\\forward.rs:11"):
        defects.append("the same declaration has two keys depending on the separator")
    for defect in defects:
        print(f"extern declarations self-test: {defect}")
    if not defects:
        print("extern declarations self-test: the key is the same on both hosts, and both spellings of a declaration match")
    return 1 if defects else 0


def main():
    strict = "--strict" in sys.argv[1:]
    if "--self-test" in sys.argv[1:]:
        return self_test()
    declared = exceptions()
    defects = []
    seen = set()
    for path in sorted(CRATES.rglob("*.rs")):
        for open_line, names in blocks_in(path):
            if guarded(path, open_line):
                continue
            for name_line, name in names:
                header = POSIX_ONLY.get(name)
                if header is None:
                    continue
                key = key_of(f"{path}:{name_line}")
                seen.add(key)
                if key in declared:
                    continue
                defects.append((path, name_line, name, header, key))

    for path, line, name, header, key in defects:
        print(f"{path}:{line}: {name} ({header}) is declared with no cfg within {LOOKBACK} lines, so the Windows build links it [key {key}]")
    # An exception the tree no longer has is a stale line, and a stale line is how a real defect gets comfortable.
    for key in sorted(set(declared) - seen):
        print(f"extern declarations: the exception file names {key}, and no declaration in the tree has that key")

    if defects:
        print(f"extern declarations: {len(defects)} unguarded POSIX-only declaration(s), {len(declared)} exception key(s) read")
    else:
        print(f"extern declarations: every POSIX-only declaration is behind a cfg or declared in the exception file ({len(declared)} exception key(s) read)")
    if strict and (defects or set(declared) - seen):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
