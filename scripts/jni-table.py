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
    "new_global_ref": "NewGlobalRef",
    "get_static_method_id": "GetStaticMethodID",
    "get_field_id": "GetFieldID",
    "get_method_id": "GetMethodID",
    "throw": "Throw",
    "throw_new": "ThrowNew",
    "new_object": "NewObject",
    "call_void": "CallVoidMethod",
    "call_static_void": "CallStaticVoidMethod",
    "get_string_length": "GetStringLength",
    "get_string_utf_chars": "GetStringUTFChars",
    "delete_global_ref": "DeleteGlobalRef",
    "exception_occurred": "ExceptionOccurred",
    "exception_clear": "ExceptionClear",
    "exception_check": "ExceptionCheck",
    "new_string": "NewString",
    "find_class": "FindClass",
    # The one hand-written entry: a trampoline that reads the return address and jumps to find_class.
    "jni_find_class_entry": "FindClass",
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


def vm_members(text):
    body = re.search(r"struct JNIInvokeInterface \{.*?\n\};", text, re.S)
    if body is None:
        sys.exit("jni-table: %s has no struct JNIInvokeInterface" % HEADER)
    out = []
    for m in re.finditer(
        r"void\s*\*\s*(reserved\d+)\s*;|\*\s*([A-Za-z_][A-Za-z0-9_]*)\s*\)", body.group(0)
    ):
        out.append(m.group(1) or m.group(2))
    return out


def emit_vm(names, path):
    """Write the JavaVM table's refusals, one per index, from the header's JNIInvokeInterface."""
    lines = [
        "// Generated from %s by `python3 scripts/jni-table.py --emit-vm`; do not edit by hand." % HEADER,
        "//",
        "// The JavaVM interface table's entries, one refusal per index, so a native that calls an entry this tree does",
        "// not answer is told which one it called (docs/DECISIONS.md entry 371).",
        "",
        "use core::ffi::c_void;",
        "",
        "/// The number of entries in the JavaVM interface table: indices 0 to %d." % (len(names) - 1),
        "pub const ENTRIES: usize = %d;" % len(names),
        "",
        "/// Print the entry a native called and end the process.",
        "pub(crate) fn refuse_named(index: usize, name: &str) -> ! {",
        "    eprintln!(",
        "        \"jni: a native called JavaVM entry {index} ({name}), which this tree does not answer; nothing here \\",
        "attaches a thread or answers an environment through the JavaVM table yet, and a guessed answer would be a \\",
        "plausible wrong one\"",
        "    );",
        "    std::process::abort()",
        "}",
        "",
    ]
    for index, name in enumerate(names):
        lines.append("unsafe extern \"C\" fn refuse_%d(_vm: *mut c_void) -> ! {" % index)
        lines.append("    refuse_named(%d, \"%s\")" % (index, name))
        lines.append("}")
        lines.append("")
    lines.append("/// The refusal for every index, in the header's order.")
    lines.append(
        "pub(crate) static REFUSALS: [unsafe extern \"C\" fn(*mut c_void) -> !; %d] = [" % len(names)
    )
    for index in range(len(names)):
        lines.append("    refuse_%d," % index)
    lines.append("];")
    lines.append("")
    open(path, "w", encoding="utf-8", newline="\n").write("\n".join(lines))
    print("jni-table: wrote %s with %d JavaVM refusals, last %s at %d" % (path, len(names), names[-1], len(names) - 1))


def emit(names, path):
    """Write the refusal table: one function per index, each naming the index and the header's name for it."""
    lines = [
        "// Generated from %s by `python3 scripts/jni-table.py --emit`; do not edit by hand." % HEADER,
        "//",
        "// One function per index, so a native that calls an entry this environment does not answer is told which",
        "// entry it called (docs/DECISIONS.md entry 365). The names come from the pinned header, not from memory.",
        "",
        "use core::ffi::c_void;",
        "",
        "/// Print the entry a native called and end the process. The alternative is a value nobody computed.",
        "pub(crate) fn refuse_named(index: usize, name: &str) -> ! {",
        "    super::note(index);",
        "    super::print_trace(&format!(\"the guest stopped at entry {index} ({name})\"));",
        "    eprintln!(",
        "        \"jni: a native called JNI entry {index} ({name}), which this environment does not answer; it refuses \\",
        "rather than answer with a guess, and AA_JNI_TRACE prints which entries it did call\"",
        "    );",
        "    std::process::abort()",
        "}",
        "",
    ]
    for index, name in enumerate(names):
        lines.append("unsafe extern \"C\" fn refuse_%d(_env: *mut c_void) -> ! {" % index)
        lines.append("    refuse_named(%d, \"%s\")" % (index, name))
        lines.append("}")
        lines.append("")
    lines.append("/// The refusal for every index, in the header's order.")
    lines.append(
        "pub(crate) static REFUSALS: [unsafe extern \"C\" fn(*mut c_void) -> !; %d] = [" % len(names)
    )
    for index in range(len(names)):
        lines.append("    refuse_%d," % index)
    lines.append("];")
    lines.append("")
    open(path, "w", encoding="utf-8", newline="\n").write("\n".join(lines))
    print("jni-table: wrote %s with %d refusals, last %s at %d" % (path, len(names), names[-1], len(names) - 1))


