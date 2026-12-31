# Fluid Simulation

!!! info "Good to know first"
    Requires **Alloy** (Vulkan renderer). Fluid simulation is **off by default** and replaces NWN:EE's stock water pass cleanly when toggled on — leaving custom `sample_framebuffer 2` content shaders untouched.

    **One line switches it on.** `parameter int cx_fluid_enable 1` in a water's `.mtr` simulates that water for every CX player, with no script, server, or setting. Every other `cx_fluid_*` line and the rows in `cx_water.2da` only say *how* a surface is simulated. `water.fluid` — set by the player, by an area variable (`cx.water.fluid`), or by a server — simulates all water, marked or not. See [Controlling fluid water per area or server](#controlling-fluid-water-per-area-or-server).

**Fluid Simulation** brings GPU-driven fluid physics and modern water optics to existing NWN:EE areas under Alloy.

It covers two things. **Water** is what already lies in an area: seas, rivers, pools and waterfalls. **[Spilled fluids](#spilled-fluids-cx_fluids2da)** are amounts of liquid, in liters, that a script pours or throws onto the ground, where they spread, run downhill and fill the joints of the floor. A water material can be made viscous, thick, or murky on its own (blood, tar, mud, oil) with the `cx_fluid_viscosity`, `cx_fluid_thickness`, and `cx_fluid_clarity` [`.mtr` parameters](#opt-in-river-and-flow-materials-mtr-fallback), and `cx_fluid_texture` makes the liquid's body the material's own diffuse texture (lava, slime, anything painted). 
---

## Water

When **Fluid water simulation** (`water.fluid`) is enabled, or the water's own `.mtr` says `cx_fluid_enable 1`, Alloy replaces stock water planes with a multi-stage Vulkan compute and subdivided-mesh simulation:

- **Wind-driven 3D ocean swells:** A dual-cascade 256×256 JONSWAP GPU FFT ocean spectrum drives real 3D wave displacement, grazing Fresnel reflections, sunlit crests, and breaking whitecaps with wind-stretched foam trails. Swell height and direction follow the area's live wind automatically.
- **The tileset's own water colour:** Water is the average colour of its diffuse texture, as in stock water, from above and from below. Nothing is graded: a blue sea, a brown swamp and a green sewer all stay as their author painted them, and hide the bed as much as the texture's alpha says.
- **Automatic basin depth & fetch detection:** A 512×512 top-down solid-and-water heightmap measures both horizontal fetch and water depth. Tight fountains, reflecting pools, and ankle-deep creeks stay flat and calm so wave troughs never expose shallow floors, while harbors and coastal seas heave freely.
- **Coupled 2D Navier-Stokes, ripple & foam clipmap:** A live 256×256 2D incompressible Navier-Stokes velocity and vorticity-confinement solver (clipped MacCormack advection + Red-Black SOR pressure projection) drives a local damped 2D ripple and advected-foam clipmap (64 m span on Low/Medium, 128 m on High, with smooth radial edge fade). Wading creatures disturb the surface rather than the current: bow ripples at a walk, a V-wake that narrows as they speed up, a thin foam collar only where a runner breaks the water (gone about a second after they pass), and arcing spray. The clipmap also reacts to wave-surge collisions against walls, quays, and pilings, waterfall plunge jets, rain impacts, spell shockwaves, projectiles skimming within about a metre, and blows landed on wading creatures — rendering multi-layered cellular sea foam that fades naturally in and out without persistent static corner buildup.
- **Wave buoyancy & bobbing:** Swimming creatures and waterline-touching placeables (static or dynamic — never tileset geometry, doors, or VFX) ride simulated waves via a 5-point GPU wave-height and slope probe and critically damped spring-damper, configured via per-instance `CxBuoyancy` (dynamic objects), `placeables.2da` `CxBuoyancy` (`ModelName` + `LowGore`), and `cx_water.2da` `Buoyancy` zone defaults.
- **Dry boats & ships:** A placeable whose walls close around it at the waterline stays dry inside: the sea is neither simulated nor drawn there, and spray does not pool on its deck. It needs a floor below the water or a deck no more than 2.5 m above it, and no gap in the hull at the waterline. Boats built into tiles are not covered.
- **Waterfalls:** Automatic and opt-in (`cx_fluid_mode 4`) waterfall cascades integrate with the simulation for downward curtain flow, plunge-pool boil and radiating ripples, rock-ledge bounce spray, and spray-zone rock/creature soaking.
- **Ballistic splashes & quay spill-over:** Breaking waves hitting quays, piers, hulls, and columns — as well as fast wading and spell impacts — launch GPU ballistic droplets and spray plumes that leave brief wet puddles when they land on decks and stone.
- **Wave-washed ground wetness:** A persistent GPU ground-wetness clipmap tracks stone quays, riverbanks, beaches, pillars, and ship decks soaked by live wave run-up, overflow, splash droplets, foam wash, and standing puddles — visibly darkening and glossing wet ground before drying organically over 60 seconds (respecting `CX_SLOT_NOWET` opt-outs).
- **Submersion wetness & dripping:** Creatures and objects entering water visibly darken and gloss up to their waterline, drip water droplets from their body, as it is posed, after stepping out (leaving subtle damp spots where drips land), and dry smoothly over 60 seconds.
- **Underwater camera & audio:** Submerging the camera switches to volumetric underwater absorption, caustic light shafts, Snell's window refraction, a physically curved waterline when half-submerged, optional wet-lens runoff streaks (`water.wet_lens`), and smoothly muffled non-music audio.
- **Opt-in rivers & flowing water (`cx_water.2da` and `.mtr`):** Module and server authors can configure each connected water body independently using `cx_water.2da` (preferred — works per river/pool even when tiles share one `.mtr` or texture), with `.mtr` parameters as a material-wide fallback and an automatic GPU 2D Laplace channel-flow solver that bends currents cleanly around river bends and obstacles.

### Settings (`cx.cfg` and `/settings`)

All fluid water settings live under **`/settings` → Graphics → Environment → Water**, apply live without restarting, and can be held by servers or single-player area variables:

| Key | Label | Kind | Default | Tier | What it does |
| --- | --- | --- | --- | --- | --- |
| `water.fluid` | Fluid water simulation | Toggle | `off` | User | Replaces stock water with the GPU fluid water simulation. Off restores stock water immediately, except where a material says `cx_fluid_enable 1`. |
| `water.fluid_materials` | Fluid water chosen by the module | Toggle | `on` | User | Simulates the water whose `.mtr` says `cx_fluid_enable 1` while `water.fluid` is off. Off keeps stock water there too. |
| `water.fluid_quality` | Fluid simulation detail | Dropdown | `Medium` (`Low` / `Medium` / `High`) | Advanced | Sets ripple clipmap resolution/span, solver substeps, splash particle cap, and mesh subdivision density. Follows `quality.effects`. |
| `water.splashes` | Water splashes & spray | Toggle | `on` | User | GPU ballistic droplets, shore spray, and landing puddles from wading, waves, and spells. |
| `water.wet_lens` | Underwater wet-lens droplets | Toggle | `on` | User | Water droplets and runoff streaks on the camera lens for a few seconds after surfacing from underwater. |
| `water.caustics` | Underwater caustics | Slider | `1.0` (`0`–`2`, step `0.1`) | Advanced | Brightness of animated refracted light patterns on submerged riverbeds and shores (`0` = off). |
| `water.foam` | Shore & crest foam | Slider | `1.0` (`0`–`2`, step `0.1`) | Advanced | Intensity of shoreline, obstacle, wake, river, and breaking-wave foam (`0` = off). |
| `water.clarity` | Water clarity | Slider | `1.0` (`0.2`–`3`, step `0.1`) | Advanced | Controls Beer-Lambert absorption distance. Lower = murky swamp or river; higher = crystal-clear coastal sea. |
| `water.area` | Water area alias | Text | `""` | ChatOnly | Optional template area resref for instanced areas (`CreateArea`/`CopyArea`, which get synthetic `nw_<n>` resrefs) so they inherit `cx_water.2da` rows. Empty uses the live area resref. |

#### Quality tiers (`water.fluid_quality`)

| Tier | Ripple & foam grid | NS velocity grid (SOR sweeps) | World span | Max substeps | Max splash particles | Target mesh edge |
| --- | --- | --- | --- | --- | --- | --- |
| `Low` | 128×128 | 256×256 (6) | 64 m | 1 | 2,048 | 0.75 m |
| `Medium` | 256×256 | 256×256 (8) | 64 m | 2 | 4,096 | 0.50 m |
| `High` | 512×512 | 256×256 (10) | 128 m | 2 | 8,192 | 0.38 m |

*(Large coastal areas automatically solve for the finest uniform mesh edge length across all water tiles within the vertex budget so adjacent tiles stay crack-free.)*

### Per-body water overrides (`cx_water.2da`, preferred)

Most NWN tilesets reuse one water material across multiple rivers, ponds, and seas in the same area, so `.mtr` files cannot tune individual rivers separately. Ship an optional **`cx_water.2da`** in your module, hak, or NWSync to override each connected body of water by area and world coordinate — with zero scripting required and no effect on vanilla clients.

CX merges touching horizontal water tiles (`|ΔZ| ≤ 0.35 m`, XY gap `≤ 0.25 m`) into connected water bodies. Rows are applied in file order (later rows win).

| Column | Required | Range / Values | What it does |
| --- | --- | --- | --- |
| `Area` | Yes | Area resref (≤ 16 chars, case-insensitive) | Area the row applies to. For instanced areas (`CreateArea`/`CopyArea`, which receive synthetic `nw_<n>` resrefs), hold `water.area=<template_resref>` via server policy. |
| `X`, `Y` | Yes | World XY meters | Seed coordinate inside (or within 2 m of) the target water body. Use **`/alloy water`** in-game to log every body's `body`, `z`, `seed=(x,y)`, `bounds`, and claimed `row`. |
| `Z` | No | World Z meters | Optional elevation filter (`±1.25 m`) to distinguish stacked water bodies (e.g., upper cliff pond above a lower river). |
| `Radius` | No | `0` or meters `> 0` | `0` / `****` (default): claims the **entire connected water body** containing `(X, Y)`. `> 0`: splits locally, overriding only water tiles within `Radius` meters of `(X, Y)` (useful for a harbor mouth or fountain). |
| `Mode` | No | `-1` (`optout`/`off`/`stock`), `0` (`auto`), `1` (`calm`), `2` (`river`), `3` (`ocean`), `4` (`waterfall`) | Overrides the body's simulation mode. `optout` / `-1` keeps stock NWN water rendering on that body. Setting `calm` or `ocean` without `FlowDeg`/`Speed` also clears any `.mtr` river flow. |
| `FlowDeg` | No | Degrees (`0` = +X east, `90` = +Y north) | World-space flow direction (`cx_fluid_flow_space 2`). Defaults speed to `1.0` m/s if `Speed` is omitted and the tile wasn't already flowing. |
| `Speed` | No | `0`–`8` m/s | Flow speed in m/s (overrides direction speed if paired with `FlowDeg`, or rescales existing flow if used alone). |
| `Turbulence` | No | `0`–`2` | River surface riffle amplitude and rapids agitation. |
| `Viscosity` | No | `0`–`1` | Overrides `cx_fluid_viscosity` for this body. |
| `Thickness` | No | `0`–`1` | Overrides `cx_fluid_thickness` for this body. |
| `Clarity` | No | `0.05`–`3` | Overrides `cx_fluid_clarity` for this body (a multiplier on `water.clarity`). |
| `Texture` | No | `0`–`1` | Overrides `cx_fluid_texture` for this body. |
| `Foam` | No | `0`–`2` | Shore, rock-collar, and rapids foam multiplier. |
| `Buoyancy` | No | `0`–`2` (float or int) | Zone default buoyancy multiplier for placeables touching this water body (`0` pins them completely). |

**Precedence:** `cx_water.2da` > `.mtr` (`cx_fluid_*`) > automatic basin detection (`auto`).

#### Example `cx_water.2da`

```text
2DA V2.0
DEFAULT: ****

    Area        X      Y      Z      Radius  Mode    FlowDeg  Speed  Turbulence  Foam  Buoyancy
0   ar_harbor   18.5   42.0   0.0    0       river   90       2.2    0.6         1.2   1.0
1   ar_harbor   55.0   88.0   0.0    12.0    calm    ****     ****   ****        ****  0
2   ar_harbor   18.5   42.0   6.5    ****    ocean   ****     ****   ****        ****  ****
3   ar_harbor   90.0   15.0   0.0    0       optout  ****     ****   ****        ****  ****
```

#### Inspecting water bodies (`/alloy water`)

Run **`/alloy water`** in chat (or press **water** in the `/alloy` panel) to write every connected water body in the current area to `cx.log`, including its tile count, elevation, guaranteed on-water seed `(X, Y)`, XY bounds, active `cx_water.2da` row index, mode, and zone buoyancy.

### Opt-in river and flow materials (`.mtr` fallback)

NWN tilesets do not store river flow vectors in tile geometry, so river currents can also be set material-wide via `.mtr` parameters as a fallback beneath `cx_water.2da`. CX does not ship `.mtr` overrides of its own — authors add `cx_fluid_*` parameters directly to their module, hak, or NWSync `.mtr` files. Vanilla NWN:EE ignores unknown `parameter` lines, so the same `.mtr` works cleanly on both vanilla and CX clients.

| Parameter | Syntax / Range | Default | What it does |
| --- | --- | --- | --- |
| `cx_fluid_enable` | `parameter int cx_fluid_enable <0\|1>` | `0` | `1` simulates this water even while the player's `water.fluid` is off, along with the waterfall sheets that drop into it. Water beside it that does not ask stays stock. On its own it changes nothing about how the simulated water looks. `cx_fluid_mode -1` still opts out. |
| `cx_fluid_flow` | `parameter float cx_fluid_flow <dx> <dy>` or `<dx> <dy> <speed>` | `0 0 0` | Flow vector in m/s (`0`–`8` m/s). With 2 floats, vector length is speed; with 3 floats, `<dx> <dy>` is normalized and `<speed>` sets m/s. |
| `cx_fluid_flow_space` | `parameter int cx_fluid_flow_space <0..3>` | `0` (`channel`) | `0` = automatic GPU 2D Laplace channel streamlines using `<dx> <dy>` as the global downstream bias (bends around corners with zero tile-rotation seams); `1` = mesh-local XY; `2` = fixed world XY; `3` = UV ribbon space (`dP/du`, `dP/dv`). |
| `cx_fluid_mode` | `parameter int cx_fluid_mode <-1..4>` | `0` (`auto`) | `-1` = `opt-out` (skips fluid simulation and keeps stock rendering); `0` = `auto` (basin-openness gated: narrow channels run river flow, river mouths blend smoothly into harbor swells, and open harbors/seas stop reading river-specific data and heave with 3D ocean waves); `1` = `calm` (flat mirror-calm pool/fountain); `2` = `river` (forces glassy flowing river everywhere regardless of basin width); `3` = `ocean` (forces full FFT ocean swells regardless of basin width); `4` = `waterfall` (forces waterfall curtain and plunge-pool integration). |
| `cx_fluid_turbulence` | `parameter float cx_fluid_turbulence <0..2>` | `0.65` (with flow) / `1.0` | Scales river surface riffle amplitude and rapids agitation. |
| `cx_fluid_foam` | `parameter float cx_fluid_foam <0..2>` | `1.0` | Multiplier on river rock-collar froth, shallow rapids foam, and waterfall cascade foam. |
| `cx_fluid_surface` | `parameter int cx_fluid_surface <0\|1>` | `0` | `1` makes CX draw this material as a fluid surface even if it is not water in vanilla, including a material with its own `customshaderVS`/`customshaderFS`. See [Fluid surfaces that are not water in vanilla](#fluid-surfaces-that-are-not-water-in-vanilla). |
| `cx_fluid_viscosity` | `parameter float cx_fluid_viscosity <0..1>` | `0` (water) | How syrupy this material is. Flattens swells, riffles, wakes, and fine surface chop, and removes flow foam; `1` leaves a slow, glossy, almost still surface. |
| `cx_fluid_thickness` | `parameter float cx_fluid_thickness <0..1>` | `0` (see-through) | How much body the liquid has regardless of depth. `1` hides the bed completely and keeps a shallow pool solid right up to its edge. Unless `cx_fluid_texture` says otherwise, the body also shows the material's diffuse texture as far as it is thick. |
| `cx_fluid_texture` | `parameter float cx_fluid_texture <0..1>` | follows `cx_fluid_thickness` | How much of the liquid's body is the material's own diffuse texture, drawn through its UVs and lit like the plain surface it is in vanilla. `0` keeps only the texture's average hue as a tint (the look of plain water); `1` draws the texture itself, leaning with the waves and drifting down the current. See [Drawing the material's own texture](#drawing-the-materials-own-texture). |
| `cx_fluid_clarity` | `parameter float cx_fluid_clarity <0.05..3>` | `1.0` | Per-material multiplier on `water.clarity`. Lower = murkier with depth; applies on top of the player/area setting. |
| `texture12` | `texture12 <resref>` | omitted | Optional RG flowmap texture: **R/G** = flow direction (`0.5` = zero), **B** = speed multiplier (`0.5` = 1×, `1.0` = 2×), **A** = authored extra foam mask. |

#### Fluid surfaces that are not water in vanilla

A material does not have to look like water in vanilla NWN:EE to be a fluid surface on CX. Vanilla ignores every `cx_fluid_*` line, so the vanilla look stays whatever the material already is:

- **Stock-shader material** (no `customshaderVS`/`customshaderFS`): any `cx_fluid_*` parameter is enough. A plain textured mesh with `parameter int cx_fluid_mode 1` draws as an ordinary mesh in vanilla and as a simulated surface on CX.
- **Material with its own shader pair**: add `parameter int cx_fluid_surface 1`. Vanilla keeps running the custom shader; CX draws the fluid surface in its place.

```text
customshaderVS vs_my_pool
customshaderFS fs_my_pool
parameter int cx_fluid_surface 1
parameter int cx_fluid_mode 1
parameter float cx_fluid_viscosity 0.9
parameter float cx_fluid_thickness 1.0
```

The fluid surface takes its colour from the material's diffuse texture: its average hue by default, the texture itself with `cx_fluid_texture` or `cx_fluid_thickness` (see [Drawing the material's own texture](#drawing-the-materials-own-texture)). When the player has `water.fluid` off and the material does not say `cx_fluid_enable 1`, CX draws such a material as its regular (non-simulated) water, not with the custom shader. `cx_fluid_mode -1` still opts a material out entirely. A shader pair that another material uses with `sample_framebuffer 2` keeps drawing as that hosted shader, so give a fluid surface a pair of its own or none.

#### Drawing the material's own texture

Plain water only borrows the average colour of its diffuse texture, the way stock NWN:EE water does. `cx_fluid_texture` makes the liquid's body the texture itself, so anything painted can be a fluid — lava, slime, a blood pool with its clots, a mosaic of oil:

- The texture is drawn through the mesh's own UVs, so it sits where it sits in vanilla.
- The liquid carries it: it leans with every wave and ripple, and on a flowing material (`cx_fluid_flow`, a `cx_water.2da` `FlowDeg`/`Speed`, a `texture12` flowmap) it drifts down the current. Upright faces such as a waterfall curtain keep it still.
- It is lit by the sun, local lights, and ambient like an ordinary surface, with the fluid's waves, reflections, highlights, and foam on top. The material's own emissive (self-illumination) map is not applied.
- It is the liquid's *body*, so how much of it you see is still up to `cx_fluid_thickness` and depth: on a see-through liquid the bed shows through the shallows and the texture fills in with depth; with `cx_fluid_thickness 1` it is the texture edge to edge.
- Left out, it follows `cx_fluid_thickness`. Write `cx_fluid_texture 0` to keep a thick liquid as a flat tint.

#### Example `.mtr` recipes

**Simulate a tileset's water, nothing else changed** (`ttr01_water01.mtr`, named after the water's texture):

```text
texture0 ttr01_water01
parameter int cx_fluid_enable 1
```

**Lava or slime: the material's own texture, flowing, opaque, slow to heave:**

```text
parameter int cx_fluid_surface 1
parameter float cx_fluid_flow 1.0 0.0 0.4
parameter float cx_fluid_viscosity 0.8
parameter float cx_fluid_thickness 1.0
parameter float cx_fluid_texture 1.0
```

**Gentle rural or snowy stream (automatic curved channel flow):**

```text
parameter float cx_fluid_flow 0.65 -0.75 1.15
parameter float cx_fluid_turbulence 0.50
parameter float cx_fluid_foam 0.70
```

**Fast mountain rapids with extra whitewater:**

```text
parameter float cx_fluid_flow 0.0 -1.0 2.6
parameter int cx_fluid_mode 2
parameter float cx_fluid_turbulence 1.35
parameter float cx_fluid_foam 1.45
```

**Still courtyard fountain or reflecting pool:**

```text
parameter int cx_fluid_mode 1
```

**Thick blood, tar, or mud pool (still, glossy, opaque, drawn with its own texture):**

```text
parameter int cx_fluid_mode 1
parameter float cx_fluid_viscosity 0.9
parameter float cx_fluid_thickness 1.0
```

**Murky swamp water that still ripples normally:**

```text
parameter float cx_fluid_clarity 0.35
```

**Custom river ribbon mesh with UV-aligned flow and flowmap:**

```text
texture12 my_river_flowmap
parameter float cx_fluid_flow 0.0 -1.0 1.8
parameter int cx_fluid_flow_space 3
parameter int cx_fluid_mode 2
```

!!! tip "Shared water materials on stock and custom tilesets"
    Many stock NWN tilesets reuse one water material (such as `ttr01_water01` or `tcm02_water01`) for both narrow streams and open coastal seas. Leaving `cx_fluid_mode` at its default `0` (`auto`) lets a single `.mtr` flow as a river in narrow channels while open harbors and seas automatically ignore river-specific data and run 3D ocean swells — with a seamless estuary blend at river mouths. Use explicit `cx_fluid_mode 2` only on dedicated river materials when you want even very wide open rivers to keep flowing.

### Wave buoyancy and floating placeables (`CxBuoyancy`, `placeables.2da`, `cx_water.2da`)

Simulated waves gently lift and rock supported objects without altering their gameplay coordinates or walkmeshes:

- **Creatures:** When baseline water elevation (`WaterZ`, independent of momentary wave height) exceeds **75%** of a creature's high-water standing height, vertical bobbing ramps smoothly from `0` to full strength at **95%**. Creatures bob strictly vertically (no pitch or roll) and are hard-clamped against the ground so wave troughs never push feet beneath the terrain (dipping below zero only by whatever clearance a swim animation lifts the mesh above ground).
- **Placeables:** Waterline-touching static and dynamic placeables (never tileset geometry, doors, or VFX) sample a 5-point wave height and chord slope across their footprint, bobbing vertically and gently pitching/rolling (up to `±0.26 rad`) around their waterline pivot. Up to 128 objects are tracked simultaneously, prioritizing creatures over placeables.
- **Who decides:** The server does. There is no player setting: swimming creatures bob automatically, and a placeable bobs only when the server opts it in through per-instance `CxBuoyancy`, `placeables.2da`, or `cx_water.2da` `Buoyancy`. A placeable that none of them names stays still.

Buoyancy is authored in three layered places (never in `.mtr` files, so objects sharing a texture behave independently):

1. **Dynamic per-instance override (NWScript, highest priority):** On dynamic placeables and creatures, call `SetMaterialShaderUniformInt(oObj, "cx", "CxBuoyancy", n)` or `SetMaterialShaderUniformVec4(oObj, "cx", "CxBuoyancy", ...)` (e.g., `Json` / `Vector(1.2, 0.0, 0.0, 0.0)`). Pass `0` to pin an instance still, `0`–`2` to scale bobbing, or `""` / reset to clear.
    !!! warning "NWN:EE parameter-name rules"
        NWN:EE strips underscores, lowercases names, and **silently drops** calls whose material string is empty (`""`) on the server. Always pass a non-empty dummy material name (such as `"cx"`) and the exact alphanumeric parameter name `"CxBuoyancy"` (never `"cx_fluid_buoyancy"`). Static placeables are not replicated by the server and never receive live uniform calls — configure static models via `placeables.2da` or `cx_water.2da`.
2. **Model default (`placeables.2da`, static & dynamic):** Add an optional **`CxBuoyancy`** column to **`placeables.2da`**. CX matches rows case-insensitively by both **`ModelName`** and distinct **`LowGore`** entries, and vanilla NWN:EE ignores the extra column.
3. **Zone default (`cx_water.2da` `Buoyancy`):** Sets a default or pin (`0`) for all placeables touching that water body.

**Precedence:** per-instance `CxBuoyancy` > explicit `0` pin (`placeables.2da` or `cx_water.2da`) > `placeables.2da` non-zero > `cx_water.2da` non-zero > creature `1.0` > `0` (an unnamed placeable).

| Column | Range | Default | What it does |
| --- | --- | --- | --- |
| `CxBuoyancy` | `0`–`2` (float or int) | `****` (omitted) | `0` pins the placeable completely (it never bobs, whatever its water body says); `1.0` opts it in with natural wave bobbing; values up to `2.0` increase liveliness for light flotsam; `****` leaves the placeable on the zone default. If multiple rows share a `ModelName` or `LowGore`, `****` and malformed cells are skipped and the last explicit value wins. |

#### Example `placeables.2da` rows

```text
2DA V2.0
DEFAULT: ****

    Label                  ModelName      LowGore        CxBuoyancy
0   "Rowboat"              plc_rowboat01  ****           1.0
1   "Light Flotsam"        plc_flotsam01  plc_flotsam_lg 1.4
2   "Pier Piling"          plc_pier01     ****           0
3   "Shore Crate"          plc_crate01    ****           ****
```

### Controlling fluid water per area or server

`water.fluid` is off by default. To show fluid water without asking each player to tick **Fluid water simulation**:

- **In the content itself (preferred):** Put `parameter int cx_fluid_enable 1` in the `.mtr` of each water material you ship. It works the same on a server, in single player, and when a toolset test-runs the module. Players can opt out with `water.fluid_materials`.
- **Single-player / local modules:** Set the area local variable `cx.water.fluid` (`int`) to `1` in the toolset — no script needed. Others: `cx.water.clarity` (`float`), `cx.water.foam` (`float`), `cx.water.caustics` (`float`), or `cx.water.area` (`string`: template resref for `cx_water.2da`).
- **Multiplayer servers:** Send `water.*` policy keys via `cx_policy` (NWScript) or `PolicySet` (C# / Anvil) — `water.fluid=1` to switch it on, and for example `water.clarity=0.45` in a murky swamp, `water.clarity=1.8` in a clear tropical cove, or `water.area=ar_template` inside an instanced area created via `CreateArea`/`CopyArea`. Leave `water.fluid_quality` unlocked for the player's GPU. See [Holdable Settings Reference](../server/holdable-settings.md).

---

## Spilled fluids (`cx_fluids.2da`)

A spilled fluid is an object whose model is named in **`cx_fluids.2da`**: a placeable, static or not, or a visual effect. CX never draws that model. When the object appears, CX pours the row's fluid where it stands: it falls or flies, splashes, spreads into a puddle, runs down slopes and stairs, and settles into the cracks between the stones. Those come from the floor's height map, or its normal map if it has none, together with its texture, where joints are painted darker than the stones. The height map may have any contrast: each spot is measured against the ground within 16 cm of it, and the deepest crevices count as 1.5 cm deep. As long as there is a crevice to run along, the fluid stays in it. It climbs onto the stones only where it lands on one, or when the crevices round it are full. It works with `water.fluid` on or off.

Players without CX see the model itself, so give it a shape that suits them, such as a flat blood stain. Players turn spilled fluids off with `water.spills` (**Spilled fluids**, on by default). They then see the model too.

### Pour one

1. Put a `cx_fluids.2da` in your module, hak or NWSync with a row for the model:

    ```text
    2DA V2.0

       Label  Model          Liters Height Power Pitch Scatter Viscosity Stickiness Opacity Gloss Colour
    0  blood  plc_t01        0.6    1.2    3.0   10    25      0.25      0.4        0.9     0.8   0x6E0808
    1  oil    my_oil_spill   2.0    0.5    ****  ****  ****    0.7       0.6        0.85    1.0   0x2A2008
    2  water  my_water_spill 1.0    ****   ****  ****  ****    ****      ****       ****    ****  ****
    ```

2. Create an object with that model from a script. `plc_t01` is the model of the stock blueprint `plc_bloodstain`:

    ```c
    CreateObject(OBJECT_TYPE_PLACEABLE, "plc_bloodstain", GetLocation(oTarget));
    ```

3. Destroy the object whenever you like. The fluid stays on the ground and dries by itself.

### Columns

A row whose `Model` is `****` stands for no model, and pours only for an object that asks for it with `CxFluidRow`. A missing column, `****` or a value that is not a number takes the default; a number outside the range is moved to its nearest end. Columns may stand in any order, and up to 252 rows are read. If two rows name one model, the last one counts.

| Column | Range | Default | What it does |
| --- | --- | --- | --- |
| `Model` | Model resref | `****` | The model that stands for this fluid (case does not matter). |
| `Liters` | `0`–`200` | `1` | How much is poured. |
| `Radius` | `0.01`–`2` m | `0.08` | Radius of the disc it pours from. |
| `Pour` | `0`–`120` s | `0.4` | How long the pour takes. `0` drops everything at once. |
| `Height` | `0`–`20` m | `0.5` | How far above the object it starts. Below 0.25 m a fluid that is not thrown wells up on the ground, with no falling drops. |
| `Power` | `0`–`20` m/s | `0` | Speed it is thrown at. `0` lets it fall. |
| `Direction` | `-360`–`360`° | `0` | Which way it is thrown, counterclockwise from the way the object faces. |
| `Pitch` | `-90`–`90`° | `0` | How far above the horizon it is thrown. `-90` is straight down. |
| `Scatter` | `0`–`90`° | `12` | How wide the throw spreads. Small is a jet, large a spatter. |
| `Viscosity` | `0`–`1` | `0` | `0` runs like water, `1` creeps like syrup. Falling drops draw longer threads, and a jet holds together longer, the more viscous and sticky the fluid is; the faster they fall, the longer too. |
| `Stickiness` | `0`–`1` | `0.1` | How much of it clings to the ground it ran over, slopes included, and how much of its colour the stones keep where it drained into the crevices. |
| `Edge` | `0.5`–`20` mm | `2.5` | How thick the rim stands before it creeps on. Larger makes smaller, thicker puddles. |
| `Soak` | `0`–`1` | `0` | How fast any ground drinks it. Sand, dirt, snow and grass drink it faster on their own. |
| `Dry` | `0`–`86400` s | `120` | How long a film as thick as `Edge` takes to dry, and then its stain to fade. `0` never dries. |
| `Opacity` | `0`–`1` | `0.1` | How much a thin layer hides the ground. |
| `Gloss` | `0`–`1` | `1` | `0` is matt, `1` mirror wet. |
| `Colour` (or `Color`) | `0xRRGGBB` | `0x8C9EA6` | Its colour. |
| `Instant` | `0` / `1` | `0` | `1` shows the finished puddle as soon as the object appears, even in front of the player: no pour, no falling drops. Amounts added later spread at once too. |

### Set the fluid, the amount and the impact from a script

Four parameters override the row for one object. Set them in the same script that creates it:

```c
object oSpill = CreateObject(OBJECT_TYPE_PLACEABLE, "plc_bloodstain", GetLocation(oTarget));
SetMaterialShaderUniformInt(oSpill, "cx", "CxFluidLiters", 2);
// power 6 m/s, direction 180 degrees from the object's facing, pitch 25 degrees up, scatter 15 degrees
SetMaterialShaderUniformVec4(oSpill, "cx", "CxFluidImpact", 6.0, 180.0, 25.0, 15.0);
```

- **`CxFluidRow`** (Int): pour as this row of `cx_fluids.2da` instead of the model's own. One blood model can bleed red, green or black, and players without CX still see the model.
- **`CxFluidLiters`**: the amount. Raise it later and CX pours the difference, so a wound or a leaking barrel can keep going. Lowering it takes nothing back.
- **`CxFluidImpact`**: power, direction, pitch and scatter, in the units of the table.
- **`CxFluidPour`**: how many seconds the pour takes, `0`–`600`. A fountain wants it short: two liters over 20 seconds are a trickle, over one second a jet.

Material names must not be empty; see the parameter-name rules under [Wave buoyancy](#wave-buoyancy-and-floating-placeables-cxbuoyancy-placeables2da-cx_water2da).

### What to expect

- **Each player's game simulates its own copy.** The puddles look alike but are not identical, and scripts cannot read them.
- **A fluid that was there first lies settled.** A player sees the pour only if they could watch it. An object already in the area when they arrive, one more than 25 m away, or one whose place is off their screen when it appears, shows its finished puddle instead, a few seconds later for a large one. It is the puddle they would have seen spread: the same rules make both. So does every object whose row has `Instant` set.
- **A fluid without its object is not remembered.** A player who arrives after the object was destroyed does not see its puddle. Keep the object for as long as newcomers should see the fluid.
- **Puddles that touch run together.** Their colours do not mix: each spot shows the fluid most of it came from.
- **There is a limit.** All the fluid in an area shares about 260 m² of ground, and eight walls at a time. When a new spill finds no ground left, the puddle that has lain longest makes way for it.
- **Soft ground drinks it.** On sand a puddle soaks in within seconds and its stain fades about five times sooner than on stone. Dirt, snow and grass do the same more slowly, and mud only a little. The game's walkmesh says what the ground is: the surface under the puddle, by its row in `surfacemat.2da`, as for [footprints](mtr-additions.md).
- **Walls take it too.** What is thrown at a wall sticks where it hits, runs down in streaks, fills the joints on its way and gathers at the foot; a few drops spring back. A thin film stays and dries there. Fluid that spreads over the floor stops at a wall and does not climb it.
- **Creatures stay clean.** Fluid does not coat them, except for [the weapon that drew blood](#blood-in-combat).
- **Placeables count as floor and wall.** A fluid poured on a table spreads over it and runs off its edge; nothing is drawn between the edge and the ground. A placeable put on top of a puddle does not move the fluid already there.

### Footprints

A creature that steps into a spilled fluid presses it aside and carries some of it on: its next steps leave prints in the fluid's colour, shaped by its own feet. How deep the fluid was where it stood decides how many. A thin film gives 2 prints a foot, 1 mm gives 5, 3 mm about 12, and 30 is the most. Prints get weaker one by one, and the stronger ones also take longer to fade. They mark the tops of the stones and leave the joints clean. A creature that stands still for a minute or two dries off.

This needs no setup and belongs to the fluid, so it does not depend on `weather.tracks` or `CxFootprints`. Creatures farther than 40 m from the player leave none.

### Blood in combat

When a hit draws blood, the game plays a short splash on the struck body part. CX draws its own in place of that one: ribbons and drops fly off, break up, slow down in the air and stain the ground where they land. The wound goes on dripping from the same body part for up to 14 seconds while the creature moves about. This works in every module, without a table.

- **How much** follows the splash the game chose: about 80 ml for a small hit, 200 ml for a large one and 450 ml for a critical, more than half of it thrown at once. A creature has at most three dripping wounds.
- **The colour** follows `BLOODCOLR` in `appearance.2da`: red, green or yellow. Creatures that spark instead of bleeding drip nothing.
- **The player's violence setting** counts. The game's milder splashes (`vwp_*_low_*`) leave about a third as much, and sparks leave nothing.
- **Your own blood:** name a splash model such as `vwp_l_blood_red` in `cx_fluids.2da`, and its row sets the liters, the look and, if it is above 0, the `Power`. The game's own splash is not drawn either way.

- **The weapon:** a melee hit that draws blood leaves some on the weapon that struck, in the blood's colour. More hits add more, up to a well-covered blade; the grip of a weapon made of three parts stays clean. It is wet for about 45 seconds, then dark and dry, and goes when a stain of that fluid would (its `Dry` time, but at least 1 minute and at most 15). Wading into simulated water washes it off. Bows, thrown weapons, fists and a creature's own claws show none.

Scripted `VFX_COM_BLOOD_*` effects bleed the same way, but leave nothing on a weapon. Players turn this off with `water.blood` (**Dripping blood**, on by default), which is separate from `water.spills`.

Next: want to tune other `.mtr` material properties like PBR metalness/roughness or weather opt-outs? Read [MTR Additions](mtr-additions.md).
