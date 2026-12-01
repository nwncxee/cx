#!/usr/bin/env python3
"""Search the NWN client decomp for a function/symbol and print only its brace-matched body."""

from __future__ import annotations

import argparse
import importlib.util
import os
import re
import sys
from dataclasses import dataclass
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


@dataclass
class SymMatch:
    addr: str
    size: str
    name: str
    signature: str
    mangled: str
    rel_file: str
    line: int
    status: str


def _build_sort_key(name: str) -> tuple[int, tuple[tuple[int, int | str], ...]]:
    is_targeted = 1 if name.endswith("-targeted") else 0
    parts = tuple(
        (0, int(tok)) if tok.isdigit() else (1, tok.lower())
        for tok in re.split(r"(\d+)", name)
        if tok
    )
    return (is_targeted, parts)


def resolve_decomp_root(cli_dir: str | None) -> str:
    base = (
        cli_dir
        or os.environ.get("NWN_DECOMP")
        or _repo_path("NWN_DECOMP")
        or os.path.expanduser("~/nwn-decomp")
    )
    if not base:
        raise FileNotFoundError(
            "NWN_DECOMP is not set (pass --decomp-dir, export NWN_DECOMP, or set NWN_DECOMP= in local.env)"
        )
    base = os.path.expanduser(base)
    if not os.path.isdir(base):
        raise FileNotFoundError(
            f"decomp directory not found: {base} (pass --decomp-dir, export NWN_DECOMP, or set NWN_DECOMP= in local.env)"
        )
    if os.path.isfile(os.path.join(base, "symbols.tsv")) or os.path.isdir(os.path.join(base, "src")):
        return base
    # Auto-pick latest build subdirectory (e.g., 8193.37-17), preferring non-targeted dumps.
    candidates = []
    for name in os.listdir(base):
        sub = os.path.join(base, name)
        if os.path.isdir(sub) and (
            os.path.isfile(os.path.join(sub, "symbols.tsv")) or os.path.isdir(os.path.join(sub, "src"))
        ):
            candidates.append((_build_sort_key(name), sub))
    if candidates:
        non_targeted = [c for c in candidates if c[0][0] == 0]
        pool = non_targeted if non_targeted else candidates
        pool.sort(key=lambda item: item[0])
        return pool[-1][1]
    return base


def search_symbols_tsv(
    root: str, query: str, use_regex: bool, case_sensitive: bool
) -> list[SymMatch]:
    tsv_path = os.path.join(root, "symbols.tsv")
    if not os.path.isfile(tsv_path):
        return []
    flags = 0 if case_sensitive else re.IGNORECASE
    rx = re.compile(query, flags) if use_regex else None
    q_norm = query if case_sensitive else query.lower()
    q_addr = q_norm.removeprefix("0x").lstrip("0") or "0"

    exact: list[SymMatch] = []
    partial: list[SymMatch] = []

    with open(tsv_path, "r", encoding="utf-8", errors="replace") as f:
        header = f.readline()
        _ = header
        for ln in f:
            parts = ln.rstrip("\r\n").split("\t")
            if len(parts) < 8:
                continue
            addr, size, name, sig, mangled, rel_file, line_s, status = parts[:8]
            try:
                line_no = int(line_s)
            except ValueError:
                line_no = 1
            if rx is not None:
                hit = bool(rx.search(name) or rx.search(mangled) or rx.search(sig) or rx.search(addr))
                is_exact = bool(rx.fullmatch(name) or rx.fullmatch(mangled))
            else:
                n_cmp = name if case_sensitive else name.lower()
                m_cmp = mangled if case_sensitive else mangled.lower()
                s_cmp = sig if case_sensitive else sig.lower()
                a_cmp = addr.lower().lstrip("0") or "0"
                is_exact = q_norm == n_cmp or q_norm == m_cmp or q_addr == a_cmp
                hit = is_exact or (q_norm in n_cmp) or (q_norm in m_cmp) or (q_norm in s_cmp)
            if not hit:
                continue
            item = SymMatch(addr, size, name, sig, mangled, rel_file, line_no, status)
            (exact if is_exact else partial).append(item)

    return exact if exact else partial


