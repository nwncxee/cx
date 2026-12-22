#!/usr/bin/env bash
# reaches: managed/* tools/gates/*
# CX-316: every non-opaque uniform lives in a std140 or scalar block on an explicit binding point, and the points live in
# managed/Alloy/Core/UboSlots.cs, read here by that file name. A point past the driver's budget fails to compile
# and costs the whole program; two blocks on one point are no error at all -- the reader gets the other block.
# Refused: a std140, scalar or layout-macro UNIFORM block's binding literal at or past the budget (the qualifier
# alone does not say which budget a block answers to -- `scalar` is legal on a storage block, which ssbo-bindings.sh
# counts -- so the declaration kind is what each gate matches on), a slot constant at or past it, and a numeric index
# handed straight to BindBufferBase/BindBufferRange on UNIFORM_BUFFER, which no table or check would ever see.
# A block whose point is a macro (binding = CX_SKY_BINDING) is held through the macro's #define CX_*_BINDING <n>.
cd "$(dirname "$0")/../.." || exit 2
python3 - <<'EOF' || exit 1
import os, re, subprocess, sys
slots = open("managed/Alloy/Core/UboSlots.cs").read()
budget = int(re.search(r"const uint Budget = (\d+);", slots).group(1))
files = subprocess.run(["git", "ls-files", "--cached", "--others", "--exclude-standard", "managed"],
                       capture_output=True, text=True).stdout.split()
# An index entry deleted from the working tree (a rename not yet staged) has no text to scan.
files = [f for f in files if os.path.isfile(f)]
bad = []
for f in files:
    if not f.endswith((".cs", ".glsl")): continue
    for n, line in enumerate(open(f, encoding="utf-8", errors="replace"), 1):
        for m in re.finditer(r"(?:std140|scalar|CX_ENGBLK),\s*binding\s*=\s*(\d+)\s*\)\s*uniform", line):
            if int(m.group(1)) >= budget: bad.append(f"{f}:{n}: binding {m.group(1)}")
        m = re.match(r"\s*#\s*define\s+(CX_\w*_BINDING)\s+(\d+)\b", line)
        if m and int(m.group(2)) >= budget: bad.append(f"{f}:{n}: {m.group(1)} {m.group(2)}")
        if re.search(r"BindBuffer(Base|Range)\(Gl\.UNIFORM_BUFFER,\s*\d", line):
            bad.append(f"{f}:{n}: a literal uniform-block index -- name a UboSlots constant")
for grp in re.findall(r"internal const uint ([^;]+);", slots):
    for name, v in re.findall(r"(\w+)\s*=\s*(\d+)", grp):
        if name != "Budget" and int(v) >= budget: bad.append(f"UboSlots.{name} = {v}")
if bad:
    print("\n".join(bad), file=sys.stderr)
    print(f"!! ubo-bindings: a uniform-block binding point at or past the budget of {budget} (above); "
          "take a slot from managed/Alloy/Core/UboSlots.cs", file=sys.stderr)
    sys.exit(1)
EOF
