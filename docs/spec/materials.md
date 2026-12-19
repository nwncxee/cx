# Materials for Alloy: the `.mtr` reference

One `.mtr` works for every player. The stock parameters are what vanilla draws. Alloy draws those
too and also reads a set of extra `Cx` parameters that vanilla ignores. You can leave an existing
material alone and it will look better under Alloy anyway, or you can add the `Cx` lines when you
want metal that looks like metal, lacquer, velvet or glowing runes. Design rationale:
[ADR 0026](../adr/0026-modern-material-model.md).

## What Alloy does with a stock material

Nothing you need to change. A spec map (`texture2`) plus a roughness map (`texture3`) is the
workflow to use, and it works the same in vanilla and Alloy. `Specularity`, `Roughness`,
`Metallicness`, `CustomSpecularColor` and the stock texture slots mean exactly what they mean in
vanilla: a roughness of 0.3 gives the same highlight shape in both. Alloy adds light the engine
drops. Rough highlights keep their energy, reflections brighten at grazing angles and fade inside
crevices, shading takes its direction from the surroundings, and highlights no longer sparkle at a
distance.

Every surface reflects the scene, whether or not the material names an environment map. Two inputs set how
strongly: the spec value (`Specularity`, or the spec map's red channel) and the specular colour
(`CustomSpecularColor`, or the colour the engine makes when you declare none). The reflection is their
product. To make a surface more reflective, raise its spec value. Keep matte surfaces near s = 0 and they
stay matte. To keep a shiny surface from turning into a mirror, control the blur with a roughness map.

Metalness tints the reflection. It does not strengthen it. The engine reads a spec-map pixel as partly metal on
the curve `metal = 25s² / (1 + 24s²)`: s = 0.05 is about 6 % metal, s = 0.1 a fifth, s = 0.2 half and
s = 0.5 nine tenths. The more metal a pixel is, the more its reflection takes the surface's own colour
instead of white, so gold reflects gold and steel reflects grey.

The maps follow the shader the engine picks. A model compiled without tangents draws with `fslit`, which
never reads `texture2` to `texture5`, so a spec, roughness, height or self-illumination map on it shows
nothing in vanilla, and Alloy drops it the same way. Give the model tangents (`renderhint
NormalAndSpecMapped` in the model or in the material), or name a shader pair that reads those maps, and they
draw in both. A normal map (`texture1`) named in the `.mtr` is the exception: Alloy draws it on any model.

`DisplacementOffset` and `DisplacementMultiplier` tune a height map's relief on a material that names both
`customShaderVS` and `customShaderFS`, as they do in vanilla. On any other material they do nothing. The
offset shifts where the relief starts, and the multiplier scales its depth and how finely it is traced. A
multiplier of 0 counts as 1.

A model with no `.mtr`, or one that sets no `Specularity` and binds no spec or roughness map, keeps
vanilla's generated look head-on but gets no brighter at low angles. To give it a grazing sheen, give it a
material.

## The optional Alloy view

The `Cx` parameters below are for people who work in Substance, Blender or another glTF exporter and
want to drop that output in as it is. Nobody has to use them.

These are ordinary `parameter` lines. Vanilla parses them, prints one "failed to link material custom
parameter" line per name when the material loads, and never uses them. Names are case-insensitive.

| line | range | default | what it does |
|---|---|---|---|
| `parameter float CxMetallic 1.0` | 0–1 | 0 | Physical metalness. At 1 there is no diffuse: the colour comes from reflection, tinted by the diffuse texture. |
| `parameter float CxRoughness 0.4` | 0–1 | the stock roughness | Roughness in **glTF/Substance units** (perceptual). `CxRoughness 0.5` equals stock `Roughness 0.25`. |
| `parameter int CxOrm 1` | 0/1 | 0 | `texture11` is a glTF-packed map: **R** occlusion, **G** roughness, **B** metalness. |
| `parameter float CxClearcoat 1.0` | 0–1 | 0 | A clear, glossy layer over the surface: varnish, lacquer, polished stone, wet paint. |
| `parameter float CxClearcoatRoughness 0.15` | 0–1 | 0.15 | The coat's roughness (perceptual). |
| `parameter float CxSheenColor 0.6 0.5 0.7` | 0–1 each | black = off | A soft rim at grazing angles, the look of velvet, silk and wool. Linear colour. |
| `parameter float CxSheenRoughness 0.5` | 0–1 | 0.5 | How wide the sheen rim spreads. |
| `parameter float CxEmissiveStrength 8` | 0–100 | 1 | Multiplies the self-illumination map (`texture5`) so it blooms. |

A material that declares `CxMetallic`, `CxRoughness` or a `CxOrm` map is **physical**. In Alloy its
Cx values win over the stock ones, and it reflects the scene whether or not it has an environment
map. The stock values stay as the vanilla fallback, so set both.

Any roughness below about 0.14 draws as 0.14. A perfect mirror would overflow the HDR target in
direct sunlight.

How the values combine follows glTF: a factor multiplies its channel of the ORM map, a factor with no
map is used as is, a map with no factor is used as is. Two deliberate differences from glTF: no metal
anywhere means a dielectric (glTF would default to full metal), and no roughness anywhere keeps the
stock roughness.

## Example: a steel blade with a leather grip, from a Substance/Blender glTF export

```
customshaderVS vslit_nm
customshaderFS fslit_nm
parameter float Specularity 0.6
parameter float Roughness 0.2
parameter float Metallicness 0.8
parameter int   CxOrm 1
texture0 w_sword_d
texture1 w_sword_n
texture2 w_sword_s
texture11 w_sword_orm
```

Vanilla draws the blade from `Specularity`/`Roughness`/`Metallicness` and the specular map. Alloy
reads metalness and roughness per texel from `w_sword_orm`: the blade is metal and the grip is
leather in one texture, with ambient occlusion from its R channel.

`/ao map 0` turns the map's occlusion off for a comparison, and `/alloy viz 54` shows the map alone.

That occlusion channel shades the ambient term and nothing else, the same term the engine's own height-map
occlusion scales ([ADR 0061](../adr/0061-screen-space-occlusion-darkens-direct-light.md)). It does not darken the
sun, a lamp or the baked light, so an AO map cannot leave a surface dark under a light that reaches it.

## Example: a velvet cloak and a varnished table

```
parameter float CxSheenColor 0.45 0.1 0.15
parameter float CxSheenRoughness 0.6
```

```
parameter float CxClearcoat 0.8
parameter float CxClearcoatRoughness 0.15
```

## Soft cut-out edges: `NWN_ALPHA_MODE 2`

Every alpha-tested texel in the game is either fully there or fully gone, with the cut at alpha 0.2.
Fine detail like layered hair cards looks like paper cut-outs under that rule. Add this line to any
material and Alloy draws it with alpha-to-coverage instead (CX-189):

```
parameter int NWN_ALPHA_MODE 2
```

The texture's alpha becomes how much of each pixel the surface covers, sampled 2, 4 or 8 times per
pixel (`alloy.a2c`, default 4x), so a fine strand fades out rather than breaking up. The part still
writes depth, so it sorts correctly against everything else and needs no blending. Shadows keep the
0.2 cut.

`transparency 1` on the same material is fine: vanilla still draws it that way. Alloy draws a
coverage material as an ordinary cutout when `alloy.a2c` is off.

A material that declares `transparency 1` and whose own fragment shader writes the fragment's alpha after
`ApplyStandardShader()` needs neither line. Vanilla blends that alpha and writes depth, and Alloy does the
same: the shader's own `discard` is kept, fully covered texels draw solid, and the rest blends over the frame.

Cards stacked at the same alpha land on the same samples, so the back one disappears. If your model
does that, `alloy.a2cmask 1` gives every triangle its own sample pattern. Use it for testing; it is
not a player setting.

It suits hair, fur, lace, chains and other small, detailed cut-outs. Each pixel it covers is lit outside the
deferred path, so whole canopies in the mode will cost frame time.

## Weather surface opt-outs: `CxSnowCover` and `CxRainWetness`

By default, Alloy's weather system covers exposed upward-facing world surfaces in snow when it snows (tiles,
placeables, doors, and static ground decals) and darkens/glosses surfaces and forms puddles when it rains. Add
either or both of these lines to a `.mtr` to opt that material out independently:

