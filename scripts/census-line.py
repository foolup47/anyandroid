#!/usr/bin/env python3
"""Reads the shim build's census line by field name, and refuses a field it does not know.

    scripts/census-line.py --line "census 818 names: ..."     # one line, prints key=value
    scripts/census-line.py --self-test

The line is a list of "name N" fields. It has grown once already: `left to the host 345` became `left to the host 195,
provided by this platform 150` when the Windows platform set arrived, and a reader that knew four names compared 195
against 345 and reported a disagreement that was not one (docs/DECISIONS.md entry 355). So the fields are read by name,
the platform field is optional because a host that provides no platform names prints no field, and any field this script
does not recognise is a failure rather than something silently dropped.
"""

import argparse
import re
import sys

KNOWN = {
    "implemented here": "impl",
    "provided by the guest": "guest",
    "left to the host": "host",
    "provided by this platform": "platform",
    "trapped here": "trap",
}
REQUIRED = ("impl", "guest", "host", "trap")


def parse(line):
    """(values, error) for one census line."""
    body = re.sub(r"^census \d+ names: ", "", line.strip())
    values = {}
    for field in body.split(", "):
        match = re.match(r"^(.*?) (\d+)$", field)
        if not match:
            return None, f"a field this script cannot read: {field!r}"
        name, number = match.group(1), int(match.group(2))
        if name not in KNOWN:
            return None, f"a field this script does not know: {name!r}"
        values[KNOWN[name]] = number
    missing = [key for key in REQUIRED if key not in values]
    if missing:
        return None, "missing field(s): " + " ".join(missing)
    values.setdefault("platform", 0)
    return values, None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--line")
    parser.add_argument("--self-test", action="store_true")
    arguments = parser.parse_args()

    if arguments.self_test:
        cases = [
            ("census 818 names: implemented here 60, provided by the guest 313, left to the host 345, trapped here 100", None, 345),
            ("census 818 names: implemented here 60, provided by the guest 313, left to the host 195, provided by this platform 150, trapped here 100", None, 345),
            ("census 818 names: implemented here 60, provided by the guest 313, left to the host 345, provided by a neighbour 9, trapped here 100", "does not know", None),
            ("census 818 names: implemented here 60, provided by the guest 313, trapped here 100", "missing field", None),
        ]
        defects = 0
        for line, expect_error, expect_host in cases:
            values, error = parse(line)
            if expect_error:
                if not error or expect_error not in error:
                    print(f"census line self-test: expected an error mentioning {expect_error!r} for: {line}")
                    defects += 1
            else:
                if error:
                    print(f"census line self-test: unexpected error {error!r} for: {line}")
                    defects += 1
                elif values["host"] + values["platform"] != expect_host:
                    print(f"census line self-test: host total {values['host'] + values['platform']} is not {expect_host}")
                    defects += 1
        # The count is pinned: the one shape this host cannot produce is the five-field line, and a test that cannot
        # notice its own case going missing is testing the host rather than the parser (entry 356).
        expected_cases = 4
        if len(cases) != expected_cases:
            print(f"census line self-test: {len(cases)} case(s) and {expected_cases} are expected; a case has gone missing")
            defects += 1
        names = ["four fields", "five fields with this platform", "an unknown field", "a missing field"]
        if len(cases) != len(names):
            print(f"census line self-test: {len(cases)} case(s) and {len(names)} named shapes")
            defects += 1
        if defects == 0:
            print(f"census line self-test: {len(cases)} case(s) read ({', '.join(names)}), the host total is the sum of its parts, and an unknown field is refused")
        return 1 if defects else 0

    if not arguments.line:
        print("usage: census-line.py --line \"...\" | --self-test")
        return 2
    values, error = parse(arguments.line)
    if error:
        print(f"census line: {error}")
        return 1
    for key in ("impl", "guest", "host", "platform", "trap"):
        print(f"{key}={values[key]}")
    print(f"host_total={values['host'] + values['platform']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
