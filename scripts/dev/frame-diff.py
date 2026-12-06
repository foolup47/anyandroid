#!/usr/bin/env python3
"""Compare two frames and census their colours, so a whole-frame count cannot hide where a change is.

Two measurements the non-white count cannot make:

    scripts/dev/frame-diff.py diff A.png B.png [--bar-height 56]
        how many pixels differ between two frames, split by band, with the bounding box of the
        differing pixels in each band. A frame pair whose bar band differs by zero pixels did not draw
        different text in the bar, whatever the whole-frame counts say.

    scripts/dev/frame-diff.py colors FRAME.png [--band bar|content|all] [--bar-height 56] [--top 12]
        the distinct colours in a band and how many pixels each covers, commonest first, with the
        band's own fill named. A band that is a single colour has no room for a glyph of another colour:
        a light-on-dark glyph inside a saturated band cannot change a non-white count, because the band
        has no white pixels to lose.

Both read the PNG files the runs wrote, with the standard library only, and share their decoder with
scripts/dev/frame-bands.py so the two cannot disagree about what a pixel is.

--self-test builds frames in memory with a known answer for each measurement and checks them.
"""
import importlib.util
import os
import shutil
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def load_bands():
    path = os.path.join(HERE, "frame-bands.py")
    spec = importlib.util.spec_from_file_location("frame_bands", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


bands = load_bands()


def rows_of(path):
    width, height, colour_type, bit_depth, pixels, size = bands.decode(path)
    return width, height, bands.CHANNELS[colour_type], pixels, size


def band_of(y, bar_height):
    return "bar" if y < bar_height else "content"


def diff(a, b, bar_height):
    wa, ha, bppa, pa, _ = rows_of(a)
    wb, hb, bppb, pb, _ = rows_of(b)
    if (wa, ha) != (wb, hb):
        raise SystemExit("frame-diff: %s is %dx%d and %s is %dx%d, so they cannot be compared"
                         % (a, wa, ha, b, wb, hb))
    out = {"bar": [0, None], "content": [0, None]}
    for y in range(ha):
        row = y * wa * bppa
        for x in range(wa):
            off = row + x * bppa
            if pa[off : off + bppa] != pb[off : off + bppa]:
                entry = out[band_of(y, bar_height)]
                entry[0] += 1
                box = entry[1]
                if box is None:
                    entry[1] = [x, y, x, y]
                else:
                    box[0] = min(box[0], x)
                    box[1] = min(box[1], y)
                    box[2] = max(box[2], x)
                    box[3] = max(box[3], y)
    return wa, ha, out


def census(path, band, bar_height, top):
    width, height, bpp, pixels, size = rows_of(path)
    counts = {}
    total = 0
    for y in range(height):
        if band != "all" and band_of(y, bar_height) != band:
            continue
        row = y * width * bpp
        for x in range(width):
            off = row + x * bpp
            px = bytes(pixels[off : off + bpp])
            counts[px] = counts.get(px, 0) + 1
            total += 1
    ordered = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))
    return width, height, total, ordered[:top], len(counts), ordered[0]


def hex_of(px):
    return "#" + "".join("%02x" % c for c in px[:3])


def describe_band(band, bar_height, height):
    if band == "all":
        return "all rows 0..%d" % (height - 1)
    if band == "bar":
        return "bar rows 0..%d (y < %d)" % (bar_height - 1, bar_height)
    return "content rows %d..%d (y >= %d)" % (bar_height, height - 1, bar_height)


def main(argv):
    if "--self-test" in argv:
        return self_test()
    args = argv[1:]
    bar_height = 56
    top = 12
    band = "all"
    if "--bar-height" in args:
        i = args.index("--bar-height")
        bar_height = int(args[i + 1])
        del args[i : i + 2]
    if "--top" in args:
        i = args.index("--top")
        top = int(args[i + 1])
        del args[i : i + 2]
    if "--band" in args:
        i = args.index("--band")
        band = args[i + 1]
        del args[i : i + 2]
        if band not in ("bar", "content", "all"):
            raise SystemExit("frame-diff: --band takes bar, content or all")
    if not args:
        raise SystemExit("frame-diff: usage: frame-diff.py diff A.png B.png | colors FRAME.png")
    if args[0] == "diff" and len(args) == 3:
        width, height, out = diff(args[1], args[2], bar_height)
        print("frame-diff: %s vs %s, %dx%d" % (args[1], args[2], width, height))
        for name in ("bar", "content"):
            n, box = out[name]
            where = describe_band(name, bar_height, height)
            if box is None:
                print("frame-diff: %s: 0 pixels differ (%s)" % (where, "identical in this band"))
            else:
                print("frame-diff: %s: %d pixels differ, bounding box x %d..%d, y %d..%d (%dx%d)"
                      % (where, n, box[0], box[2], box[1], box[3], box[2] - box[0] + 1, box[3] - box[1] + 1))
        total = out["bar"][0] + out["content"][0]
        print("frame-diff: total %d + %d = %d pixels differ of %d"
              % (out["bar"][0], out["content"][0], total, width * height))
        return 0
    if args[0] == "colors" and len(args) == 2:
        width, height, total, ordered, distinct, commonest = census(args[1], band, bar_height, top)
        print("frame-diff: %s, %dx%d, %s: %d pixels, %d distinct colours"
              % (args[1], width, height, describe_band(band, bar_height, height), total, distinct))
        for px, n in ordered:
            print("frame-diff:   %s  %d pixels (%.3f%%)" % (hex_of(px), n, 100.0 * n / total))
        if distinct == 1:
            print("frame-diff: the band is a single colour (%s), so no glyph of another colour could be "
                  "counted in it by a non-white count" % hex_of(commonest[0]))
        else:
            print("frame-diff: the band has %d distinct colours; the commonest is %s with %d pixels"
                  % (distinct, hex_of(commonest[0]), commonest[1]))
        return 0
    raise SystemExit("frame-diff: usage: frame-diff.py diff A.png B.png | colors FRAME.png")