def main():
    names = members(open(HEADER, encoding="utf-8").read())
    if len(sys.argv) == 3 and sys.argv[1] == "--emit-vm":
        emit_vm(vm_members(open(HEADER, encoding="utf-8").read()), sys.argv[2])
        return 0
    if len(sys.argv) == 3 and sys.argv[1] == "--emit":
        emit(names, sys.argv[2])
        return 0
    problems = []

    declared = re.search(r"pub const ENTRIES: usize = (\d+);", open(ENTRIES, encoding="utf-8").read())
    if declared is None:
        problems.append("%s: no `pub const ENTRIES: usize = N;`" % ENTRIES)
    elif int(declared.group(1)) != len(names):
        problems.append(
            "%s: ENTRIES is %s and the header's table has %d members (indices 0 to %d)"
            % (ENTRIES, declared.group(1), len(names), len(names) - 1)
        )

    for index, name in re.findall(
        r"t\[(\d+)\] = (\w+) as \*const", open(ENV, encoding="utf-8").read()
    ):
        want = ANSWERS.get(name)
        have = names[int(index)] if int(index) < len(names) else None
        if want is None:
            problems.append("%s: t[%s] = %s is not a function this checker knows" % (ENV, index, name))
        elif have != want:
            problems.append(
                "%s: t[%s] = %s, and the header's index %s is %s" % (ENV, index, name, index, have)
            )

    if re.search(r"JNI_ENV_ENTRIES: u64 = \d+;", open(RUNNER, encoding="utf-8").read()):
        problems.append(
            "%s: JNI_ENV_ENTRIES is a literal; it has to come from %s" % (RUNNER, ENTRIES)
        )

    vm_names = vm_members(open(HEADER, encoding="utf-8").read())
    vm_text = open("crates/native/src/jnivm_refusals.rs", encoding="utf-8").read()
    # The JavaVM names are checked here as well as by the row's regenerate-and-diff step, so a drift is caught by a
    # check that does not need a formatter on the box (docs/DECISIONS.md entry 373).
    for index, name in re.findall(r"refuse_named\((\d+), \"([A-Za-z_][A-Za-z0-9_]*)\"\)", vm_text):
        index = int(index)
        if index >= len(vm_names):
            problems.append(
                "crates/native/src/jnivm_refusals.rs: index %d is past the header's %d JavaVM entries"
                % (index, len(vm_names))
            )
        elif vm_names[index] != name:
            problems.append(
                "crates/native/src/jnivm_refusals.rs: index %d is %s in the file and %s in the header"
                % (index, name, vm_names[index])
            )
    # A refusal message that recites the answered entries by name goes stale the moment the table grows, which is how
    # the environment's message still named six after it answered nine (docs/DECISIONS.md entry 375).
    if re.search(r"it answers (GetVersion|IsSameObject|PushLocalFrame)", open("crates/native/src/jni_refusals.rs", encoding="utf-8").read()):
        problems.append(
            "crates/native/src/jni_refusals.rs: a refusal recites the answered entries by name; that list goes stale"
        )
    vm_declared = re.search(r"pub const ENTRIES: usize = (\d+);", vm_text)
    if vm_declared is None:
        problems.append("crates/native/src/jnivm_refusals.rs: no `pub const ENTRIES: usize = N;`")
    elif int(vm_declared.group(1)) != len(vm_names):
        problems.append(
            "crates/native/src/jnivm_refusals.rs: ENTRIES is %s and the header's JavaVM table has %d members"
            % (vm_declared.group(1), len(vm_names))
        )

    if problems:
        for p in problems:
            print("jni-table: %s" % p)
        print("jni-table: %d disagreement(s) with %s" % (len(problems), HEADER))
        return 1
    print(
        "jni-table: %d environment entries (0 to %d, last %s) and %d JavaVM entries (0 to %d, last %s) agree with %s, and both environment tables read the length from %s"
        % (len(names), len(names) - 1, names[-1], len(vm_names), len(vm_names) - 1, vm_names[-1], HEADER, ENTRIES)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
