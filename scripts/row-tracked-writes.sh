#!/bin/bash
# Does any row write into a path the repository tracks?
#
# The defect: a row patched `crates/native/src/shim/winconf.rs` and restored it in a trap. A killed chunk runs no trap, so the
# patched file survived, and every row after it in that tree read a file that was not the committed one - a false green that no
# row can see, because each row believes what it reads (docs/DECISIONS.md entry 793). The same shape cost three restarts tonight.
#
# The check is static and deliberately narrow: a line is flagged only when it writes with `>` or `>>` to a literal path, or
# runs `sed -i`, `cp`, `mv` or `patch` onto a literal path, and that path is one `git ls-files` names. A script that makes its
# own worktree (`git worktree add`) or its own temp directory (`mktemp -d`) is skipped as a whole, because what it writes is
# outside the tree by construction. Paths built from variables are not judged - the row says how many it did not judge rather
# than guessing at them, so its silence is not mistaken for coverage.
set -Eeuo pipefail
trap 'echo "FAILED at ${BASH_SOURCE[0]}:${LINENO}: ${BASH_COMMAND}" >&2' ERR
cd "$(dirname "$0")/.."
exec python3 - <<'PY'
import re, subprocess, sys
tracked = set(subprocess.run(["git", "ls-files"], capture_output=True, text=True).stdout.split())
# The listing is `git ls-files -z` and is split on NUL, not on whitespace: `ls` quotes a name it thinks needs quoting, and on
# Windows one token came back as `"'wsl.exe"` - a path beginning with a quote character, which no file has and which the row
# then reported as unreadable. A listing that quotes its own output is the defect, so the fix is here rather than in the reader
# (docs/DECISIONS.md entry 796).
_listing = subprocess.run(["git", "ls-files", "-z", "--", "scripts/row-*.sh", "scripts/entry-*.sh", "scripts/gate.sh"],
                          capture_output=True)
scripts = sorted(p.decode() for p in _listing.stdout.split(b"\0") if p)
flagged, skipped, unjudged, skipped_binary = [], 0, 0, []
for path in scripts:
    # A listing that carries a NUL in a path produced `embedded null character` from open() on Windows, where the error names the
    # open and not the listing. The NUL is stripped here and the path is named if it still cannot be read, so a bad listing is a
    # failure this row reports rather than a death it cannot explain (docs/DECISIONS.md entry 796).
    path = path.replace("\x00", "").strip()
    if not path:
        continue
    # A path cannot begin with a quote; a token that does is a listing defect, and saying so is more use than trying to open it.
    if path[0] in "\"'":
        print("tracked writes: FAILED: the listing produced %r, which begins with a quote and is not a path" % path, file=sys.stderr)
        sys.exit(1)
    # Read bytes and decode with a stated policy, and skip a file that carries a NUL: on Windows a UTF-16 or binary file read
    # as text raised `ValueError: embedded null character` before the row judged anything, and a row that cannot read its own
    # inputs must say which file it skipped rather than die (docs/DECISIONS.md entry 793).
    try:
        raw = open(path, "rb").read()
    except OSError as e:
        print("tracked writes: FAILED: the listing named %r and it cannot be read: %s" % (path, e), file=sys.stderr)
        sys.exit(1)
    if b"\x00" in raw:
        skipped_binary.append(path)
        continue
    text = raw.decode("utf-8", "replace")
    if "git worktree add" in text or "mktemp -d" in text:
        skipped += 1
        continue
    # Simple literal assignments are resolved, because a row that says `src=crates/.../winconf.rs` and then writes `"$src"` is
    # writing a tracked path: without this the check would have missed the very case it exists for, which is a check that cannot
    # fail for the reason it names.
    assign = dict(re.findall(r"(?m)^\s*([A-Za-z_][A-Za-z0-9_]*)=(\"?[A-Za-z0-9_./-]+\"?)", text))
    def resolve(word):
        for name, value in assign.items():
            value = value.strip('"')
            word = word.replace("${%s}" % name, value).replace("$" + name, value)
        return word
    for number, line in enumerate(text.splitlines(), 1):
        if line.lstrip().startswith("#"):
            continue
        targets = []
        targets += [resolve(t) for t in re.findall(r"(?:^|\s)>>?\s*\"?([A-Za-z0-9_./$(){}-]+)\"?", line)]
        targets += re.findall(r"sed\s+-i[^\s]*\s+(?:-e\s+)?\"[^\"]*\"\s+\"?([A-Za-z0-9_./-]+)\"?", line)
        targets += [resolve(t) for t in re.findall(r"\b(?:cp|mv|install)\s+(?:-[A-Za-z]+\s+)*\S+\s+\"?([A-Za-z0-9_./$(){}-]+)\"?", line)]
        targets += re.findall(r"\bpatch\s+(?:-[A-Za-z]+\s+)*\"?([A-Za-z0-9_./-]+)\"?", line)
        if not targets:
            continue
        for target in targets:
            if "$" in target:
                unjudged += 1
                continue
            if target in tracked:
                flagged.append("%s:%d writes %s" % (path, number, target))
excused = set()
try:
    for line in open("scripts/tracked-writes-exceptions.txt", encoding="utf-8"):
        if line.strip() and not line.lstrip().startswith("#"):
            parts = line.split()
            excused.add((parts[0], int(parts[1])))
except OSError:
    pass
unexcused = [f for f in flagged if (f.split(":")[0], int(f.split(":")[1].split()[0])) not in excused]
for one in flagged:
    mark = " (excused)" if (one.split(":")[0], int(one.split(":")[1].split()[0])) in excused else ""
    print("tracked writes: " + one + mark)
if unexcused:
    print("tracked writes: %d line(s) write into a path the repository tracks and are not excused, so a killed chunk can leave it changed" % len(unexcused))
    raise SystemExit(1)
print("tracked writes: no row writes into a tracked path except the %d excused line(s) (%d script(s) skipped for making their own worktree or temp dir, %d skipped for carrying a NUL, %d target(s) not judged because they are built from variables)" % (len(excused), skipped, len(skipped_binary), unjudged))
PY
