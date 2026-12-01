#!/usr/bin/env python3
"""Inspect NWN NWSync textures/materials strictly read-only.

Opens ~/.local/share/Neverwinter Nights/nwsync/*.sqlite3 with SQLite URI
`?mode=ro` (never writable), decompresses NSYC blobs (zstd/zlib/raw), prints
.txi/.mtr text, reports DDS/TGA format and dimensions, and computes mip 0..4
alpha histograms for BIO-DDS/MS-DDS BC3 (DXT5) and TGA textures.
"""

from __future__ import annotations

import argparse
import glob
import importlib.util
import os
import sqlite3
import struct
import subprocess
import sys
import urllib.parse
import zlib
from pathlib import Path


def _repo_path(key: str) -> str | None:
    paths_py = Path(__file__).resolve().parents[4] / "tools" / "paths.py"
    if paths_py.is_file():
        spec = importlib.util.spec_from_file_location("cx_tools_paths", paths_py)
        if spec and spec.loader:
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            return mod.get(key)
    return os.environ.get(key)


DEFAULT_USERDIR = _repo_path("NWN_USERDIR") or os.path.expanduser(
    "~/.local/share/Neverwinter Nights"
)
DEFAULT_NWSYNC_DIR = os.path.join(DEFAULT_USERDIR, "nwsync")

RESTYPE_TGA = 3
RESTYPE_PLT = 6
RESTYPE_TXI = 2022
RESTYPE_DDS = 2033
RESTYPE_MTR = 2072

FOURCC_NAMES = {
    b"DXT1": ("BC1/DXT1", 8, 3),
    b"DXT3": ("BC2/DXT3", 16, 4),
    b"DXT5": ("BC3/DXT5", 16, 4),
    b"ATI1": ("BC4/ATI1", 8, 1),
    b"BC4U": ("BC4U", 8, 1),
    b"BC4S": ("BC4S", 8, 1),
    b"ATI2": ("BC5/ATI2", 16, 2),
    b"BC5U": ("BC5U", 16, 2),
    b"BC5S": ("BC5S", 16, 2),
}

DXGI_NAMES = {
    71: ("BC1_UNORM", 8, 3),
    72: ("BC1_SRGB", 8, 3),
    74: ("BC2_UNORM", 16, 4),
    75: ("BC2_SRGB", 16, 4),
    77: ("BC3_UNORM", 16, 4),
    78: ("BC3_SRGB", 16, 4),
    80: ("BC4_UNORM", 8, 1),
    81: ("BC4_SNORM", 8, 1),
    83: ("BC5_UNORM", 16, 2),
    84: ("BC5_SNORM", 16, 2),
    95: ("BC6H_UF16", 16, 4),
    96: ("BC6H_SF16", 16, 4),
    98: ("BC7_UNORM", 16, 4),
    99: ("BC7_SRGB", 16, 4),
}


def open_ro(path: str) -> sqlite3.Connection:
    abs_path = os.path.abspath(path)
    uri = "file:" + urllib.parse.quote(abs_path, safe="/") + "?mode=ro"
    con = sqlite3.connect(uri, uri=True, timeout=1.0)
    con.execute("PRAGMA query_only = ON")
    return con


def decompress_zstd(frame: bytes) -> bytes:
    try:
        from compression import zstd as std_zstd  # Python 3.14+

        return std_zstd.decompress(frame)
    except ImportError:
        pass
    try:
        import zstandard  # type: ignore

        return zstandard.ZstdDecompressor().decompress(frame)
    except ImportError:
        pass
    proc = subprocess.run(
        ["zstd", "-d", "-c"],
        input=frame,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"zstd failed: {proc.stderr.decode('utf-8', 'replace').strip()}")
    return proc.stdout


