# Holdable Settings Reference

This reference applies to both [Server Settings (NWScript)](server-settings-nwscript.md) (`cx_policy`) and [Server Settings (C# / Anvil)](server-settings-anvil.md) (`PolicySet`), as well as single-player area local variables (`cx.<key>`).

In-game, `/knobs` prints every key with its type, `[restart]` status, and allowed range; `/policy` lists all active server holds and any refused keys.

## What servers can hold

Servers can lock or override almost any **live** setting in **Graphics**, **Interface**, or **Controls**:

- **Graphics:** volumetric fog (`vfog.*`), air & ground mist (`air.*`), fog (`fog.*`), grass (`grass.*`), live weather settings (`weather.*`), shadows (`shadow.*`), lighting (`light.*`), post-processing (`post.*`), 3D color LUTs (`lut.*`, `lut.area.<area_resref>`), ambient occlusion (`ao.*`), depth of field (`dof.*`), particles (`particles.*`), water (`water.*`), animations (`anim.*`), model detail (`lod.*`), selection highlight (`alloy.highlight`: `glow`, `outline`, `outlineonly` or `mixed`) & invisibility thickness (`alloy.ghost`), level of detail (`alloy.lod`, etc.), and out-of-sight silhouettes (`silhouette.enabled`).
- **Interface:** look, palette, fonts, and tooltips (`ui.look`, `ui.palette`, `ui.typeface`, `ui.weight`, `ui.style`, `ui.stocktips`, `ui.tipdelay`, `ui.tipfadein`, `ui.tipfadeout`, `<group>.typeface` / `weight` / `style`), inventory (`inventory.*`), spellbook (`spellbook.*`), examine windows (`examine.*`), area map & minimap (`map.*`), dialog (`dialog.*`), chat/snippets (`chat.*`, `snippets.*`), quickbar (`quickbar.*`), action queue (`actionqueue.*`) and effects list (`activeeffects.*`) except their session-only `preview`, nameplates (`nameplate.*`), combat text (`combattext.*`), radial menu (`radial.*`), FPS readout (`fps.*`), NUI (`nui.*`), plus component policy keys (`*.skin.*`, `map.marker.*`, `map.overlay`, `map.ping`, `map.time`, `daynight.server`).
- **Controls:** server hotkeys (`hotkeys.enabled=0` only — see below), photo mode (`photo.enabled=0` / `photo.*`; the old `free.*` keys still work and hold the same settings), Interact (`interact.*`), Tab-target (`tabtarget.*`), camera modes (`chase.*`, `topdown.*`, `driving.*`), and `actioncam.*`.

## What stays the player's own

Servers cannot override:

- **General** and **Audio** settings (`general.*`, `sound.*`).
- **Restart-only (`[restart]`)** settings, hardware quality ladders (`quality.*`, `mdl.*`, `models.*`, `dbtiles.*`), saved window coordinates/state (`*.x`, `*.y`, `*.placed`), and local diagnostic keys (`nui.cardfile`, `ui.customname`, `hotkeys.keydiag`, etc.).
- **Forcing hotkeys or map exploration assists on:** A server can turn `hotkeys.enabled` and exploration-assist map knobs (`map.minimap`, `map.coords`, `map.trail`, `map.clickwalk`) **off (`0`)** or release them, never force them on against a player's preference. `map.lock`, `map.clickthrough`, and `map.minimapkey` stay strictly the player's own.

## Volumetric fog (`vfog.*`)

| Key | Type & range | Default | What it sets |
| --- | --- | --- | --- |
| `vfog.enabled` | bool (`0` / `1`) | `0` | Enables volumetric fog (replaces classic fog ramp) |
| `vfog.haze` | float `0`–`0.9` | `0` | Near-air haze catching sun shafts and lamp glow |
| `vfog.sun` | float `0`–`1` | `0.5` | Contrast of sunlight shafts through the fog |
| `vfog.lights` | float `0`–`4` | `0.15` | Brightness of point lights and torches in fog |
| `vfog.reach` | float `0`–`1` | `0.1` | Reach-based light intensity falloff weighting |
| `vfog.sky` | float `0`–`1` | `0.5` | Mix from area fog color (`0`) toward sky color (`1`) |
| `vfog.aniso` | float `0`–`0.9` | `0.4` | Forward scattering toward light sources |
| `vfog.height` | float `0`–`0.2` | `0.08` | Vertical density falloff (`/m`) |
| `vfog.floor` | float `-20`–`50` | `0` | Height relative to player feet where haze begins thinning (`m`) |
| `vfog.noise` | float `0`–`1` | `0.6` | Patchiness of fog density |
| `vfog.noisesize` | float `2`–`64` | `16` | Patch scale (`m`) |
| `vfog.wind` | float `0`–`8` | `1.5` | Drift speed along area wind (`m/s`) |
| `vfog.top` | float `2`–`100` | `15` | Height above the player's feet where fog starts thinning into sky (`m`); areas with fog ending past 60 m raise it automatically |
| `vfog.aerial` | float `0`–`1` | `0.5` | Thin distance haze above the fog bank that fades hills, treetops and the low sky |
| `vfog.farview` | float `0`–`1000` | `300` | Distance (`m`) out to which things rising above the fog bank stay drawn; `0` cuts at the fog's end |
| `vfog.temporal` | float `0`–`0.98` | `0.9` | Temporal smoothing blend factor |
| `vfog.lightshadows` | bool (`0` / `1`) | `1` | Lamp shadow casting through volumetric fog |
| `vfog.quality` | `low` / `medium` / `high` / `ultra` | `medium` | Grid resolution (usually best left to the player's hardware) |

## Air & ground mist (`air.*`)

| Key | Type & range | Default | What it sets |
| --- | --- | --- | --- |
| `air.enabled` | bool (`0` / `1`) | `0` | Enables Air particles and ground mist |
| `air.place` | `auto`, `none`, `crypt`, `city`, `forest`, `meadow`, `desert`, `frost`, `ash`, `swamp`, `coastal` | `auto` | Atmospheric preset for the area |
| `air.dust` | float `0`–`2` | `1` | Floor dust density multiplier |
| `air.<effect>` | bool (`0` / `1`) | `1` | Individual effect toggles: `floordust`, `haze`, `mist`, `wisps`, `streaks`, `windwaves`, `motes`, `pollen`, `leaves`, `sand`, `frost`, `embers`, `spores`, `spray` |
| `air.quality` | `low` / `medium` / `high` | `medium` | Particle and wind detail level (usually left to the player) |

!!! note "When server-held `air.*` takes effect"
    Server-held `air.*` changes apply on the **next area entry**, while the player's own `air.enabled` toggle acts immediately. See [Air and Ground Mist](../assets/air-and-ground-mist.md).

## Fluid water (`water.*`)

| Key | Type & range | Default | What it sets |
| --- | --- | --- | --- |
| `glass.enabled` | bool (`0` / `1`) | `1` | Draws materials whose `.mtr` says `CxTransmission` as [glass](../assets/mtr-additions.md#glass) |
| `water.fluid` | bool (`0` / `1`) | `0` | Enables GPU fluid water simulation (waves, wakes, caustics, foam, splashes, submersion wetness, underwater optics) |
| `water.fluid_materials` | bool (`0` / `1`) | `1` | Simulates the water whose `.mtr` says `cx_fluid_enable 1` while `water.fluid` is `0` |
| `water.fluid_quality` | `low` / `medium` / `high` | `medium` | Ripple grid, solver substeps, splash cap, and mesh density (usually left to the player's hardware) |
| `water.splashes` | bool (`0` / `1`) | `1` | Ballistic water droplets, shore spray, and landing puddles |
| `water.spills` | bool (`0` / `1`) | `1` | Fluids poured by the models of `cx_fluids.2da`; `0` draws those models instead |
| `water.blood` | bool (`0` / `1`) | `1` | Hits in combat throw blood that stains the ground and the weapon, and the wound drips for a while; `0` shows the game's own splash instead |
| `water.wet_lens` | bool (`0` / `1`) | `1` | Camera wet-lens droplets and runoff streaks after surfacing |
| `water.caustics` | float `0`–`2` | `1.0` | Underwater refracted caustic brightness (`0` = off) |
| `water.foam` | float `0`–`2` | `1.0` | Shore, obstacle, wake, river, and breaking-wave foam intensity (`0` = off) |
| `water.clarity` | float `0.2`–`3` | `1.0` | Water clarity / light absorption depth (`0.2` murky, `3.0` crystal clear) |
| `water.area` | string (resref) | `""` | Optional template area resref for instanced areas (`CreateArea`/`CopyArea`) so they inherit `cx_water.2da` rows |

See [Fluid Simulation](../assets/fluid-simulation.md) for `cx_water.2da` per-body overrides, `placeables.2da` (`CxBuoyancy`), per-instance `CxBuoyancy`, and `.mtr` fallback flow parameters (`cx_fluid_*`, `texture12`).

## Color grading LUTs (`lut.*`)

| Key | Type & range | Default | What it sets |
| --- | --- | --- | --- |
| `lut.enabled` | bool (`0` / `1`) | `1` | Enables 3D color LUT grading |
| `lut.name` | string (resref or `none`) | `""` | Active global 3D LUT resref (`.txt` Adobe `.cube` or `.tga` strip/Hald CLUT) |
| `lut.strength` | float `0`–`1` | `1` | Blend strength of the active LUT |
| `lut.fade` | float `0`–`10` | `0.5` | Crossfade duration in seconds when switching LUTs or entering another area (`0` = instant) |
| `lut.area.<area_resref>` | resref, `none`, or JSON | — | Per-area LUT policy rule (`{"resref":"lut_crypt","strength":0.85,"fade":1.0}`); overrides global `lut.name` and `cx_lut.2da` while the player is in `<area_resref>` |

Servers can also ship a static `cx_lut.2da` table (`Area`, `Lut`, optional `Strength`, optional `Fade`, `*` for module default) in a hak or NWSync so per-area LUTs work with no scripting at all. See [Color Grading (3D LUTs)](../assets/color-grading-luts.md) for supported formats, creation workflows, precedence, and scripting examples.

## Snow on the ground (`snow.*`)

These are the server's own keys, not player settings: nothing in `/settings` changes them, and the player's **Snow cover** slider still scales the result.

| Key | Type & range | Default | What it sets |
| --- | --- | --- | --- |
| `snow.ground` | JSON | — | The snow wherever the player is (interiors only while it snows in them) |
| `snow.area.<area_resref>` | JSON | — | The snow in one area (up to 256 areas); comes before `snow.ground` |

The JSON object may hold any of `cover` (`0`–`1`), `seed` (whole number), `wind` (degrees it blew from, clockwise from north), `roads` (`0` buried – `1` clear), `condition` (`0` powder – `1` crust) and `melt` (`10`–`86400` seconds), as in `snow.area.ar_pass={"cover":0.95,"roads":0}`. What you leave out is automatic. An empty value releases the key.

Servers can also ship a `cx_snow.2da` table (`Area`, `Cover`, `Seed`, `Wind`, `Roads`, `Condition`, `Melt`) with no scripting at all. See [Snow Cover](../assets/snow-cover.md) for the table, the order the two are read in, and snow that lies where none is falling.

## UI & tooltips (`ui.*`)

| Key | Type & range | Default | What it sets |
| --- | --- | --- | --- |
| `ui.stocktips` | bool (`0` / `1`) | `0` | Draws tooltips on stock game windows (inventory, containers, stores, spellbook, character sheet, quickbar, HUD buttons) with CX's font, inline `<cRGB>` colours, look, and fade timings instead of the game's built-in bubble |
| `ui.tipdelay` | float `0`–`2` | `0.45` | Seconds the pointer rests on an element before a CX tooltip shows |
| `ui.tipfadein` | float `0`–`1` | `0.12` | Seconds a CX tooltip takes to fade in (`0` is instant) |
| `ui.tipfadeout` | float `0`–`1` | `0.15` | Seconds a CX tooltip takes to fade out after the pointer leaves (`0` is instant) |
| `ui.areaswap` | `0`–`6` | `0` | What shows between two areas in place of the loading screen: `0` the game's own, `1` Mist, `2` Tiles, `3` Sketch, `4` Embers, `5` Fade, `6` Just load. A player who picked Just load keeps it whatever you hold |

## Single-player area variables and Moonglow plugin

In single-player or locally hosted modules, an area's `.git` `VarTable` can hold settings directly as local variables named `cx.<knob key>` (the prefix is case-insensitive):

- **Types:** switches are `int` (`0` / `1`), dials are `float` (or `int`), and choices are `string`.
- **Common examples:** `cx.fog.enabled`, `cx.fog.extintensity` / `intintensity`, `cx.fog.extdensity` / `intdensity` (`0`–`3`), `cx.vfog.*`, `cx.air.*`, `cx.lut.name`, `cx.lut.strength`, and `cx.lut.fade`.
- **Snow:** `cx.snow.ground` is a `string` with the JSON of [`snow.ground`](#snow-on-the-ground-snow).
- **Whole-group rule:** naming any key of a group holds the whole group while the player is in that area — the master switch is held on unless named, and unnamed dials are held at their defaults. Quality presets (`vfog.quality`, `air.quality`) stay unlocked unless named.
- **Load-time snapshot:** CX reads variables from the `.git` when the area loads; script calls like `SetLocalFloat` at runtime do not reach the client. Invalid or unholdable variables appear under `refused:` in `/policy`.
- **Single-player only:** remote multiplayer clients never receive area local variables. On multiplayer servers, send holds via `cx_policy` or `PolicySet` on area entry instead.

**Moonglow Toolset plugin:** `moonglow/nwncx/` in the repository adds **Plugins → NWNCX:EE Area Settings...** (for Enhanced fog `cx.fog.*` and Volumetric fog `cx.vfog.*`) and a **Build → Verify Module** check. Install it by copying `moonglow/nwncx/` to `~/.local/share/moonglow/plugins/` (Linux) or `%APPDATA%\Moonglow\plugins\` (Windows), or pack it with `mg plugin pack`.

## Component properties

Alongside knobs, both `cx_policy` and `PolicySet` accept UI component properties such as `inventory.gold.visible=0`, `inventory.readonly=1`, `card.<key>=...`, custom component skins (`*.skin.*`), `daynight.server`, and [Area Map & Minimap](map-and-minimap.md) properties (`map.time`, `map.marker.<id>`, `map.overlay`, `map.ping`, `map.title`, `map.subtitle`, `map.click.route`).

For the exhaustive protocol spec and every component property, see [`docs/ui-policy-contract.md`](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md).
