#!/usr/bin/env python3
"""Summarize a CX/Alloy frame dump (cx_frame_dump/frame.txt).

Reports totals by (class, blend), top textures by triangle count, material slot
usage, and transform scale / world-Z ranges.
"""

from __future__ import annotations

import argparse
import importlib.util
import math
import os
import statistics
import sys
from collections import Counter, defaultdict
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
DEFAULT_FRAME = os.path.join(DEFAULT_USERDIR, "logs", "cx_frame_dump", "frame.txt")

MAP_SLOT_NAMES = ("nrm", "spec", "rough", "height", "illum", "flow", "ao")

AURORA_BLEND = {
    0: "SrcA",
    1: "InvSrcA",
    2: "One",
    3: "Zero",
    4: "DstC",
    5: "SrcC",
    6: "InvDstA",
}


def parse_kv(tokens: list[str]) -> dict[str, str]:
    out: dict[str, str] = {}
    for tok in tokens:
        if tok == "|":
            break
        eq = tok.find("=")
        if eq > 0:
            out[tok[:eq]] = tok[eq + 1 :]
    return out


def decode_blend(cls: str, blend: int) -> str:
    wash = blend >> 16
    src = (blend >> 8) & 0xFF
    dst = blend & 0xFF
    parts = []
    if cls in ("Blended", "Water", "Additive") or (blend & 0xFFFF) != 0:
        s_name = AURORA_BLEND.get(src, str(src))
        d_name = AURORA_BLEND.get(dst, str(dst))
        parts.append(f"{s_name}/{d_name}")
    else:
        parts.append("opaque")
    if wash:
        parts.append(f"wash={wash}")
    return f"{blend} ({', '.join(parts)})"


def tris_for_mode(idx_count: int, mode: int) -> int:
    if idx_count <= 0:
        return 0
    if mode == 4:  # GL_TRIANGLES
        return idx_count // 3
    if mode in (5, 6):  # GL_TRIANGLE_STRIP, GL_TRIANGLE_FAN
        return max(0, idx_count - 2)
    return idx_count // 3


def decode_mask_bits(mask: int) -> list[str]:
    flags = []
    for i in range(6):
        if mask & (1 << i):
            flags.append(MAP_SLOT_NAMES[i])
    if mask & (1 << 6):
        flags.append("env")
    if mask & (1 << 7):
        flags.append("ao")
    if mask & (1 << 8):
        flags.append("noshadow")
    for p in range(4):
        if mask & (1 << (9 + p)):
            flags.append(f"pal{p}")
    sil = (mask >> 13) & 0xFF
    if sil:
        flags.append(f"sil={sil}")
    return flags


def parse_matrix_stats(m_str: str) -> tuple[float, float, float, float, float, float, bool] | None:
    parts = m_str.split(",")
    if len(parts) != 16:
        return None
    m = [float(x) for x in parts]
    # System.Numerics.Matrix4x4 row-major: rows 0..2 are basis vectors, row 3 is translation.
    sx = math.sqrt(m[0] * m[0] + m[1] * m[1] + m[2] * m[2])
    sy = math.sqrt(m[4] * m[4] + m[5] * m[5] + m[6] * m[6])
    sz = math.sqrt(m[8] * m[8] + m[9] * m[9] + m[10] * m[10])
    det = (
        m[0] * (m[5] * m[10] - m[6] * m[9])
        - m[1] * (m[4] * m[10] - m[6] * m[8])
        + m[2] * (m[4] * m[9] - m[5] * m[8])
    )
    return sx, sy, sz, m[12], m[13], m[14], det < -1e-6