```
parameter int CxSnowCover 0
parameter int CxRainWetness 0
```

- **Values:** `0` disables that weather effect on surfaces using the material; `1` allows it (the default when omitted).
- **Syntax:** Names are case-insensitive, `parameter float CxSnowCover 0` and `parameter float CxRainWetness 0` are also
  accepted, and when stated more than once the last line wins.
- **NWScript override:** You can toggle either per object at runtime via
  `SetMaterialShaderUniformInt(oObj, "<material>", "CxSnowCover", 0)` or
  `SetMaterialShaderUniformInt(oObj, "<material>", "CxRainWetness", 0)`
  (pass `1` to re-allow, or `""` to reset overrides back to `.mtr` defaults).
  NWN:EE strips underscores and lowercases material/parameter names and silently drops calls whose material string is
  empty — always pass a non-empty material string (e.g., `"cx"` or the material's resref).
- **Lighting independence:** Both apply regardless of `light.brdf` and do not mark a stock material as physical (`Cx*` PBR).
- **Surface-only scope:** `CxSnowCover 0` disables snow accumulation on that surface alone (rain wetness and puddles
  still apply); `CxRainWetness 0` disables rain wetting, standing puddles, and puddle ripples on that surface alone (snow
  cover still applies). Neither stops the geometry from casting shadows or sheltering surfaces beneath it
  (`weather.cover`). Static ground decals with either opt-out stay out of the deferred decal layer so weather on the
  ground underneath does not cover them.
- **Vanilla fallback:** Vanilla clients ignore both lines.

## Surface footprints: `CxFootprints`

By default, Alloy presses footprints into lying weather snow and onto soft walkmesh terrain surfaces (`surfacemat.2da`
snow, sand, dirt, and mud — read dynamically from `Label`, `Name`, and `Sound`, so custom `surfacemat.2da` layouts work
without conflict). Add `CxFootprints` to a `.mtr` to disable footprints on a surface or force footprints onto a custom
tile, placeable, or decal regardless of walkmesh material:

```
parameter int CxFootprints 0   // never stamp or draw footprints on this surface
parameter int CxFootprints 1   // force footprints on (auto/sand-like style)
parameter int CxFootprints 2   // force snow-style footprints
parameter int CxFootprints 3   // force sand-style footprints
parameter int CxFootprints 4   // force dirt-style footprints (deepens when rain-wet)
parameter int CxFootprints 5   // force mud-style footprints
```

- **Values:** Omitted = automatic (weather snow + soft walkmesh surfaces); `0` = off; `1` = forced on (auto style,
  defaulting to sand-like); `2` = snow; `3` = sand; `4` = dirt; `5` = mud.
- **Syntax:** Name is case-insensitive, `parameter float CxFootprints ...` is also accepted, and when stated more than
  once the last line wins.
- **NWScript override:** Toggle or change per object at runtime via
  `SetMaterialShaderUniformInt(oObj, "<material>", "CxFootprints", n)` (pass `""` to reset back to `.mtr` defaults).
  Always pass a non-empty material string (NWN:EE silently drops empty material names).
- **Lighting independence:** Applies regardless of `light.brdf` and does not mark a stock material as physical (`Cx*` PBR).
  Coexists independently with `CxOrm`.
- **Decals:** Static ground decals declaring `CxFootprints` stay out of the deferred decal layer so their footprint
  override applies to the decal itself rather than inheriting the ground underneath.
- **Vanilla fallback:** Vanilla clients ignore this line.

## `texture7`..`texture10`

These are the engine's own last four material stages. A content pair's shader reaches them under the engine's
names -- `texUnit7`..`texUnit10`, with `texture7Bound`..`texture10Bound` saying which of them the material
actually stated -- and Alloy's own shading reads none of them. `texture11` is still the AO/ORM map and is not one
of the four. They reach the shader as bindless texture handles, because the lit stage has already spent every
ordinary texture unit. How a content pair runs is `docs/shader-overrides.md`,
"Content shaders".

## Player settings

`light.brdf` (Modern materials) turns all of this on and off. Off is the stock shading exactly, the
Cx lines included. `light.ambientdir` sets how strongly ambient light takes direction from the scene,
and `light.specaa` turns highlight smoothing on and off. With chat commands on, `/light brdf 0` and
`/light brdf 1` give a quick side-by-side.
