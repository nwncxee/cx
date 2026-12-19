# MTR Additions

!!! info "Good to know first"
    You should recognize a Neverwinter Nights `.mtr` material file. Reading [Alloy and Vulkan](alloy-and-vulkan.md) first helps explain how materials sit beneath shaders.

NWN uses `.mtr` material files to describe how a surface should be drawn. CX extends `.mtr` files with optional `parameter` lines for weather response, surface footprints, fluid water flow, physically based (PBR) surface properties, and smooth alpha cut-outs.

**One file works everywhere:** You can put stock NWN fields and CX parameters in the same `.mtr`. The vanilla client silently ignores unknown `parameter` lines, while Alloy reads them. Parameter names are case-insensitive.

!!! tip "Start with `.mtr` before touching shaders"
    If you only want a surface to look more metallic, rougher, shinier, or stay dry in the rain, a single `.mtr` line can do it — no custom shader needed.

## Weather opt-outs

By default under Alloy, outdoor rain wets surfaces and forms puddles, and snow settles on exposed upward-facing geometry. Add either or both lines to opt a material out:

```text
parameter int CxSnowCover 0
parameter int CxRainWetness 0
```

| Line | Default | What it does |
| --- | --- | --- |
| `parameter int CxSnowCover 0` | `1` (allowed) | Prevents weather snow from accumulating on surfaces using this material. |
| `parameter int CxRainWetness 0` | `1` (allowed) | Prevents rain darkening, standing puddles, and puddle ripples on this material. |

Good to know:

