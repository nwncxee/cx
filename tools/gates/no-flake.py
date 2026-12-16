#!/usr/bin/env python3
"""Gate: the repository is never a flake, and no workflow, action or script invokes nix on it as one.

Nix copies every tracked file of a flake's repository into the store for each commit and each edit.
This repository uses plain Nix files (default.nix, shell.nix, nix/pins.nix, nix/pins.lock) instead.
Uses Python stdlib only so it runs in the minimal `gates` shell without PyYAML.
"""
from pathlib import Path
import re
import shlex
import subprocess
import sys

FIX_MSG = (
    "nix then copies every tracked file into the store for each commit and each edit | fix: "
)

# Matches `nix [global flags] (develop|run|build|shell|eval) ...` up to a command separator.
NIX_CMD_RE = re.compile(
    r"""\bnix\b(?:\s+(?:--extra-experimental-features|--option)\s+(?:'[^']*'|"[^"]*"|\S+))*"""
    r"""\s+(develop|run|build|shell|eval)\b[^\n&|;]*"""
)

# Matches list-form Python invocations such as ["nix", "develop", "-c"] or ["nix", "build", f"{root}#openal"].
NIX_LIST_RE = re.compile(
    r"""\[\s*["']nix["']\s*,[^\]]*\]"""
)

# Drops arguments that nix passes through to the wrapped command so `-f` meant for the command is ignored.
OWN_ARGS_SPLIT_RE = re.compile(r"""(?:^|\s)(?:--|-c|--command)(?:\s|$)""")

# A flake reference targeting this repository (`.#x`, `"$root#x"`, `{root}#x`), not external `nixpkgs#x`.
REPO_FLAKE_REF_RE = re.compile(
    r"""(?:^|[\s"'=])(?:\.[^\s"'#]*|[^\s"'#]*\}[^\s"'#]*|\$\{?\w+\}?)?#[\w{$.]"""
)

EXTERNAL_FLAKE_PREFIX_RE = re.compile(r"""^(?:nixpkgs|github:|path:)""")


def own_args(call: str) -> str:
    m = OWN_ARGS_SPLIT_RE.search(call)
    return call[: m.start()] if m else call


def has_repo_flake_ref(args: str) -> bool:
    for tok in re.findall(r"""[^\s"']+""", args):
        if "#" not in tok:
            continue
        if EXTERNAL_FLAKE_PREFIX_RE.match(tok):
            continue
        if REPO_FLAKE_REF_RE.search(" " + tok):
            return True
    return False


def extract_file_arg(args: str) -> str | None:
    try:
        toks = shlex.split(args)
    except ValueError:
        toks = args.split()
    for i, t in enumerate(toks):
        if t in ("-f", "--file") and i + 1 < len(toks):
            return toks[i + 1]
    return None


def check_nix_call(call: str, *, require_existing_file: bool = False, base_dir: Path | None = None) -> str | None:
    m = NIX_CMD_RE.search(call)
    if not m:
        return None
    subcmd = m.group(1)
    args = own_args(m.group(0))
    if "--inputs-from" in args:
        return f"{m.group(0)!r} uses --inputs-from (reads a flake), and {FIX_MSG}use `-f <root> pkgs.<attr>`"
    if has_repo_flake_ref(args):
        return f"{m.group(0)!r} names a flake output of this repo, and {FIX_MSG}use `-f <root> <attr>` or `-f shell.nix`"
    file_arg = extract_file_arg(args)
    if subcmd == "develop" and file_arg is None:
        return f"{m.group(0)!r} reads a flake, and {FIX_MSG}name the file (`nix develop -f shell.nix` or `nix develop -f . <shell>`)"
    if require_existing_file:
        if file_arg is None:
            # Allow external flake refs like `nix shell nixpkgs#...` if ever used.
            if any(EXTERNAL_FLAKE_PREFIX_RE.match(t) and "#" in t for t in re.findall(r"""[^\s"']+""", args)):
                return None
            return f"{m.group(0)!r} names no -f/--file, and {FIX_MSG}name the file (`nix develop -f . <shell>` or `nix develop -f shell.nix`)"
        assert base_dir is not None
        if "$" not in file_arg:
            target = (base_dir / file_arg).resolve()
            if not target.exists():
                return f"{m.group(0)!r} names {file_arg}, which does not exist from {base_dir}"
    return None


