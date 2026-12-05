#!/usr/bin/env python3
"""Write the hex test fixtures as binary files for the CI smoke steps: out/{activity.dex,ui-activity.dex,resfix.apk}."""
import pathlib, sys
out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "target/ci-fixtures")
out.mkdir(parents=True, exist_ok=True)
root = pathlib.Path(__file__).resolve().parent.parent
for src, name in [
    ("crates/vm/tests/fixtures/activity/classes.dex.hex", "activity.dex"),
    ("crates/ui/tests/fixtures/ui-activity/classes.dex.hex", "ui-activity.dex"),
    ("crates/apk/tests/resfix.apk.hex", "resfix.apk"),
]:
    text = "".join((root / src).read_text().split())
    (out / name).write_bytes(bytes.fromhex(text))
    print("wrote", out / name)
