#!/usr/bin/env python3
"""Check the input table in docs/NATIVE_SHIM_SPIKE.md against the APK it describes.

    scripts/a5-input-table.py docs/NATIVE_SHIM_SPIKE.md <apk>

Why: the table named `lib/arm64-v8a/` paths for digests taken from the x86_64 objects, so a reader following it fetched
the wrong object and would have built a shim for the wrong architecture with nothing red (docs/DECISIONS.md entry 484). A
table that is a claim about an artifact is checked against the artifact.
"""
import hashlib
import re
import sys
import zipfile

ROW = re.compile(r"^\|\s*`([^`]+)`\s*\|\s*([^|]*?)\s*\|\s*`([0-9a-f]{64})`\s*\|\s*([0-9]+)\s*\|\s*$")


def main() -> int:
    doc, apk = sys.argv[1], sys.argv[2]
    rows = []
    for line in open(doc, encoding="utf-8"):
        match = ROW.match(line.rstrip("\n"))
        if match:
            rows.append((match.group(1), match.group(2), match.group(3), int(match.group(4))))
    if not rows:
        print(f"a5 input table: no input rows found in {doc}, so nothing was checked")
        return 2
    apk_sha = hashlib.sha256(open(apk, "rb").read()).hexdigest()
    failures = 0
    with zipfile.ZipFile(apk) as archive:
        names = set(archive.namelist())
        for path, abi, digest, size in rows:
            if path.endswith(".apk"):
                actual_sha, actual_size = apk_sha, len(open(apk, "rb").read())
            elif path in names:
                data = archive.read(path)
                actual_sha, actual_size = hashlib.sha256(data).hexdigest(), len(data)
            else:
                print(f"a5 input table: the table names {path} and the APK does not carry it")
                failures += 1
                continue
            if actual_sha != digest or actual_size != size:
                print(
                    f"a5 input table: the table says {path} is {size} bytes sha256 {digest}, and the APK has "
                    f"{actual_size} bytes sha256 {actual_sha}"
                )
                failures += 1
            else:
                print(f"a5 input table: {path} ({abi or 'the APK'}) is {size} bytes sha256 {digest}, which is what the APK has")
    print(f"a5 input table: {len(rows)} row(s) checked against the APK, {failures} disagree")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
