#!/usr/bin/env python3
"""Refuses unguarded self-check calls inside IExtenderService Initialize/Init* methods.

Every self-check invoked from a service's Initialize path must go through
SelfCheckGuard.Run (skipped in real player launches unless CX_SELFCHECK=1, and
wrapped in a config snapshot) or SelfCheckGuard.Isolate (for the few boot-safety
contract gates that must still run on-device, wrapped in a config snapshot).
"""
import argparse
import pathlib
import re
import sys


def mask_cs(src: str) -> str:
    """Replace comments and string/char literals with spaces while preserving newlines."""
    out = []
    i = 0
    n = len(src)
    while i < n:
        c = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            while i < n and src[i] != "\n":
                out.append(" ")
                i += 1
        elif c == "/" and nxt == "*":
            out.append("  ")
            i += 2
            while i < n and not (src[i] == "*" and i + 1 < n and src[i + 1] == "/"):
                out.append("\n" if src[i] == "\n" else " ")
                i += 1
            if i < n:
                out.append("  ")
                i += 2
        elif c == "@" and nxt == '"':
            out.append("  ")
            i += 2
            while i < n:
                if src[i] == '"':
                    if i + 1 < n and src[i + 1] == '"':
                        out.append("  ")
                        i += 2
                        continue
                    out.append(" ")
                    i += 1
                    break
                out.append("\n" if src[i] == "\n" else " ")
                i += 1
        elif c == '"':
            out.append(" ")
            i += 1
            while i < n:
                if src[i] == "\\" and i + 1 < n:
                    out.append("  ")
                    i += 2
                    continue
                ch = src[i]
                out.append("\n" if ch == "\n" else " ")
                i += 1
                if ch == '"':
                    break
        elif c == "'":
            out.append(" ")
            i += 1
            while i < n:
                if src[i] == "\\" and i + 1 < n:
                    out.append("  ")
                    i += 2
                    continue
                ch = src[i]
                out.append("\n" if ch == "\n" else " ")
                i += 1
                if ch == "'":
                    break
        else:
            out.append(c)
            i += 1
    return "".join(out)


INIT_HEADER_RE = re.compile(
    r"\b(?:public|private|internal)\s+(?:static\s+)?(?:unsafe\s+)?void\s+(?:Initialize|Init[A-Za-z0-9_]*)\s*\([^)]*\)"
)
GUARD_CALL_RE = re.compile(r"\bSelfCheckGuard\.(?:Run|Isolate)\s*(?:<[^>]+>)?\s*\(")
CALL_RE = re.compile(
    r"(?P<name>(?:[A-Za-z_][A-Za-z0-9_]*\.)*[A-Za-z_][A-Za-z0-9_]*)\s*\("
)
TEST_CALL_RE = re.compile(
    r"(?:^|\.)(?:[A-Za-z0-9_]*(?:SelfCheck|ApprovedExamples|Regressions)|[A-Za-z0-9_]*Check\.(?:SelfCheck|Run))$"
)
ALLOWED_EXACT = {
    "SelfCheckGuard.Run",
    "SelfCheckGuard.Isolate",
    "PassRegistry.Global.RunSelfChecks",
}


def find_body_span(masked: str, start: int) -> tuple[int, int] | None:
    """Return (body_start, body_end) after a method signature starting at `start`."""
    n = len(masked)
    i = start
    while i < n and masked[i].isspace():
        i += 1
    if i >= n:
        return None
    if masked[i] == "{":
        depth = 0
        j = i
        while j < n:
            if masked[j] == "{":
                depth += 1
            elif masked[j] == "}":
                depth -= 1
                if depth == 0:
                    return (i + 1, j)
            j += 1
        return None
    if masked[i : i + 2] == "=>":
        semi = masked.find(";", i + 2)
        return (i + 2, semi) if semi >= 0 else None
    return None


def guarded_ranges(body: str) -> list[tuple[int, int]]:
    """Return character ranges inside SelfCheckGuard.Run(...) or SelfCheckGuard.Isolate(...)."""
    ranges = []
    for m in GUARD_CALL_RE.finditer(body):
        open_idx = m.end() - 1
        depth = 0
        j = open_idx
        n = len(body)
        while j < n:
            if body[j] == "(":
                depth += 1
            elif body[j] == ")":
                depth -= 1
                if depth == 0:
                    ranges.append((open_idx, j + 1))
                    break
            j += 1
    return ranges


def in_any(pos: int, ranges: list[tuple[int, int]]) -> bool:
    for lo, hi in ranges:
        if lo <= pos < hi:
            return True
    return False


def check_file(path: pathlib.Path, root: pathlib.Path) -> list[str]:
    src = path.read_text(encoding="utf-8")
    if "IExtenderService" not in src:
        return []
    masked = mask_cs(src)
    hits = []
    for m in INIT_HEADER_RE.finditer(masked):
        span = find_body_span(masked, m.end())
        if span is None:
            continue
        b_start, b_end = span
        body = masked[b_start:b_end]
        guarded = guarded_ranges(body)
        for cm in CALL_RE.finditer(body):
            name = cm.group("name")
            if name in ALLOWED_EXACT or name.startswith("SelfCheckGuard.") or name.startswith("SelfCheckUnits."):
                continue
            if not TEST_CALL_RE.search(name):
                continue
            if in_any(cm.start(), guarded):
                continue
            abs_pos = b_start + cm.start()
            line = masked.count("\n", 0, abs_pos) + 1
            rel = path.relative_to(root) if path.is_relative_to(root) else path
            hits.append(f"  {rel}:{line}: unguarded self-check call `{name}(...)` in service Initialize -- wrap in SelfCheckGuard.Run or SelfCheckGuard.Isolate, or use [SelfCheckSuite]")
    return hits


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default="managed", help="directory to scan")
    args = ap.parse_args()
    root = pathlib.Path(args.root).resolve()
    repo_root = pathlib.Path.cwd().resolve()
    hits = []
    for p in sorted(root.rglob("*.cs")):
        if "obj" in p.parts or "bin" in p.parts:
            continue
        hits.extend(check_file(p, repo_root))
    if hits:
        print("!! selfcheck-isolation: unguarded self-check call(s) in IExtenderService Initialize:")
        for h in hits:
            print(h)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
