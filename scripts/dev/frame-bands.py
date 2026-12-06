#!/usr/bin/env python3
"""Count a frame PNG's non-white pixels, split into the bar band and the content band.

The run prints one number for a whole frame ("20205 of 269640 pixels not white"), which cannot say
where those pixels are. This splits that number by row band, so a frame where the app drew text in its
bar can be told from one where it drew text in its editor. It reads the frame file the run wrote, so
the count is of the pixels that were kept, not of a log line.

    scripts/dev/frame-bands.py FRAME.png [--bar-height 56]

Bands, named in the output:
    bar      rows 0 .. bar_height-1   (y <  56)
    content  rows bar_height .. h-1   (y >= 56)
A pixel is non-white when any of its first three channels is not 255, which is the same rule the run
uses for its own count (crates/cli/src/main.rs: `p[..3] != [255, 255, 255]`).

Standard library only (zlib), because this runs on the CI runner where Pillow is not installed.
Handles 8-bit greyscale, greyscale+alpha, RGB and RGBA, no interlacing; anything else is an error
rather than a guess.

--self-test builds a synthetic frame in memory with a known split and known filters, decodes it with
the same code, and checks the counts: the measurer is measured before its numbers are believed.
"""
import os
import shutil
import struct
import sys
import tempfile
import zlib

CHANNELS = {0: 1, 2: 3, 4: 2, 6: 4}
WHITE = 255


