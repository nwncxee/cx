# MTR Additions

!!! info "Good to know first"
    You should recognize a Neverwinter Nights `.mtr` material file. Reading [Alloy and Vulkan](alloy-and-vulkan.md) first helps explain how materials sit beneath shaders.

NWN uses `.mtr` material files to describe how a surface should be drawn. CX extends `.mtr` files with optional `parameter` lines for weather response, surface footprints, fluid water flow, physically based (PBR) surface properties, and smooth alpha cut-outs.

**One file works everywhere:** You can put stock NWN fields and CX parameters in the same `.mtr`. The vanilla client silently ignores unknown `parameter` lines, while Alloy reads them. Parameter names are case-insensitive.

!!! tip "Start with `.mtr` before touching shaders"
    If you only want a surface to look more metallic, rougher, shinier, or stay dry in the rain, a single `.mtr` line can do it — no custom shader needed.

## How Alloy shades stock materials

You do not need to edit existing `.mtr` files for them to benefit from Alloy. Stock `Specularity`, `Roughness`, `Metallicness`, `CustomSpecularColor`, `texture2` (spec), and `texture3` (roughness) keep their vanilla meaning, while Alloy adds energy-conserving rough highlights, grazing reflections, crevice occlusion, directional ambient shading, and highlight anti-aliasing.

- **Reflections & metalness:** Every surface reflects the scene in proportion to `spec × specularColor`. When `Metallicness` is omitted, the engine reads a spec-map pixel *s* as partly metal on the curve `metal = 25s² / (1 + 24s²)` (0.05 ≈ 6%, 0.1 ≈ 20%, 0.2 ≈ 50%, 0.5 ≈ 90%). Keep matte surfaces near `s = 0`.
- **Tangents & texture slots:** A model compiled without tangents draws with `fslit`, which skips `texture2`–`texture5` in both vanilla and Alloy. Add `renderhint NormalAndSpecMapped` (in the model or `.mtr`) to read them. In Alloy, a normal map (`texture1`) still draws on any model.
- **Black without CX:** A material that names a shader pair such as `vslit_nm` and `fslit_nm` and has a normal map (`texture1`) needs a model with tangents. On a model without them the game without CX draws it black, while Alloy draws it well. The usual cause is a script that puts the material on with `ReplaceObjectTexture`: tangents are made when the model loads, from the material it ships with, so a `renderhint` in the new material comes too late. Give the material the model ships with a `renderhint NormalAndSpecMapped` line. `cx.log` names each such material and model once; look for `draws it black`.
- **Parallax tuning:** `DisplacementOffset` and `DisplacementMultiplier` tune height-map relief (`texture4`) only when a `.mtr` names **both** `customShaderVS` and `customShaderFS`, matching vanilla. A multiplier of `0` counts as `1`.
- **Untextured/default materials:** A model with no `.mtr`, no `Specularity`, and no spec or roughness map keeps vanilla's generated look head-on with no extra grazing sheen.

## Snow and rain on a material

By default under Alloy, outdoor rain wets surfaces and forms puddles, and snow settles on exposed upward-facing geometry. Add a line to change that for one material:

```text
parameter float CxSnowCover 0.4
parameter int CxRainWetness 0
```

| Line | Default | What it does |
| --- | --- | --- |
| `parameter float CxSnowCover 0.4` | `1` (all of it) | How much of the snow this material holds, from `0` (none, ever) to `1` (as much as open ground). Steps of an eighth. |
| `parameter int CxRainWetness 0` | `1` (allowed) | Prevents rain darkening, standing puddles, and puddle ripples on this material. |

A value between `0` and `1` is for ground that people or warmth keep partly clear. About `0.4` looks like a trodden road: dark at first, then white once the snow is heavy. On a floor, Alloy takes such a material for a road and lays a low bank of snow along its edge.

Without any line, Alloy finds roads by itself: tiles whose walkmesh has a strip of dirt or stone through softer ground, and tiles whose tileset gives a side the crosser *Road* or *Street*. See-through sheets laid on the ground, such as path and road decals, also hold as little snow as a road.

Good to know:

