#!/usr/bin/env python3
"""Every name this shim implements in C carries the guest's convention, or is one of the two that cannot.

The defect this row exists for (docs/DECISIONS.md entry 859): the C bodies in `crates/shim/c/windows.c` and
`crates/shim/c/strings.c` are compiled by the host's own C compiler, and on x86_64 Windows that is `cl`, which has no
`sysv_abi`. A C body there reads rcx, rdx, r8 and r9; the guest writes rdi, rsi, rdx and rcx. So `fopen` read the
guest's mode string as its path, `fread` read the stream as its element size, and `__android_log_write` read the tag as
the priority - all of them returning something plausible rather than trapping. A green run cannot refute that class:
the DLL links, the names are exported, and the calls return.

So each C implementation keeps the host's convention under an `anyandroid_c_` name and a Rust `extern "sysv64"`
function in `crates/shim/src/c_exports.rs` carries the guest's. This row checks the pairing in both directions and
refuses a C definition that keeps a guest-visible name.

Two names are exempt and the exemption is checked, not assumed: `__android_log_print` and `__android_log_assert` are
C-variadic, and Rust cannot define a variadic function, so no forward exists for them yet. They stay in C at the host's
convention, which is the same silent defect, and entry 859 says so rather than letting this row's green imply otherwise.

The row proves itself failable on every run: it re-runs its own checks against three mutated copies and requires each
mutation to be refused. A check that has never refused is a check nobody knows the meaning of.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
C_FILES = [ROOT / "crates/shim/c/windows.c", ROOT / "crates/shim/c/strings.c"]
WRAPPERS = ROOT / "crates/shim/src/c_exports.rs"
PREFIX = "anyandroid_c_"

# C-variadic names: Rust cannot define a variadic function, so the forward does not exist for them. Each one named here is
# a name that still reads the host's registers on Windows, which is the defect this cut does not close.
VARIADIC = {"__android_log_print", "__android_log_assert"}

DEF = re.compile(r"^(?!\s)(?:[A-Za-z_][A-Za-z0-9_ ]*?[\s*])?([A-Za-z_][A-Za-z0-9_]*)\s*\([^;]*\)\s*\{", re.M)
WRAPPER = re.compile(r"pub unsafe extern \"sysv64\" fn ([A-Za-z_][A-Za-z0-9_]*)\(")


def c_definitions(sources):
    """Every non-static function definition in the C sources, as {name: file}."""
    found = {}
    for path, text in sources.items():
        for m in DEF.finditer(text):
            line_start = text.rfind("\n", 0, m.start()) + 1
            line = text[line_start : m.end()]
            if "static" in line or line.lstrip().startswith(("#", "//", "/*", "*")):
                continue
            found.setdefault(m.group(1), path)
    return found


def wrapper_head(text, guest):
    """The attribute lines immediately above the wrapper's `pub unsafe extern "sysv64" fn <guest>(`."""
    marker = f'pub unsafe extern "sysv64" fn {guest}('
    at = text.find(marker)
    if at < 0:
        return ""
    return text[max(0, at - 200) : at]


def wrappers(text):
    return set(WRAPPER.findall(text))


