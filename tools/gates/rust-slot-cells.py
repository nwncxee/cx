#!/usr/bin/env python3
"""Refuses a hook chain slot that is given a cell whose function address was never exposed.

A slot is an `AtomicPtr` some `read_slot` call under rust/ reads. The cell it points at holds an address as an `isize`,
and `read_slot` makes a function pointer of it again with `with_exposed_provenance`. That is only defined when the address
was exposed: `f as *const () as usize as isize`, or `(f as *const ()).expose_provenance() as isize`. A cell that is a typed
function pointer runs the same natively, so `cargo test` passes it and only Miri refuses it.

  rust-slot-cells.py [--self-test] [PATH...]

Only a local cell is judged, by the last `let` of its name before the store. One it cannot find is left to Miri.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
COMMENT = re.compile(r"//[^\n]*")
READ = re.compile(r"\bread_slot\b.{0,300}?\(\s*&([\w.:]+)\s*\)", re.S)
STORE = re.compile(r"\b(\w+)\s*\.\s*store\s*\(")
ADDRESS = re.compile(r"&\s*(?:raw\s+)?mut\s+(\w+)|\baddr_of_mut!\s*\(\s*(\w+)")
EXPOSED = re.compile(r"\bas\s+usize\b|\bexpose_provenance\s*\(")
NUMBER = re.compile(r"\s*\[?\s*\d[\w.]*\s*(?:;[^\]]*)?\]?\s*")


def uncommented(path):
    return COMMENT.sub("", path.read_text(encoding="utf-8", errors="replace"))


def slots(src):
    """The names of the slots `src` reads: a field's own name for `STOCK.open_focus`."""
    return {re.split(r"[.:]+", m)[-1] for m in READ.findall(src)}


def argument(src, at):
    """The first argument of the call whose parenthesis opens just before `at`."""
    depth = 0
    for i in range(at, len(src)):
        c = src[i]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        if depth < 0 or (c == "," and depth == 0):
            return src[at:i]
    return src[at:]


def let(src, name, before):
    """What the last `let` of `name` before that offset sets it to, or None."""
    found = None
    for m in re.finditer(rf"\blet\s+(?:mut\s+)?{name}\b(?:\s*:[^=;]*)?\s*=(?!=)\s*([^;]*(?:\[[^\]]*\][^;]*)?);", src[:before]):
        found = m.group(1)
    return found


def check(src, names):
    """(line, slot, cell) of each store of a cell that holds an address nobody exposed."""
    bad = []
    for m in STORE.finditer(src):
        if m[1] not in names:
            continue
        arg = argument(src, m.end())
        if re.fullmatch(r"\s*\w+\s*", arg):
            arg = let(src, arg.strip(), m.start()) or ""
        cell = ADDRESS.search(arg)
        if not cell:
            continue
        cell = cell[1] or cell[2]
        value = let(src, cell, m.start())
        if value is not None and not EXPOSED.search(value) and not NUMBER.fullmatch(value):
            bad.append((src.count("\n", 0, m.start()) + 1, m[1], cell))
    return bad


def self_test():
    read = "unsafe { read_slot::<fns::F>(&NEXT) }; unsafe { read_slot::<unsafe extern \"C\" fn(isize)>(&S.focus) };\n"
    raw = "NEXT.store((&raw mut c).cast::<c_void>(), Ordering::Release);"
    refused = [
        "let mut c: fns::F = f; " + raw,
        "let mut c = f as fns::F; " + raw,
        "let mut c = f as *const (); " + raw,
        "let mut c = (f as *const ()).addr() as isize; " + raw,
        "let mut c: unsafe extern \"C\" fn(isize) = f; S.focus.store((&mut c as *mut _).cast(), Ordering::Release);",
        "let mut c: fns::F = f; NEXT.store(core::ptr::addr_of_mut!(c).cast(), Ordering::Release);",
        "let mut c: fns::F = f; let p = (&raw mut c).cast::<c_void>(); NEXT.store(p, Ordering::Release);",
        "let mut c = f as *const () as usize as isize; let mut c: fns::F = f; " + raw,
    ]
    passed = [
        "let mut c = f as *const () as usize as isize; " + raw,
        "let mut c: isize = (f as *const ()).expose_provenance() as isize; " + raw,
        "let mut c = 0isize; " + raw,
        "let mut c = [0isize; 2]; " + raw,
        "NEXT.store(core::ptr::null_mut(), Ordering::Release);",
        "let next = unsafe { hooks.chain(h) }; NEXT.store(next.cast::<c_void>(), Ordering::Release);",
        "let mut c: fns::F = f; OTHER.store((&raw mut c).cast::<c_void>(), Ordering::Release);",
        "// let mut c: fns::F = f; " + raw,
    ]
    wrong = [f"passed: {s}" for s in refused if not check(COMMENT.sub("", read + s), slots(read))]
    wrong += [f"refused: {s}" for s in passed if check(COMMENT.sub("", read + s), slots(read))]
    for w in wrong:
        print(f"!! rust-slot-cells self-test {w}", file=sys.stderr)
    return 1 if wrong else 0


def main():
    args = sys.argv[1:]
    if args == ["--self-test"]:
        return self_test()
    files = sorted(ROOT.glob("rust/*/src/**/*.rs")) + [pathlib.Path(a) for a in args]
    text = {f: uncommented(f) for f in files}
    names = set().union(*map(slots, text.values()))
    if not names:
        print("!! rust-slot-cells: no read_slot call under rust/, so this gate checks nothing", file=sys.stderr)
        return 1
    bad = 0
    for f, src in text.items():
        for line, slot, cell in check(src, names):
            bad += 1
            where = f.relative_to(ROOT) if f.is_relative_to(ROOT) else f
            print(f"{where}:{line}: {slot} is given `{cell}`, whose function address was never exposed, which is undefined "
                  f"behaviour when read_slot reads it: `let mut {cell} = f as *const () as usize as isize;`", file=sys.stderr)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