def unframe_nsyc(blob: bytes) -> tuple[bytes, str]:
    if len(blob) < 16 or blob[:4] != b"NSYC":
        return blob, "raw"
    version, provider, plain_size = struct.unpack_from("<III", blob, 4)
    if version != 3:
        raise ValueError(f"unsupported NSYC version {version}")
    if provider == 0:
        out = blob[16:]
        prov_name = "none"
    elif provider == 1:
        if len(blob) < 20:
            raise ValueError("truncated NSYC zlib subheader")
        (tag,) = struct.unpack_from("<I", blob, 16)
        if tag != 1:
            raise ValueError(f"unexpected zlib tag {tag}")
        out = zlib.decompress(blob[20:])
        prov_name = "zlib"
    elif provider == 2:
        if len(blob) < 24:
            raise ValueError("truncated NSYC zstd subheader")
        tag, dict_id = struct.unpack_from("<II", blob, 16)
        if tag != 1 or dict_id != 0:
            raise ValueError(f"unsupported zstd subheader tag={tag} dict={dict_id}")
        out = decompress_zstd(blob[24:])
        prov_name = "zstd"
    else:
        raise ValueError(f"unknown NSYC provider {provider}")
    if len(out) != plain_size:
        prov_name += f" (size mismatch: got {len(out)}, hdr {plain_size})"
    return out, prov_name


def format_alpha_hist(level: int, w: int, h: int, hist: list[int]) -> str:
    total = sum(hist)
    if total == 0:
        return f"    mip {level} ({w}x{h}): empty"
    a_min = next(i for i, c in enumerate(hist) if c)
    a_max = next(i for i in range(255, -1, -1) if hist[i])
    mean = sum(i * c for i, c in enumerate(hist)) / total
    b0 = hist[0]
    b_lo = sum(hist[1:64])
    b_mid1 = sum(hist[64:128])
    b_mid2 = sum(hist[128:192])
    b_hi = sum(hist[192:255])
    b255 = hist[255]
    p = lambda n: 100.0 * n / total
    return (
        f"    mip {level} ({w:>4}x{h:<4}): min={a_min:>3} max={a_max:>3} mean={mean:>5.1f} | "
        f"0:{p(b0):5.1f}%  1-63:{p(b_lo):5.1f}%  64-127:{p(b_mid1):5.1f}%  "
        f"128-191:{p(b_mid2):5.1f}%  192-254:{p(b_hi):5.1f}%  255:{p(b255):5.1f}%"
    )