- `parameter float` (`0` / `1`) is also accepted. If a line appears more than once, the last one wins.
- **Runtime NWScript toggle:** Override either flag per object at runtime with `SetMaterialShaderUniformInt(oObj, "<material>", "CxSnowCover", 0)` or `SetMaterialShaderUniformInt(oObj, "<material>", "CxRainWetness", 0)` (`1` re-enables; clearing/resetting restores the `.mtr` default). NWN:EE strips underscores and silently drops calls whose material string is empty — always pass a non-empty material string (e.g. `"cx"` or the material's resref).
- **Independent of PBR:** Opting out of weather does not convert a stock material into a physical (`Cx*`) PBR material.
- **Surface-only:** Shadows and overhead shelter still work normally. Static ground decals with either opt-out stay above ground weather so rain or snow underneath won't bury them.

## Surface footprints

By default under Alloy (with `weather.tracks` enabled), creatures leave footprints in lying weather snow and on soft walkmesh terrain surfaces — terrain snow, sand, dirt (which deepens and darkens when rain-wet), and mud — both outdoors and indoors. CX reads `surfacemat.2da` dynamically (`Label`, `Name`, and `Sound`), so custom module `surfacemat.2da` layouts work without conflict.

Add `CxFootprints` to a `.mtr` to suppress footprints on a surface or force them onto a custom tile, placeable, or ground decal regardless of walkmesh material:

```text
parameter int CxFootprints 0   // never stamp or draw footprints
parameter int CxFootprints 1   // force footprints on (auto/sand-like style)
parameter int CxFootprints 2   // force snow-style footprints
parameter int CxFootprints 3   // force sand-style footprints
parameter int CxFootprints 4   // force dirt-style footprints (wet-responsive)
parameter int CxFootprints 5   // force mud-style footprints
```

| Line | Default | What it does |
| --- | --- | --- |
| `parameter int CxFootprints 0` | omitted (auto) | Disables footprints on surfaces using this material, even under lying snow or soft walkmeshes. |
| `parameter int CxFootprints 1` | omitted (auto) | Forces footprints on (matches snow/dirt/mud if present, otherwise sand-like). |
| `parameter int CxFootprints 2` | omitted (auto) | Forces snow-style footprints (cool-tinted packed snow indent). |
| `parameter int CxFootprints 3` | omitted (auto) | Forces sand-style footprints (sculpted warm-shadowed sand indent). |
| `parameter int CxFootprints 4` | omitted (auto) | Forces dirt-style footprints (subtler when dry, deeper and damper when rain-wet). |
| `parameter int CxFootprints 5` | omitted (auto) | Forces mud-style footprints (deep, dark, low-roughness wet impression). |

Good to know:

- `parameter float` is also accepted, parameter names are case-insensitive, and if `CxFootprints` appears more than once the last line wins.
- **Runtime NWScript toggle:** Override per object at runtime with `SetMaterialShaderUniformInt(oObj, "<material>", "CxFootprints", n)` (pass `""` to reset back to the `.mtr` default). Always pass a non-empty material string (NWN:EE silently drops empty material names).
- **Independent of PBR:** Declaring `CxFootprints` does not convert a stock material into a physical (`Cx*`) PBR material, and coexists independently with `CxOrm`.
- **Decals:** Static ground decals declaring `CxFootprints` stay out of the deferred decal layer so their override applies to the decal itself instead of inheriting the terrain beneath it.

## Modern PBR & cut-out parameters

CX reads glTF-style physically based parameters alongside stock `.mtr` fields:

- **Metallic (`CxMetallic`)** controls how much a surface behaves like bare metal under light.
- **Roughness (`CxRoughness`)** controls how crisp or broad reflections appear (using perceptual glTF/Substance roughness, where `0.5` corresponds roughly to stock `0.25`).
- **ORM packing (`CxOrm`)** lets a single texture (`texture11`) carry Ambient **O**cclusion (red), **R**oughness (green), and **M**etalness (blue).
- **Clearcoat** adds a glossy secondary layer (varnish, lacquer, wet stone); **Sheen** adds a soft grazing-angle rim (cloth, velvet).
- **Emissive strength** scales your self-illumination map (`texture5`) into HDR so glowing runes or lava can bloom naturally.

| Line | Range | Default | What it does |
| --- | --- | --- | --- |
| `parameter float CxMetallic 1.0` | `0`–`1` | `0` | Physical metalness. Marks the material as physical PBR. |
| `parameter float CxRoughness 0.4` | `0`–`1` | stock roughness | Perceptual glTF/Substance roughness (`0.5` ≈ stock `0.25`). Marks the material as physical PBR. |
| `parameter int CxOrm 1` | `0` / `1` | `0` | Reads `texture11` as glTF-packed **R** occlusion, **G** roughness, **B** metalness. Marks the material as physical PBR. |
| `parameter float CxClearcoat 1.0` | `0`–`1` | `0` | Glossy clear coat layer (varnish, lacquer, wet stone). |
| `parameter float CxClearcoatRoughness 0.15` | `0`–`1` | `0.15` | Perceptual roughness of the clear coat layer. |
| `parameter float CxSheenColor 0.6 0.5 0.7` | `0`–`1` each | black (off) | Grazing-angle cloth rim colour (linear RGB). |
| `parameter float CxSheenRoughness 0.5` | `0`–`1` | `0.5` | Spread of the sheen rim. |
| `parameter float CxEmissiveStrength 8` | `0`–`100` | `1` | HDR multiplier on the self-illumination map (`texture5`). |
| `parameter int NWN_ALPHA_MODE 2` | `2` | — | Draws cut-out textures with alpha-to-coverage instead of a hard `0.2` alpha cutoff (ideal for hair cards, fur, foliage, and chains). |

## Fluid & river flow

When Alloy's [Fluid Simulation](fluid-simulation.md) (`water.fluid`) is enabled, water materials can opt into flowing rivers, rapids, calm pools, or forced ocean swells using `cx_fluid_*` parameters and an optional `texture12` RG flowmap:

```text
parameter float cx_fluid_flow 0.65 -0.75 1.15
parameter int cx_fluid_flow_space 0
parameter int cx_fluid_mode 0
parameter float cx_fluid_turbulence 0.55
parameter float cx_fluid_foam 0.75
```

See [Fluid Simulation — Per-body water overrides (`cx_water.2da`)](fluid-simulation.md#per-body-water-overrides-cx_water2da-preferred) to tune individual rivers, ponds, and pools separately when they share a `.mtr`, and [Opt-in river and flow materials](fluid-simulation.md#opt-in-river-and-flow-materials-mtr-fallback) for the `.mtr` fallback parameter reference, flow spaces (`channel`, `local`, `world`, `uv`), and `texture12` flowmap layout.

!!! note "Looking for wave buoyancy?"
    Wave buoyancy is never configured in `.mtr` files — so objects sharing a texture can float or stay pinned independently. Use per-instance `SetMaterialShaderUniformInt/Vec4(oObj, "cx", "CxBuoyancy", ...)` (dynamic objects), `placeables.2da` `CxBuoyancy` (`ModelName` + `LowGore`, static & dynamic), or `cx_water.2da` `Buoyancy` (per water body). See [Fluid Simulation — Wave buoyancy and floating placeables](fluid-simulation.md#wave-buoyancy-and-floating-placeables-cxbuoyancy-placeables2da-cx_water2da).

For the full materials specification — including examples and how every parameter interacts with stock `.mtr` texture slots — see [`docs/spec/materials.md`](https://github.com/nwncxee/cx/blob/main/docs/spec/materials.md).

For map values, texture compression, model compilation and the faults that recur, see the [PBR & Asset Standard](pbr-asset-standard.md).

Next: building server interfaces? Start with [Server NUI Primitives](../server/nui-primitives.md). Writing shaders? Head to [Custom Shaders](../shaders/index.md).
