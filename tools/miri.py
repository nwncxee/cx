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

  tools/miri.py [--jobs N] [--part K/N] [--list] [--all] [FILTER...]
  --part   the Kth of N shares of the batches, for as many machines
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
TARGET = os.environ.get("CARGO_TARGET_DIR", str(ROOT / "build/rust-target"))
TEST = re.compile(r"^test (\S+)(?: - should panic)? \.\.\. ", re.M)  # Miri's warnings may stand between this and the verdict
VERDICT = re.compile(r"(?:^|\.\.\. )ok <([\d.]+)s>$", re.M)
RESULT = re.compile(r"^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored;", re.M)


def owner(path):
    """The module a file or a test belongs to: its path without a trailing `tests` module."""
    return path[:-1] if path and re.fullmatch(r"(\w+_)?tests", path[-1]) else path


def unsafe_modules(crate):
    src = ROOT / "rust" / crate / "src"
    found = set()
    for f in src.rglob("*.rs"):
        code = (line.split("//")[0] for line in f.read_text(encoding="utf-8").splitlines())
        if any(re.search(r"\bunsafe\b", line) for line in code):
            parts = list(f.relative_to(src).with_suffix("").parts)
            if parts[-1] in ("mod", "lib"):
                parts.pop()
            found.add(tuple(owner(parts)))
    return found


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
        p = subprocess.Popen(cmd, cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, start_new_session=True)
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
    if r.returncode or not names:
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
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("filter", nargs="*")
    a = ap.parse_args()

    began = time.monotonic()
    built = subprocess.run(["cargo", f"+{TOOLCHAIN}", "miri", "test", "--manifest-path", "rust/Cargo.toml", "--target-dir",
                            TARGET, "--locked", *(x for c in CRATES for x in ("-p", c)), "--lib", "--no-run"], cwd=ROOT)
    if built.returncode:
        sys.exit("!! miri: the build failed")
    with concurrent.futures.ThreadPoolExecutor(a.jobs) as pool:
        listed = dict(zip(CRATES, pool.map(tests_of, CRATES)))
        batches = []
        for crate, names in listed.items():
            mods = tested(unsafe_modules(crate), names)
            take = [n for n in names if a.all or tuple(owner(n.split("::")[:-1])) in mods]
            print(f">> {crate}: {len(take)} of {len(names)} tests are in modules with unsafe", flush=True)
            if not take:
                sys.exit(f"!! miri: no test of {crate} is in a module with unsafe -- tools/miri.py reads its source wrong")
            take = [n for n in take if not a.filter or any(f in n for f in a.filter)]
            # dealt out like cards, so that one module's slow tests land in different batches
            n = -(-len(take) // BATCH)
            batches += [(crate, take[i::n]) for i in range(n)]
        if not batches:
            sys.exit("!! miri: no test matches")
        k, n = a.part
        batches = batches[k::n]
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
