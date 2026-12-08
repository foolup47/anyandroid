#!/usr/bin/env python3
"""Prove the retry rule in `scripts/bionic-maps.py`, and print what the row prints while it does.

    scripts/bionic-maps-retry-test.py [DIR]     default target/bionic-maps

Four cases, each on one library with the other seven already on disk, so the row makes no network call: the
host answers 503 three times, the host answers 404, and the host answers 200 with bytes that are not the pinned
ones. The first and the fourth must be retried and end with a message about the host, the second and third must fail on
their first answer with a message about the pin, and all four must fail the row (docs/DECISIONS.md entry 130).

The wait between attempts is set to zero here so the row takes a second rather than a minute; the wait itself is
the same code path the real fetch takes.
"""

import contextlib
import importlib.util
import io
import os
import shutil
import sys
import tempfile
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
MODULE = os.path.join(HERE, "bionic-maps.py")
LIBRARIES = ("libc.so", "libm.so", "libdl.so", "liblog.so", "libandroid.so", "libEGL.so", "libGLESv2.so",
             "libOpenSLES.so")


def load_module():
    spec = importlib.util.spec_from_file_location("bionic_maps", MODULE)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def one_case(module, case: str, source: str) -> list:
    """Run the real fetch loop once with a fake opener. Returns the lines it printed."""
    directory = tempfile.mkdtemp(prefix="bionic-maps-retry-")
    try:
        for library in LIBRARIES:
            if library != "libc.so":
                shutil.copy(os.path.join(source, library + ".map.txt"), directory)
        calls = {"n": 0}
        real = urllib.request.urlopen

        def fake(url, timeout=None):
            if "libc.map.txt" not in url:
                return real(url, timeout=timeout)
            calls["n"] += 1
            if case == "host":
                raise urllib.error.HTTPError(url, 503, "Service Unavailable", {}, None)
            if case == "pin":
                raise urllib.error.HTTPError(url, 404, "Not Found", {}, None)
            if case == "reset":
                raise urllib.error.URLError("connection reset by peer")
            return io.BytesIO(b"bm90IHRoZSBwaW5uZWQgYnl0ZXM=")

        urllib.request.urlopen = fake
        module.WAIT_SECONDS = 0
        arguments = sys.argv
        sys.argv = ["bionic-maps.py", "--dir", directory]
        buffer = io.StringIO()
        try:
            with contextlib.redirect_stdout(buffer):
                code = module.main()
        finally:
            sys.argv = arguments
            urllib.request.urlopen = real
        lines = buffer.getvalue().splitlines()
        # The row prints every attempt it makes, and this test prints the lines of the library under test: the
        # other seven are on disk in the directory it builds, so their lines say nothing about the retry.
        print("\n".join(line for line in lines
                        if line.startswith("bionic-maps: tag ")
                        or line.startswith("bionic-maps: libc.so")
                        or line.startswith("bionic-maps: WRONG: ")))
        return lines, code, calls["n"]
    finally:
        shutil.rmtree(directory, ignore_errors=True)


def main() -> int:
    source = sys.argv[1] if len(sys.argv) > 1 else "target/bionic-maps"
    module = load_module()
    failures = 0

    print("bionic-maps-retry: case 1: the host answers 503 on libc.so")
    lines, code, calls = one_case(module, "host", source)
    attempts = [line for line in lines if line.startswith("bionic-maps: libc.so attempt ")]
    wrong = [line for line in lines if line.startswith("bionic-maps: WRONG: ")]
    ok = (len(attempts) == 3 and calls == 3 and code == 1 and len(wrong) == 1
          and "the host did not answer in 3 attempts" in wrong[0] and "HTTP 503" in wrong[0])
    print("check: a host failure is tried 3 times and the message is about the host: %s" % ("ok" if ok else "FAILED"))
    failures += 0 if ok else 1

    print("bionic-maps-retry: case 2: the host answers 404 on libc.so")
    lines, code, calls = one_case(module, "pin", source)
    attempts = [line for line in lines if line.startswith("bionic-maps: libc.so attempt ")]
    wrong = [line for line in lines if line.startswith("bionic-maps: WRONG: ")]
    ok = (len(attempts) == 1 and calls == 1 and code == 1 and len(wrong) == 1
          and "not retried" in wrong[0] and "the commit or the path in MAPS is wrong" in wrong[0])
    print("check: a 404 is answered once and the message is about the pin: %s" % ("ok" if ok else "FAILED"))
    failures += 0 if ok else 1

    print("bionic-maps-retry: case 3: the host answers 200 with bytes that are not the pinned ones")
    lines, code, calls = one_case(module, "bytes", source)
    attempts = [line for line in lines if line.startswith("bionic-maps: libc.so attempt ")]
    wrong = [line for line in lines if line.startswith("bionic-maps: WRONG: ")]
    ok = (len(attempts) == 1 and calls == 1 and code == 1 and len(wrong) == 1
          and "pinned" in wrong[0] and "sha256" in wrong[0])
    print("check: wrong bytes are answered once and the message names both hashes: %s" % ("ok" if ok else "FAILED"))
    failures += 0 if ok else 1

    print("bionic-maps-retry: case 4: the connection is reset, which arrives as a URLError with no status")
    lines, code, calls = one_case(module, "reset", source)
    attempts = [line for line in lines if line.startswith("bionic-maps: libc.so attempt ")]
    wrong = [line for line in lines if line.startswith("bionic-maps: WRONG: ")]
    ok = (len(attempts) == 3 and calls == 3 and code == 1 and len(wrong) == 1
          and "the host did not answer in 3 attempts" in wrong[0] and "connection reset by peer" in wrong[0])
    print("check: a transport error with no status is tried 3 times and the message names it: %s"
          % ("ok" if ok else "FAILED"))
    failures += 0 if ok else 1

    print("bionic-maps-retry: 4 cases, %d failed" % failures)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