def main() -> int:
    ap = argparse.ArgumentParser(description="Summarize CX/Alloy frame.txt dump.")
    ap.add_argument("path", nargs="?", default=DEFAULT_FRAME, help="Path to frame.txt")
    ap.add_argument("--top", type=int, default=20, help="Top N textures by tri count (default: 20)")
    ap.add_argument("--class", dest="cls_filter", help="Filter to a single class (e.g. Blended, Cutout, Opaque)")
    ap.add_argument("--tex", dest="tex_filter", help="Filter draws whose texture contains this substring")
    args = ap.parse_args()

    if not os.path.isfile(args.path):
        print(f"error: frame dump not found: {args.path}", file=sys.stderr)
        return 1

    header_summary = ""
    cur_g: dict[str, str] = {}
    cur_mode = 4
    cur_cls = "?"
    cur_blend = 0
    cur_nocull = 0
    cur_dis = 0
    cur_mask = 0
    cur_g_tex = "-"
    cur_g_slots = "-|-|-|-|-|-|-"

    # Aggregates
    cb_groups: Counter[tuple[str, int]] = Counter()
    cb_draws: Counter[tuple[str, int]] = Counter()
    cb_tris: Counter[tuple[str, int]] = Counter()
    cb_nocull: Counter[tuple[str, int]] = Counter()
    cb_dis: Counter[tuple[str, int]] = Counter()
    seen_group_keys: set[tuple[str, int, int]] = set()
    group_idx = 0

    tex_draws: Counter[str] = Counter()
    tex_tris: Counter[str] = Counter()
    tex_classes: defaultdict[str, Counter[str]] = defaultdict(Counter)
    tex_z: defaultdict[str, list[float]] = defaultdict(list)

    slot_draws = [0] * len(MAP_SLOT_NAMES)
    slot_tris = [0] * len(MAP_SLOT_NAMES)
    slot_names_counter: list[Counter[str]] = [Counter() for _ in MAP_SLOT_NAMES]
    mask_flag_draws: Counter[str] = Counter()
    mask_draws: Counter[int] = Counter()

    scales: list[float] = []
    non_unit_scale = 0
    non_uniform_scale = 0
    mirrored = 0
    xs: list[float] = []
    ys: list[float] = []
    zs: list[float] = []
    cls_zs: defaultdict[str, list[float]] = defaultdict(list)
    cls_scales: defaultdict[str, list[float]] = defaultdict(list)

    total_draws = 0
    total_tris = 0

    with open(args.path, "r", encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            if line.startswith("#"):
                if "draws=" in line and "distinct-keys=" in line:
                    header_summary = line.lstrip("# ").strip()
                continue
            if line.startswith("G "):
                group_idx += 1
                cur_g = parse_kv(line.split()[1:])
                cur_cls = cur_g.get("cls", "?")
                cur_blend = int(cur_g.get("blend", "0"))
                cur_mode = int(cur_g.get("mode", "0x4"), 0)
                cur_nocull = int(cur_g.get("nocull", "0"))
                cur_dis = int(cur_g.get("dis", "0"))
                cur_mask = int(cur_g.get("mask", "0"))
                cur_g_tex = cur_g.get("tex", "-")
                cur_g_slots = cur_g.get("slots", "-|-|-|-|-|-|-")
                continue
            if not line.startswith("D "):
                continue

            if args.cls_filter and cur_cls.lower() != args.cls_filter.lower():
                continue

            d = parse_kv(line.split()[1:])
            tex = d.get("tex", cur_g_tex)
            if tex == "<merged>":
                tex = "-"
            if args.tex_filter and args.tex_filter.lower() not in tex.lower():
                continue

            n = int(d.get("n", "0"))
            tris = tris_for_mode(n, cur_mode)
            total_draws += 1
            total_tris += tris

            cb = (cur_cls, cur_blend)
            gkey = (cur_cls, cur_blend, group_idx)
            if gkey not in seen_group_keys:
                seen_group_keys.add(gkey)
                cb_groups[cb] += 1
            cb_draws[cb] += 1
            cb_tris[cb] += tris
            if cur_nocull:
                cb_nocull[cb] += 1
            if cur_dis:
                cb_dis[cb] += 1

            tex_draws[tex] += 1
            tex_tris[tex] += tris
            tex_classes[tex][cur_cls] += 1

            slots_str = d.get("slots", cur_g_slots)
            slot_vals = slots_str.split("|")
            for i, sname in enumerate(slot_vals[: len(MAP_SLOT_NAMES)]):
                if sname and sname != "-":
                    slot_draws[i] += 1
                    slot_tris[i] += tris
                    slot_names_counter[i][sname] += 1

            mask_draws[cur_mask] += 1
            for flag in decode_mask_bits(cur_mask):
                mask_flag_draws[flag] += 1

            m_str = d.get("m")
            if m_str:
                ms = parse_matrix_stats(m_str)
                if ms is not None:
                    sx, sy, sz, tx, ty, tz, neg = ms
                    s_avg = (sx + sy + sz) / 3.0
                    scales.append(s_avg)
                    cls_scales[cur_cls].append(s_avg)
                    if abs(sx - 1.0) > 1e-3 or abs(sy - 1.0) > 1e-3 or abs(sz - 1.0) > 1e-3:
                        non_unit_scale += 1
                    if max(sx, sy, sz) - min(sx, sy, sz) > 1e-3:
                        non_uniform_scale += 1
                    if neg:
                        mirrored += 1
                    xs.append(tx)
                    ys.append(ty)
                    zs.append(tz)
                    cls_zs[cur_cls].append(tz)
                    tex_z[tex].append(tz)

    print(f"=== Frame Dump: {args.path} ===")
    if header_summary:
        print(f"Header: {header_summary}")
    if args.cls_filter or args.tex_filter:
        print(f"Filters: class={args.cls_filter or '*'} tex={args.tex_filter or '*'}")
    print(f"Matched: {len(seen_group_keys)} groups, {total_draws:,} draws, {total_tris:,} tris")

    if total_draws == 0:
        return 0

    print("\n--- Totals by Class / Blend ---")
    print(f"{'Class':<10} {'Blend':<28} {'Groups':>6} {'Draws':>7} {'Tris':>10} {'%Tris':>6} {'NoCull':>6} {'Dis':>5}")
    for (cls, blend), tris in sorted(cb_tris.items(), key=lambda kv: (-kv[1], kv[0])):
        pct = 100.0 * tris / total_tris if total_tris else 0.0
        print(
            f"{cls:<10} {decode_blend(cls, blend):<28} "
            f"{cb_groups[(cls, blend)]:>6} {cb_draws[(cls, blend)]:>7,} "
            f"{tris:>10,} {pct:>5.1f}% {cb_nocull[(cls, blend)]:>6} {cb_dis[(cls, blend)]:>5}"
        )

    print(f"\n--- Top {args.top} Textures by Triangle Count ---")
    print(f"{'Texture':<28} {'Draws':>6} {'Tris':>10} {'%Tris':>6} {'Classes':<18} {'Z range':<17}")
    for tex, tris in tex_tris.most_common(args.top):
        pct = 100.0 * tris / total_tris if total_tris else 0.0
        cls_summary = ",".join(f"{c}:{n}" for c, n in tex_classes[tex].most_common(2))
        tzs = tex_z.get(tex)
        z_rng = f"{min(tzs):.1f}..{max(tzs):.1f}" if tzs else "-"
        print(f"{tex:<28} {tex_draws[tex]:>6,} {tris:>10,} {pct:>5.1f}% {cls_summary:<18} {z_rng:<17}")

    print("\n--- Material Slots ---")
    for i, name in enumerate(MAP_SLOT_NAMES):
        top3 = ", ".join(f"{k}({v})" for k, v in slot_names_counter[i].most_common(3)) or "-"
        print(f"  [{i}] {name:<6}: {slot_draws[i]:>6,} draws, {slot_tris[i]:>9,} tris | top: {top3}")
    if mask_flag_draws:
        flags_str = ", ".join(f"{k}={v}" for k, v in mask_flag_draws.most_common())
        print(f"  Mask flags (draws): {flags_str}")
    masks_str = ", ".join(f"{m}:{c}" for m, c in mask_draws.most_common(8))
    print(f"  Top raw masks: {masks_str}")

    print("\n--- Transform Scale & Z Range ---")
    if scales:
        s_sorted = sorted(scales)
        z_sorted = sorted(zs)
        p5_z = z_sorted[int(0.05 * (len(z_sorted) - 1))]
        p95_z = z_sorted[int(0.95 * (len(z_sorted) - 1))]
        print(
            f"  Scale: min={s_sorted[0]:.4f} med={statistics.median(s_sorted):.4f} "
            f"max={s_sorted[-1]:.4f} | non-unit={non_unit_scale} non-uniform={non_uniform_scale} mirrored={mirrored}"
        )
        print(
            f"  Pos X: {min(xs):.2f}..{max(xs):.2f}  Y: {min(ys):.2f}..{max(ys):.2f}  "
            f"Z: min={z_sorted[0]:.2f} p5={p5_z:.2f} med={statistics.median(z_sorted):.2f} p95={p95_z:.2f} max={z_sorted[-1]:.2f}"
        )
        for cls in sorted(cls_zs):
            cz = cls_zs[cls]
            cs = cls_scales[cls]
            print(
                f"    {cls:<10}: Z={min(cz):.2f}..{max(cz):.2f}  "
                f"scale={min(cs):.4f}..{max(cs):.4f} ({len(cz):,} draws)"
            )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