def bc3_alpha_hist(data: memoryview, w: int, h: int) -> list[int]:
    hist = [0] * 256
    bx_count = max(1, (w + 3) // 4)
    by_count = max(1, (h + 3) // 4)
    off = 0
    for by in range(by_count):
        y0 = by * 4
        y_lim = min(4, h - y0)
        for bx in range(bx_count):
            x0 = bx * 4
            x_lim = min(4, w - x0)
            a0 = data[off]
            a1 = data[off + 1]
            if a0 > a1:
                pal = (
                    a0,
                    a1,
                    (6 * a0 + a1) // 7,
                    (5 * a0 + 2 * a1) // 7,
                    (4 * a0 + 3 * a1) // 7,
                    (3 * a0 + 4 * a1) // 7,
                    (2 * a0 + 5 * a1) // 7,
                    (a0 + 6 * a1) // 7,
                )
            else:
                pal = (
                    a0,
                    a1,
                    (4 * a0 + a1) // 5,
                    (3 * a0 + 2 * a1) // 5,
                    (2 * a0 + 3 * a1) // 5,
                    (a0 + 4 * a1) // 5,
                    0,
                    255,
                )
            bits = (
                data[off + 2]
                | (data[off + 3] << 8)
                | (data[off + 4] << 16)
                | (data[off + 5] << 24)
                | (data[off + 6] << 32)
                | (data[off + 7] << 40)
            )
            if x_lim == 4 and y_lim == 4:
                for p in range(16):
                    hist[pal[(bits >> (p * 3)) & 7]] += 1
            else:
                for py in range(y_lim):
                    row_base = py * 4
                    for px in range(x_lim):
                        hist[pal[(bits >> ((row_base + px) * 3)) & 7]] += 1
            off += 16
    return hist


def inspect_dds(raw: bytes, max_mips: int) -> None:
    if len(raw) < 20:
        print(f"    DDS: too short ({len(raw)} bytes)")
        return
    if raw[:4] == b"DDS ":
        if len(raw) < 128:
            print(f"    DDS: truncated MS header ({len(raw)} bytes)")
            return
        h, w = struct.unpack_from("<II", raw, 12)
        mips_hdr = max(1, struct.unpack_from("<I", raw, 28)[0])
        fourcc = raw[84:88]
        caps2 = struct.unpack_from("<I", raw, 112)[0]
        data_off = 128
        container = "MS-DDS"
        if fourcc == b"DX10":
            if len(raw) < 148:
                print("    DDS: truncated DX10 header")
                return
            dxgi = struct.unpack_from("<I", raw, 128)[0]
            fmt_name, block_bytes, channels = DXGI_NAMES.get(dxgi, (f"DXGI_{dxgi}", 0, 0))
            container = "MS-DDS+DX10"
            data_off = 148
        else:
            fmt_name, block_bytes, channels = FOURCC_NAMES.get(fourcc, (repr(fourcc), 0, 0))
        cube = " cube" if (caps2 & 0x200) else ""
        print(
            f"    {container}: {w}x{h} fmt={fmt_name} ch={channels} "
            f"hdr_mips={mips_hdr}{cube} bytes={len(raw)}"
        )
    else:
        w, h, channels, level0_sz, alpha_mean = struct.unpack_from("<IIIIf", raw, 0)
        if channels == 4:
            fmt_name, block_bytes = "BC3/DXT5", 16
        elif channels == 3:
            fmt_name, block_bytes = "BC1/DXT1", 8
        else:
            fmt_name, block_bytes = f"unknown(ch={channels})", 0
        data_off = 20
        print(
            f"    BIO-DDS: {w}x{h} fmt={fmt_name} ch={channels} "
            f"level0={level0_sz} alpha_mean={alpha_mean:.4f} bytes={len(raw)}"
        )

    if block_bytes == 0 or w <= 0 or h <= 0:
        return

    mv = memoryview(raw)
    off = data_off
    mw, mh = w, h
    mip = 0
    present = 0
    is_bc3 = fmt_name.startswith("BC3")
    while True:
        lvl_sz = max(1, (mw + 3) // 4) * max(1, (mh + 3) // 4) * block_bytes
        if off + lvl_sz > len(raw):
            break
        present += 1
        if is_bc3 and mip < max_mips:
            hist = bc3_alpha_hist(mv[off : off + lvl_sz], mw, mh)
            print(format_alpha_hist(mip, mw, mh, hist))
        off += lvl_sz
        mip += 1
        if mw == 1 and mh == 1:
            break
        mw = max(1, mw >> 1)
        mh = max(1, mh >> 1)
    print(f"    mip chain present: {present} level(s), consumed {off - data_off}/{len(raw) - data_off} payload bytes")


def decode_tga_alpha(raw: bytes) -> tuple[int, int, int, str, bytearray | None]:
    if len(raw) < 18:
        raise ValueError(f"TGA too short ({len(raw)} bytes)")
    id_len, cmap_type, img_type = struct.unpack_from("<BBB", raw, 0)
    cmap_len, cmap_depth = struct.unpack_from("<HB", raw, 5)
    w, h, bpp, desc = struct.unpack_from("<HHBB", raw, 12)
    top_down = bool(desc & 0x20)
    origin = "top-down" if top_down else "bottom-up"
    kind_map = {1: "colormapped", 2: "truecolor", 3: "grayscale", 9: "RLE-colormapped", 10: "RLE-truecolor", 11: "RLE-grayscale"}
    kind = kind_map.get(img_type, f"type={img_type}")
    info = f"TGA {kind} {w}x{h} {bpp}bpp {origin} bytes={len(raw)}"

    if bpp != 32 or img_type not in (2, 10) or w == 0 or h == 0:
        return w, h, bpp, info, None

    off = 18 + id_len + (cmap_len * ((cmap_depth + 7) // 8) if cmap_type else 0)
    npx = w * h
    alpha = bytearray(npx)
    if img_type == 2:
        need = off + npx * 4
        if need > len(raw):
            raise ValueError(f"TGA truncated: need {need}, have {len(raw)}")
        alpha[:] = raw[off + 3 : need : 4]
    else:
        pi = 0
        n = len(raw)
        while pi < npx and off < n:
            hdr = raw[off]
            off += 1
            cnt = (hdr & 0x7F) + 1
            if hdr & 0x80:
                if off + 4 > n:
                    break
                a = raw[off + 3]
                off += 4
                end = min(npx, pi + cnt)
                alpha[pi:end] = bytes([a]) * (end - pi)
                pi = end
            else:
                for _ in range(cnt):
                    if pi >= npx or off + 4 > n:
                        break
                    alpha[pi] = raw[off + 3]
                    off += 4
                    pi += 1
    if not top_down:
        flipped = bytearray(npx)
        for y in range(h):
            src_row = (h - 1 - y) * w
            dst_row = y * w
            flipped[dst_row : dst_row + w] = alpha[src_row : src_row + w]
        alpha = flipped
    return w, h, bpp, info, alpha


def downsample_alpha_2x(alpha: bytearray, w: int, h: int) -> tuple[bytearray, int, int]:
    nw = max(1, w >> 1)
    nh = max(1, h >> 1)
    out = bytearray(nw * nh)
    for y in range(nh):
        sy0 = min(h - 1, y * 2)
        sy1 = min(h - 1, sy0 + 1)
        r0 = sy0 * w
        r1 = sy1 * w
        dr = y * nw
        for x in range(nw):
            sx0 = min(w - 1, x * 2)
            sx1 = min(w - 1, sx0 + 1)
            out[dr + x] = (alpha[r0 + sx0] + alpha[r0 + sx1] + alpha[r1 + sx0] + alpha[r1 + sx1] + 2) >> 2
    return out, nw, nh


def inspect_tga(raw: bytes, max_mips: int) -> None:
    try:
        w, h, bpp, info, alpha = decode_tga_alpha(raw)
    except ValueError as exc:
        print(f"    TGA parse error: {exc}")
        return
    print(f"    {info}")
    if alpha is None:
        if bpp == 24:
            print("    (24-bit RGB: no alpha channel)")
        return
    mw, mh = w, h
    cur = alpha
    for mip in range(max_mips):
        hist = [0] * 256
        for a in cur:
            hist[a] += 1
        print(format_alpha_hist(mip, mw, mh, hist))
        if mw == 1 and mh == 1:
            break
        cur, mw, mh = downsample_alpha_2x(cur, mw, mh)


def fetch_blob(shards: list[sqlite3.Connection], sha1: str) -> bytes | None:
    for con in shards:
        row = con.execute("select data from resrefs where sha1 = ? limit 1", (sha1,)).fetchone()
        if row is not None:
            return bytes(row[0])
    return None


def main() -> int:
    ap = argparse.ArgumentParser(description="Read-only inspector for NWSync textures, .txi, and .mtr.")
    ap.add_argument("resrefs", nargs="+", help="Resref names (extension optional, case-insensitive)")
    ap.add_argument("--nwsync-dir", default=DEFAULT_NWSYNC_DIR, help="Path to nwsync directory")
    ap.add_argument("--manifest", help="Specific manifest SHA-1 (default: latest manifest containing resref)")
    ap.add_argument("--all-manifests", action="store_true", help="Show matches across all manifests")
    ap.add_argument("--mips", type=int, default=5, help="Mip levels to histogram (default: 5 -> mip 0..4)")
    args = ap.parse_args()

    meta_path = os.path.join(args.nwsync_dir, "nwsyncmeta.sqlite3")
    if not os.path.isfile(meta_path):
        print(f"error: nwsyncmeta.sqlite3 not found in {args.nwsync_dir}", file=sys.stderr)
        return 1

    shard_paths = sorted(glob.glob(os.path.join(args.nwsync_dir, "nwsyncdata_*.sqlite3")))
    if not shard_paths:
        print(f"error: no nwsyncdata_*.sqlite3 shards found in {args.nwsync_dir}", file=sys.stderr)
        return 1

    meta = open_ro(meta_path)
    shards = [open_ro(p) for p in shard_paths]

    try:
        # Order manifests by most recently used / created.
        m_rows = meta.execute(
            "select sha1, coalesce(last_used_at, created_at, 0) as ts from manifests order by ts desc"
        ).fetchall()
        manifest_order = [r[0] for r in m_rows]
        manifest_rank = {sha: i for i, sha in enumerate(manifest_order)}

        wanted_types = (RESTYPE_TXI, RESTYPE_MTR, RESTYPE_DDS, RESTYPE_TGA, RESTYPE_PLT)
        type_names = {
            RESTYPE_TXI: "txi",
            RESTYPE_MTR: "mtr",
            RESTYPE_DDS: "dds",
            RESTYPE_TGA: "tga",
            RESTYPE_PLT: "plt",
        }

        for raw_rr in args.resrefs:
            rr = os.path.splitext(raw_rr)[0].lower()
            print(f"=== {rr} ===")
            if args.manifest:
                rows = meta.execute(
                    "select manifest_sha1, restype, resref_sha1 from manifest_resrefs "
                    "where manifest_sha1 = ? and resref = ? and restype in (3,6,2022,2033,2072)",
                    (args.manifest, rr),
                ).fetchall()
            else:
                rows = meta.execute(
                    "select manifest_sha1, restype, resref_sha1 from manifest_resrefs "
                    "where resref = ? and restype in (3,6,2022,2033,2072)",
                    (rr,),
                ).fetchall()

            if not rows:
                print("  (not found in nwsyncmeta.sqlite3)")
                continue

            by_manifest: dict[str, dict[int, str]] = {}
            for msha, rtype, rsha in rows:
                by_manifest.setdefault(msha, {})[rtype] = rsha

            ordered_manifests = sorted(by_manifest, key=lambda s: manifest_rank.get(s, 10**9))
            if not args.all_manifests and not args.manifest:
                if len(ordered_manifests) > 1:
                    print(
                        f"  found in {len(ordered_manifests)} manifests; showing newest "
                        f"{ordered_manifests[0][:12]} (use --all-manifests for all)"
                    )
                ordered_manifests = ordered_manifests[:1]

            for msha in ordered_manifests:
                entries = by_manifest[msha]
                present_str = ", ".join(type_names[t] for t in wanted_types if t in entries)
                print(f"  manifest {msha[:12]}: [{present_str}]")

                for rtype in wanted_types:
                    if rtype not in entries:
                        continue
                    sha = entries[rtype]
                    blob = fetch_blob(shards, sha)
                    if blob is None:
                        print(f"  .{type_names[rtype]} ({sha[:12]}): MISSING in shards")
                        continue
                    try:
                        data, prov = unframe_nsyc(blob)
                    except Exception as exc:
                        print(f"  .{type_names[rtype]} ({sha[:12]}): decompress error: {exc}")
                        continue

                    print(f"  .{type_names[rtype]} ({sha[:12]}, {prov}, {len(data)} bytes):")
                    if rtype in (RESTYPE_TXI, RESTYPE_MTR):
                        text = data.decode("utf-8", errors="replace").strip()
                        if not text:
                            print("    (empty)")
                        else:
                            for ln in text.splitlines():
                                print(f"    {ln}")
                    elif rtype == RESTYPE_DDS:
                        inspect_dds(data, args.mips)
                    elif rtype == RESTYPE_TGA:
                        inspect_tga(data, args.mips)
                    elif rtype == RESTYPE_PLT:
                        if len(data) >= 24 and data[:4] == b"PLT ":
                            pw, ph = struct.unpack_from("<II", data, 16)
                            print(f"    PLT {pw}x{ph}")
                        else:
                            print(f"    PLT header={data[:8]!r}")
    finally:
        meta.close()
        for con in shards:
            con.close()

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
