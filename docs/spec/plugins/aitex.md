# aitex: AI textures

A native plugin (`plugins-src/aitex`, C# NativeAOT) that rebuilds textures as they load, through CX's `cx.texture`
service: small model textures upscaled (Real-ESRGAN on DirectML, or the classic Lanczos-2 rebuild), and normal, height
and roughness maps derived for colour textures that have none (DeepBump). Its relief terms reach the lit shader through
the `cx.shader` slot `ai`.

Before the port this was built into CX (`alloy.upscale*`, `light.ainormals`, `light.airelief`, `light.aimaterial`,
`light.relief`, `light.aibump`). Without the plugin CX upscales nothing, derives no maps, and the lit stage reads a
material's own relief depth or 0.6.

## Settings

Saved as `plugin_aitex.<key>`, all Advanced, none per server.

| key | label | kind | values · default | applies |
|---|---|---|---|---|
| `upscale` | Upscale small textures | dropdown | off / up to 256 px / up to 512 px / up to 1024 px · up to 512 px | at once (reload) |
| `upscaleai` | AI texture upscaling | toggle | on | at once (reload) |
| `upscalefactor` | AI upscale size | dropdown | 2x / 4x · 4x | at once (reload) |
| `upscalemodel` | AI upscale model | dropdown | compact / full · full | at once (reload) |
| `upscaleprotect` | AI upscale: keep smooth areas smooth | slider | 0-1 step 0.05 · 1 | at once (reload) |
| `ainormals` | AI surface relief on plain textures | toggle | on | next start |
| `airelief` | AI relief on plain textures | toggle | on | next start |
| `aimaterial` | AI material response on plain textures | toggle | on | next start |
| `relief` | Relief depth | slider | 0-2 step 0.05 · 0.6 | at once |
| `aibump` | AI surface bump strength | slider | 0-1.5 step 0.05 · 1 | at once |

`/aitexcheck` runs the plugin's pixel self-checks (no model, no GPU) and replies pass or fail.

## The cx.texture service (version 1)

`sdk/services/cx_texture.h`; C# `sdk/dotnet/Services/CxTexture.cs`. CX keeps the decode, the disk cache
(`<cache>/textures/<resref>-<key>.up|nrm|hgt|rgh`), the BC encode and mips, and the upload; a plugin sees and writes only
plain pixels (RGBA8, or PLT intensity/layer pairs).

| member | what it does |
|---|---|
| `out(ctx, which, w, h)` | CX's buffer for one result of the running work callback: `0` the upscale (the same 2..4x of the source on both sides, in its layout), or one `CX_TEX_MAP_*` (RGBA8, 1..4096 a side) |
| `provide_maps(self, maps, variant)` | the derived maps this plugin makes; draws acquire only these. One plugin. Init only |
| `reload()` | reads every upscaled texture again on the next game tick (after a settings change). Any thread |

| point | context | thread | phase |
|---|---|---|---|
| `cx.texture.offer` | `CxTexOffer` | a loader worker, once per load of a model colour texture (one cell, not data, not a screen texture or a head's PLT) | BEFORE: set `variant` nonzero to want it upscaled |
| `cx.texture.upscale` | `CxTexWork` | the registry's one background rebuild thread, on a cache miss | REPLACE: `out(ctx, 0, ...)` and fill it |
| `cx.texture.maps` | `CxTexWork` | the same thread, for a derived-map slot (source at most 1024 px a side) | REPLACE: `out(ctx, map, ...)` per map in `maps` |

`variant` names every setting the result depends on; CX folds it into the cache key, so a cached rebuild answers at load
without the plugin running. A work callback may set `variant` to what it actually made (the AI refused: the classic one).
A callback that writes nothing fails the texture with its `why`; the texture keeps its original or its flat map.

A draw that binds a plugin-derived normal map carries `leaf.z = 1` (`AlloyRenderer.DbWriteLeaf`), which
`cx_plug_ai.glsl` reads as `derived`.

## The `ai` shader slot

`managed/Alloy/Shaders/cx_plug_ai.glsl`, included at the top of `cx_ownlit_synth.glsl`. Its functions:

    float CxPlugReliefDepth(float matDepth, bool derived)    // the parallax depth; matDepth 0 = the material sets none
    float CxPlugReliefOcclusion(float o, bool derived)       // the height map's self-occlusion before clamp and square
    vec2 CxPlugNormalXY(vec2 xy, bool derived)               // the tangent-space normal's xy as sampled

The default returns the material's depth or 0.6 and leaves the rest as sampled. The plugin's text reads
`CX_PLUG_AITEX` (x the relief depth, y the bump strength) from `cx_plug_params.glsl`, whose `uCxPlug[16]` uniform the
renderer declares and uploads.

## Packaging

The plugin folder holds `plugin.json`, `cx_aitex.dll`, the licences, and, for the AI paths on Windows, the helpers that
`plugin.json` lists under `helpers`: the ONNX Runtime loader `cxai.dll` (`plugins-src/aitex/native/cxai.cpp`, built by
`native/build-cxai.sh`), ONNX Runtime with DirectML (`onnxruntime.dll`, `DirectML.dll`) and the models
(`cx_upscale.onnx`, `cx_upscale_full.onnx`, `cx_normals.onnx`). The signed index vouches for each helper, and CX copies
the library and its helpers, under their own names, into one hash-named temp folder before loading. The plugin finds that
folder from its own module (`GetModuleHandleExW` on Windows, `dladdr` on Linux) and loads `cxai.dll`, the runtime and the
models only from there, never from the plugin folder. Without them, or off Windows, the AI rows stand down once (said in
`cx.log`) and the classic upscale runs; derived-map slots stay flat.