- `parameter int CxSnowCover` is a plain yes or no: `0` is none, anything else is all of it. Use `parameter float` for a share. `CxRainWetness` takes `0` or `1` either way. If a line appears more than once, the last one wins.
- **Runtime NWScript override:** Change either one per object at runtime with `SetMaterialShaderUniformInt(oObj, "<material>", "CxSnowCover", 0)`, `SetMaterialShaderUniformVec4(oObj, "<material>", "CxSnowCover", 0.4)` or `SetMaterialShaderUniformInt(oObj, "<material>", "CxRainWetness", 0)` (`1` re-enables; clearing/resetting restores the `.mtr` default). NWN:EE strips underscores and silently drops calls whose material string is empty — always pass a non-empty material string (e.g. `"cx"` or the material's resref).
- **Independent of PBR:** Opting out of weather does not convert a stock material into a physical (`Cx*`) PBR material.
- **Surface-only:** Shadows and overhead shelter still work normally. Static ground decals with `CxSnowCover 0` or `CxRainWetness 0` stay above ground weather so rain or snow underneath won't bury them.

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
| `parameter float CxStrand 1` | `0`–`1` | `0` | Hair or satin: how far bands across the strands take the round highlight's place ([below](#hair-and-satin)). |
| `parameter float CxStrandRoughness 0.45` | `0.25`–`1` | `0.35` | How wide the bands are. |
| `parameter float CxStrandAngle 90` | degrees | `0` | Which way the strands run in the texture: `0` along u, `90` along v. |
| `parameter float CxStrandSecond 1` | `0`–`1` | `0` | A second band in the surface's own colour: `1` for hair, `0` for satin. |
| `parameter float CxSkin 1` | `0`–`1` | `0` (off) | Lights the surface as skin: the edge of the shade turns red, as it does on a face. |
| `parameter float CxSkinSoftness 0.5` | `0`–`1` | `0.5` | How far that soft edge reaches. |
| `parameter float CxThinness 0.5` | `0`–`1` | `0` | How much light comes through from behind, for ears and other thin parts. |
| `parameter float CxEmissiveStrength 8` | `0`–`100` | `1` | HDR multiplier on the self-illumination map (`texture5`). |
| `parameter int NWN_ALPHA_MODE 2` | `2` | — | Draws cut-out textures with alpha-to-coverage instead of a hard `0.2` alpha cutoff (ideal for hair cards, fur, foliage, and chains). |

### Sheen and clear coat on part of a material

The four sheen and clear coat parameters cover the whole material. A custom fragment shader can set them for each pixel instead, for example from a mask texture: velvet on the trim, lacquer on the buttons, one material for both. The names are `cxSheenColor`, `cxSheenRoughness`, `cxClearcoat` and `cxClearcoatRoughness`. They start at the values in your `.mtr`, and you change them before `ApplyStandardShader()`:

```glsl
#ifdef CX_LAYERS
    cxSheenColor *= mask.r;
    cxClearcoat *= mask.g;
#endif
    ApplyStandardShader();
```

Keep the `#ifdef`: the stock client and older CX versions do not know these names. The full rules are in [`docs/shader-overrides.md`](https://github.com/nwncxee/cx/blob/main/docs/shader-overrides.md).

### Hair and satin

Hair and satin shine in bands that run across their strands, not in a round spot. The bands move as the head, the light or the camera turns. Four lines in the `.mtr` give a whole material that highlight, with no shader.

Hair, with its roots at the top of the texture:

```text
parameter float CxStrand 1
parameter float CxStrandAngle 270
parameter float CxStrandSecond 1
```

Satin, whose shiny threads run up the texture:

```text
parameter float CxStrand 1
parameter float CxStrandRoughness 0.45
parameter float CxStrandAngle 90
```

- The angle follows the texture, so it bends with the mesh. Hair runs from root to tip: `270` is down the texture, `0` is toward its right edge. Half a turn more moves the second band to the other side of the first.
- The bands are as bright as the material's `Specularity`, so raise that if they look dull. The second one also takes the colour of the texture: it is strong on blond hair and hardly there on black.
- A material is cloth, skin or strands, never two. One with `CxStrand` has no sheen, and `cx.log` says so if its `.mtr` asks for both.
- They work with `NWN_ALPHA_MODE 2` and on two-sided cards. The inventory figure keeps the round highlight.

A custom fragment shader can give only part of a material the highlight. Its four names start at the values in your `.mtr`, and you change them before `ApplyStandardShader()`. Satin on a masked panel:

```glsl
#ifdef CX_STRANDS
    cxStrandStrength = mask.r;      // 0 keeps today's highlight, 1 is all bands
    cxStrandRoughness = 0.45;
    cxStrandAngle = 90.0;
    cxStrandSecond = 0.0;
#endif
    ApplyStandardShader();
```

The full rules are in [`docs/shader-overrides.md`](https://github.com/nwncxee/cx/blob/main/docs/shader-overrides.md).

### Skin

`CxSkin 1` marks a material as skin. Light then reaches a little past the edge of the shade, red the furthest, so a face by a torch has a warm edge where it turns away and not a grey one. `CxThinness` adds light that comes through from behind. It covers the whole material, so on a head keep it at `0` and set the ears from a mask in a custom fragment shader:

```glsl
#ifdef CX_SKIN
    cxSkin = mask.r;       // where the texture shows skin
    cxThinness = mask.g;   // the ears and the nostrils
#endif
    ApplyStandardShader();
```

- A material is cloth, skin or hair, never two. If it has `CxSkin` and `CxSheenColor`, it is skin, has no sheen, and `cx.log` says so once.
- Light comes through a thin part only from the sun and from lamps that cast shadows.
- The *Soft character lighting* setting (`light.sss`) also sets how strong this is. At `0` there is none.
- The 3D figure on the character sheet does not show it.

### Combining `Cx*` factors with `CxOrm`

Declaring `CxMetallic`, `CxRoughness`, or `CxOrm 1` marks a material as **physical PBR**, so its `Cx*` values win over stock ones under Alloy (keep stock parameters alongside them for vanilla players). Factors multiply the corresponding channel of `texture11` (R occlusion, G roughness, B metalness); a factor with no map or a map with no factor works on its own.

- **Two deliberate differences from glTF:** omitted metalness defaults to **dielectric (`0`)** instead of full metal, and omitted roughness keeps the **stock roughness**.
- **Minimum roughness:** values below about `0.14` draw as `0.14` so mirrors do not overflow HDR in direct sunlight.
- **AO scope:** `texture11`'s R channel darkens **ambient light only**, never the sun, lamps, or baked light.

**Examples:**

```text
// Steel blade with leather grip from a Substance / Blender glTF export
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

```text
// Velvet cloak (grazing sheen)
parameter float CxSheenColor 0.45 0.1 0.15
parameter float CxSheenRoughness 0.6

// Varnished table (glossy clearcoat)
parameter float CxClearcoat 0.8
parameter float CxClearcoatRoughness 0.15
```

### Alpha-to-coverage notes (`NWN_ALPHA_MODE 2`)

Coverage draws at 2×, 4×, or 8× MSAA (`alloy.a2c`, default `4×`) and writes depth so stacked strands sort without blending; shadows keep the `0.2` cutout. When `alloy.a2c` is off, the material draws as a normal cutout. `transparency 1` alongside `NWN_ALPHA_MODE 2` is safe (vanilla still blends it), and a `transparency 1` material whose custom fragment shader writes alpha after `ApplyStandardShader()` keeps its own `discard` with solid interiors and blended edges.

- **Testing stacked equal-alpha cards:** `alloy.a2cmask 1` gives each triangle its own sample mask (diagnostic/testing toggle, not a player setting).
- **Performance note:** coverage pixels shade outside the deferred lighting pass, so using `NWN_ALPHA_MODE 2` on whole tree canopies is expensive.

## Glass

One line turns a material into glass under Alloy: `parameter float CxTransmission 1`. The glass then tints, blurs or bends what is behind it, and mirrors its surroundings more the flatter you look along it. A material without that line never changes, so existing windows look as they did.

| Line | Range | Default | What it does |
| --- | --- | --- | --- |
| `parameter float CxTransmission 1.0` | `0`–`1` | `0` (not glass) | How much light passes through. The texture's colour tints it. |
| `parameter float CxRoughness 0.3` | `0`–`1` | clear | Frosting. Without it the glass takes the stock `Roughness` or roughness map, and with neither it is clear. |
| `parameter float CxIor 1.5` | `1`–`3` | `1.5` | Index of refraction: how strongly it mirrors, and how far solid glass bends. Water is `1.33`, window glass `1.5`, diamond `2.4`. |
| `parameter float CxThickness 0.3` | `0`–`100` metres | `0` | `0` is a flat pane, which bends nothing. Above `0` it is solid and bends what is behind it. |
| `parameter float CxAttenuationColor 0.2 0.8 0.4` | `0`–`1` each | white | The colour that light takes on inside solid glass (linear RGB). |
| `parameter float CxAttenuationDistance 0.5` | metres | none | How far light travels in the glass before it has that colour. Shorter is deeper. |
| `parameter float CxPaneMask 2 0.3 0.5` | mode, low, high | all pane | Which parts of the texture are glass. Everything else stays an ordinary solid surface. See [below](#frames-and-lead-cxpanemask). |
| `parameter float CxDiffuseTransmission 0.8` | `0`–`1` | `0` | How much of the light that does not pass straight through arrives from the far side instead of the near one. Makes stained glass glow when lit from behind. |
| `parameter float CxBacking 3` | `0`–`100` metres | `0` (off) | Shows a made-up room this deep behind the pane instead of what is really there. |
| `parameter float CxBackingColor 0.35 0.32 0.28` | `0`–`1` each | as shown | Colour of that room's walls (linear RGB). The area's ambient light lights them. |
| `parameter float CxBackingGlow 3 1.6 0.6` | `0`–`16` each | `0` (dark) | Light in that room (linear RGB). Full strength at night and indoors, faint in full daylight. |
| `parameter float CxSolid 1` | `0`, `1`, `2` | `0` | A solid body that light really travels through: `1` is rounded (crystal ball, orb, bottle stopper), `2` is a cut stone (gem, crystal shard). See [below](#crystal-balls-and-gems-cxsolid). |
| `parameter float CxDispersion 0.36` | `0`–`1` | `0` | Rainbow edges: how far red and blue part inside a solid body. `0.36` is diamond. Needs `CxSolid`. |

```text
// A clear window pane
transparency 1
parameter float CxTransmission 1.0
texture0 my_window

// Frosted glass
transparency 1
parameter float CxTransmission 1.0
parameter float CxRoughness 0.4
texture0 my_window

// A thick green bottle
transparency 1
parameter float CxTransmission 1.0
parameter float CxThickness 0.15
parameter float CxAttenuationColor 0.2 0.8 0.4
parameter float CxAttenuationDistance 0.1
texture0 my_bottle
```

- **Texture alpha** is how much of the glass the texture's colour covers. At `0` there is no glass there at all, which makes a hole. For evenly tinted glass, use an opaque texture. With `CxPaneMask 1` the alpha only separates pane from frame, and the whole pane is painted.
- **Leaded windows:** with `CxOrm 1`, whatever is metal in `texture11`'s blue channel lets no light through. Paint the lead there.
- **Normal maps** (`texture1`) ripple the reflection, and the view through solid glass.
- **Other players:** the vanilla game, and CX with **Glass** switched off, draw the texture and its alpha as before. Pick an alpha that looks right there too, and keep `transparency 1`.
- **Self-illumination:** many old models give their glass a `selfillumcolor`, which makes clear glass look milky or white. On a glass material `CxEmissiveStrength` scales that colour along with the `texture5` map, so `CxEmissiveStrength 0` turns it off.
- **Settings:** `glass.enabled` is on by default and a server can hold it. `glass.layers` (default `4`) is how many panes in a row still show each other.

### Frames and lead: `CxPaneMask`

One texture often holds the panes and the wood, lead or wall around them. `CxPaneMask <mode> <low> <high>` tells them apart by a measure of the texture itself:

| Mode | Measures | Good for |
| --- | --- | --- |
| `1` | alpha | a texture whose alpha you paint yourself |
| `2` | luminance, dark `0` to bright `1` | bright panes in dark lead |
| `3` | saturation, grey `0` to pure colour `1` | coloured panes in grey stone or lead |
| `4` | blue minus red, `-1` to `1` | bluish panes in brown wood |
| `5` | the alpha of `texture11` | a mask painted by hand, for whatever the others cannot tell apart |

A texel at `low` or under is frame, one at `high` or over is pane, with a soft edge between. Put the larger number first to turn it round: `CxPaneMask 1 1 0` makes the transparent parts the pane. The numbers are those an image editor shows, divided by 255. A frame keeps the texture's own alpha, so holes around it stay holes (with mode `1` the alpha is the mask, and the frame is solid).

Mode `5` works with or without `CxOrm 1`. Either way the red channel of `texture11` still darkens ambient light, so leave it white if you want only the mask. Without a `texture11` the whole texture is pane.

The mask also limits `CxClearcoat` on a material that is not glass, so an opaque painted window can have glossy panes in a matt frame.

### Crystal balls and gems: `CxSolid`

`CxThickness` bends the view as a slab of glass does. `CxSolid` follows the light through a whole body instead: in at the surface you look at, on to the far side, and out again, thrown back inside up to twice on the way. A crystal ball therefore shows the scene behind it upside down.

- **Shape:** the body is a sphere or egg that just fits the box around the mesh. Balls, stoppers and compact stones look right. A long bent shape such as a whole bottle does not, so use `CxThickness` there.
- **`CxSolid 2`** adds facets on the far side of the stone, on top of the ones you model. They turn with the object, which makes it sparkle. A stone only a few pixels wide loses them.
- **Colour:** `CxAttenuationDistance` counts the real way the light took, so keep it near the size of the body. `CxThickness` and `CxBacking` do nothing here.
- **What it shows:** whatever is on your screen, and the area's reflection probe where the light goes somewhere the screen does not show.
- **One mesh, one body:** CX joins meshes of a tile that share a material and never move into one, and that one no longer knows where each body was. It then ignores `CxSolid` and uses `CxThickness`. Give each body on a tile a `.mtr` of its own. Skinned meshes ignore `CxSolid` too.

### Recipes

```text
// Stained glass that glows with the sun or a lamp behind it
transparency 1
parameter float CxTransmission 0.35
parameter float CxDiffuseTransmission 0.8
parameter float CxPaneMask 2 0.12 0.25
texture0 my_stained

// Painted window on an opaque wall texture: only the panes shine
parameter float CxClearcoat 1.0
parameter float CxClearcoatRoughness 0.08
parameter float CxPaneMask 3 0.15 0.3
texture0 my_house_wall

// Window onto a dark room that lights up at night
parameter float CxTransmission 0.8
parameter float CxPaneMask 2 0.25 0.4
parameter float CxBacking 3
parameter float CxBackingGlow 3 1.6 0.6
texture0 my_house_window

// Crystal ball
transparency 1
parameter float CxTransmission 1.0
parameter float CxRoughness 0
parameter float CxSolid 1
parameter float CxIor 1.5
texture0 my_ball

// Cut gem, 5 cm across
transparency 1
parameter float CxTransmission 1.0
parameter float CxRoughness 0
parameter float CxSolid 2
parameter float CxIor 1.77
parameter float CxDispersion 0.3
parameter float CxAttenuationColor 0.8 0.05 0.1
parameter float CxAttenuationDistance 0.05
texture0 my_ruby

// Frosted lamp glass around a light
transparency 1
parameter float CxTransmission 0.5
parameter float CxRoughness 0.6
parameter float CxDiffuseTransmission 0.7
texture0 my_lantern
```

- **The room** is a row of boxes 3 metres wide and high behind the wall, so neighbouring windows look into neighbouring rooms. It needs no geometry and works on a solid wall. The texture's colour still tints it.
- **The glow lights only the window.** Place a light of your own if it should fall on the street.

What it does not do:

- `CxPaneMask` moves the whole material to the glass pass, its frame too. The frame draws without `CustomSpecularColor`, `CxClearcoat` and `CxSheenColor`, and with less smoothing than other solid surfaces. Where the windows are a small part of a large wall texture, prefer the glossy `CxClearcoat` recipe.
- The room behind `CxBacking` is empty, lines up with the wall rather than with your windows, and does not show in water reflections.
- Light passes through `CxDiffuseTransmission` onto the pane alone. It throws no coloured light on the floor.
- Glass casts no shadow, and neither does lead painted on it. Make the lead a mesh of its own if you want its shadow.
- It bends only what is on the screen. Where the bent view would leave the screen, you see straight through, or in a `CxSolid` body the area's reflection probe.
- Smoke, spells and glowing surfaces behind a pane are drawn over it, sharp and untinted. Other see-through surfaces in front of a pane are drawn as if behind it.
- Glass under a water surface, or in a water reflection, is not drawn. In item and character previews it is a plain see-through surface.
- A custom `customShaderVS` / `customShaderFS` pair in the same `.mtr` is not used while the material draws as glass.
- Scripts can change `CxRoughness` with `SetMaterialShaderUniform…`, but none of the other lines here.

## Spell effects, fire and smoke

One line gives the particles of an emitter a modern look under Alloy: `parameter int CxEffect 1`. They are then drawn with real brightness, can hide what is behind them, and fade from one flipbook frame to the next. With [`CxEffectVolume`](#balls-of-gas) a particle stops being a flat card and becomes a ball of burning gas or smoke. An emitter without such a material never changes, so stock effects look as they did.

**To use it,** give the emitter in your model the name of your `.mtr` as its `texture`, and name the picture in the `.mtr` with `texture0`. The vanilla game reads that line too, so players without CX see the emitter with an ordinary flipbook. Work on a model of your own: a `.mtr` named after a stock texture changes every effect that uses it.

The emitter still decides how many particles there are, how they move, and how long they live. The light an effect throws on the room is the light in its model.

| Line | Range | Default | What it does |
| --- | --- | --- | --- |
| `parameter int CxEffect 1` | `0`, `1` | `0` | Turns the look on. |
| `parameter float CxEffectGlow 6` | `0`–`64` | `1`, smoke `0` | How brightly it shines. Above about `2` it blooms. |
| `parameter float CxEffectCover 0.8` | `0`–`1` | `0`, smoke and gas `1` | How much it hides what is behind it. Fire needs some of this to be visible by day. |
| `parameter float CxEffectHeat 3300 1400` | `500`–`12000` kelvin | off | Colours the glow by temperature, at a particle's birth and at its death. `1200` is dull red, `3000` yellow-white, `10000` blue-white. |
| `parameter float CxEffectSoot 0.05 0.04 0.04` | `0`–`1` each | near black, smoke its texture | Colour of what covers (linear RGB). The room lights it. |
| `parameter float CxEffectErode 0.8 3 0.5 0.2` | amount, grain, speed, edge | off | Eats holes into it as it ages, instead of only fading it. A ball of gas uses only the amount. |
| `parameter float CxEffectChurn 0.05 3 1` | amount, grain, speed | off | Stirs the texture, so the same flipbook does not look the same twice. For a ball of gas the speed is how fast it boils upwards. |
| `parameter float CxEffectHaze 0.2` | `0`–`1` metre | `0` | Bends the view behind it, like hot air. It fades out within 6 metres of the camera, so it never swings the view. |
| `parameter float CxEffectSize 2 1.5` | `0.05`–`8` | `1` | Times the emitter's size, at birth and at death. |
| `parameter float CxEffectSoft 3` | `0`–`10` metres | the emitter's | How far it fades where it meets the ground or a wall. Not for a ball of gas, which meets them as a solid does. |
| `parameter int CxEffectFrames 0` | `0`, `1` | `1` | `0` switches the fade between flipbook frames off. |
| `parameter float CxEffectVolume 14 2.6 0.2 7` | thickness, lumps, roll, burst | off | Each particle is a [ball of gas](#balls-of-gas). |

"Smoke" above means an emitter whose blend is `Normal`. Everything else counts as light.

```text
// A flame that glows, hides what is behind it and shimmers
texture0 fxpa_flame00
parameter int   CxEffect 1
parameter float CxEffectGlow 5
parameter float CxEffectHeat 2600 1100
parameter float CxEffectCover 0.5
parameter float CxEffectHaze 0.12
```

### Balls of gas

`CxEffectVolume` fills a sphere around each particle with lumpy gas. It is in the room: crates and walls stand in it, it looks different from every side, the sun and the lamps light it, and its fire lights its own smoke. No texture is read, so `texture0` is only what players without CX see.

| Number | Range | Default | What it does |
| --- | --- | --- | --- |
| thickness | `0`–`64` | — | How much it hides across its radius. `3` is thin smoke, `14` a dense blast. `0` leaves the particle a card. |
| lumps | `0.1`–`16` | `2` | How many there are across it. |
| roll | `-4`–`4` turns | `0` | How far it rolls over itself in its life, up through the middle and down the sides. |
| burst | `0`–`32` | `0` | How suddenly it swells to its size. `0` has it full-sized at birth, `7` is an explosion. |

```text
// One particle that is a whole explosion: fire that cools into smoke
texture0 fxpa_explode1
parameter int   CxEffect 1
parameter float CxEffectVolume 14 2.6 0.2 7
parameter float CxEffectGlow 7
parameter float CxEffectHeat 3300 2500
parameter float CxEffectSoot 0.13 0.12 0.1
parameter float CxEffectErode 1
```

- **Its size** is the emitter's: `sizeStart 3` is a ball about 3 metres across, times `CxEffectSize`.
- **Use few and large ones.** Each is worked out pixel by pixel, so one ball of 5 metres looks better and costs less than thirty small ones on top of each other.
- **Order:** within one model, `renderorder` on the emitters says what is drawn over what, the highest last. Other emitters stand in front of or behind the whole effect by their distance.
- **Close to the camera** the gas thins out, so that a player who stands in it still sees something.

## Giving a material to one part of a model

A `.mtr` belongs to a texture name, so it changes every mesh that uses the texture. Often you want less than that: the window of a house but not its wall, or the globe of a lantern but not its frame. A file called `cx_materials.2da` in your hak or NWSync content does it without touching a model. The vanilla game never reads it.

Each row picks meshes and names a `.mtr` that CX lays over the material they already have.

| Column | What to write |
| --- | --- |
| `Model` | The model's resref, such as `tno01_a01_01`. |
| `Part` | The name of the node inside the model, as the `.mdl` or your modelling program shows it. |
| `Texture` | The material the mesh uses now: its `materialname`, or its `bitmap` if it has none. |
| `Material` | The `.mtr` to lay over it, without the extension. `****` keeps the mesh from being glass. |

```text
2DA V2.0

    Model        Part      Texture         Material
0   ****         ****      tno01_glass*    cx_window
1   plc_lantern  globe     ****            cx_lantern
2   tno01_shop   ****      tno01_glass02   ****
```

```text
// cx_window.mtr
transparency 1
parameter float CxTransmission 0.8
parameter float CxRoughness 0.2
```

Here every mesh whose texture starts with `tno01_glass` becomes glass, wherever it is, and so does the globe of one lantern. The shop keeps its painted window.

- **Matching:** `****` in `Model`, `Part` or `Texture` means any, and a `*` at the end means "starts with". Upper and lower case are the same. A row needs a `Model` or a `Texture`; one with neither is left out, and `cx.log` says so. A table can hold 16,384 rows and name 1,024 different materials.
- **Order:** when several rows match a mesh, the last one counts. Put the general rows first and the exceptions after them.
- **What changes:** only what the `.mtr` says. Its parameters, textures, `renderhint`, `transparency` and `twosided` replace the mesh's own, and anything it leaves out stays as it was. It does not need a `texture0`, so one `cx_window.mtr` can serve windows with a hundred different textures.
- **Any material line works,** not just glass: you can give one part `CxClearcoat` or a normal map.
- **Shaders:** a `customShaderVS` / `customShaderFS` pair in the `.mtr` is ignored. The mesh keeps its own.
- **`****` as the material** takes the glass lines out of the mesh's own `.mtr` and keeps the rest. An empty or missing cell does not mean `****`; that row is left out.
- **Scripts:** if a script swaps the material with `ReplaceObjectTexture`, the row is matched against the new material's name. A new name without a `.mtr` of its own changes only the picture: the mesh keeps the row it had.
- **Changing the file:** CX reads it when a module or its content loads and when a new area appears.

## Pictures only CX draws (`texture13`, `texture14`)

A texture that looks right as glass often looks wrong in the vanilla game, and the other way round. Two lines let one `.mtr` name both:

| `.mtr` line | Under Alloy |
|---|---|
| `texture13 my_ruby_cut` | Drawn in place of the colour texture (`texture0`) |
| `texture14 my_ruby_cut_n` | Drawn in place of the normal map (`texture1`) |

The vanilla game skips both lines, so players without CX keep seeing `texture0` and `texture1`.

```
// A painted gem in vanilla, a cut stone under CX
texture0 my_ruby
texture13 my_ruby_cut
parameter float CxTransmission 0.9
parameter float CxIor 1.77
parameter float CxSolid 2
```

- **Any material can use them,** not just glass. They work the same with **Glass** switched off, so give the picture an alpha that also looks right then.
- **`cx_materials.2da`:** a row whose `.mtr` names a `texture0` replaces the mesh's own `texture13` too, and one that names a `texture1` its `texture14`. `****` as the material takes both out.
- **Scripts:** `ReplaceObjectTexture` with a plain texture shows only where the `.mtr` names no `texture0`, as in the vanilla game, and it then wins over `texture13`. To change a material that names one, swap to a name that has a `.mtr` of its own.

## Extra material texture slots (`texture7`–`texture10`)

`texture7`–`texture10` are the engine's last four material stages. Alloy's built-in shading ignores them, but custom shader pairs (`customShaderVS` / `customShaderFS`) can sample them as `texUnit7`–`texUnit10` with `texture7Bound`–`texture10Bound` flags (delivered via bindless handles). `texture11` remains dedicated to AO/ORM.

## Fluid & river flow

`parameter int cx_fluid_enable 1` draws a water material with Alloy's [Fluid Simulation](fluid-simulation.md) for every CX player. Simulated water, switched on that way or by `water.fluid`, can opt into flowing rivers, rapids, calm pools, forced ocean swells, or thick viscous liquids (blood, tar, mud) using `cx_fluid_*` parameters and an optional `texture12` RG flowmap:

```text
parameter int cx_fluid_enable 1
parameter float cx_fluid_flow 0.65 -0.75 1.15
parameter int cx_fluid_flow_space 0
parameter int cx_fluid_mode 0
parameter float cx_fluid_turbulence 0.55
parameter float cx_fluid_foam 0.75
parameter float cx_fluid_viscosity 0.0
parameter float cx_fluid_thickness 0.0
parameter float cx_fluid_clarity 1.0
parameter float cx_fluid_texture 0.0
```

A material does not need to be water in vanilla NWN:EE for this. On a stock-shader material any `cx_fluid_*` parameter makes CX draw it as a fluid surface; on a material with its own `customshaderVS`/`customshaderFS`, add `parameter int cx_fluid_surface 1`. Vanilla ignores these lines and keeps drawing the material as it was. `cx_fluid_texture` (or `cx_fluid_thickness`) makes the fluid's body that material's own diffuse texture rather than a water-coloured tint. Apart from `cx_fluid_enable`, these lines shape a fluid surface but do not switch the simulation on; `water.fluid`, from the player, an area variable, or a server, switches it on for all water. See [Fluid surfaces that are not water in vanilla](fluid-simulation.md#fluid-surfaces-that-are-not-water-in-vanilla).

See [Fluid Simulation — Per-body water overrides (`cx_water.2da`)](fluid-simulation.md#per-body-water-overrides-cx_water2da-preferred) to tune individual rivers, ponds, and pools separately when they share a `.mtr`, and [Opt-in river and flow materials](fluid-simulation.md#opt-in-river-and-flow-materials-mtr-fallback) for the `.mtr` fallback parameter reference, flow spaces (`channel`, `local`, `world`, `uv`), and `texture12` flowmap layout.

!!! note "Looking for wave buoyancy?"
    Wave buoyancy is never configured in `.mtr` files — so objects sharing a texture can float or stay pinned independently. Use per-instance `SetMaterialShaderUniformInt/Vec4(oObj, "cx", "CxBuoyancy", ...)` (dynamic objects), `placeables.2da` `CxBuoyancy` (`ModelName` + `LowGore`, static & dynamic), or `cx_water.2da` `Buoyancy` (per water body). See [Fluid Simulation — Wave buoyancy and floating placeables](fluid-simulation.md#wave-buoyancy-and-floating-placeables-cxbuoyancy-placeables2da-cx_water2da).

## Comparing materials in-game

With chat commands enabled (`general.commands`), these commands help verify `.mtr` behavior side by side:

- `/light brdf 0` / `/light brdf 1` — toggle modern PBR shading off (exact stock shading, ignoring `Cx*` lines) vs on.
- `/light ambientdir` — control how strongly ambient light takes direction from the scene.
- `/light ambientwrap` — darken ambient light on surfaces turned away from the sun or moon (`0` keeps vanilla's even ambient).
- `/light bounce` — light from the sun and from lamps that the ground sends back up onto creatures and objects that are not in the baked lightmap (`0.15` as shipped; `0` is off, as in vanilla).
- `/light specaa` — toggle specular highlight smoothing.
- `/ao map 0` / `/alloy viz 54` — disable or visualize the `texture11` AO channel directly.

For map values, texture compression, model compilation and the faults that recur, see the [PBR & Asset Standard](pbr-asset-standard.md).

Next: building server interfaces? Start with [Server NUI Primitives](../server/nui-primitives.md). Writing shaders? Head to [Custom Shaders](../shaders/index.md).
