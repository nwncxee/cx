---
name: nwn-cx-forensics
description: >-
  Forensic analysis workflow and helper scripts for NWNCX:EE (CX) / Alloy
  rendering, GPU performance, NWSync texture/material inspection, cx.log triage,
  and NWN:EE client decompilation comparison. Use when diagnosing CX or Alloy
  bugs, GPU frame time regressions, batching/blending/cutout issues, texture
  alpha or mipmap anomalies, or verifying engine behavior against the NWN
  client decomp.
---

# NWN / CX / Alloy Forensics

Targeted scripts and triage workflow for diagnosing **NWNCX:EE (CX)** and **Alloy** issues using live captures, NWSync assets, logs, and the local NWN:EE client decompilation.

## Hard Rules

1. **Always open `nwsync/*.sqlite3` strictly read-only.** Use a SQLite URI with `?mode=ro` (never a plain writable path) and `PRAGMA query_only = ON`. Never modify or create journal/WAL files alongside `<NWN_USERDIR>/nwsync/`.
2. **For GPU performance issues, inspect `passtime.txt` + `frame.txt` first.** Establish which GPU pass dominates frame time (`passtime.txt`) and what draw/batch/triangle/texture mix feeds it (`frame.txt`) before reading shaders or speculating on fixes.
3. **Never guess engine behavior — verify in the decomp.** Use `decomp-fn.py` to pull exact brace-matched function bodies rather than dumping multi-thousand-line `.c` files. Never paste decompiled code or Ghidra variable names into the CX repository.

## Path Configuration

All scripts under `.agents/skills/nwn-cx-forensics/scripts/` use Python 3 standard library only (with `zstd` CLI or `zstandard` fallback for Python < 3.14) and resolve machine paths through `tools/paths.py` (`env` > `local.env` > stock default):

- **`NWN_USERDIR`**: defaults to `~/.local/share/Neverwinter Nights` (logs and `nwsync/`).
- **`NWN_DECOMP`**: set in the environment or `local.env` (see `local.env.example`), or pass `--decomp-dir` to `decomp-fn.py`.

## Helper Scripts

### 1. Frame Dump Summary — [inspect-framedump.py](./scripts/inspect-framedump.py)

Summarizes `<NWN_USERDIR>/logs/cx_frame_dump/frame.txt` (captured in-game via `/alloy framedump`):
- Batch/draw/triangle totals by `(class, blend)` with decoded wash and Aurora blend factors
- Top textures by triangle count (handles both bindless `<merged>` and unmerged groups)
- Material slot usage (`nrm`, `spec`, `rough`, `height`, `illum`, `flow`, `ao`) and slot mask flags (`env`, `ao`, `noshadow`, `pal`)
- World transform scale range (non-unit / mirrored counts) and Z range overall and per class

```bash
python3 .agents/skills/nwn-cx-forensics/scripts/inspect-framedump.py
python3 .agents/skills/nwn-cx-forensics/scripts/inspect-framedump.py /path/to/frame.txt --top 30 --class Blended
```

### 2. NWSync Texture & Material Inspector — [inspect-nwsync-tex.py](./scripts/inspect-nwsync-tex.py)

Opens `<NWN_USERDIR>/nwsync/*.sqlite3` strictly read-only (`mode=ro`), decompresses `NSYC` blobs (zstd/zlib/raw), and inspects one or more resrefs:
- Prints `.txi` (restype `2022`) and `.mtr` (restype `2072`) text if present
- Reports `.dds` (restype `2033`, BIO-DDS legacy and Microsoft/DX10 DDS) and `.tga` (restype `3`, uncompressed/RLE) container, format, dimensions, channels, and mip chain info
- Computes **mip 0..4 alpha histograms** for BIO-DDS/MS-DDS BC3 (DXT5) and 32-bit TGA (box-filtered mip chain for TGA)

```bash
python3 .agents/skills/nwn-cx-forensics/scripts/inspect-nwsync-tex.py tcm02_winglass02 tcm02_windows01
python3 .agents/skills/nwn-cx-forensics/scripts/inspect-nwsync-tex.py --mips 5 --all-manifests <resref>
```