def extract_brace_body(path: str, start_line: int) -> list[tuple[int, str]]:
    """Return [(1-based line_no, text), ...] from start_line through the matching '}'."""
    lines: list[tuple[int, str]] = []
    depth = 0
    entered = False
    in_block_comment = False
    in_str = False
    in_chr = False

    with open(path, "r", encoding="utf-8", errors="replace") as f:
        for lineno, raw in enumerate(f, 1):
            if lineno < start_line:
                continue
            text = raw.rstrip("\r\n")
            # Stop if we hit the next function banner before ever seeing '{' (e.g. timeout/stub).
            if lineno > start_line and not entered and text.startswith("// ===== "):
                break
            lines.append((lineno, text))

            i = 0
            n = len(text)
            while i < n:
                ch = text[i]
                nxt = text[i + 1] if i + 1 < n else ""
                if in_block_comment:
                    if ch == "*" and nxt == "/":
                        in_block_comment = False
                        i += 2
                        continue
                    i += 1
                    continue
                if in_str:
                    if ch == "\\":
                        i += 2
                        continue
                    if ch == '"':
                        in_str = False
                    i += 1
                    continue
                if in_chr:
                    if ch == "\\":
                        i += 2
                        continue
                    if ch == "'":
                        in_chr = False
                    i += 1
                    continue
                if ch == "/" and nxt == "/":
                    break
                if ch == "/" and nxt == "*":
                    in_block_comment = True
                    i += 2
                    continue
                if ch == '"':
                    in_str = True
                    i += 1
                    continue
                if ch == "'":
                    in_chr = True
                    i += 1
                    continue
                if ch == "{":
                    depth += 1
                    entered = True
                elif ch == "}":
                    depth -= 1
                i += 1

            if entered and depth <= 0:
                break
    return lines


def fallback_scan_src(
    root: str, query: str, use_regex: bool, case_sensitive: bool
) -> list[SymMatch]:
    src_dir = os.path.join(root, "src") if os.path.isdir(os.path.join(root, "src")) else root
    flags = 0 if case_sensitive else re.IGNORECASE
    rx = re.compile(query, flags) if use_regex else None
    q_norm = query if case_sensitive else query.lower()
    matches: list[SymMatch] = []

    for dirpath, _, filenames in os.walk(src_dir):
        for fn in sorted(filenames):
            if not fn.endswith((".c", ".cpp", ".cc", ".h")):
                continue
            full = os.path.join(dirpath, fn)
            rel = os.path.relpath(full, root)
            with open(full, "r", encoding="utf-8", errors="replace") as f:
                for lineno, raw in enumerate(f, 1):
                    if not raw.startswith("// ===== "):
                        continue
                    hay = raw if case_sensitive else raw.lower()
                    hit = bool(rx.search(raw)) if rx else (q_norm in hay)
                    if hit:
                        rest = raw[len("// ===== ") :].strip()
                        name, _, addr = rest.partition(" @")
                        matches.append(SymMatch(addr or "?", "?", name, "", "", rel, lineno, "ok"))
    return matches


def print_callgraph(root: str, sym_name: str, show_callers: bool, show_callees: bool) -> None:
    cg_path = os.path.join(root, "callgraph.tsv")
    if not os.path.isfile(cg_path):
        print("  (callgraph.tsv not found)")
        return
    callers: list[str] = []
    callees: list[str] = []
    with open(cg_path, "r", encoding="utf-8", errors="replace") as f:
        _ = f.readline()
        for ln in f:
            parts = ln.rstrip("\r\n").split("\t")
            if len(parts) < 4:
                continue
            c_addr, caller, t_addr, callee = parts[:4]
            if show_callers and callee == sym_name:
                callers.append(f"{caller} @{c_addr}")
            if show_callees and caller == sym_name:
                callees.append(f"{callee} @{t_addr}")
    if show_callers:
        print(f"  Callers ({len(callers)}): {', '.join(sorted(set(callers))) or '(none)'}")
    if show_callees:
        print(f"  Callees ({len(callees)}): {', '.join(sorted(set(callees))) or '(none)'}")


