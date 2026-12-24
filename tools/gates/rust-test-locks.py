#!/usr/bin/env python3
"""Refuses concurrent Rust unit tests that reset global state without a test lock.

Inside any `#[cfg(test)]` module under `rust/`, when two or more `#[test]`
functions call `reset_for_test(...)` (directly or through a module-local helper
such as a test guard), cargo's parallel test runner executes them concurrently
against the same process-global state unless each test acquires a shared
test mutex (`static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());` / `.lock()`).
"""
import argparse
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
RUST_ROOT = ROOT / "rust"

CFG_TEST_MOD_RE = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*(?:pub\s+)?mod\s+[A-Za-z_]\w*\s*\{")
STATIC_MUTEX_RE = re.compile(
    r"\bstatic\s+([A-Z_][A-Z0-9_]*)\s*:\s*[^=;]*(?:SpinMutex|Mutex)\s*<"
)
FN_DEF_RE = re.compile(r"\bfn\s+([A-Za-z_]\w*)\s*(?:<[^>{;]*>)?\s*\(")
IMPL_RE = re.compile(r"\bimpl\b(?:\s*<[^>{;]*>)?\s*(?:[A-Za-z_][\w:]*\s+for\s+)?([A-Za-z_]\w*)")
TEST_ATTR_RE = re.compile(r"#\s*\[\s*(?:core::prelude::v1::)?test\b")


def mask_rust(src: str) -> str:
    """Replace Rust comments and string literals with spaces while preserving newlines."""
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
            depth = 1
            out.append("  ")
            i += 2
            while i < n and depth > 0:
                if src[i] == "/" and i + 1 < n and src[i + 1] == "*":
                    depth += 1
                    out.append("  ")
                    i += 2
                elif src[i] == "*" and i + 1 < n and src[i + 1] == "/":
                    depth -= 1
                    out.append("  ")
                    i += 2
                else:
                    out.append("\n" if src[i] == "\n" else " ")
                    i += 1
        elif (c == "r" or (c == "b" and nxt == "r")) and i + 1 < n:
            j = i + (2 if c == "b" else 1)
            hashes = 0
            while j < n and src[j] == "#":
                hashes += 1
                j += 1
            if j < n and src[j] == '"':
                out.extend(" " * (j - i + 1))
                i = j + 1
                end_seq = '"' + ("#" * hashes)
                while i < n:
                    if src.startswith(end_seq, i):
                        out.extend(" " * len(end_seq))
                        i += len(end_seq)
                        break
                    out.append("\n" if src[i] == "\n" else " ")
                    i += 1
            else:
                out.append(c)
                i += 1
        elif c == '"':
            out.append(" ")
            i += 1
            while i < n:
                if src[i] == "\\" and i + 1 < n:
                    out.append(" ")
                    out.append("\n" if src[i + 1] == "\n" else " ")
                    i += 2
                elif src[i] == '"':
                    out.append(" ")
                    i += 1
                    break
                else:
                    out.append("\n" if src[i] == "\n" else " ")
                    i += 1
        else:
            out.append(c)
            i += 1
    return "".join(out)


def find_matching_brace(src: str, open_idx: int) -> int:
    depth = 0
    for i in range(open_idx, len(src)):
        c = src[i]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return i
    return -1


def parse_block_items(masked: str, start: int, end: int, impl_type: str | None = None):
    """Parse top-level fn items (and recurse into impl blocks) inside a brace span."""
    items = []
    i = start
    depth = 0
    attr_start = None
    while i < end:
        c = masked[i]
        if c == "{":
            depth += 1
            i += 1
            continue
        if c == "}":
            depth -= 1
            i += 1
            continue
        if depth != 0:
            i += 1
            continue

        if c.isspace():
            i += 1
            continue

        if c == "#":
            if attr_start is None:
                attr_start = i
            bracket = masked.find("[", i + 1, end)
            if bracket < 0:
                i += 1
                continue
            bd = 0
            j = bracket
            while j < end:
                if masked[j] == "[":
                    bd += 1
                elif masked[j] == "]":
                    bd -= 1
                    if bd == 0:
                        j += 1
                        break
                j += 1
            i = j
            continue

        if impl_type is None and masked.startswith("impl", i) and (i == start or not (masked[i - 1].isalnum() or masked[i - 1] == "_")):
            m_impl = IMPL_RE.match(masked, i)
            if m_impl:
                brace = masked.find("{", m_impl.end(), end)
                if brace >= 0:
                    close = find_matching_brace(masked, brace)
                    if close > brace:
                        items.extend(parse_block_items(masked, brace + 1, close, impl_type=m_impl.group(1)))
                        i = close + 1
                        attr_start = None
                        continue

        if masked.startswith("fn", i) and (i == start or not (masked[i - 1].isalnum() or masked[i - 1] == "_")):
            m_fn = FN_DEF_RE.match(masked, i)
            if m_fn:
                fn_name = m_fn.group(1)
                brace = masked.find("{", m_fn.end(), end)
                semi = masked.find(";", m_fn.end(), end)
                if brace >= 0 and (semi < 0 or brace < semi):
                    close = find_matching_brace(masked, brace)
                    if close > brace:
                        attrs = masked[attr_start:i] if attr_start is not None else ""
                        is_test = bool(TEST_ATTR_RE.search(attrs)) if impl_type is None else False
                        line = masked.count("\n", 0, i) + 1
                        qual_name = f"{impl_type}::{fn_name}" if impl_type else fn_name
                        items.append((qual_name, is_test, line, masked[brace + 1 : close]))
                        i = close + 1
                        attr_start = None
                        continue

        # Advance past other statements/items cleanly.
        if c == ";":
            attr_start = None
        i += 1
    return items


def check_file(path: pathlib.Path, rel: str) -> list[str]:
    src = path.read_text(encoding="utf-8", errors="replace")
    if "reset_for_test" not in src:
        return []
    masked = mask_rust(src)
    findings = []

    for m in CFG_TEST_MOD_RE.finditer(masked):
        open_brace = m.end() - 1
        close_brace = find_matching_brace(masked, open_brace)
        if close_brace < 0:
            continue
        mod_body = masked[open_brace + 1 : close_brace]
        lock_names = set(STATIC_MUTEX_RE.findall(mod_body))
        # one lock may be shared by the test modules of several files that reset the same state
        lock_names |= set(re.findall(r"\b([A-Z0-9_]*TEST_LOCK)\b", mod_body))

        items = parse_block_items(masked, open_brace + 1, close_brace)
        if not items:
            continue

        # Helper propagation: any non-test function calling reset_for_test (or another helper)
        # marks callers as resetting global test state; any helper acquiring a test lock marks callers locked.
        reset_fns: set[str] = set()
        lock_helpers: set[str] = set()

        def body_locks(body: str) -> bool:
            for lname in lock_names:
                if re.search(rf"\b{re.escape(lname)}\s*\.\s*lock\s*\(", body):
                    return True
            return False

        for name, is_test, _, body in items:
            if not is_test:
                if re.search(r"\breset_for_test\s*\(", body):
                    reset_fns.add(name)
                if body_locks(body):
                    lock_helpers.add(name)

        changed = True
        while changed:
            changed = False
            for name, is_test, _, body in items:
                if is_test:
                    continue
                if name not in reset_fns and any(
                    re.search(rf"\b{re.escape(h)}\s*\(", body) for h in reset_fns
                ):
                    reset_fns.add(name)
                    changed = True
                if name not in lock_helpers and any(
                    re.search(rf"\b{re.escape(h)}\s*\(", body) for h in lock_helpers
                ):
                    lock_helpers.add(name)
                    changed = True

        reset_tests = []
        for name, is_test, line, body in items:
            if not is_test:
                continue
            resets = bool(re.search(r"\breset_for_test\s*\(", body)) or any(
                re.search(rf"\b{re.escape(h)}\s*\(", body) for h in reset_fns
            )
            if not resets:
                continue
            locked = body_locks(body) or any(
                re.search(rf"\b{re.escape(h)}\s*\(", body) for h in lock_helpers
            )
            reset_tests.append((name, line, locked))

        if len(reset_tests) < 2:
            continue
        for name, line, locked in reset_tests:
            if not locked:
                findings.append(
                    f"{rel}:{line}: #[test] {name} resets global state concurrently with {len(reset_tests) - 1} other test(s) without holding a test mutex (add static TEST_LOCK: SpinMutex<()> and let _guard = TEST_LOCK.lock())"
                )
    return findings


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("paths", nargs="*", help="optional files or directories to scan (default: rust/)")
    args = ap.parse_args()

    targets = [pathlib.Path(p) for p in args.paths] if args.paths else [RUST_ROOT]
    files: list[pathlib.Path] = []
    for t in targets:
        if t.is_file():
            files.append(t)
        elif t.is_dir():
            files.extend(sorted(t.rglob("*.rs")))

    findings: list[str] = []
    for f in files:
        try:
            rel = str(f.resolve().relative_to(ROOT))
        except ValueError:
            rel = str(f)
        findings.extend(check_file(f, rel))

    for line in findings:
        print(line, file=sys.stderr)
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
