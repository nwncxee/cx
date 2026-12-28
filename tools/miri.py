#!/usr/bin/env python3
"""Runs the Rust tests that Miri can say something about, a few batches at a time (ci.yml's rust-miri job).

Miri finds undefined behaviour, which only `unsafe` can cause, at several hundred times a test's native cost. So it
runs the tests of each module whose source holds `unsafe`, read from rust/ on every run: a module that gains its
first `unsafe` joins by itself. One without tests of its own is tested by those of the module it belongs to.
`cargo test` runs every test, these and the rest.

A test's cost is read off Miri's own clock, which counts the work interpreted and not the time it took: the same on
every machine. One that costs more than CAP_SECS fails the run. Give it a smaller fixture, or, when the costly part is
safe code, `#[cfg_attr(miri, ignore = "why")]`. One that is still at it after STUCK_SECS is stopped and named, or CI's job
would run out of time and say nothing.

The harness itself is interpreted too: with every test of cx_core in it, it takes over a minute to pick a batch before the
first one runs. So Miri builds a mirror of rust/ (build/miri-src) in which only the files whose tests may be asked for
still say #[test]; the rest compiles as it stands.

  tools/miri.py [--jobs N] [--part K/N] [--since REF] [--list] [--all] [FILTER...]
  --part   the Kth of N shares of the batches, for as many machines
  --since  only the tests near a module that differs from REF (near()), or all when what differs is no module. What a
           pull request runs; main runs them all (miri.yml), for a change that breaks unsafe code far from it
  --list   print what would run, and run nothing
  --all    take every module, `unsafe` or not, and hold none to the cap
  FILTER   only tests whose name holds one of these

Needs the nightly below with miri and rust-src (rustup). Off CI, point CARGO_TARGET_DIR somewhere of its own.
"""
import argparse
import concurrent.futures
import os
import pathlib
import re
import signal
import subprocess
import sys
import tempfile
import time

TOOLCHAIN = "nightly-2026-04-14"  # ffx-cache.yml seeds this one's sysroot and ci.yml installs it: bump the three together
CRATES = ["cx_core", "cx_ffi", "cx_host", "cx_vk", "cx_alloy"]
CAP_SECS = 15.0
STUCK_SECS = 150.0  # of the machine's time, not Miri's: ten times the cap, for a slow machine
BATCH = 48  # tests to a process: a start costs 4 to 8 seconds, and a long batch leaves the other cores idle at the end
ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = os.path.abspath(os.environ.get("CARGO_TARGET_DIR", ROOT / "build/rust-target"))
MIRROR = ROOT / "build/miri-src"
TEST = re.compile(r"^test (\S+)(?: - should panic)? \.\.\. ", re.M)  # Miri's warnings may stand between this and the verdict
VERDICT = re.compile(r"(?:^|\.\.\. )ok <([\d.]+)s>$", re.M)
RESULT = re.compile(r"^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored;", re.M)


def owner(path):
    """The module a file or a test belongs to: its path without a trailing `tests` module."""
    return path[:-1] if path and re.fullmatch(r"(\w+_)?tests", path[-1]) else path


def module(rel):
    """The module a file under a crate's src/ holds, a test file standing for the module it tests."""
    parts = list(rel.with_suffix("").parts)
    if parts[-1] in ("mod", "lib"):
        parts.pop()
    return tuple(owner(parts))


def unsafe_modules(crate):
    src = ROOT / "rust" / crate / "src"
    found = set()
    for f in src.rglob("*.rs"):
        code = (line.split("//")[0] for line in f.read_text(encoding="utf-8").splitlines())
        if any(re.search(r"\bunsafe\b", line) for line in code):
            found.add(module(f.relative_to(src)))
    return found


def changed_since(ref):
    """{crate: the modules whose files differ from `ref`}, or None when something else that Miri's run rests on does."""
    r = subprocess.run(["git", "diff", "--name-only", "--no-renames", ref, "--", "rust", ".cargo", "tools/miri.py"],
                       cwd=ROOT, stdout=subprocess.PIPE, text=True)
    if r.returncode:
        sys.exit(f"!! miri: git cannot compare with {ref}")
    found = {c: set() for c in CRATES}
    for path in map(pathlib.PurePosixPath, r.stdout.splitlines()):
        p = path.parts
        if len(p) > 3 and p[2] == "tests":  # integration tests, which Miri never runs
            continue
        if len(p) < 4 or p[0] != "rust" or p[1] not in CRATES or p[2] != "src" or path.suffix != ".rs":
            return None
        found[p[1]].add(module(pathlib.PurePosixPath(*p[3:])))
    return found


