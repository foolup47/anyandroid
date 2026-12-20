#!/usr/bin/env python3
"""Check the pending-exception safe set against the pinned header.

`crates/native/src/jni_pending_safe.rs` holds the JNI specification's list of entries that are safe to call with a
pending exception (design chapter, "Exception Handling"), by the index `fixtures/jni/jni.h` gives each name. This
script reads the header and refuses:

* an index whose header name is not the name the table writes beside it,
* a name in the table that the header does not have,
* an entry missing from the table that the specification's list names - the list below is the specification's, so a
  name dropped from the table shows up here rather than silently narrowing what a native may call.
"""
import re
import sys

HEADER = "fixtures/jni/jni.h"
TABLE = "crates/native/src/jni_pending_safe.rs"

# The specification's list, verbatim by name, with Release<Type>ArrayElements expanded to the header's eight names.
# DetachCurrentThread is in the specification's list and is not checked here: it is an entry of the JavaVM table, not
# of JNIEnv, and this environment models the environment table.
SPEC = [
    "ExceptionOccurred",
    "ExceptionDescribe",
    "ExceptionClear",
    "ExceptionCheck",
    "ReleaseStringChars",
    "ReleaseStringUTFChars",
    "ReleaseStringCritical",
    "ReleaseBooleanArrayElements",
    "ReleaseByteArrayElements",
    "ReleaseCharArrayElements",
    "ReleaseShortArrayElements",
    "ReleaseIntArrayElements",
    "ReleaseLongArrayElements",
    "ReleaseFloatArrayElements",
    "ReleaseDoubleArrayElements",
    "ReleasePrimitiveArrayCritical",
    "DeleteLocalRef",
    "DeleteGlobalRef",
    "DeleteWeakGlobalRef",
    "MonitorExit",
    "PushLocalFrame",
    "PopLocalFrame",
]


def members(text):
    body = re.search(r"struct JNINativeInterface \{.*?\n\};", text, re.S)
    if body is None:
        sys.exit("jni-pending: %s has no struct JNINativeInterface" % HEADER)
    out = []
    for m in re.finditer(
        r"void\s*\*\s*(reserved\d+)\s*;|\*\s*([A-Za-z_][A-Za-z0-9_]*)\s*\)", body.group(0)
    ):
        out.append(m.group(1) or m.group(2))
    return out


def main():
    names = members(open(HEADER, encoding="utf-8").read())
    rows = re.findall(r"\((\d+), \"([A-Za-z_][A-Za-z0-9_]*)\"\)", open(TABLE, encoding="utf-8").read())
    problems = []
    seen = set()
    for index, name in rows:
        index = int(index)
        seen.add(name)
        if index >= len(names):
            problems.append("%s: index %d is past the header's %d entries" % (TABLE, index, len(names)))
        elif names[index] != name:
            problems.append(
                "%s: index %d is %s in the table and %s in the header" % (TABLE, index, name, names[index])
            )
    for name in SPEC:
        if name not in names:
            problems.append("%s: the specification names %s and the header has no such entry" % (HEADER, name))
        elif name not in seen:
            problems.append("%s: the specification's %s is missing from the safe set" % (TABLE, name))
    extra = sorted(seen - set(SPEC))
    for name in extra:
        problems.append("%s: %s is in the safe set and not in the specification's list" % (TABLE, name))

    if problems:
        for p in problems:
            print("jni-pending: %s" % p)
        print("jni-pending: %d disagreement(s)" % len(problems))
        return 1
    print(
        "jni-pending: %d safe entries, every index the header's name for it, and the set is the specification's list"
        % len(rows)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
