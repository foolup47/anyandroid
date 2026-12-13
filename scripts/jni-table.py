#!/usr/bin/env python3
"""Check the JNI environment table against the pinned header.

The table's length and the meaning of each index are facts about `struct JNINativeInterface` in
`fixtures/jni/jni.h` (Android's libnativehelper jni.h, Apache-2.0, pinned in `fixtures/jni/PIN.txt`), not
facts about what this tree remembers. This script reads them out of the header and refuses:

* a length constant that does not match the header's member count,
* a table entry written at an index whose header member is a different function,
* a length written as a literal in the loader's runner instead of read from the one file that holds it.

Exit 0 when every check agrees, 1 with one line per disagreement.
"""
import re
import sys

HEADER = "fixtures/jni/jni.h"
ENTRIES = "crates/native/src/jni_entries.rs"
ENV = "crates/native/src/jnienv.rs"
RUNNER = "crates/loader/examples/elfrun.rs"

# The table entries this environment answers, by the Rust function the table stores. The name is the header's.
ANSWERS = {
    "get_version": "GetVersion",
    "push_local_frame": "PushLocalFrame",
    "pop_local_frame": "PopLocalFrame",
    "delete_local_ref": "DeleteLocalRef",
    "is_same_object": "IsSameObject",
    "new_local_ref": "NewLocalRef",
}


def members(text):
    body = re.search(r"struct JNINativeInterface \{.*?\n\};", text, re.S)
    if body is None:
        sys.exit("jni-table: %s has no struct JNINativeInterface" % HEADER)
    out = []
    for m in re.finditer(
        r"void\s*\*\s*(reserved\d+)\s*;|\*\s*([A-Za-z_][A-Za-z0-9_]*)\s*\)", body.group(0)
    ):
        out.append(m.group(1) or m.group(2))
    return out


def main():
    names = members(open(HEADER).read())
    problems = []

    declared = re.search(r"pub const ENTRIES: usize = (\d+);", open(ENTRIES).read())
    if declared is None:
        problems.append("%s: no `pub const ENTRIES: usize = N;`" % ENTRIES)
    elif int(declared.group(1)) != len(names):
        problems.append(
            "%s: ENTRIES is %s and the header's table has %d members (indices 0 to %d)"
            % (ENTRIES, declared.group(1), len(names), len(names) - 1)
        )

    for index, name in re.findall(
        r"t\[(\d+)\] = (\w+) as \*const", open(ENV).read()
    ):
        want = ANSWERS.get(name)
        have = names[int(index)] if int(index) < len(names) else None
        if want is None:
            problems.append("%s: t[%s] = %s is not a function this checker knows" % (ENV, index, name))
        elif have != want:
            problems.append(
                "%s: t[%s] = %s, and the header's index %s is %s" % (ENV, index, name, index, have)
            )

    if re.search(r"JNI_ENV_ENTRIES: u64 = \d+;", open(RUNNER).read()):
        problems.append(
            "%s: JNI_ENV_ENTRIES is a literal; it has to come from %s" % (RUNNER, ENTRIES)
        )

    if problems:
        for p in problems:
            print("jni-table: %s" % p)
        print("jni-table: %d disagreement(s) with %s" % (len(problems), HEADER))
        return 1
    print(
        "jni-table: %d entries (0 to %d, last %s) agree with %s, and both tables read the length from %s"
        % (len(names), len(names) - 1, names[-1], HEADER, ENTRIES)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