def check_python_list_call(line: str) -> str | None:
    for m in NIX_LIST_RE.finditer(line):
        raw = m.group(0)
        if "--inputs-from" in raw:
            return f"{raw} uses --inputs-from (reads a flake), and {FIX_MSG}use `-f <root> pkgs.<attr>`"
        if re.search(r"""["']develop["']""", raw) and not re.search(r"""["'](?:-f|--file)["']""", raw):
            return f"{raw} reads a flake, and {FIX_MSG}pass `-f`, `shell.nix` (or `.`)"
        if re.search(r"""(?:\.|[\w}]|['"])#[\w{$]""", raw) and "nixpkgs#" not in raw:
            return f"{raw} names a flake output of this repo, and {FIX_MSG}use `-f <root> <attr>`"
    return None


def iter_workflow_runs(path: Path):
    """Yield (lineno, working_dir, command_text) for every `run:` block in a GitHub Actions YAML file."""
    lines = path.read_text(encoding="utf-8").splitlines()
    # Track indentation-scoped working-directory defaults (workflow, job, step).
    default_wd = ""
    job_wd = ""
    step_wd = ""
    in_jobs = False
    job_indent = None
    step_indent = None

    i = 0
    while i < len(lines):
        raw = lines[i]
        stripped = raw.lstrip(" ")
        indent = len(raw) - len(stripped)

        if not stripped or stripped.startswith("#"):
            i += 1
            continue

        if indent == 0 and stripped.startswith("jobs:"):
            in_jobs = True
            i += 1
            continue

        if in_jobs and job_indent is not None and indent <= job_indent and not stripped.startswith("-"):
            job_wd = ""
            step_wd = ""
            step_indent = None

        if in_jobs and indent == 2 and stripped.endswith(":") and not stripped.startswith("-"):
            job_indent = 2
            job_wd = ""
            step_wd = ""
            step_indent = None

        if stripped.startswith("- "):
            step_indent = indent
            step_wd = ""

        wd_m = re.match(r"""^(?:-\s+)?working-directory:\s*(.+)$""", stripped)
        if wd_m:
            val = wd_m.group(1).split("#", 1)[0].strip().strip("'\"")
            if not in_jobs:
                default_wd = val
            elif step_indent is not None and indent >= step_indent:
                step_wd = val
            else:
                job_wd = val
            i += 1
            continue

        run_m = re.match(r"""^(?:-\s+)?run:\s*(.*)$""", stripped)
        if run_m:
            rest = run_m.group(1).strip()
            start_line = i + 1
            wd = step_wd or job_wd or default_wd
            if rest in ("|", "|-", "|+", ">", ">-", ">+"):
                block_indent = None
                block_lines = []
                i += 1
                while i < len(lines):
                    braw = lines[i]
                    bstripped = braw.lstrip(" ")
                    bindent = len(braw) - len(bstripped)
                    if bstripped == "":
                        block_lines.append("")
                        i += 1
                        continue
                    if block_indent is None:
                        if bindent <= indent:
                            break
                        block_indent = bindent
                    elif bindent < block_indent:
                        break
                    block_lines.append(braw[block_indent:])
                    i += 1
                text = " ".join(block_lines) if rest.startswith(">") else "\n".join(block_lines)
                yield start_line, wd, text
                continue
            else:
                yield start_line, wd, rest
                i += 1
                continue
        i += 1


def check_no_flake_files(root: Path) -> list[str]:
    out = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "flake.nix", "**/flake.nix"],
        check=True,
        capture_output=True,
    ).stdout
    errs = []
    for raw in out.split(b"\0"):
        if not raw:
            continue
        rel = raw.decode("utf-8", "surrogateescape")
        if (root / rel).exists():
            errs.append(
                f"{rel}: makes this repository a flake, and {FIX_MSG}put packages/shells in default.nix and pins in nix/pins.nix"
            )
    return errs


def check_workflows(root: Path) -> list[str]:
    errs = []
    yamls = sorted((root / ".github" / "workflows").glob("*.y*ml"))
    yamls += sorted((root / ".github" / "actions").glob("*/action.y*ml"))
    for wf in yamls:
        rel = wf.relative_to(root)
        for lineno, wd, cmd in iter_workflow_runs(wf):
            joined = cmd.replace("\\\n", " ")
            for m in NIX_CMD_RE.finditer(joined):
                base = (root / wd) if wd else root
                err = check_nix_call(m.group(0), require_existing_file=True, base_dir=base)
                if err:
                    errs.append(f"{rel}:{lineno}: {err}")
    return errs


