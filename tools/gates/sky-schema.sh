#!/usr/bin/env bash
# reaches: tools/sky/* managed/Alloy/Shaders/cx_se_block.glsl managed/Alloy/Pass/SkyEngine.cs docs/shader-overrides.md rust/cx_core/src/alloy/sky/* wiki/docs/server/sky-engine-fields.md wiki/docs/server/sky-engine-looks.md tools/gates/*
# tools/sky/schema.tsv is the one declaration of the sky block. The GLSL block (cx_se_block.glsl) and the
# Rust table (rust/cx_core/src/alloy/sky/schema_gen.rs) and the server owners' field reference
# (wiki/docs/server/sky-engine-fields.md) are generated from it. CX's looks (tools/sky/cx_skylooks.2da, which the
# client also embeds) are read by the client's rules and must load with no row or column refused; they generate
# wiki/docs/server/sky-engine-looks.md and tools/sky/cx_skylooks.outcome, the reading Rust's test holds its own parser
# to. tools/sky/looks_cases.2da is read against its hand-written tools/sky/looks_cases.outcome, as Rust's test reads
# it. A schema row or a look edited without regenerating, a look the rules refuse, a generated file edited by hand,
# or gen.py reading the cases differently fails here. python3 tools/sky/gen.py rewrites all six generated files.
# Two hand-written sizes are held to the block too: SkyEngine.cs's BlockFloats (a short buffer makes the pack refuse
# every frame and the engine draws an empty, black block) and the length docs/shader-overrides.md gives it.
# Photo mode's Sky tab draws a row per field from the generated rust/cx_core/src/alloy/sky/photo_ui_gen.rs, so every
# field it shows must have a range; tools/sky/gen_test.py proves a field added to a scratch schema becomes a row.
cd "$(dirname "$0")/../.." || exit 2
out=$(python3 tools/sky/gen.py --check 2>&1) || { echo "$out" >&2; exit 1; }
out=$(python3 tools/sky/gen_test.py 2>&1) && exit 0
echo "$out" >&2
exit 1
