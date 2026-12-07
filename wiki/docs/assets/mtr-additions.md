# MTR Additions

!!! info "Good to know first"
    You should recognize a Neverwinter Nights `.mtr` material file. Reading [Alloy and Vulkan](alloy-and-vulkan.md) first helps explain how materials sit beneath shaders.

NWN uses `.mtr` material files to describe how a surface should be drawn. CX extends `.mtr` files with optional `parameter` lines for weather response, physically based (PBR) surface properties, and smooth alpha cut-outs.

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
- **Runtime NWScript toggle:** Override either flag per object at runtime with `SetMaterialShaderUniformInt(oObj, "CxSnowCover", 0)` or `SetMaterialShaderUniformInt(oObj, "CxRainWetness", 0)` (`1` re-enables; clearing/resetting restores the `.mtr` default).
- **Independent of PBR:** Opting out of weather does not convert a stock material into a physical (`Cx*`) PBR material.
- **Surface-only:** Shadows and overhead shelter still work normally. Static ground decals with either opt-out stay above ground weather so rain or snow underneath won't bury them.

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

For the full materials specification — including examples and how every parameter interacts with stock `.mtr` texture slots — see [`docs/spec/materials.md`](https://github.com/nwncxee/cx/blob/main/docs/spec/materials.md).

Next: building server interfaces? Start with [Server NUI Primitives](../server/nui-primitives.md). Writing shaders? Head to [Custom Shaders](../shaders/index.md).
