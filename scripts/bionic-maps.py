#!/usr/bin/env python3
"""Fetch the platform libraries' own export lists, so the census can attribute an import to the library that
actually defines it (docs/DECISIONS.md entry 128).

    scripts/bionic-maps.py --dir DIR

Eight version scripts, from five AOSP repositories at the tag this project already cites for AOSP sources,
`android-14.0.0_r1`, each resolved to a commit and each pinned by the sha256 of the text this script writes. A
fetch that returns other bytes fails here rather than changing the census's numbers quietly. The files are not
committed: they are AOSP's source, and the rule in this repository is that third-party source is fetched at a
pinned identity and not vendored (entry 84's neighbours).

The five repositories matter: libEGL and libGLESv2 are `frameworks/native`'s, libandroid is `frameworks/base`'s,
liblog is `system/logging`'s and libOpenSLES is `frameworks/wilhelm`'s, so a reader who assumes `platform/bionic`
for all of them will not find half of these files.
"""

import argparse
import base64
import hashlib
import os
import sys
import urllib.request

TAG = "android-14.0.0_r1"

# library, repository, commit at TAG, path in that repository, sha256 of the decoded text, size in bytes.
MAPS = [
    ("libc.so", "platform/bionic", "e4df46f213d8d363017dce7ded5d1f2159614425", "libc/libc.map.txt",
     "bc7f6e18480e55484ce2ae0f94907197b14ecb5d375df63e950ae90e02be903a", 46778),
    ("libm.so", "platform/bionic", "e4df46f213d8d363017dce7ded5d1f2159614425", "libm/libm.map.txt",
     "253aa26941f7cd37517da06c24c215e55475506d5de98b4373739812eb660949", 7487),
    ("libdl.so", "platform/bionic", "e4df46f213d8d363017dce7ded5d1f2159614425", "libdl/libdl.map.txt",
     "66f84b25cbf6548d0bf27eec414e872d51709be9a478281c49d54ded9d7f0823", 1182),
    ("liblog.so", "platform/system/logging", "0d18f57987b1dbf3494ca7d2b13645eac002d3cd", "liblog/liblog.map.txt",
     "7477e071de023751db40660ecfde5ec65ce446fe53f53111eeab418c36550b64", 2699),
    ("libandroid.so", "platform/frameworks/base", "299fe6f5d6fc6f1af7c3411dcf4e5efdf7217368",
     "native/android/libandroid.map.txt",
     "21664480b7073602ec7531f23002881aacec11b341cb63132bb3d4d2fa41c441", 16279),
    ("libEGL.so", "platform/frameworks/native", "bfcf75076e562945bae131a4929f29a90d0d2481",
     "opengl/libs/libEGL.map.txt",
     "80e78f622c06294c952b6abc50cd0a0f03b266412e85071c95ea475930c79f97", 3435),
    ("libGLESv2.so", "platform/frameworks/native", "bfcf75076e562945bae131a4929f29a90d0d2481",
     "opengl/libs/libGLESv2.map.txt",
     "4020e92780ff70f7593f9fe03b1175eba7e1ce749a651aeb8a664e902128d014", 5815),
    ("libOpenSLES.so", "platform/frameworks/wilhelm", "3da03263a5ab1faa896e3cfa28b36f94046c1f09",
     "src/libOpenSLES.map.txt",
     "cca5f11bb355dacc08e3b2eb99eb37e87d6b7942051e81ef72a756cdf65d9012", 2004),
]


def fetch(repository: str, commit: str, path: str) -> bytes:
    url = "https://android.googlesource.com/%s/+/%s/%s?format=TEXT" % (repository, commit, path)
    with urllib.request.urlopen(url, timeout=60) as response:
        encoded = response.read()
    return base64.b64decode(encoded)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dir", required=True)
    arguments = parser.parse_args()
    os.makedirs(arguments.dir, exist_ok=True)
    print("bionic-maps: tag %s, %d version scripts" % (TAG, len(MAPS)))
    commits = {}
    wrong = []
    for library, repository, commit, path, digest, size in MAPS:
        commits.setdefault(repository, commit)
        target = os.path.join(arguments.dir, library + ".map.txt")
        if os.path.exists(target):
            text = open(target, "rb").read()
            if hashlib.sha256(text).hexdigest() == digest:
                print("bionic-maps: %s %s, %d bytes sha256 %s (already on disk, the bytes are the pinned ones)"
                      % (library, path, len(text), digest))
                continue
        try:
            text = fetch(repository, commit, path)
        except Exception as error:  # noqa: BLE001 - the message is the report
            wrong.append("%s: %s" % (library, error))
            continue
        got = hashlib.sha256(text).hexdigest()
        if got != digest or len(text) != size:
            wrong.append("%s %s: %d bytes sha256 %s, pinned %d bytes sha256 %s"
                         % (library, path, len(text), got, size, digest))
            continue
        with open(target, "wb") as handle:
            handle.write(text)
        print("bionic-maps: %s %s %d bytes sha256 %s" % (library, path, len(text), got))
    for repository, commit in commits.items():
        print("bionic-maps: %s at %s" % (repository, commit))
    if wrong:
        for line in wrong:
            print("bionic-maps: WRONG: " + line)
        return 1
    print("bionic-maps: %d version scripts, every sha256 the pinned one" % len(MAPS))
    return 0


if __name__ == "__main__":
    sys.exit(main())