def self_test():
    width, height, bar_height = 24, 12, 4
    problems = []

    def frame(bar_fill, content_fill, extra):
        rows = []
        for y in range(height):
            px = bytearray((bar_fill if y < bar_height else content_fill) * width)
            for (x, colour) in extra.get(y, []):
                px[x * 3 : x * 3 + 3] = bytes(colour)
            rows.append((bytes(px), 0))
        return bands.png(width, height, rows, colour_type=2)

    # A directory this test creates and removes, not a hardcoded /tmp: see the note in frame-bands.py's
    # self-test and docs/DECISIONS.md entry 63.
    tmp = tempfile.mkdtemp(prefix="frame-diff-self-test-")
    a = os.path.join(tmp, "a.png")
    b = os.path.join(tmp, "b.png")
    c = os.path.join(tmp, "c.png")
    open(a, "wb").write(frame((40, 40, 40), (255, 255, 255), {6: [(2, (0, 0, 0))]}))
    # b differs from a in one content pixel only.
    open(b, "wb").write(frame((40, 40, 40), (255, 255, 255), {6: [(3, (0, 0, 0))]}))
    # c differs from a in one bar pixel only.
    open(c, "wb").write(frame((40, 40, 40), (255, 255, 255), {1: [(0, (255, 0, 0))], 6: [(2, (0, 0, 0))]}))

    _, _, out = diff(a, b, bar_height)
    if out["bar"][0] != 0:
        problems.append("bar band of a vs b: %d differing, expected 0" % out["bar"][0])
    if out["content"][0] != 2:
        problems.append("content band of a vs b: %d differing, expected 2 (the two pixels that moved)"
                        % out["content"][0])
    _, _, out = diff(a, c, bar_height)
    if out["bar"][0] != 1:
        problems.append("bar band of a vs c: %d differing, expected 1" % out["bar"][0])
    if out["content"][0] != 0:
        problems.append("content band of a vs c: %d differing, expected 0" % out["content"][0])
    _, _, out = diff(a, a, bar_height)
    if out["bar"][0] or out["content"][0]:
        problems.append("a frame compared with itself reported a difference")

    width2, height2, total, ordered, distinct, commonest = census(a, "bar", bar_height, 12)
    if total != width * bar_height:
        problems.append("bar census covered %d pixels, expected %d" % (total, width * bar_height))
    # a's bar is one flat colour, and that is the case the census exists to name.
    if distinct != 1:
        problems.append("bar census of a found %d distinct colours, expected 1" % distinct)
    if hex_of(commonest[0]) != "#282828":
        problems.append("bar census commonest is %s, expected #282828" % hex_of(commonest[0]))
    _, _, _, _, distinct_c, _ = census(c, "bar", bar_height, 12)
    if distinct_c != 2:
        problems.append("bar census of c found %d distinct colours, expected 2" % distinct_c)
    _, _, total, _, distinct, _ = census(a, "content", bar_height, 12)
    if total != width * (height - bar_height):
        problems.append("content census covered %d pixels, expected %d"
                        % (total, width * (height - bar_height)))
    if distinct != 2:
        problems.append("content census found %d distinct colours, expected 2" % distinct)

    if problems:
        shutil.rmtree(tmp)
        print("self-test: FAILED " + "; ".join(problems))
        return 1
    shutil.rmtree(tmp)
    print("self-test: ok, a 24x12 frame compared with itself reports no difference; a one-pixel change in "
          "the content band reports 2 (the pixel that moved) and 0 in the bar; a one-pixel change in the "
          "bar reports 1 and 0 in the content; and the colour census splits the bands by row, finds a "
          "flat bar as one colour and a bar with a mark as two")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