def decode(path):
    """Return (width, height, colour_type, bit_depth, bytes, file_size)."""
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise SystemExit("frame-bands: %s is not a PNG" % path)
    pos = 8
    idat = []
    header = None
    while pos < len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        kind = data[pos + 4 : pos + 8]
        body = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat.append(body)
        elif kind == b"IEND":
            break
    if header is None:
        raise SystemExit("frame-bands: %s has no IHDR" % path)
    width, height, bit_depth, colour_type, compression, filt, interlace = header
    if bit_depth != 8:
        raise SystemExit("frame-bands: %s is %d-bit, only 8-bit is handled" % (path, bit_depth))
    if colour_type not in CHANNELS:
        raise SystemExit("frame-bands: %s has colour type %d, not handled" % (path, colour_type))
    if compression != 0 or filt != 0 or interlace != 0:
        raise SystemExit(
            "frame-bands: %s uses compression %d, filter %d, interlace %d; none are handled"
            % (path, compression, filt, interlace)
        )
    raw = zlib.decompress(b"".join(idat))
    bpp = CHANNELS[colour_type]
    stride = width * bpp
    if len(raw) != (stride + 1) * height:
        raise SystemExit(
            "frame-bands: %s has %d bytes of scanlines, expected %d"
            % (path, len(raw), (stride + 1) * height)
        )
    out = bytearray(stride * height)
    prev = bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        ftype = raw[start]
        line = bytearray(raw[start + 1 : start + 1 + stride])
        if ftype == 1:  # Sub
            for i in range(bpp, stride):
                line[i] = (line[i] + line[i - bpp]) & 0xFF
        elif ftype == 2:  # Up
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 0xFF
        elif ftype == 3:  # Average
            for i in range(stride):
                left = line[i - bpp] if i >= bpp else 0
                line[i] = (line[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:  # Paeth
            for i in range(stride):
                a = line[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[i] = (line[i] + pred) & 0xFF
        elif ftype != 0:
            raise SystemExit("frame-bands: %s row %d has filter type %d" % (path, y, ftype))
        out[y * stride : (y + 1) * stride] = line
        prev = line
    return width, height, colour_type, bit_depth, bytes(out), len(data)


def bands(width, height, colour_type, pixels, bar_height):
    """Count non-white pixels per band, and the bounding box of the content band's."""
    bpp = CHANNELS[colour_type]
    bar = content = 0
    box = None  # x0, y0, x1, y1
    for y in range(height):
        row = y * width * bpp
        in_bar = y < bar_height
        for x in range(width):
            off = row + x * bpp
            px = pixels[off : off + bpp]
            white = px[0] == WHITE and (bpp < 3 or (px[1] == WHITE and px[2] == WHITE))
            if white:
                continue
            if in_bar:
                bar += 1
            else:
                content += 1
                if box is None:
                    box = [x, y, x, y]
                else:
                    box[0] = min(box[0], x)
                    box[1] = min(box[1], y)
                    box[2] = max(box[2], x)
                    box[3] = max(box[3], y)
    return bar, content, box


def report(path, bar_height):
    width, height, colour_type, bit_depth, pixels, size = decode(path)
    bar, content, box = bands(width, height, colour_type, pixels, bar_height)
    total = bar + content
    names = {0: "grey", 2: "RGB", 4: "grey+alpha", 6: "RGBA"}
    print("frame-bands: %s %dx%d %s, %d-bit, %d bytes" % (path, width, height, names[colour_type], bit_depth, size))
    print("frame-bands: bar rows 0..%d (y < %d): %d non-white" % (bar_height - 1, bar_height, bar))
    print("frame-bands: content rows %d..%d (y >= %d): %d non-white" % (bar_height, height - 1, bar_height, content))
    print("frame-bands: total %d + %d = %d non-white of %d pixels" % (bar, content, total, width * height))
    if box is not None:
        print(
            "frame-bands: content bounding box x %d..%d, y %d..%d (%dx%d) %s"
            % (
                box[0], box[2], box[1], box[3],
                box[2] - box[0] + 1, box[3] - box[1] + 1,
                "one glyph if the box is small" if (box[2] - box[0] + 1) <= 40 else "wider than one glyph",
            )
        )
    else:
        print("frame-bands: content bounding box: none, the content band is pure white")
    return bar, content, total


def png(width, height, rows, colour_type=6):
    """Encode 8-bit rows (each a bytes of raw pixels) with a given filter type per row."""
    bpp = CHANNELS[colour_type]
    raw = bytearray()
    prev = bytearray(width * bpp)
    for line, ftype in rows:
        line = bytearray(line)
        stride = len(line)
        enc = bytearray(stride)
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if ftype == 0:
                pred = 0
            elif ftype == 2:
                pred = b
            elif ftype == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
            elif ftype == 1:
                pred = a
            else:
                raise SystemExit("self-test: filter %d not written here" % ftype)
            enc[i] = (line[i] - pred) & 0xFF
        raw += bytes([ftype]) + enc
        prev = line

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, colour_type, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
        + chunk(b"IEND", b"")
    )


def self_test():
    width, height, bar_height = 40, 20, 6
    rows = []
    for y in range(height):
        line = bytearray(b"\xff\xff\xff\xff" * width)
        if y == 1:  # three bar pixels: black, red, green
            for x, px in ((0, b"\x00\x00\x00\xff"), (5, b"\xff\x00\x00\xff"), (39, b"\x00\xff\x00\xff")):
                line[x * 4 : x * 4 + 4] = px
        if y == 7:  # two content pixels: blue at x 2 and x 3
            for x in (2, 3):
                line[x * 4 : x * 4 + 4] = b"\x00\x00\xff\xff"
        rows.append((bytes(line), [0, 1, 2, 4, 0][y % 5]))
    blob = png(width, height, rows)
    # A directory this test creates and removes: a hardcoded /tmp is a POSIX assumption, and on Windows
    # there is no /tmp, so the self-test failed there and took the rest of that job's steps with it
    # (docs/DECISIONS.md entry 63).
    tmp = tempfile.mkdtemp(prefix="frame-bands-self-test-")
    try:
        path = os.path.join(tmp, "frame.png")
        open(path, "wb").write(blob)
        bar, content, total = report(path, bar_height)
        width2, height2, colour_type, bit_depth, pixels, _ = decode(path)
        box = bands(width2, height2, colour_type, pixels, bar_height)[2]
    finally:
        shutil.rmtree(tmp)
    problems = []
    if bar != 3:
        problems.append("bar %d, expected 3" % bar)
    if content != 2:
        problems.append("content %d, expected 2" % content)
    if total != 5:
        problems.append("total %d, expected 5" % total)
    if box != [2, 7, 3, 7]:
        problems.append("content bounding box %r, expected [2, 7, 3, 7]" % (box,))
    if problems:
        print("self-test: FAILED " + "; ".join(problems))
        return 1
    print("self-test: ok, a synthetic 40x20 frame with 3 bar pixels and 2 content pixels split 3 + 2 = 5,"
          " through five different row filters, and the content box came back x 2..3, y 7..7")
    return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    args = [a for a in argv[1:]]
    bar_height = 56
    if "--bar-height" in args:
        i = args.index("--bar-height")
        bar_height = int(args[i + 1])
        del args[i : i + 2]
    if len(args) != 1:
        print(__doc__.strip().splitlines()[0], file=sys.stderr)
        print("usage: frame-bands.py FRAME.png [--bar-height 56] | --self-test", file=sys.stderr)
        return 2
    report(args[0], bar_height)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