def check(sources, wrapper_text):
    """Return a list of refusals. Empty means the pairing holds."""
    defs = c_definitions(sources)
    wraps = wrappers(wrapper_text)
    problems = []
    forwarded = []
    for name, path in sorted(defs.items()):
        if name.startswith(PREFIX):
            guest = name[len(PREFIX) :]
            if guest in VARIADIC:
                problems.append(f"{guest} is variadic and has no forward, so it must stay in C under its own name")
                continue
            if guest not in wraps:
                problems.append(
                    f"{path.name} defines {name} but {WRAPPERS.name} has no `extern \"sysv64\" fn {guest}` for it"
                )
                continue
            forwarded.append(guest)
        elif name in VARIADIC:
            continue
        else:
            problems.append(
                f"{path.name} defines {name} under the guest's own name, so the guest's call reaches a body that reads "
                f"the host's registers; rename it {PREFIX}{name} and add the sysv64 forward"
            )
    for guest in sorted(wraps - {n[len(PREFIX) :] for n in defs if n.startswith(PREFIX)} - VARIADIC):
        problems.append(f"{WRAPPERS.name} forwards {guest} but no C source defines {PREFIX}{guest}")
    # The cfg on each forward says where its C body exists. `windows.c` is compiled into the DLL on Windows alone, so a
    # forward to it must be Windows-gated; `strings.c` is compiled on the ELF path too (`versions.c` includes it and
    # aliases these names to `@LIBC`), so gating its forwards removes the definitions those aliases need - the ELF link
    # failed on `wcslcpy@LIBC` both when nothing here was gated and when everything was.
    # The cfg on each forward says where its C body's convention needs carrying. `windows.c` is compiled into the DLL on
    # Windows alone, so its forwards are Windows-only and an ungated one leaves undefined `anyandroid_c_*` at a Rust-only
    # link. `strings.c` is compiled into the crate itself (`build.rs`), and on the ELF path its forwards ARE the guest's
    # names - `libc.map` stamps them with bionic's node - so gating them would take `strlcpy` and the other five out of
    # the shared object while the counts stayed the same (docs/DECISIONS.md entry 862).
    for guest, path in sorted((g, p) for g, p in ((n[len(PREFIX):], f) for n, f in defs.items() if n.startswith(PREFIX))):
        gated = "#[cfg(windows)]" in wrapper_head(wrapper_text, guest)
        if path.name == "windows.c" and not gated:
            problems.append(
                f"{WRAPPERS.name} forwards {guest}, whose C body is in windows.c, without #[cfg(windows)]: that file is "
                f"compiled into the DLL on Windows alone, and an ungated forward leaves undefined symbols at a Rust-only link"
            )
        if path.name == "strings.c" and gated:
            problems.append(
                f"{WRAPPERS.name} gates {guest} off Windows, but strings.c is compiled into the crate on every host and "
                f"libc.map stamps this name at LIBC: gating it takes the guest's name out of the shared object"
            )
    # A C body that calls a guest name the same file defines is the same disagreement as a forward that names the wrong
    # function: after the rename, `anyandroid_c_strlcat` still called `strlcpy` and gcc refused the implicit declaration
    # (docs/DECISIONS.md entry 861). The pairing above cannot see it, because both names exist and pair correctly.
    for path, text in sources.items():
        defined = {n[len(PREFIX):] for n in defs if n.startswith(PREFIX) and defs[n] == path}
        body = text
        for guest in sorted(defined):
            for m in re.finditer(r"(?<![A-Za-z0-9_])" + re.escape(guest) + r"\s*\(", body):
                line_start = body.rfind("\n", 0, m.start()) + 1
                line = body[line_start : m.start()]
                if "anyandroid_c_" in line or line.lstrip().startswith(("*", "//", "/*")):
                    continue
                if re.search(re.escape(PREFIX + guest) + r"\s*\($", body[line_start : m.start() + len(guest) + 1]):
                    continue
                problems.append(
                    f"{path.name} calls {guest} inside its own body, and the file defines {PREFIX}{guest}: a C call "
                    f"site left on the guest name reaches the Rust forward, or nothing, and gcc refuses the declaration"
                )
    for guest in sorted(VARIADIC):
        if guest in wraps:
            problems.append(
                f"{WRAPPERS.name} claims a forward for {guest}, which is variadic: a Rust function cannot take the "
                f"guest's variable arguments, so a forward here would compile and drop them"
            )
        if not any(n == guest for n in defs):
            problems.append(f"{guest} is listed as variadic but no C source defines it; the exemption is stale")
    return problems, forwarded


def mutations(sources, wrapper_text):
    """Three copies that must each be refused: the check has to bite in both directions."""
    first = sorted(n for n in c_definitions(sources) if n.startswith(PREFIX))[0]
    guest = first[len(PREFIX) :]
    out = []
    renamed = {p: t.replace(first + "(", guest + "(", 1) for p, t in sources.items()}
    out.append(("a C definition back under the guest's name", renamed, wrapper_text))
    dropped = "\n".join(l for l in wrapper_text.splitlines() if f'fn {guest}(' not in l)
    out.append(("a forward deleted from the Rust side", sources, dropped))
    variadic_forwarded = wrapper_text + f'\npub unsafe extern "sysv64" fn __android_log_print() {{}}\n'
    out.append(("a variadic name claimed as forwarded", sources, variadic_forwarded))
    ungated = wrapper_text.replace("#[cfg(windows)]\n#[no_mangle]\n", "#[no_mangle]\n", 1)
    out.append(("a windows.c forward left ungated", sources, ungated))
    gated_six = wrapper_text.replace('#[no_mangle]\npub unsafe extern "sysv64" fn strlcpy(', '#[cfg(windows)]\n#[no_mangle]\npub unsafe extern "sysv64" fn strlcpy(', 1)
    out.append(("a strings.c forward gated off Windows", sources, gated_six))
    stale = {p: t.replace("anyandroid_c_strlcpy(", "strlcpy(", 1) for p, t in sources.items()}
    out.append(("a C body calling its own file's guest name", stale, wrapper_text))
    return out


def main():
    sources = {p: p.read_text() for p in C_FILES}
    wrapper_text = WRAPPERS.read_text()
    problems, forwarded = check(sources, wrapper_text)
    if problems:
        for p in problems:
            print(f"c export abi: {p}", file=sys.stderr)
        return 1
    for label, s, w in mutations(sources, wrapper_text):
        bad, _ = check(s, w)
        if not bad:
            print(f"c export abi: the check did not refuse {label}, so it proves nothing", file=sys.stderr)
            return 1
    print(
        f"c export abi: {len(forwarded)} C implementations carry the guest's convention through a sysv64 forward "
        f"({', '.join(sorted(forwarded)[:4])}, ...), and the {len(VARIADIC)} variadic names stay in C at the host's "
        f"convention, which is the defect this row does not close"
    )
    print("c export abi: the check refused all five mutations (a C definition back under its guest name, a forward deleted, a variadic name claimed as forwarded, a windows.c forward left ungated, a strings.c forward gated off Windows, a C body calling its own file's guest name)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
