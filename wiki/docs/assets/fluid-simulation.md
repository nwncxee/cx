# Fluid Simulation

!!! info "Good to know first"
    Requires **Alloy** (Vulkan renderer). Fluid simulation is **off by default** and replaces NWN:EE's stock water pass cleanly when toggled on — leaving custom `sample_framebuffer 2` content shaders untouched.

**Fluid Simulation** brings GPU-driven fluid physics and modern water optics to existing NWN:EE areas under Alloy.

Currently, **Water** is the first simulated fluid type. Additional opt-in fluid types (such as ground blood splatters and viscous pools) are planned on top of the same GPU simulation architecture.

---

## Water

When **Fluid water simulation** (`water.fluid`) is enabled, Alloy replaces stock water planes with a multi-stage Vulkan compute and subdivided-mesh simulation:

- **Wind-driven 3D ocean swells:** A dual-cascade 256×256 JONSWAP GPU FFT ocean spectrum drives real 3D wave displacement, grazing Fresnel reflections, sunlit subsurface emerald crests, and breaking whitecaps with wind-stretched foam trails. Swell height and direction follow the area's live wind automatically.
- **Automatic basin depth & fetch detection:** A 512×512 top-down solid-and-water heightmap measures both horizontal fetch and water depth. Tight fountains, reflecting pools, and ankle-deep creeks stay flat and calm so wave troughs never expose shallow floors, while harbors and coastal seas heave freely.
- **Coupled 2D Navier-Stokes, ripple & foam clipmap:** A live 256×256 2D incompressible Navier-Stokes velocity and vorticity-confinement solver (clipped MacCormack advection + Red-Black SOR pressure projection) drives a local damped 2D ripple and advected-foam clipmap (64 m span on Low/Medium, 128 m on High, with smooth radial edge fade). It reacts to wading creatures (speed-scaled ripples, swirling turbulent wake eddies, lacy foam, and arcing spray), wave-surge collisions against walls, quays, and pilings, waterfall plunge jets, rain impacts, and spell shockwaves — rendering multi-layered cellular sea foam that fades naturally in and out without persistent static corner buildup.
- **Wave buoyancy & bobbing (`water.buoyancy`):** Swimming creatures and waterline-touching placeables (static or dynamic — never tileset geometry, doors, or VFX) ride simulated waves via a 5-point GPU wave-height and slope probe and critically damped spring-damper, with per-material `.mtr` control (`cx_fluid_buoyancy`).
- **Waterfalls:** Automatic and opt-in (`cx_fluid_mode 4`) waterfall cascades integrate with the simulation for downward curtain flow, plunge-pool boil and radiating ripples, rock-ledge bounce spray, and spray-zone rock/creature soaking.
- **Ballistic splashes & quay spill-over:** Breaking waves hitting quays, piers, hulls, and columns — as well as fast wading and spell impacts — launch GPU ballistic droplets and spray plumes that leave brief wet puddles when they land on decks and stone.
- **Wave-washed ground wetness:** A persistent GPU ground-wetness clipmap tracks stone quays, riverbanks, beaches, pillars, and ship decks soaked by live wave run-up, overflow, splash droplets, foam wash, and standing puddles — visibly darkening and glossing wet ground before drying organically over 60 seconds (respecting `CX_SLOT_NOWET` opt-outs).
- **Submersion wetness & dripping:** Creatures and objects entering water visibly darken and gloss up to their waterline, drip water droplets after stepping out (leaving subtle damp spots where drips land), and dry smoothly over 60 seconds.
- **Underwater camera & audio:** Submerging the camera switches to volumetric underwater absorption, caustic light shafts, Snell's window refraction, a physically curved waterline when half-submerged, optional wet-lens runoff streaks (`water.wet_lens`), and smoothly muffled non-music audio.
- **Opt-in rivers & flowing water (`.mtr`):** Module and server authors can turn any water material into a flowing river, rapids, calm pool, or forced ocean using `.mtr` parameters, with an automatic GPU 2D Laplace channel-flow solver that bends currents cleanly around river bends and obstacles.

### Settings (`cx.cfg` and `/settings`)

All fluid water settings live under **`/settings` → Graphics → Environment → Water**, apply live without restarting, and can be held by servers or single-player area variables:

