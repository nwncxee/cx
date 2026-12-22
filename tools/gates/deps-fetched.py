#!/usr/bin/env python3
"""Gate: every build/deps/ path a build script reads, itself or through a script it runs, is one it fetches.

What a fetch unpacks comes from tools/deps.json, by tools/deps.py's rules: a tarball keeps its top folder, a zip's
members land flat in the destination, and each fetch leaves a `.<name>.sha256` stamp.
"""
import json
import re
import sys
from pathlib import Path

ROOTS = ("build.sh", "build-win.sh", "build-win-native.sh")
FETCH = re.compile(r"tools/deps\.py\s+([\w-]+)\s+(build/deps[\w./-]*)")
READ = re.compile(r"build/deps/[\w./+-]+")
SCRIPT = re.compile(r"(?:tools|packaging)/[\w./-]+\.sh")


def code(text):
    """The script without its comments."""
    return re.sub(r"(?m)(^|\s)#.*$", "", text)


def unpacked(name, dest, deps):
    """The paths a fetch of `name` into `dest` leaves behind."""
    dep, dest = deps[name], dest.rstrip("/")
    members = dep.get("members")
    if not dep["file"].endswith(".tar.gz"):
        tops = {m.rsplit("/", 1)[-1] for m in members}
    elif members:
        tops = {m.split("/", 1)[0] for m in members}
    else:
        tops = {dep["file"].removesuffix(".tar.gz")}
    return {f"{dest}/{t}" for t in tops} | {f"{dest}/.{name}.sha256"}


def check(root, read, deps):
    """The faults of one build script; `read(path)` gives a script's text, or None when there is none."""
    seen, todo, have, reads, errs = set(), [root], set(), [], []
    while todo:
        path = todo.pop()
        if path in seen or path.startswith("tools/gates/"):
            continue
        seen.add(path)
        text = read(path)
        if text is None:
            continue
        text = code(text)
        for name, dest in FETCH.findall(text):
            if name in deps:
                have |= unpacked(name, dest, deps)
            else:
                errs.append(f"{path} fetches {name}, which tools/deps.json does not pin")
        reads += [(path, r.rstrip("/.")) for r in READ.findall(FETCH.sub("", text))]
        todo += SCRIPT.findall(text)
    for path, want in dict.fromkeys(reads):
        if not any(want == h or want.startswith(h + "/") for h in have):
            via = "" if path == root else f" through {path}"
            errs.append(f"{root} reads {want}{via} and never fetches it | fix: add its tools/deps.py line to {root}")
    return errs


def self_test():
    deps = {
        "src": {"file": "lib-1.0.tar.gz"},
        "sdk": {"file": "sdk.tar.gz", "members": ["SDK-2/include/", "SDK-2/LICENSE"]},
        "win": {"file": "lib-bin.zip", "members": ["lib-bin/Win64/lib.dll"]},
    }
    lic = 'cat "$here/build/deps/lib-1.0/COPYING"\n'
    src = "python tools/deps.py src build/deps\n"
    cases = [  # (the root script, the script it runs, how many faults)
        ("packaging/l.sh out\n", lic, 1),
        (src + "packaging/l.sh out\n", lic, 0),
        ("# " + src + "packaging/l.sh out\n", lic, 1),
        ("packaging/l.sh out\n", '"$PY" tools/deps.py src build/deps\n' + lic, 0),
        ("python3 tools/deps.py win build/deps/win\ncp build/deps/win/lib.dll out\n", "", 0),
        ("python3 tools/deps.py win build/deps/win\ncp build/deps/win/other.dll out\n", "", 1),
        ("python3 tools/deps.py win build/deps/win\ncp build/deps/lib.dll out\n", "", 1),
        ("python3 tools/deps.py sdk build/deps\ncc -Ibuild/deps/SDK-2/include x.c\ncat build/deps/.sdk.sha256\n", "", 0),
        (src + "cat build/deps/lib-1.0.1/COPYING\n", "", 1),
        ("python3 tools/deps.py gone build/deps\n", "", 1),
        ("# reads build/deps/lib-1.0/COPYING\n", "", 0),
    ]
    for i, (root, ran, want) in enumerate(cases):
        got = check("b.sh", {"b.sh": root, "packaging/l.sh": ran}.get, deps)
        if len(got) != want:
            print(f"SELF-TEST FAIL: case {i}: expected {want} fault(s), got {got}", file=sys.stderr)
            return 1
    print("deps-fetched self-test: ok")
    return 0


def main(argv):
    if argv[1:] == ["--self-test"]:
        return self_test()
    repo = Path(__file__).resolve().parents[2]
    deps = json.loads((repo / "tools/deps.json").read_text())

    def read(path):
        f = repo / path
        return f.read_text() if f.is_file() else None

    errs = [f"{r} is gone; name the build scripts in ROOTS" for r in ROOTS if read(r) is None]
    errs += [e for r in ROOTS for e in check(r, read, deps)]
    for e in errs:
        print(f"!! deps-fetched: {e}", file=sys.stderr)
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