def check_scripts(root: Path) -> list[str]:
    out = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        check=True,
        capture_output=True,
    ).stdout
    errs = []
    skip = {"tools/gates/no-flake.py", "tools/gates/no-flake.sh"}
    for raw in out.split(b"\0"):
        if not raw:
            continue
        rel = raw.decode("utf-8", "surrogateescape")
        if rel in skip:
            continue
        p = root / rel
        if not p.is_file():
            continue
        is_script = rel.endswith((".sh", ".py")) or rel.startswith("bin/")
        if not is_script:
            continue
        try:
            text = p.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        # Join backslash-continued lines for shell scripts while tracking original line numbers.
        lines = text.splitlines()
        i = 0
        while i < len(lines):
            lineno = i + 1
            line = lines[i]
            while line.rstrip().endswith("\\") and i + 1 < len(lines):
                i += 1
                line = line.rstrip()[:-1] + " " + lines[i].lstrip()
            i += 1
            stripped = line.lstrip()
            if not stripped or stripped.startswith("#"):
                continue
            for m in NIX_CMD_RE.finditer(line):
                err = check_nix_call(m.group(0))
                if err:
                    errs.append(f"{rel}:{lineno}: {err}")
            err = check_python_list_call(line)
            if err:
                errs.append(f"{rel}:{lineno}: {err}")
    return errs


def self_test() -> int:
    root = Path(__file__).resolve().parents[2]
    bad_calls = [
        "nix develop -c ./build.sh",
        "nix develop .#ci --command bash -c 'true'",
        "nix develop .#win -c ./build-win.sh",
        "nix --extra-experimental-features 'nix-command flakes' develop --command ./build.sh",
        "nix build .#openal --no-link",
        'nix build --no-link --print-out-paths "$root#osslsigncode"',
        'nix build --no-link --print-out-paths --inputs-from "$REPO" nixpkgs#vulkan-validation-layers',
        "nix eval --raw .#openal.outPath",
        "nix shell .#openal -c true",
    ]
    good_calls = [
        "nix develop -f shell.nix --command ./build.sh",
        "nix --extra-experimental-features nix-command develop -f shell.nix --command ./build.sh",
        "nix develop -f . ci --command bash -c 'true'",
        "nix develop -f . gates --command bash tools/gates/workflows.sh",
        "nix develop -f . win -c ./build-win.sh",
        "nix build -f . openal --no-link",
        'nix build --no-link --print-out-paths -f "$root" osslsigncode',
        'nix build --no-link --print-out-paths -f "$REPO" pkgs.vulkan-validation-layers',
        "nix shell nixpkgs#mermaid-cli -c mmdc",
        "nix eval -f . --raw openal.outPath",
    ]
    for c in bad_calls:
        if check_nix_call(c, require_existing_file=True, base_dir=root) is None:
            print(f"SELF-TEST FAIL: expected bad: {c}", file=sys.stderr)
            return 1
    for c in good_calls:
        err = check_nix_call(c, require_existing_file=True, base_dir=root)
        if err is not None:
            print(f"SELF-TEST FAIL: expected good: {c} -> {err}", file=sys.stderr)
            return 1
    if check_nix_call("nix develop -f nonexistent.nix -c true", require_existing_file=True, base_dir=root) is None:
        print("SELF-TEST FAIL: expected missing -f file to fail", file=sys.stderr)
        return 1
    if check_python_list_call('["nix", "develop", "-c", "make"]') is None:
        print("SELF-TEST FAIL: expected list-form nix develop to fail", file=sys.stderr)
        return 1
    if check_python_list_call('["nix", "shell", "nixpkgs#mermaid-cli", "-c", "mmdc"]') is not None:
        print("SELF-TEST FAIL: expected list-form nixpkgs#mermaid-cli to pass", file=sys.stderr)
        return 1
    print("no-flake self-test: ok")
    return 0


def main(argv: list[str]) -> int:
    if argv[1:] == ["--self-test"]:
        return self_test()
    root = Path(__file__).resolve().parents[2]
    errs = check_no_flake_files(root) + check_workflows(root) + check_scripts(root)
    if errs:
        for e in errs:
            print(f"!! no-flake: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
