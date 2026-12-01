#!/usr/bin/env python3
"""Extract high-signal diagnostics from cx.log and passtime.txt.

Filters out DbGui:/TileBuild: spam and summarizes passtime.txt, [vkgpu],
[bench], NwSyncReader, texcov, and concise [alloy] period counters.
"""

from __future__ import annotations

import argparse
import importlib.util
import os
import re
import sys
from collections import Counter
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
DEFAULT_LOG = os.path.join(DEFAULT_USERDIR, "logs", "cx.log")
DEFAULT_PASSTIME = os.path.join(DEFAULT_USERDIR, "logs", "passtime.txt")

TS_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T(\d{2}:\d{2}:\d{2})\.\d+[+-]\d{2}:\d{2}\s+\[cx\]\s*")
PASSTIME_ROW_RE = re.compile(
    r"^(\s*)(.+?)\s+(\d+)\s+([0-9.]+)\s+([0-9.]+)\s+([0-9.]+)\s+([0-9.]+)\s*$"
)
TEXCOV_VERDICT_RE = re.compile(r'texcov:\s+"([^"]+)"\s+(.*?)\s+->\s+([A-Za-z]+)')


def short_ts(line: str) -> tuple[str, str]:
    m = TS_RE.match(line)
    if m:
        return m.group(1), line[m.end() :]
    return "", line


def summarize_alloy_line(ts: str, body: str) -> list[str]:
    if "parts owned" not in body:
        text = body if len(body) <= 220 else body[:217] + "..."
        return [f"  [{ts}] {text}"]
    out = [f"  [{ts}]"]
    patterns = [
        ("parts", r"\[alloy\]\s+(\d+\s+parts owned)"),
        ("draws", r"(Alloy draws [^)]+\)(?:\s*\([^)]+\))?)"),
        ("not_drawn", r"(NOT DRAWN this frame:[^)]+\))"),
        ("transcode", r"(transcode:\s*[^;\]]+)"),
        ("texcache", r"(texcache:\s*[^;\]]+)"),
        ("texload", r"(texload:\s*[^;\]]+)"),
        ("modelload", r"(modelload:\s*[^;\]]+)"),
        ("dds/tga", r"(dds:\s*[^;\]]+;\s*dds beyond[^;\]]+;\s*tga:[^;\]]+;\s*plt:[^;\]]+)"),
        ("nwsync", r"(nwsyncread\s+[^,]+(?:,\s*[^,]+){0,6})"),
        ("texreg", r"(texreg:\s*[^|;]+?FAILED[^,]+,\s*[^,]+,\s*[^,]+)"),
        ("mtr", r"(\[mtr\]\s*[^,]+(?:,\s*[^,]+){0,5})"),
        ("lights", r"(lights\s+\d+\s*\([^)]+\))"),
        ("worst", r"(worst frame in play [^,]+)"),
    ]
    for label, pat in patterns:
        m = re.search(pat, body)
        if m:
            val = m.group(1).strip()
            if len(val) > 220:
                val = val[:217] + "..."
            out.append(f"    {label:<10}: {val}")
    return out


def print_passtime(path: str, top_n: int) -> None:
    if not os.path.isfile(path):
        print(f"\n--- passtime.txt ---\n  (not found: {path})")
        return
    headers = []
    top_level = []
    rows = []
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        for raw in f:
            line = raw.rstrip("\r\n")
            if line.startswith("#"):
                headers.append(line)
                continue
            m = PASSTIME_ROW_RE.match(line)
            if not m:
                continue
            indent, label, n, med, p90, mean, mx = (
                len(m.group(1)),
                m.group(2).strip(),
                int(m.group(3)),
                float(m.group(4)),
                float(m.group(5)),
                float(m.group(6)),
                float(m.group(7)),
            )
            entry = (indent, label, n, med, p90, mean, mx)
            if indent == 0:
                top_level.append(entry)
            if label != "(gaps)":
                rows.append(entry)

    print(f"\n--- passtime.txt ({path}) ---")
    for h in headers:
        print(f"  {h}")
    if top_level:
        print("  Top-level queues:")
        for _, label, n, med, p90, mean, mx in top_level:
            print(f"    {label:<24} n={n:<5} med={med:6.3f}  p90={p90:6.3f}  mean={mean:6.3f}  max={mx:6.3f} ms")
    sub_rows = [r for r in rows if r[0] > 0]
    sub_rows.sort(key=lambda r: r[3], reverse=True)
    print(f"  Top {top_n} passes by median ms:")
    for indent, label, n, med, p90, mean, mx in sub_rows[:top_n]:
        tag = f"{'  ' * max(0, (indent // 2) - 1)}{label}"
        print(f"    {tag:<32} med={med:6.3f}  p90={p90:6.3f}  mean={mean:6.3f}  max={mx:6.3f} ms")