| Key | Label | Kind | Default | Tier | What it does |
| --- | --- | --- | --- | --- | --- |
| `water.fluid` | Fluid water simulation | Toggle | `off` | User | Replaces stock water with the GPU fluid water simulation. Off restores stock water immediately. |
| `water.fluid_quality` | Fluid simulation detail | Dropdown | `Medium` (`Low` / `Medium` / `High`) | Advanced | Sets ripple clipmap resolution/span, solver substeps, splash particle cap, and mesh subdivision density. Follows `quality.effects`. |
| `water.splashes` | Water splashes & spray | Toggle | `on` | User | GPU ballistic droplets, shore spray, and landing puddles from wading, waves, and spells. |
| `water.wet_lens` | Underwater wet-lens droplets | Toggle | `on` | User | Water droplets and runoff streaks on the camera lens for a few seconds after surfacing from underwater. |
| `water.caustics` | Underwater caustics | Slider | `1.0` (`0`–`2`, step `0.1`) | Advanced | Brightness of animated refracted light patterns on submerged riverbeds and shores (`0` = off). |
| `water.foam` | Shore & crest foam | Slider | `1.0` (`0`–`2`, step `0.1`) | Advanced | Intensity of shoreline, obstacle, wake, river, and breaking-wave foam (`0` = off). |
| `water.clarity` | Water clarity | Slider | `1.0` (`0.2`–`3`, step `0.1`) | Advanced | Controls Beer-Lambert absorption distance. Lower = murky swamp or river; higher = crystal-clear coastal sea. |
| `water.buoyancy` | Wave buoyancy | Dropdown | `Creatures` (`Off` / `Creatures` / `All`) | User | Bobs swimming creatures (above 75% of standing height, never below ground) and optional placeables with simulated waves. `Creatures` = auto for creatures, `.mtr` `cx_fluid_buoyancy` opt-in for placeables; `All` = auto for both unless `cx_fluid_buoyancy 0` pins them. |

#### Quality tiers (`water.fluid_quality`)

| Tier | Ripple & foam grid | NS velocity grid (SOR sweeps) | World span | Max substeps | Max splash particles | Target mesh edge |
| --- | --- | --- | --- | --- | --- | --- |
| `Low` | 128×128 | 256×256 (6) | 64 m | 1 | 2,048 | 0.75 m |
| `Medium` | 256×256 | 256×256 (8) | 64 m | 2 | 4,096 | 0.50 m |
| `High` | 512×512 | 256×256 (10) | 128 m | 2 | 8,192 | 0.38 m |

*(Large coastal areas automatically solve for the finest uniform mesh edge length across all water tiles within the vertex budget so adjacent tiles stay crack-free.)*

### Opt-in river and flow materials (`.mtr`)

NWN tilesets do not store river flow vectors in tile geometry, so river currents are **opt-in via `.mtr` material parameters**. CX does not ship `.mtr` overrides of its own — authors add `cx_fluid_*` parameters directly to their module, hak, or NWSync `.mtr` files. Vanilla NWN:EE ignores unknown `parameter` lines, so the same `.mtr` works cleanly on both vanilla and CX clients.

| Parameter | Syntax / Range | Default | What it does |
| --- | --- | --- | --- |
| `cx_fluid_flow` | `parameter float cx_fluid_flow <dx> <dy>` or `<dx> <dy> <speed>` | `0 0 0` | Flow vector in m/s (`0`–`8` m/s). With 2 floats, vector length is speed; with 3 floats, `<dx> <dy>` is normalized and `<speed>` sets m/s. |
| `cx_fluid_flow_space` | `parameter int cx_fluid_flow_space <0..3>` | `0` (`channel`) | `0` = automatic GPU 2D Laplace channel streamlines using `<dx> <dy>` as the global downstream bias (bends around corners with zero tile-rotation seams); `1` = mesh-local XY; `2` = fixed world XY; `3` = UV ribbon space (`dP/du`, `dP/dv`). |
| `cx_fluid_mode` | `parameter int cx_fluid_mode <-1..4>` | `0` (`auto`) | `-1` = `opt-out` (skips fluid simulation and keeps stock rendering); `0` = `auto` (basin-openness gated: narrow channels run river flow, river mouths blend smoothly into harbor swells, and open harbors/seas stop reading river-specific data and heave with 3D ocean waves); `1` = `calm` (flat mirror-calm pool/fountain); `2` = `river` (forces glassy flowing river everywhere regardless of basin width); `3` = `ocean` (forces full FFT ocean swells regardless of basin width); `4` = `waterfall` (forces waterfall curtain and plunge-pool integration). |
| `cx_fluid_turbulence` | `parameter float cx_fluid_turbulence <0..2>` | `0.65` (with flow) / `1.0` | Scales river surface riffle amplitude and rapids agitation. |
| `cx_fluid_foam` | `parameter float cx_fluid_foam <0..2>` | `1.0` | Multiplier on river rock-collar froth, shallow rapids foam, and waterfall cascade foam. |
| `texture12` | `texture12 <resref>` | omitted | Optional RG flowmap texture: **R/G** = flow direction (`0.5` = zero), **B** = speed multiplier (`0.5` = 1×, `1.0` = 2×), **A** = authored extra foam mask. |

