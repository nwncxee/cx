# Snow you stand in (plugin `snow`)

Lying snow with real depth: a layer of its own over the walkable ground, carved by the footprint field, thinned toward
walls, water and shelter, and ploughed into furrows by bodies wading through it. It used to be built into CX
(`weather.snowlayer*`); it is now the native plugin in `plugins-src/snow/`, and CX keeps only the three services it
reaches CX through.

## Settings

Under Graphics > Plugins > Snow you stand in, saved as `plugin_snow.<key>`:

| key | row | kind | default | tier | notes |
|---|---|---|---|---|---|
| `standin` | Snow you stand in | toggle | on | advanced | was `weather.snowlayer` |
| `depth` | Snow depth you stand in (cm) | slider 0–40 step 1 | 15 | advanced | was `weather.snowlayerdepth` |
| `buildtime` | Snow depth build-up time (s) | slider 60–7200 step 60 | 1200 | advanced | was `weather.snowlayertime` |
| `slot` | Server snow depth slot | choice Off, 1–16 | 5 | user, per server, server may hold | was `weather.snowlayerslot` (chat only, default 0) |

`slot` is the `SetShaderUniformInt` slot a server sends the area's snow depth on, in cm. It is kept per server address,
so each server the player visits remembers its own slot, and a server may hold it through `cx_policy` under
`plugin_snow.slot`. Off keeps the depth local (`depth` and `buildtime`). The default is 5 (`SHADER_UNIFORM_5`): on a
server that sends nothing there, the slot reads 0 cm and no layer stands until the player picks Off.

Commands: `/snow` says the layer's depth, its ground map and what the server holds; `/snowcheck` runs the plugin's own
checks (the raster, settle and lift of the ground map, the rings, the fill and the server follow, the furrow, and the
stages it hands over).

## Services

### cx.weather (v1) — `sdk/services/cx_weather.h`

Read-only weather: `state()` (precipitation kind and density, the wet, snow and ice shown, the cover knob, the area
wind, the on/interior/tileset flags) and `scriptable_int` / `scriptable_float` (NWScript's shader uniform slots 1..16).
No temperature or season: CX reads no such engine value.

| point | context | fires |
|---|---|---|
| `cx.weather.surface` | `CxWeatherSurfaceCtx` | once a frame as the lying weather integrates; an AFTER may raise `snow` (the cover) |
| `cx.weather.edge` | `CxWeatherEdgeCtx` | the lying weather cleared at an area edge, or an area load returned / the player was placed |

### cx.snow (v1) — `sdk/services/cx_snow.h`

What other systems read: `set_depth` / `depth`, `set_grass_buried` (the grass culls that share by rank), and
`provide` / `depth_at` (snow over a world point, answered by the providing plugin). The ground the layer stands on, cold:
`ground_serial`, `ground_scene`, `ground_cell`, `ground_cells`, `walk_faces` (each walkmesh cell's own faces, with its
surfacemat row) and `tile_tris` (the drawn tile triangles), plus `focus`. The footprint field, per footfall:
`track_press` and `track_bounds`.

| point | context | fires |
|---|---|---|
| `cx.snow.stride` | `CxSnowStrideCtx` | after each new footfall a creature makes (from the foot geometry, or the stand-in stamp) |

### cx.pass (v1; v2 adds the compute step) — `sdk/services/cx_pass.h`

A plugin's own Vulkan pass: `declare` (init only) names the pass, its insertion point, its GLSL (CX includes by name),
its inputs (`CX_PASS_LIT`: CX's lit world terms and, while lighting is on, the cluster light SSBOs), its data image's
sampler and its vec4 uniforms. Each frame CX calls the pass's `record` at its point; inside it `set` stages uniforms
and `draw` draws vertices with no vertex input. `image` hands over the data image, copied when its generation changes.

Insertion points: `after.deferred_lights` (after the deferred lights, the sky fog and the coverage layer, ahead of the
grass; draws into the lit scene colour testing and writing the scene depth).

Limits of v1: one pass per plugin per point, triangles without culling or blending, 16 vec4 uniforms, one 2D data image
(R32F, RG32F or RGBA32F, linear and clamped, unit 28), no G-buffer or normals as sampled inputs. A program that does not
build is logged once and its pass sits the session out.

## Seams in CX

- `managed/Alloy/AlloyRenderer.VkPasses.cs`: the plugin passes at `after.deferred_lights`, where the snow layer drew.
- `managed/Alloy/Pass/Weather.Surface.cs`: `cx.weather.surface` after the cover integrates; `cx.weather.edge` (cleared)
  where the arrival surface clears.
- `managed/Alloy/Pass/Weather.cs`: `cx.weather.edge` (arrived) after the area load and at placement.
- `managed/Alloy/Pass/Weather.Tracks.cs`, `Weather.Feet.cs`: `cx.snow.stride` after each new footfall.
- `managed/Alloy/Pass/GrassField.cs`: the grass reads `cx.snow`'s buried share.
- `managed/Alloy/Pass/Weather.SnowSeams.cs` holds the seams' bodies and the footprint field's press.