### 3. CX Log & Pass-Time Extractor — [inspect-cxlog.py](./scripts/inspect-cxlog.py)

Extracts high-signal diagnostics from `<NWN_USERDIR>/logs/cx.log` (or a specified log file) while stripping `DbGui:` and `TileBuild:` spam:
- Summarizes `passtime.txt` (GPU ms per pass, sorted hotspots + top-level frame/async/gui totals)
- Extracts `[vkgpu]`, `[bench]`, `NwSyncReader` lines, and `texcov` verdict counts + recent entries
- Parses the sprawling `[alloy]` periodic lines into concise, readable counter blocks

```bash
python3 .agents/skills/nwn-cx-forensics/scripts/inspect-cxlog.py
python3 .agents/skills/nwn-cx-forensics/scripts/inspect-cxlog.py <NWN_USERDIR>/logs/cx.1.log --all-alloy
```

### 4. NWN Client Decomp Function Extractor — [decomp-fn.py](./scripts/decomp-fn.py)

Searches the NWN client decomp (`symbols.tsv` + `src/*.c`, or fallback C scan) for a function/symbol and prints only the brace-matched function body.

Decomp root resolution order: `--decomp-dir` > `$NWN_DECOMP` > `tools/paths.py` (`local.env` > stock default). Auto-descends into the latest build subdirectory (e.g., `8193.37-17`) when `symbols.tsv` is nested.

```bash
python3 .agents/skills/nwn-cx-forensics/scripts/decomp-fn.py 'CResDDS::GetChannelCount'
python3 .agents/skills/nwn-cx-forensics/scripts/decomp-fn.py --list 'Scene::Render'
python3 .agents/skills/nwn-cx-forensics/scripts/decomp-fn.py --callers --callees 'NWCompressedBuffer::CompressedBufferHandler::DecompressFromBuffer'
```

## Triage Workflows

### GPU Performance Regression
1. Run `inspect-cxlog.py` to check `passtime.txt` (dominant pass median/p90/max ms) and `[vkgpu]` / `[bench]` / `[alloy]` counters.
2. Run `inspect-framedump.py` on `cx_frame_dump/frame.txt` to inspect batch fragmentation, class/blend distribution, top tri-count textures, and unexpected `nocull` / `Blended` / `Cutout` draws.
3. If cutout/blended overdraw or alpha-tested foliage looks wrong, run `inspect-nwsync-tex.py <resref>` on the top textures to inspect `.txi`/`.mtr` and mip 0..4 alpha coverage.

### Rendering / Visual Parity Bug
1. Check `inspect-framedump.py --tex <substr>` to verify draw class, blend, mask, slots, and transforms.
2. Inspect the source asset with `inspect-nwsync-tex.py <resref>` (`.mtr`, `.txi`, format, alpha histogram).
3. Verify vanilla client behavior with `decomp-fn.py` (and check Windows parity in `nwmain.exe` / build files when touching hooks or offsets).

## CX Build & Verification Quick Reference

Run from the CX repository root:

| Command | Purpose |
| :--- | :--- |
| `./check-shaders.py` | Offline GLSL -> SPIR-V compile (`glslangValidator`), `spirv-val`, and `ShaderSource.Get` audit |
| `tools/gates/run.sh` | Run repo safety gates in parallel (`--for <path>` to filter, `--list` to inspect) |
| `cargo test --manifest-path rust/Cargo.toml --offline` | Rust unit tests (`rust/cx_core`, `rust/cx_ffi`, `rust/cx_host`) |
| `tools/verify-verus.sh` | Verus deductive proofs over `rust/cx_core` |
| `tools/selfcheck/run.sh` | Fast IL/JIT self-check suite (adds to `./run-demo.sh`, never replaces AOT verification) |
| `./build.sh` | Full Rust + NativeAOT + native build (auto-enters `nix develop` when Nix is available) |
| `./run-demo.sh` | Boots staged NativeAOT extender in stub host + rot-gate check (`CX_NO_BUILD=1` skips rebuild) |