#### Example `.mtr` recipes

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

**Custom river ribbon mesh with UV-aligned flow and flowmap:**

```text
texture12 my_river_flowmap
parameter float cx_fluid_flow 0.0 -1.0 1.8
parameter int cx_fluid_flow_space 3
parameter int cx_fluid_mode 2
```

!!! tip "Shared water materials on stock and custom tilesets"
    Many stock NWN tilesets reuse one water material (such as `ttr01_water01` or `tcm02_water01`) for both narrow streams and open coastal seas. Leaving `cx_fluid_mode` at its default `0` (`auto`) lets a single `.mtr` flow as a river in narrow channels while open harbors and seas automatically ignore river-specific data and run 3D ocean swells — with a seamless estuary blend at river mouths. Use explicit `cx_fluid_mode 2` only on dedicated river materials when you want even very wide open rivers to keep flowing.

### Wave buoyancy and floating placeables (`.mtr`)

When both `water.fluid` and `water.buoyancy` are enabled, simulated waves gently lift and rock supported objects without altering their gameplay coordinates or walkmeshes:

- **Creatures:** When baseline water elevation (`WaterZ`, independent of momentary wave height) exceeds **75%** of a creature's high-water standing height, vertical bobbing ramps smoothly from `0` to full strength at **95%**. Creatures bob strictly vertically (no pitch or roll) and are hard-clamped against the ground so wave troughs never push feet beneath the terrain (dipping below zero only by whatever clearance a swim animation lifts the mesh above ground).
- **Placeables:** Waterline-touching static and dynamic placeables (never tileset geometry, doors, or VFX) sample a 5-point wave height and chord slope across their footprint, bobbing vertically and gently pitching/rolling (up to `±0.26 rad`) around their waterline pivot. Up to 128 objects are tracked simultaneously, prioritizing creatures over placeables.
- **Modes (`water.buoyancy`):**
    - `Off`: Disables wave buoyancy for all objects.
    - `Creatures` *(default)*: Swimming creatures bob automatically; placeables bob only if a material declares `cx_fluid_buoyancy` above `0`.
    - `All`: Both swimming creatures and waterline-touching placeables bob automatically unless pinned with `cx_fluid_buoyancy 0`.

| Parameter | Syntax / Range | Default | What it does |
| --- | --- | --- | --- |
| `cx_fluid_buoyancy` | `parameter float cx_fluid_buoyancy <0..2>` | omitted | Overrides wave buoyancy strength (`parameter int` is also accepted; case-insensitive; ignored by vanilla NWN:EE). `0` pins the object completely (never bobs, even in `All` mode); `1.0` gives natural wave bobbing (opts a placeable in under `Creatures` mode); values up to `2.0` increase liveliness for light flotsam. On multi-material objects, any material declaring `0` pins the whole object; otherwise the highest declared value wins. |

#### Example `.mtr` buoyancy recipes

**Floating boat, barrel, or buoy (opts in under default `Creatures` mode):**

```text
parameter float cx_fluid_buoyancy 1.0
```

**Lively light flotsam or debris:**

```text
parameter float cx_fluid_buoyancy 1.4
```

**Pinned pier piling, boulder, or bridge (stays fixed even in `All` mode):**

```text
parameter float cx_fluid_buoyancy 0
```

### Controlling fluid water per area or server

- **Single-player / local modules:** Set area local variables such as `cx.water.fluid` (`int`: `0`/`1`), `cx.water.clarity` (`float`), `cx.water.foam` (`float`), `cx.water.caustics` (`float`), or `cx.water.buoyancy` (`string`: `"Off"`, `"Creatures"`, `"All"`).
- **Multiplayer servers:** Send `water.*` policy keys via `cx_policy` (NWScript) or `PolicySet` (C# / Anvil) — for example `water.clarity=0.45` in a murky swamp, `water.clarity=1.8` in a clear tropical cove, or `water.buoyancy=all` / `water.buoyancy=creatures` / `water.buoyancy=off`. Leave `water.fluid_quality` unlocked for the player's GPU. See [Holdable Settings Reference](../server/holdable-settings.md).

Next: want to tune other `.mtr` material properties like PBR metalness/roughness or weather opt-outs? Read [MTR Additions](mtr-additions.md).
