#!/usr/bin/env python3
"""Enforce standardized CX UI theming and context menus across managed/Services/.

Rules:
1. Services must host right-click context menus through CX.Ui.ContextMenu so every
   context menu automatically inherits radial.* settings (scale, cascade/drill mode,
   dwell, opacity, animation, font/outline) and Theme/NativeChrome look. Direct
   `new CascadeMenu` construction is limited to the explicit allowlist below.
2. Any allowlisted service calling CascadeMenu.OpenAt (other than RadialService and
   server-styled ItemMenuService) must configure it through ConfigureCascade.
3. Passing a bare `null` literal as a Skin? argument to UiChrome.* or DrawThemed(...)
   is forbidden; deliberate flat-only surfaces must pass `UiChrome.FlatOnly` explicitly.
"""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
SERVICES = ROOT / "managed" / "Services"

# Only these non-test service files may construct raw CascadeMenu instances.
CASCADE_ALLOWLIST = {
    "managed/Services/Radial/RadialService.cs",       # the radial menu engine itself
    "managed/Services/NuiItems/ItemMenuService.cs",   # server-styled NUI replacement menu
    "managed/Services/Spellbook/SpellbookService.cs", # spell-drag context menu (uses ConfigureCascade)
}

CASCADE_OPEN_EXEMPT = {
    "managed/Services/Radial/RadialService.cs",
    "managed/Services/NuiItems/ItemMenuService.cs",
}

RE_TEST_FILE = re.compile(r"(SelfCheck|ApprovedExamples|Regressions)\.cs$")
RE_NEW_CASCADE = re.compile(r"\bnew\s+(?:CX\.Ui\.)?CascadeMenu\b|\bCascadeMenu\s+\w+\s*=\s*new\s*\(")
RE_BARE_NULL_CHROME = re.compile(
    r"\b(?:UiChrome\.(?:Frame|Header|Footer|Panel|Edit|Button|Tab|Close|Scrollbar|Tooltip)\s*\([^;\n]*?,\s*null\b"
    r"|\.DrawThemed\s*\([^;\n]*?,\s*null\b)"
)


def strip_comments(line: str) -> str:
    idx = line.find("//")
    return line if idx < 0 else line[:idx]


def main() -> int:
    findings: list[str] = []

    # Anti-rot: every allowlisted file must still exist and still construct CascadeMenu.
    for rel in sorted(CASCADE_ALLOWLIST):
        p = ROOT / rel
        if not p.is_file():
            findings.append(f"stale CASCADE_ALLOWLIST entry (file missing): {rel}")
        else:
            txt = p.read_text(encoding="utf-8")
            if not RE_NEW_CASCADE.search(txt):
                findings.append(f"stale CASCADE_ALLOWLIST entry (no raw CascadeMenu): {rel}")

    for path in sorted(SERVICES.rglob("*.cs")):
        rel = path.relative_to(ROOT).as_posix()
        if RE_TEST_FILE.search(path.name):
            continue

        text = path.read_text(encoding="utf-8")
        lines = text.splitlines()

        has_raw_cascade = False
        for lineno, raw in enumerate(lines, 1):
            code = strip_comments(raw)
            if RE_NEW_CASCADE.search(code):
                has_raw_cascade = True
                if rel not in CASCADE_ALLOWLIST:
                    findings.append(
                        f"{rel}:{lineno}: direct `new CascadeMenu` bypasses radial.* settings and theme; "
                        f"use CX.Ui.ContextMenu instead"
                    )
            if RE_BARE_NULL_CHROME.search(code):
                findings.append(
                    f"{rel}:{lineno}: passing literal `null` skin skips NativeChrome; "
                    f"pass your ThemedSkin.Begin(...) or explicitly opt out with UiChrome.FlatOnly"
                )

        if has_raw_cascade and rel not in CASCADE_OPEN_EXEMPT:
            if ".OpenAt(" in text and "ConfigureCascade" not in text:
                findings.append(
                    f"{rel}: raw CascadeMenu.OpenAt without RadialService.ConfigureCascade; "
                    f"use CX.Ui.ContextMenu or call ConfigureCascade"
                )

    if findings:
        for f in findings:
            print(f"ui-theme: {f}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
