#!/usr/bin/env python3
"""Print the guest capture and the walk's frames side by side, with the delta of every value (entry 308).

    python3 scripts/arm64-frame-table.py CAPTURE UNWIND

CAPTURE is `scripts/arm64-framecap.py`'s output: one `captured pc .. sp .. fp .. lr ..` line and one
`stack <addr> <value>` line per word. UNWIND is `scripts/arm64-cfi.py --unwind`'s output: one line per frame,
naming the pc, sp, fp, the rule and the canonical frame address it computed, and the return address it recovered.

Why this exists: a comparison that fails with two numbers and no context cannot say which side is wrong, and the
first attempt at this row printed exactly that. The table puts the capture's own registers next to the walk's frame 0
and, for every later frame, the stack word the capture holds at the slot the walk read, so a disagreement is
attributable to a frame and to a byte count rather than to the whole row.

Exit 0 when every compared value agrees, 1 when one does not - naming the frame and the delta.
"""

import re
import sys


def capture(path):
    registers = None
    stack = {}
    for line in open(path, encoding="utf-8"):
        parts = line.split()
        if not parts:
            continue
        if parts[0] == "captured":
            fields = dict(zip(parts[1::2], parts[2::2]))
            registers = {k: int(v, 16) for k, v in fields.items()}
        elif parts[0] == "stack" and len(parts) >= 3:
            try:
                stack[int(parts[1], 16)] = int(parts[2], 16)
            except ValueError:
                # The first stack line is the window, `stack window 0x200000..0x210000`, not a word.
                continue
    if registers is None:
        raise SystemExit(f"{path}: no `captured` line, so there is no capture to compare against")
    return registers, stack


def unwind(path):
    frames = []
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        # Only the frame's own line is a frame: the line after it says where the saved frame pointer was read, and a
        # `no FDE covers` line ends the walk. Anything else in this file is commentary.
        if not re.match(r"^frame \d+: pc 0x", line) and "no FDE covers" not in line:
            continue
        index = int(line.split()[1].rstrip(":"))
        if "no FDE covers" in line:
            frames.append({"index": index, "stop": True, "text": line})
            continue
        values = {}
        for key in ("pc", "sp", "fp", "cfa"):
            match = re.search(rf"\b{key} (0x[0-9a-f]+)", line)
            values[key] = int(match.group(1), 16) if match else None
        slot = re.search(r"slot (0x[0-9a-f]+) = (0x[0-9a-f]+)", line)
        rule = re.search(r"rule (.*?) -> cfa", line)
        frames.append(
            {
                "index": index,
                "stop": False,
                "pc": values["pc"],
                "sp": values["sp"],
                "fp": values["fp"],
                "cfa": values["cfa"],
                "slot": int(slot.group(1), 16) if slot else None,
                "recovered": int(slot.group(2), 16) if slot else None,
                "rule": rule.group(1).strip() if rule else "",
                "text": line,
            }
        )
    if not frames:
        raise SystemExit(f"{path}: no frame lines, so there is no walk to compare")
    return frames


def h(value):
    return "--" if value is None else "0x%x" % value


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: arm64-frame-table.py CAPTURE UNWIND")
    registers, stack = capture(sys.argv[1])
    frames = unwind(sys.argv[2])

    print("frame-table: capture pc 0x%x sp 0x%x fp 0x%x lr 0x%x" % (
        registers.get("pc", 0), registers.get("sp", 0), registers.get("fp", 0), registers.get("lr", 0)))
    bad = []

    first = frames[0]
    if first["stop"]:
        raise SystemExit("frame-table: the walk stopped at its first frame, so there is nothing to compare")
    print("frame-table: frame 0, the capture beside the walk")
    for key in ("pc", "sp", "fp"):
        captured = registers.get(key)
        walked = first[key]
        if captured is None or walked is None:
            continue
        delta = walked - captured
        print(f"frame-table:   {key}: capture 0x{captured:x} walk 0x{walked:x} delta {delta:+d}")
        if delta != 0:
            bad.append((0, key, captured, walked, delta))
    # The walk's recovered return address is what the capture's lr should be, and its CFA is the caller's sp.
    if first["recovered"] is not None:
        delta = first["recovered"] - registers.get("lr", 0)
        print(
            "frame-table:   return address: walk 0x%x, capture lr 0x%x, delta %+d"
            % (first["recovered"], registers.get("lr", 0), delta)
        )
        if delta != 0:
            bad.append((0, "lr", registers.get("lr", 0), first["recovered"], delta))

    for frame in frames[1:]:
        if frame["stop"]:
            print(f"frame-table: frame {frame['index']} stops the walk: {frame['text']}")
            continue
        previous = next((f for f in frames if f["index"] == frame["index"] - 1), None)
        if previous is None:
            continue
        print(
            "frame-table: frame %d pc %s sp %s fp %s cfa %s rule %s"
            % (frame["index"], h(frame["pc"]), h(frame["sp"]), h(frame["fp"]), h(frame["cfa"]), frame["rule"])
        )
        if previous["cfa"] is not None:
            delta = frame["sp"] - previous["cfa"]
            print(f"frame-table:   sp against the previous frame's cfa: delta {delta:+d}")
            if delta != 0:
                bad.append((frame["index"], "sp", previous["cfa"], frame["sp"], delta))
        if frame["slot"] is not None and frame["slot"] in stack:
            delta = stack[frame["slot"]] - frame["recovered"]
            print(
                "frame-table:   the capture holds 0x%x at slot 0x%x and the walk recovered 0x%x, delta %+d"
                % (stack[frame["slot"]], frame["slot"], frame["recovered"], delta)
            )
            if delta != 0:
                bad.append((frame["index"], "slot", stack[frame["slot"]], frame["recovered"], delta))

    print(f"frame-table: {len(frames)} frame(s) compared, {len(bad)} disagreement(s)")
    for index, what, captured, walked, delta in bad:
        print(f"frame-table: frame {index} {what}: capture 0x{captured:x} walk 0x{walked:x} delta {delta:+d}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
