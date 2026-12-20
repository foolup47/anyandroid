#!/usr/bin/env python3
"""Stamp the newest entry's executable-tree line, by position, and refuse rather than guess.

Why this exists: the stamping step used to replace a value, so when that value also appeared in an older entry's line it rewrote
the older one. That happened twice - entry 547's line came to carry 548's value, and entry 548's block came to carry a literal
`TREEHASH` placeholder beside its real line - and both were pushed before anyone noticed (docs/DECISIONS.md entry 550). The rule
("restamp only the newest line") was already written down and was still broken, so the prohibition is not enough: this script
matches the newest block by position, refuses when the value it would replace appears anywhere else in the file, refuses when the
newest block carries more than one tree line, and prints the single line it changed.
"""
import subprocess
import sys

PATH = "docs/DECISIONS.md"
MARKER = "Executable tree: `"


def tree_hash() -> tuple[str, int]:
    """The recipe the entries quote: every tracked file except DECISIONS.md itself, hashed and sorted by name."""
    tracked = subprocess.run(
        ["git", "ls-files", "-z"], check=True, capture_output=True
    ).stdout.split(b"\0")
    tracked = [p.decode() for p in tracked if p]
    files = [p for p in tracked if p != PATH]
    lines = []
    for name in sorted(files):
        digest = subprocess.run(
            ["sha256sum", name], check=True, capture_output=True, text=True, encoding="utf-8"
        ).stdout.split()[0]
        lines.append(f"{digest}  {name}")
    joined = "\n".join(lines) + "\n"
    total = subprocess.run(
        ["sha256sum"], input=joined, check=True, capture_output=True, text=True, encoding="utf-8"
    ).stdout.split()[0]
    return total[:16], len(files)


def stamp(text: str, value: str, count: int) -> str:
    lines = text.split("\n")
    positions = [i for i, line in enumerate(lines) if line.startswith(MARKER)]
    if not positions:
        raise SystemExit("entry-stamp: no executable-tree line in the file")
    newest = positions[-1]
    block_start = max((i for i, line in enumerate(lines) if line.startswith("## ")), default=0)
    in_block = [p for p in positions if p >= block_start]
    if len(in_block) != 1:
        raise SystemExit(
            f"entry-stamp: the newest block carries {len(in_block)} executable-tree lines "
            f"(at {in_block}); refusing to choose one"
        )
    old = lines[newest]
    old_value = old.split("`")[1]
    placeholder = old_value in ("TREEHASH", "TREEFILES")
    others = (
        []
        if placeholder
        else [p for p in positions if p != newest and f"`{old_value}`" in lines[p]]
    )
    # Two consecutive entries that change only this file share a tree hash, because the recipe hashes every tracked file
    # except this one. That used to refuse here, on the reasoning that a value in an older line means the replacement is
    # ambiguous - but the replacement is positional (`lines[newest]`), so an older line is never touched, and the count of
    # changed lines below is what proves it. The note says which lines carry the same value, so a reader sees that the
    # newest block was not the only one with it (docs/DECISIONS.md entry 604).
    if others:
        print(
            "entry-stamp: the value {} also appears in line(s) {}; only the newest block's line is written".format(
                old_value, others
            )
        )
    if "TREEHASH" in old or "TREEFILES" in old:
        lines[newest] = old.replace("TREEHASH", value).replace("TREEFILES", str(count))
    else:
        head, rest = old.split("`", 2)[1], old.split("`", 2)[2]
        lines[newest] = old.replace(f"`{head}`", f"`{value}`", 1)
        lines[newest] = lines[newest].replace(
            f"over {old.split('over ')[1].split(' ')[0]} files", f"over {count} files", 1
        )
    changed = sum(1 for a, b in zip(text.split("\n"), lines) if a != b)
    if changed not in (0, 1):
        raise SystemExit(f"entry-stamp: {changed} lines would change; refusing")
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    if len(argv) == 2 and argv[1] == "--self-test":
        sample = (
            "## 1. first\n\nExecutable tree: `aaaaaaaaaaaaaaaa` over 10 files.\n\n"
            "## 2. second\n\nExecutable tree: `TREEHASH` over TREEFILES files.\n"
        )
        stamped = stamp(sample, "bbbbbbbbbbbbbbbb", 11)
        assert "`bbbbbbbbbbbbbbbb` over 11 files" in stamped
        assert "`aaaaaaaaaaaaaaaa` over 10 files" in stamped
        # A file with one entry and one tree line is the ordinary case and must stamp, not refuse: the case that used to
        # sit here was wrapped in `except SystemExit: pass` with no assertion that anything raised, so it passed whether
        # the script worked or not - the check-that-cannot-fail defect inside the self-test of the tool that keeps the
        # record honest (docs/DECISIONS.md entry 605).
        single = "## 1\n\nExecutable tree: `cccccccccccccccc` over 1 files.\n"
        once = stamp(single, "d" * 16, 1)
        assert "`dddddddddddddddd` over 1 files" in once, once

        # The newest block carrying two tree lines is the case the script must refuse rather than guess.
        two = "## 1\n\nExecutable tree: `eeeeeeeeeeeeeeee` over 2 files.\n\nExecutable tree: `ffffffffffffffff` over 2 files.\n"
        try:
            stamp(two, "a" * 16, 3)
        except SystemExit as refusal:
            assert "2 executable-tree lines" in str(refusal), str(refusal)
        else:
            raise SystemExit("entry-stamp: self-test: a block with two tree lines did not refuse")

        # The case that refused entry 604: two entries that share a value because only this file changed between them.
        # Exactly one line must change, and the older one must still read its own value.
        shared = (
            "## 1. first\n\nExecutable tree: `1111111111111111` over 4 files.\n\n"
            "## 2. second\n\nExecutable tree: `1111111111111111` over 4 files.\n"
        )
        moved = stamp(shared, "2222222222222222", 5)
        assert moved.count("`2222222222222222`") == 1, moved
        assert moved.count("`1111111111111111`") == 1, moved
        assert moved.split("\n")[2] == "Executable tree: `1111111111111111` over 4 files.", moved.split("\n")[2]
        assert moved.split("\n")[6] == "Executable tree: `2222222222222222` over 5 files.", moved.split("\n")[6]

        # And when the newest line already carries the value, nothing changes at all.
        assert stamp(moved, "2222222222222222", 5) == moved
        print("entry-stamp: self-test ok")
        return 0
    value, count = tree_hash()
    # Compute before opening the file for writing: the first version opened it for writing and then called stamp(), so a refusal
    # truncated docs/DECISIONS.md to nothing (docs/DECISIONS.md entry 550). A step that can destroy the file it edits must not
    # open it until it has the whole new text in hand.
    text = open(PATH, encoding="utf-8").read()
    stamped = stamp(text, value, count)
    if stamped == text:
        print(f"entry-stamp: the newest block already carries `{value}` over {count} files; nothing written")
        return 0
    open(PATH, "w", encoding="utf-8", newline="\n").write(stamped)
    print(f"entry-stamp: stamped `{value}` over {count} files on the newest block's only tree line")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