def main() -> int:
    ap = argparse.ArgumentParser(description="Extract key CX/Alloy diagnostics from cx.log.")
    ap.add_argument("log", nargs="?", default=DEFAULT_LOG, help="Path to cx.log")
    ap.add_argument("--passtime", help="Path to passtime.txt (default: beside log or standard logs dir)")
    ap.add_argument("--no-passtime", action="store_true", help="Skip passtime.txt summary")
    ap.add_argument("--all-alloy", action="store_true", help="Show all [alloy] period summaries (default: last 5)")
    ap.add_argument("--texcov-limit", type=int, default=20, help="Show last N non-selfcheck texcov lines (default: 20)")
    ap.add_argument("--vkgpu-limit", type=int, default=20, help="Show last N [vkgpu] lines (default: 20)")
    args = ap.parse_args()

    if not os.path.isfile(args.log):
        print(f"error: log file not found: {args.log}", file=sys.stderr)
        return 1

    total_lines = 0
    spam_dbgui = 0
    spam_tilebuild = 0

    vkgpu_lines: list[str] = []
    bench_lines: list[str] = []
    nwsync_lines: list[str] = []
    passtime_log_lines: list[str] = []
    alloy_entries: list[tuple[str, str]] = []
    texcov_verdicts: Counter[str] = Counter()
    texcov_recent: list[str] = []
    texcov_selfcheck = 0

    with open(args.log, "r", encoding="utf-8", errors="replace") as f:
        for raw in f:
            total_lines += 1
            line = raw.rstrip("\r\n")
            if "DbGui:" in line:
                spam_dbgui += 1
                continue
            if "TileBuild:" in line:
                spam_tilebuild += 1
                continue

            ts, body = short_ts(line)
            if "[vkgpu]" in body and "[alloy]" not in body:
                vkgpu_lines.append(f"  [{ts}] {body}")
            if "[bench]" in body and "[alloy]" not in body:
                bench_lines.append(f"  [{ts}] {body}")
            if "passtime" in body.lower() and "[alloy]" not in body:
                passtime_log_lines.append(f"  [{ts}] {body}")
            if "NwSyncReader" in body:
                if "SelfCheck" not in body and "/tmp/cx-nwsync-selfcheck" not in body:
                    nwsync_lines.append(f"  [{ts}] {body}")
            if "texcov:" in body:
                m = TEXCOV_VERDICT_RE.search(body)
                if m:
                    rr, _, verdict = m.group(1), m.group(2), m.group(3)
                    if rr.startswith("cx_"):
                        texcov_selfcheck += 1
                    else:
                        texcov_verdicts[verdict] += 1
                        texcov_recent.append(f"  [{ts}] {body}")
                else:
                    texcov_recent.append(f"  [{ts}] {body}")
            if "[alloy]" in body:
                alloy_entries.append((ts, body))

    sz_kb = os.path.getsize(args.log) / 1024.0
    print(f"=== CX Log Summary: {args.log} ({sz_kb:.1f} KiB, {total_lines:,} lines) ===")
    print(f"Filtered spam: DbGui={spam_dbgui:,}, TileBuild={spam_tilebuild:,}")

    if not args.no_passtime:
        pt_path = args.passtime
        if not pt_path:
            sibling = os.path.join(os.path.dirname(os.path.abspath(args.log)), "passtime.txt")
            pt_path = sibling if os.path.isfile(sibling) else DEFAULT_PASSTIME
        print_passtime(pt_path, top_n=15)

    if passtime_log_lines:
        print(f"\n--- passtime log mentions ({len(passtime_log_lines)}) ---")
        for ln in passtime_log_lines[-10:]:
            print(ln)

    print(f"\n--- [vkgpu] ({len(vkgpu_lines)} lines, showing last {args.vkgpu_limit}) ---")
    if vkgpu_lines:
        for ln in vkgpu_lines[-args.vkgpu_limit :]:
            print(ln)
    else:
        print("  (none)")

    print(f"\n--- [bench] ({len(bench_lines)} lines) ---")
    if bench_lines:
        for ln in bench_lines[-30:]:
            print(ln)
    else:
        print("  (none)")

    print(f"\n--- NwSyncReader ({len(nwsync_lines)} non-selfcheck lines) ---")
    if nwsync_lines:
        for ln in nwsync_lines[-20:]:
            print(ln)
    else:
        print("  (none)")

    print(
        f"\n--- texcov (verdicts: {dict(texcov_verdicts)}; selfcheck skipped: {texcov_selfcheck}) ---"
    )
    if texcov_recent:
        for ln in texcov_recent[-args.texcov_limit :]:
            print(ln)
    else:
        print("  (none)")

    show_alloy = alloy_entries if args.all_alloy else alloy_entries[-5:]
    print(f"\n--- [alloy] counters ({len(alloy_entries)} total, showing {len(show_alloy)}) ---")
    if show_alloy:
        for ts, body in show_alloy:
            for out_ln in summarize_alloy_line(ts, body):
                print(out_ln)
    else:
        print("  (none)")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
