# Replacing Alloy's Shaders

!!! info "Good to know first"
    Intended for experienced graphics modders. If you only want to customize specific materials or add a custom effect, prefer [MTR Additions](../assets/mtr-additions.md) or [Native Shaders & Shims](native-shaders.md) — they are far less likely to break across CX updates.

Every stage of Alloy's built-in Vulkan pipeline — lit shading, water, grass, shadows, bloom, tone mapping, and the libraries they include — ships inside CX under a `cx_*` resource name (`<= 16` characters). Shipping a `.shd` file with the same name replaces that stage or library.

## How to override a built-in stage

1. Enable chat commands (`general.commands`) and type `/alloy shaderdump` in chat.
   CX writes every overridable stage and library, exactly as your running build compiles them, into `cx_shader_dump/` beside `cx.cfg`.
2. Copy and edit the stage or library file you want to change.
3. Ship it in your `.hak` or over NWSync under the same filename (or test locally in `development/` with [Live Hot-Reload](../assets/live-hot-reload.md), or in `override/` with a restart).
4. Verify in `cx.log`: look for `shader override: <name>.shd from resman`.

## Keeping overrides working across CX updates

- **Don't touch `$CAP$` tokens:** Alloy fills those placeholders in at compile time so your shader stays valid if internal buffer capacities change.
- **Keep `//@cx-lib` and `//@cx-end` markers** around included libraries so any library-level override still splices cleanly into your stage.
- **Re-dump after every CX release:** Run `/alloy shaderdump` after updating CX and diff the fresh dump against your override to catch layout or uniform changes immediately.
- **Keep the `#ifndef CX_NO_…` blocks:** Alloy also compiles the lit stage without its rain, snow and spill code, for frames that have none of it. Your shader needs no change for that, since the values such code reads are 0 on those frames, but the blocks are what makes it faster. Never change the look under these defines: Alloy switches between the versions during play.
- **Automatic safety fallback:** If an override fails to compile to SPIR-V or breaks one of Alloy's renderer contracts (per-draw data layout, alpha cutouts, skinning, or color space), Alloy discards it, falls back to the built-in stage, and logs the exact contract failure in `cx.log`.

## Outlines in `cx_toon_fs`

`cx_toon_fs` draws the game's Toon option, and finds its outlines in the depth it reads from `uDepth`. Under FSR that depth is at your screen's resolution and averaged over the last frames, so outlines hold still. Step from pixel to pixel with `textureSize(uDepth, 0)`, as the built-in stage does, not with the render size.

For the full list of overridable stages and every contract rule a replacement must keep, see [`docs/shader-overrides.md`](https://github.com/nwncxee/cx/blob/main/docs/shader-overrides.md).