def near(modules, changed):
    """Those of `modules` that are a changed one, lie above or below it, or beside it from the third level down: up at
    the top stand things that only share a crate."""
    return {m for m in modules for c in changed
            if m == c[:len(m)] or (len(c) > 1 and m[:len(c)] == c) or (len(c) > 2 and m[:len(c) - 1] == c[:-1])}


def mirror(wanted):
    """Writes MIRROR: this tree by links, and rust/ as a copy that keeps #[test] only where `wanted` may need it.

    `wanted` is {crate: modules}, or None for every test. A module without tests is tested by one above it, so those
    keep theirs too. A file is written only when it changes, or cargo would build it all again."""
    MIRROR.mkdir(parents=True, exist_ok=True)
    for top in ROOT.iterdir():
        link = MIRROR / top.name
        if top.name not in ("rust", "build", ".git") and not link.is_symlink():
            link.symlink_to(top)
    keep = {(c, m[:n]) for c, ms in (wanted or {}).items() for m in ms for n in range(len(m) + 1)}
    there = set()
    for f in (ROOT / "rust").rglob("*"):
        rel = f.relative_to(ROOT / "rust")
        if f.is_dir() or rel.parts[0] == "target":
            continue
        text = f.read_bytes()
        p = rel.parts
        if wanted is not None and f.suffix == ".rs" and len(p) > 2 and p[1] == "src" and (p[0], module(pathlib.Path(*p[2:]))) not in keep:
            text = text.replace(b"#[test]", b"#[allow(dead_code, unused_attributes)]")
        out = MIRROR / "rust" / rel
        there.add(out)
        if not out.is_file() or out.read_bytes() != text:
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_bytes(text)
    for f in list((MIRROR / "rust").rglob("*")):
        if f.is_file() and f not in there:
            f.unlink()


def tested(modules, names):
    """The modules whose tests reach `modules`: each itself, or the nearest one above it that has any test."""
    have = {tuple(owner(n.split("::")[:-1])) for n in names}
    found = set()
    for m in modules:
        while m and m not in have:
            m = m[:-1]
        found.add(m)
    return found


def open_test(said):
    """The test that has begun and not ended, or None."""
    last = None
    for last in TEST.finditer(said):
        pass
    return last[1] if last and not re.search(r"(?:^|\.\.\. )(?:ok|FAILED|ignored)\b", said[last.end() - 4:], re.M) else None


def watched(cmd, patience):
    """Runs it, and ends it with all it started once one test has gone on for `patience` seconds."""
    with tempfile.TemporaryFile() as out:
        p = subprocess.Popen(cmd, cwd=MIRROR, stdout=out, stderr=subprocess.STDOUT, start_new_session=True)
        size, since = 0, time.monotonic()

        def said():
            return os.pread(out.fileno(), size, 0).decode("utf-8", "replace")

        while True:
            try:
                p.wait(1)
                break
            except subprocess.TimeoutExpired:
                now = os.fstat(out.fileno()).st_size
                if now != size:
                    size, since = now, time.monotonic()
                # the harness picks a batch out of all tests before the first one, which takes up to a minute and says nothing
                elif time.monotonic() - since > patience and open_test(said()):
                    os.killpg(p.pid, signal.SIGKILL)
                    p.wait()
                    break
        size = os.fstat(out.fileno()).st_size
        return subprocess.CompletedProcess(cmd, p.returncode, said())


def miri(crate, *args, patience=float("inf")):
    cmd = ["cargo", f"+{TOOLCHAIN}", "miri", "test", "--manifest-path", "rust/Cargo.toml", "--target-dir", TARGET,
           "--locked", "-p", crate, "--lib", *args]
    return watched(cmd, patience)


def tests_of(crate):
    r = miri(crate, "--", "--list", "--format", "terse")
    names = re.findall(r"^(\S+): test$", r.stdout, re.M)
    if r.returncode:
        sys.exit(f"{r.stdout}\n!! miri: could not list the tests of {crate}")
    return names


def run(batch, patience):
    crate, names = batch
    r = miri(crate, "--", "--exact", "--test-threads=1", "-Zunstable-options", "--report-time", *names, patience=patience)
    return crate, names, r


