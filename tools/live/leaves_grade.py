#!/usr/bin/env python3
"""Grades CX775-8 from two leaves-showcase runs, one with Alloy and one with it off. Each run's shots are both.png,
front.png, back.png and none.png. Where both trees cover a pixel (the front tree's own pixels, and the back tree's
shot differs from the empty one there), the see-through share is how many of those pixels change when the back tree is added behind the front one.
Solid front leaves hide the back tree, so that share is small, and the soft edges still let some of it through.
PASS when Alloy's share is no more than a quarter above Alloy-off's (plus 0.01), and at least half of it less 0.01.

    tools/live/leaves_grade.py ALLOY_SHOTS_DIR VANILLA_SHOTS_DIR
Exit 0 PASS, 1 FAIL, 2 when the shots are missing or the scene did not come out (no overlap to measure)."""
import os, struct, sys, zlib

DIFF = 40        # summed RGB step that counts as a changed pixel, above the frame-to-frame noise of a still view
MIN_OVERLAP = 2000


def read_png(path):
    with open(path, "rb") as f:
        b = f.read()
    if b[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"{path}: not a PNG")
    i, idat, w = 8, b"", 0
    while i < len(b):
        n, tag = struct.unpack(">I4s", b[i:i + 8])
        data = b[i + 8:i + 8 + n]
        if tag == b"IHDR":
            w, h, depth, ctype = struct.unpack(">IIBB", data[:10])
            if depth != 8 or ctype not in (2, 6):
                raise ValueError(f"{path}: only 8-bit RGB or RGBA")
            bpp = 3 if ctype == 2 else 4
        elif tag == b"IDAT":
            idat += data
        i += 12 + n
    raw, stride = zlib.decompress(idat), w * bpp
    out, prev = bytearray(), bytearray(stride)
    for y in range(h):
        ft, row = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = row[x - bpp] if x >= bpp else 0
            c = prev[x - bpp] if x >= bpp else 0
            p = prev[x]
            if ft == 1: row[x] = (row[x] + a) & 255
            elif ft == 2: row[x] = (row[x] + p) & 255
            elif ft == 3: row[x] = (row[x] + (a + p) // 2) & 255
            elif ft == 4:
                pa, pb, pc = abs(p - c), abs(a - c), abs(a + p - 2 * c)
                row[x] = (row[x] + (a if pa <= pb and pa <= pc else p if pb <= pc else c)) & 255
        rgb = row if bpp == 3 else bytearray(v for k, v in enumerate(row) if k % 4 != 3)
        out += rgb
        prev = row
    return w, h, bytes(out)


def changed(a, b, i):
    return abs(a[i] - b[i]) + abs(a[i + 1] - b[i + 1]) + abs(a[i + 2] - b[i + 2]) > DIFF


def parts(on, w, h):
    """The connected patches of the pixels set in on, four-neighbour."""
    seen = bytearray(w * h)
    for start in range(w * h):
        if not on[start] or seen[start]:
            continue
        seen[start], part, todo = 1, [], [start]
        while todo:
            p = todo.pop()
            part.append(p)
            x = p % w
            for q in ((p - 1) if x else -1, (p + 1) if x + 1 < w else -1, p - w, p + w):
                if 0 <= q < w * h and on[q] and not seen[q]:
                    seen[q] = 1
                    todo.append(q)
        yield part


def front_tree(front, none, w, h):
    """The pixels of the largest patch the front tree changes over the empty shot that reaches the frame's top edge: the
    showcase's camera puts the crown past it, and the area's ground mist, which drifts between shots, lies below the
    horizon. On 2026-11-28 a drift changed a mist patch larger than the tree, so size alone picked the mist."""
    on = bytearray(1 if changed(front, none, p * 3) else 0 for p in range(w * h))
    tops = [part for part in parts(on, w, h) if min(part) < w]
    return max(tops, key=len) if tops else []


def see_through(d):
    shots = {}
    for k in ("both", "front", "back", "none"):
        p = os.path.join(d, k + ".png")
        if not os.path.isfile(p):
            print(f"leaves-grade: {p} is missing", file=sys.stderr)
            sys.exit(2)
        shots[k] = read_png(p)
    sizes = {s[:2] for s in shots.values()}
    if len(sizes) != 1:
        print(f"leaves-grade: {d}: the shots differ in size {sizes}", file=sys.stderr)
        sys.exit(2)
    w, h = shots["none"][:2]
    both, front, back, none = (shots[k][2] for k in ("both", "front", "back", "none"))
    overlap = through = 0
    for p in front_tree(front, none, w, h):
        if changed(back, none, p * 3):
            overlap += 1
            through += changed(both, front, p * 3)
    if overlap < MIN_OVERLAP:
        print(f"leaves-grade: {d}: only {overlap} pixels hold both trees -- the scene did not come out", file=sys.stderr)
        sys.exit(2)
    return through / overlap, overlap


alloy, a_n = see_through(sys.argv[1])
vanilla, v_n = see_through(sys.argv[2])
ok = alloy <= vanilla * 1.25 + 0.01 and alloy >= vanilla / 2 - 0.01
print(f"{'PASS' if ok else 'FAIL'}: the back tree shows through {alloy:.1%} of the {a_n} pixels both trees cover with Alloy, "
      f"{vanilla:.1%} of {v_n} with Alloy off")
sys.exit(0 if ok else 1)