def main() -> int:
    ap = argparse.ArgumentParser(description="Extract brace-matched function body from NWN client decomp.")
    ap.add_argument("query", help="Function/symbol name, mangled name, address, or regex")
    ap.add_argument("-d", "--decomp-dir", help="Decomp root directory (overrides NWN_DECOMP)")
    ap.add_argument("-r", "--regex", action="store_true", help="Treat query as regular expression")
    ap.add_argument("-s", "--case-sensitive", action="store_true", help="Case-sensitive match")
    ap.add_argument("-l", "--list", action="store_true", help="List matching symbols without printing bodies")
    ap.add_argument("-i", "--index", type=int, help="Print only the Nth match (1-based)")
    ap.add_argument("-a", "--all", action="store_true", help="Print all matching bodies")
    ap.add_argument("--max-matches", type=int, default=3, help="Auto-print up to N matches (default: 3)")
    ap.add_argument("--max-lines", type=int, default=0, help="Cap printed lines per function (0 = unlimited)")
    ap.add_argument("--no-line-numbers", action="store_true", help="Omit line numbers")
    ap.add_argument("--callers", action="store_true", help="Show direct callers from callgraph.tsv")
    ap.add_argument("--callees", action="store_true", help="Show direct callees from callgraph.tsv")
    args = ap.parse_args()

    try:
        root = resolve_decomp_root(args.decomp_dir)
    except FileNotFoundError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    matches = search_symbols_tsv(root, args.query, args.regex, args.case_sensitive)
    if not matches and not os.path.isfile(os.path.join(root, "symbols.tsv")):
        matches = fallback_scan_src(root, args.query, args.regex, args.case_sensitive)

    if not matches:
        print(f"No matches for {args.query!r} in {root}", file=sys.stderr)
        return 1

    if args.list or (args.index is None and not args.all and len(matches) > args.max_matches):
        print(f"Found {len(matches)} matches in {root}:")
        for idx, m in enumerate(matches[:50], 1):
            print(f"  [{idx:>2}] @{m.addr} {m.name}  ({m.rel_file}:{m.line}, {m.status})  {m.signature}")
        if len(matches) > 50:
            print(f"  ... ({len(matches) - 50} more)")
        if not args.list:
            print("Refine query, or pass --index N / --all to print bodies.")
        return 0

    selected = matches
    if args.index is not None:
        if args.index < 1 or args.index > len(matches):
            print(f"error: --index {args.index} out of range (1..{len(matches)})", file=sys.stderr)
            return 1
        selected = [matches[args.index - 1]]

    for m in selected:
        full_path = os.path.join(root, m.rel_file)
        print(f"=== {m.name} @{m.addr} ({m.rel_file}:{m.line}, size={m.size}, status={m.status}) ===")
        if m.mangled:
            print(f"  mangled: {m.mangled}")
        if args.callers or args.callees:
            print_callgraph(root, m.name, args.callers, args.callees)
        if not os.path.isfile(full_path):
            print(f"  error: file missing: {full_path}", file=sys.stderr)
            continue
        body = extract_brace_body(full_path, m.line)
        truncated = 0
        if args.max_lines > 0 and len(body) > args.max_lines:
            truncated = len(body) - args.max_lines
            body = body[: args.max_lines]
        for lineno, text in body:
            if args.no_line_numbers:
                print(text)
            else:
                print(f"{lineno:>6}: {text}")
        if truncated:
            print(f"  ... ({truncated} more lines truncated; omit --max-lines for full body)")
        print()

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
