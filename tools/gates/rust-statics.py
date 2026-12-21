#!/usr/bin/env python3
"""Census of loose mutable statics in Rust host services, the Vulkan backend and the Rust Alloy passes: per .rs
file under rust/cx_host/src/services/, rust/cx_vk/src/ and rust/cx_alloy/src/, the number of top-level mutable `static` items that are
not a lifetime owner (`...State` / `...Hooks` / `AreaSlot` / `AreaOwned`), a hook
trampoline (`AtomicPtr`), or an immutable `KnobRef`.

Prints "<count> <file>" for tools/gates/ratchet.sh; `-v` lists each static instead.
Test modules (`#[cfg(test)] mod ...`) are excluded.
"""
import os
import re
import sys

ROOTS = ("rust/cx_host/src/services", "rust/cx_vk/src", "rust/cx_alloy/src")

STATIC_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?static\s+(mut\s+)?([A-Za-z_]\w*)\s*:\s*([^=;]+?)\s*=",
    re.MULTILINE,
)
MUTABLE_TYPE_RE = re.compile(
    r"\b(AtomicBool|AtomicI8|AtomicI16|AtomicI32|AtomicI64|AtomicIsize"
    r"|AtomicU8|AtomicU16|AtomicU32|AtomicU64|AtomicUsize"
    r"|SpinMutex|LazyGlobal|UnsafeCell|OnceCell|OnceLock|Mutex|RwLock|RefCell|Cell)\b"
)
OWNER_TYPE_RE = re.compile(
    r"^(?:(?:crate::platform::sync::|crate::sync::|cx_host::platform::sync::)?(?:LazyGlobal|SpinMutex)\s*<\s*)*"
    r"(?:(?:[A-Za-z_]\w*::)*[A-Za-z_]\w*(?:State|Hooks)|AreaSlot<[^>]+>|AreaOwned<[^>]+>)"
    r"(?:\s*>)*$"
)


def strip_comments_and_strings(src: str) -> str:
    """Replace comments and string literals with spaces while preserving line numbers."""
    out = []
    i, n = 0, len(src)
    while i < n:
        c = src[i]
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif c == "/" and i + 1 < n and src[i + 1] == "*":
            depth = 1
            j = i + 2
            while j < n and depth > 0:
                if src[j] == "/" and j + 1 < n and src[j + 1] == "*":
                    depth += 1
                    j += 2
                elif src[j] == "*" and j + 1 < n and src[j + 1] == "/":
                    depth -= 1
                    j += 2
                else:
                    j += 1
            out.append(re.sub(r"[^\n]", " ", src[i:j]))
            i = j
        elif c == '"' or (c == "b" and i + 1 < n and src[i + 1] == '"'):
            start = i
            if c == "b":
                i += 1
            i += 1
            while i < n:
                if src[i] == "\\":
                    i += 2
                elif src[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            out.append(re.sub(r"[^\n]", " ", src[start:i]))
        elif c == "r" and i + 1 < n and src[i + 1] in ('"', "#"):
            start = i
            i += 1
            hashes = 0
            while i < n and src[i] == "#":
                hashes += 1
                i += 1
            if i < n and src[i] == '"':
                i += 1
                end_seq = '"' + "#" * hashes
                end = src.find(end_seq, i)
                i = n if end < 0 else end + len(end_seq)
                out.append(re.sub(r"[^\n]", " ", src[start:i]))
            else:
                out.append(src[start:i])
        else:
            out.append(c)
            i += 1
    return "".join(out)


def strip_cfg_test_modules(src: str) -> str:
    """Blank out `#[cfg(test)] mod ... { ... }` blocks so test-only statics are not counted."""
    pat = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*(?:pub\s+)?mod\s+\w+\s*\{")
    chars = list(src)
    pos = 0
    n = len(src)
    while True:
        m = pat.search(src, pos)
        if not m:
            break
        depth = 1
        i = m.end()
        while i < n and depth > 0:
            if src[i] == "{":
                depth += 1
            elif src[i] == "}":
                depth -= 1
            i += 1
        for k in range(m.start(), i):
            if chars[k] != "\n":
                chars[k] = " "
        pos = i
    return "".join(chars)


def is_counted(is_mut: bool, raw_ty: str) -> bool:
    ty = re.sub(r"\s+", " ", raw_ty).strip()
    if is_mut:
        return True
    if "KnobRef" in ty or ty.startswith("AtomicPtr<") or "AtomicPtr<" in ty:
        return False
    if OWNER_TYPE_RE.match(ty):
        return False
    return bool(MUTABLE_TYPE_RE.search(ty))


def scan_file(path: str):
    with open(path, encoding="utf-8", errors="ignore") as f:
        src = f.read()
    clean = strip_cfg_test_modules(strip_comments_and_strings(src))
    hits = []
    # Only count top-level statics (brace depth == 0)
    # Build line-start brace depth map
    depths = []
    d = 0
    for line in clean.splitlines(keepends=True):
        depths.append(d)
        d += line.count("{") - line.count("}")
    line_starts = [0]
    for line in clean.splitlines(keepends=True):
        line_starts.append(line_starts[-1] + len(line))

    def offset_to_line_idx(off: int) -> int:
        lo, hi = 0, len(depths) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if line_starts[mid] <= off:
                lo = mid
            else:
                hi = mid - 1
        return lo

    for m in STATIC_RE.finditer(clean):
        line_idx = offset_to_line_idx(m.start())
        if depths[line_idx] != 0:
            continue
        is_mut = bool(m.group(1))
        name = m.group(2)
        ty = re.sub(r"\s+", " ", m.group(3)).strip()
        if is_counted(is_mut, ty):
            hits.append((line_idx + 1, name, ("mut " if is_mut else "") + ty))
    return hits


def main():
    verbose = "-v" in sys.argv[1:]
    paths = []
    for root in ROOTS:
        for dirpath, _, files in os.walk(root):
            for fn in sorted(files):
                if fn.endswith(".rs") and fn != "mod.rs":
                    paths.append(os.path.join(dirpath, fn).replace(os.sep, "/"))
    paths.sort()
    for p in paths:
        hits = scan_file(p)
        if not hits:
            continue
        if verbose:
            for ln, name, ty in hits:
                print(f"{p}:{ln}: static {name}: {ty}")
        else:
            print(f"{len(hits)} {p}")


if __name__ == "__main__":
    main()