def part(s):
    """`K/N` as (K - 1, N)."""
    k, n = map(int, s.split("/"))
    if not 1 <= k <= n:
        raise ValueError(s)
    return k - 1, n


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--jobs", type=int, default=os.cpu_count())
    ap.add_argument("--part", type=part, default=(0, 1))
    ap.add_argument("--since", metavar="REF")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("filter", nargs="*")
    a = ap.parse_args()

    began = time.monotonic()
    risky = {c: unsafe_modules(c) for c in CRATES}
    if not all(risky.values()):
        sys.exit("!! miri: a crate has no module with unsafe -- tools/miri.py reads its source wrong")
    changed = changed_since(a.since) if a.since else None
    if changed is not None:
        risky = {c: near(ms, changed[c]) for c, ms in risky.items()}
        print(f">> since {a.since}: {sum(map(len, risky.values()))} modules with unsafe lie near what changed", flush=True)
        if not any(risky.values()):
            return
    mirror(None if a.all else risky)
    built = subprocess.run(["cargo", f"+{TOOLCHAIN}", "miri", "test", "--manifest-path", "rust/Cargo.toml", "--target-dir",
                            TARGET, "--locked", *(x for c in CRATES for x in ("-p", c)), "--lib", "--no-run"], cwd=MIRROR)
    if built.returncode:
        sys.exit("!! miri: the build failed")
    with concurrent.futures.ThreadPoolExecutor(a.jobs) as pool:
        listed = dict(zip(CRATES, pool.map(tests_of, CRATES)))
        batches = []
        for crate, names in listed.items():
            mods = tested(risky[crate], names)
            take = [n for n in names if a.all or tuple(owner(n.split("::")[:-1])) in mods]
            print(f">> {crate}: {len(take)} tests to run", flush=True)
            if not take and changed is None:
                sys.exit(f"!! miri: no test of {crate} is in a module with unsafe -- tools/miri.py reads its source wrong")
            take = [n for n in take if not a.filter or any(f in n for f in a.filter)]
            # dealt out like cards, so that one module's slow tests land in different batches
            n = -(-len(take) // BATCH)
            batches += [(crate, take[i::n]) for i in range(n)]
        if not batches and changed is None:
            sys.exit("!! miri: no test matches")
        k, n = a.part
        batches = batches[k::n]
        if not batches and changed is not None:
            print(">> nothing for this part to run")
            return
        if not batches:
            sys.exit(f"!! miri: part {k + 1} of {n} has no batch: there are fewer than that")
        if a.list:
            print("\n".join(f"{c} {n}" for c, names in batches for n in sorted(names)))
            return
        print(f">> built and listed in {time.monotonic() - began:.0f}s; {len(batches)} batches, {a.jobs} at a time", flush=True)

        failed, cost = [], []
        for crate, names, r in pool.map(lambda b: run(b, float("inf") if a.all else STUCK_SECS), batches):
            starts, timed = list(TEST.finditer(r.stdout)), len(cost)
            for m, after in zip(starts, starts[1:] + [None]):
                took = VERDICT.search(r.stdout, m.end() - 4, after.start() if after else len(r.stdout))
                if took:
                    cost.append((float(took[1]), crate, m[1]))
            if r.returncode == -signal.SIGKILL and (stuck := open_test(r.stdout)):
                failed.append(f"{crate} {stuck} was stopped after {STUCK_SECS:.0f}s, over the {CAP_SECS:.0f}s cap (this file says what to do)")
            done = RESULT.search(r.stdout)
            ran = int(done[1]) + int(done[2]) if done else 0
            if r.returncode or ran != len(names) or len(cost) - timed != int(done[1]):
                print(r.stdout, flush=True)
                failed.append(f"{crate}: a batch of {len(names)} failed (exit {r.returncode}, {ran} ran, {len(cost) - timed} timed), output above")
    cost.sort(reverse=True)
    print(f">> {len(cost)} tests run, {sum(c[0] for c in cost):.0f}s on Miri's clock, {time.monotonic() - began:.0f}s in all. The costliest:")
    for secs, crate, name in cost[:10]:
        print(f">>   {secs:5.1f}s  {crate} {name}")
    failed += [f"{crate} {name} costs {secs:.1f}s on Miri's clock, over the {CAP_SECS:.0f}s cap (tools/miri.py says what to do)"
               for secs, crate, name in cost if secs > CAP_SECS and not a.all]
    for f in failed:
        print(f"!! miri: {f}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
