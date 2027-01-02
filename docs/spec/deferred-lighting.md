# Deferred point lights (CX-188, ADR 0029)

The contract between the colour pass that WRITES the G-buffer and the compute pass that LIGHTS from it. The
lane format is `managed/Alloy/Shaders/cx_gbuf.glsl` and nothing else; this page says what each lane means and
what each side owes the other.

## What moves and what stays

Only the **point lights** move: the work `CxClusteredLightLm` (cx_lightfrag.glsl) and `CxFilmStatics`
(cx_material.glsl) do for an opaque or cutout fragment of the main view. Everything else the lit stage does
stays in the lit stage and still lands in the HDR target during the colour pass: sun and cascades, ambient,
the lightmap term at full strength, the probe, SSR records, weather, emissive, keyhole, fog, overlays.

Forward, unchanged by this contract:

- the probe capture (`uCapture == 1`) and the planar mirror (`uCapture == 2`);
- the blended class and the OIT-lists twin, water, grass, blades, particles, weather (step 5 slims their loop);
- `/alloy viz` modes (any `uViz != 0` draws with the forward program, so every debug view stays truthful);
- `light.deferred 0`, the A/B.

### The light record: fallback ground decals on a deferred surface

The deferred walk also stores its own answer per pixel -- `point` and `pointSpec` before the transfer weights,
the record's view depth (negative on a baked receiver) and the share of its baked term the movers took back --
in `GBuffer.TexLight` (`CxLightRecPack`, cx_gbuf.glsl). `cx_deferred_cs` writes every pixel of the rect (zero
where no walk ran) and `cx_moverapply` adds its debt.

Independent transparent meshes (hair cards, glass, veils, hosted content shaders) always evaluate local lights
with their own position, normal and material, even when their view depth sits near an opaque surface. Ground
decals normally fold into the underlying surface's albedo via `DecalLayer` before deferred lighting; only when
that fold layer is unavailable may a classified plain-lit ground-decal batch sample `uLightRec`, where depth
proximity (`CX_GB_RECORD`) and matching baked state decide whether the decal fragment reuses the surface's
record.

The deviation: a fallback decal's specular lobe is the surface's (rough, specularity and the specular colour
scale the record was walked with), and it takes no film highlights of its own -- the surface's show through it
at `1 - alpha`.

### Ground decals fold into the surface (`DecalLayer`, CX-273)

A ground decal is not lit at all. `AlloyRenderer.DbDecal` marks a lit, plainly alpha-blended (`SrcAlpha`,
`OneMinusSrcAlpha`), up-facing sheet on a static object with no self-illumination, env map or content vertex half (an
alpha-tested cover, even one drawing blended: a cover hides its ground's relief and material as well as its colour,
and a fold keeps both -- see washes below); the blended run puts those first, and before the opaque pass `DecalLayer` draws them with the lit stage built as
`CX_DECAL_WRITE`, which stops at the albedo. Ground decals are excluded from `CasterPass` (`DbCastAdmission`), because
the opaque ground beneath them already casts shadows and sloped tileset sheets whose quad diagonals cross the ground's
would otherwise shadow the terrain they decorate. A fragment lying on the prepassed surface (`CxDecalOn`: at most
0.1 m above it for non-tile decals/surfaces, `CX_DECAL_TOL_M`, or 0.5 m for tileset sheets/surfaces, `CX_DECAL_TILE_M`,
because rural slope roads bridge opposite terrain quad diagonals by up to ~0.46 m; plus 0.005% of view depth, measured
as height off the surface so a grazing view does not stretch it;
one-sided, so a surface standing over the decal -- a foot on it -- is never taken for its ground; the writer allows 0.1% of view depth under the surface, because it cannot tell whose surface it is) over-blends `albedo * coverage` into an RGBA16F layer whose alpha is the share
of the surface left showing, and writes an RG32F pair under `MIN`: the prepass depth it was judged on, and the
nearest decal's view depth. Every other fragment is discarded there. In the opaque pass, the cutout pass and the
wash interiors, a fragment the nearest decal lies on (`CxDecalOn` again, this surface against that decal depth;
a tileset's own surface, `emi.w = 1`, takes a decal up to 0.1% of view depth under it, `CX_DECAL_DIP`, and up to 0.5 m
above it, `CX_DECAL_TILE_M`, because tilesets cut road and splotch sheets coarser than their ground and they dip millimetres under it or bridge opposite diagonals on slopes, and any other
surface keeps 0.005% under and 0.1 m above, so a rug lying on a road never shows the road on top of itself and a floating slope sheet never paints over a creature or placeable beneath it)
folds the layer into its albedo (`albedo * a + rgb`) before anything is lit (the ground itself stays where the
sheet was laid on it: a part of a tile whose model carries a ground sheet, `AlloyRenderer.DbDecalGround`, draws its
authored triangles at every distance and joins no `TileHlod` proxy, because a simplified run lifts the ground
centimetres over a sheet authored 1 cm above it), so the decal takes the surface's
normal, material, sun and local shadows, lightmap, SSR, wetness and point lights by being that surface. A cutout
or wash interior drawn over the prepassed ground (a tileset's grass rim along a road) therefore shows the decal
rather than covering it. The blended pass draws the decal batches again and drops exactly the fragments the layer
took (`uDecal == 2`, the same `CxDecalOn` on the same prepass depth), so a sheet that only partly lies on the
ground keeps the rest as before.

The deviations: the decal has no specular, roughness or normal of its own (the surface's stand); no 0.2 alpha
discard on a blended-class decal (the layer takes the whole graded edge); a surface lying under the nearest decal
at a pixel takes every decal folded there, even one that in fact lies below it; a decal over an unlit surface is
lost at those pixels.
`/alloy viz 53` shows what each surface folded. The layer is not drawn into the probe capture or the mirror.

### Sheets that are not decals draw as washes

A see-through sheet (every triangle within 45 degrees of horizontal or of the first triangle's plane, judged off
the triangles, so a decal hung on a wall counts) that
is not a ground decal -- alpha-tested, refused by `DbDecal`, or a cover meant to hide what it lies on -- keeps
its own surface and lighting, and is drawn as a **wash** (`AlloyRenderer.DbWash`): pulled toward the eye by a
fixed fraction of its distance (`WorldDepth.EyePull`, 2^-16, added to clip z by `WorldDepth.Pull`), so it does
not z-fight the surface it lies on (content lays these at +1 cm, a quarter of the stock ones at exactly 0). The
pull has no slope term, so a sheet buried 1 cm under the ground stays hidden at any pitch out to 655 m. A wash
drawn against its own prepass depth (an equal test) is not pulled; the highlight mask pulls a wash as the colour
pass does, so its test meets the depth that pass wrote. An alpha-tested wash whose diffuse measures
graded alpha draws in the blended class, as
vanilla draws its alpha-tested bucket (blend and the 0.2 test together): drawn hard, its edge showed the colour
the texture keeps under alpha 0, white on many decal sheets. A blending wash that is not a decal is
**split** (`AlloyRenderer.WashSplit`): its fully covered texels (coverage times part alpha at least 0.99,
`uSolid`) draw solid with the cutouts through the deferred twin (the wash split, the `washes` GPU
term); the rest blends, drawn under `GL_LESS` so every interior fragment meets its own depth and is dropped
unshaded. A forward-lit blended fragment costs several opaque ones, and these sheets cover much of a town's ground. Only static objects' sheets are washes, and
never a coverage or env-mapped material or a posed mesh. `[decals] flat sheet ... draws as a wash` in `cx.log` names the first 64 a
session with the reason each is not a decal.

### The forward consumers' slim walk (`CX_LIGHT_LITE`)

A transparent or per-vertex receiver compiled the whole of `CxClusteredLightLm`, which exists for a baked
opaque surface. Step 5 brackets that function: a stage head that sets `CX_LIGHT_LITE` before including
`cx_lightfrag` gets a slim body with the same signature and the same per-light arithmetic, and every other
program -- the forward opaque lit stage, its deferred twin, the compute pass, the bake -- gets the full one,
unchanged. The nine heads that set it are the forward consumers of the walk, vertex and fragment both: grass
cards, grass blades, water, particles, weather drops and splashes. `RendererContract` asserts all nine set it
and that the lit head does not.

What the slim body leaves out, and why it is not a behaviour change:

- **the baked-receiver half** -- the hot-light branch, its 16-sphere mover ray test, `CxMoverOwe` and the
  mirror walk of baked statics. Every call arrives through `CxClusteredLight` or `CxClusteredDiffuse`, whose
  `baked` is 0, so `inPages` is false and none of it was reachable; `lmSub` is 0 by construction.
- **the glossy mirror candidate** (`light.hidden`, the one extra tap after the loop). None of these programs
  uploads `uLightOcc`, so it reads `(0, 0)` and `CxGlossy` is already false at all of them -- water included,
  whose roughness would otherwise qualify.
- **the two-candidate shadow cap and its filter.** The slim body gives *every* shadowing light one hardware
  tap (`CxLocalShadowQ(..., soft: false)`, which folds the blocker search and both Vogel discs out of the
  inlined body) -- the full walk's own `shadow.cap 0` path, measured cheaper than two PCSS candidates.
  `/shadow cubedist`, `/shadow floor`, the per-slot fade, `light.relevance` and the program's own
  `uLocalCubes` (`/particles shadows 0`, the grass shadow knob) all still apply, term for term.

The look deviation is the shadow edge: a point-light shadow on grass, water, a particle or a raindrop is a
hardware tap rather than a contact-hardened disc, so it has no penumbra. Against that, the cap's evicted
lights were drawn *unshadowed* and are now shadowed, which is the larger difference and the correct one.

There is no `light.lite` knob. A `#define` cannot be toggled live, and the uniform branch that could would
keep the full walk's registers allocated in the very programs the step exists to free -- the same reason
`cx_ownlit_synth` does not branch into the walk for its viz modes.

### Deferred OIT foliage lighting (`light.oitfoliage`, CX-786)

Stock-shader soft-alpha foliage (`WashFoliage`) accumulates overlapping leaf cards in the weighted-blended
OIT pass. Lighting every overlapping card in `LitBlended` repeats sun shadows, point lights, sky view, rain
wetness, and fog once per layer. With `light.oitfoliage 1` (the default; chat-only A/B toggle), eligible
batches instead accumulate weighted surface properties and are lit **once per covered pixel** before OIT
resolve:

- **Classification (`AlloyRenderer.FoliageOitEligible`)**: stock-shader (`!IsContent`), lit, textured,
  non-PLT, non-env-mapped, non-emissive, bare-matte (`amb == dif`, no specular/roughness/height/illum/env/AO/
  no-shadow/no-wet maps or authored PBR overrides) `SrcAlpha`/`OneMinusSrcAlpha` soft-alpha bodies whose solid
  interiors (`>= 0.99`) still split into the deferred G-buffer like `WashBody`. Normal maps (`CX_SLOT_NORMAL`),
  area-border (`CX_SLOT_BORDER`), and no-snow flags remain eligible.
- **Accumulation (`ProgId.LitOitFoliage`, `CX_OIT_FOLIAGE`)**: when a frame has at least one eligible
  `WashFoliage` batch (and neither snow nor `/alloy viz` nor `/weather viz` is active), the OIT accum pass
  attaches two zero-extra-VRAM aliased `Rgba16F` targets alongside `oAccum` (`AliasLanes.Wide`) and `oReveal`
  (`AliasLanes.Second`): `oFolAlbedo` (`AliasLanes.Record`, weighted linear albedo and sum of weights `wa`) and
  `oFolNormal` (`AliasLanes.Narrow`, weighted world normal and `vDepth * 0.0625 * wa`). `LitOitFoliage` masks
  off `oAccum`; non-foliage OIT batches (`LitBlended`, `Fullbright`, custom shaders) mask off `oFolAlbedo` and
  `oFolNormal`. Both write the shared `oReveal` target and honour `uOitDepth` (`CX_OIT_BURIED`).
- **Once-per-pixel compute lighting (`cx_oitfol_cs.glsl`, optional `CX_WALK_WAVE 1`)**: runs right after
  `oit accum` and before `oit resolve`. Tiles with no foliage pixels return immediately after the workgroup
  reduction. Covered pixels reconstruct `worldPos` from the weighted linear depth (`ndcZ = uProj[3].z / viewDepth
  - uProj[2].z`), normalize the weighted normal, evaluate rain wetness, sun + 1-tap sun shadow, tile-cached
  point lights + baked tile-light volume (`uLightVol`) + 1-slot cube shadow, ambient + `CxAmbientShape` +
  `CxSkyView`, matte env reflection, area border haze, scene + volumetric fog, and optional display-space
  encoding (`uDisplayBlend`), then add `vec4(lit * wOut, wOut)` into `uAccum` (with `ImageUse.Storage`). Both
  `VkOitResolveCompute` and graphics `VkOitResolve` then composite foliage and forward blended layers together
  with exact shared revealage.
- **Stand-downs**: frames with zero `WashFoliage` batches keep the 2-attachment `VkTargets.Oit` pass unchanged;
  snow frames (`hasSnow || Weather.Viz.V != 0`), captures, `/alloy viz != 0`, `light.oitfoliage 0`, custom
  shaders, and overrides of `cx_ownlit_fs` that drop `oFolAlbedo` fall back cleanly to `LitBlended`.
- **Deviations**: overlapping leaf cards at a pixel share one weighted-average surface normal and linear depth
  for lighting/shadows/fog rather than lighting each card independently; bare-matte roughness (`0.55`) and
  specularity (`0.04`) are fixed on eligible batches; rain wetness uses single-tap cover exposure rather than
  the multi-tap Vogel disk.

## Frame order

`DepthPrepass -> AmbientOcclusion -> OpaqueOwned -> SkyOwned -> CutoutOwned -> DeferredLights -> CoverageOwned -> GrassOwned -> Reflections -> ...`

`DeferredLights` is one pass and two dispatches: the shadow record (`DeferredShadows`, `cx_defshadow_cs`) and then
the light walk (`DeferredLights`, `cx_deferred_cs`), each with its own GPU term.

- The frame clears G0 to zero before the opaque batches. G1 and G2 are never cleared: G0's flag byte
  gates every read. G3 is cleared to zero too: a pixel no twin covered reads as bare ground with no layer of its own.
- G3 (R32UI, COLOR7) is attached only on a frame something reads it. Bits 0..7 are `cxWxStand`, the water standing over
  the surface: the rain splash reads it at each landing point after the walk, so a crown thins where a puddle has formed.
  Bits 8..31 are the pixel's own layer, which the walk and the sun read (see The pixel's own layer). It has
  memory of its own and no alias lane, because the splash may draw after the frame's resolve.
- `OpaqueOwned` and `CutoutOwned` attach G0..G2 at COLOR4..6, and on Vulkan G3 at COLOR7 (draw buffers `{0, NONE, 2, 3, 4, 5, 6}`
  while Ssr's records are attached, `{0, NONE, NONE, NONE, 4, 5, 6}` otherwise) and detach after
  `CutoutOwned`. A prepassed batch draws at `GL_EQUAL`, a non-prepassed one at `LEQUAL` with depth writes, so
  the nearest writer wins either way. The sky draws between them and writes no G-buffer: its pixels keep G0 = 0.
- A content pair (CX-303) draws through its own deferred twin: the pair's program text under the same two defines.
  Its fragment half's surface body only edits the surface inputs, so it writes the G-buffer like any other; a pair
  that edits the lit colour or lights itself has no twin and draws forward. A post body that only sets its alpha and
  cuts on it is no such edit: the twin runs it ahead of the lights, the way the depth twin does. Nor is light a stage
  adds after its own `ComputeLighting()` call: the twin carries it as self-illumination. A plain-blended
  content part whose pair has a twin splits the way a wash does (`Issue.SplitsSolid`), with no pull toward the eye: its
  fully covered texels draw through the twin and the rest blends.
- A forward draw in those passes (a content pair with no twin, a viz batch) writes no G-buffer
  and can land on a pixel a twin already wrote. The record carries the twin's view depth; the reader drops it when the frame's depth no longer
  agrees within `CX_GB_RECORD` (Ssr's record test) plus `CxGbufDepthSlack`. The slack is the smaller depth step to each axis's two neighbours, so a grazing floor's slope is
  allowed and a silhouette's jump is not. The depth the deferred pass reads is the depth buffer AFTER
  the cutout pass -- the prepass plus any colour-pass writes -- and the tile depth bounds come from it too.
- `DeferredLights` runs after the last writer and before grass, whose root blend copies the lit frame under
  each blade. SSR traces after it, so reflections see lit surfaces.

## The twin

The lit fragment stage compiled with `#define CX_DEFERRED` (and `CX_GBUF_OUT` for the outputs) is the
**deferred twin**. The pass picks it for an opaque or cutout batch when `light.deferred` is on, the view is the main
perspective one and no `/alloy viz` mode is live (`AlloyRenderer.VkPasses`). It:

1. skips `CxClusteredLightLm` and `CxFilmStatics` (`point`, `pointSpec`, `lmSub`, film all zero) -- the loop
   code is compiled out, not branched over: its registers are the reason this exists;
2. keeps the lightmap term `lm` at full strength (no hot-light debt: the compute pass takes that back);
3. writes the G-buffer through `CxGbufWrite`, setting `CX_GB_DEFERRED` on every pixel it covers.

A content override of `cx_ownlit_fs` that does not call `CxGbufWrite` cannot be a twin: the extender checks
the compiled text, and `light.deferred` stands down for the session with one loud log line naming the
override. It is never silently half-deferred.

The twin is also built for frames with less on their surfaces (`cx_core::alloy::shader::surfaces`): dry ones, rain without
snow and snow without rain, each without the code for the rest and for spilled fluid, blood and the wet of a swim. The
registers are the reason again. Rust names the cut a frame may draw with, and only while every term it lacks is exactly 0; a
batch in which somebody is wet or bloody takes the whole twin. A cut is compiled off the frame the first time one could draw
with it, and the whole twin draws until it is there. A GPU golden (`SurfaceCutsSelfCheck`) draws one scene with both and lets
no pixel differ, and `check-shaders.py` (`check_cuts`) fails when the stage reads weather or fluid that no define covers.

## Lane semantics

The compute pass must reproduce, at every pixel the twin covered, exactly the change the forward loop's
results made to the finished pixel. The forward lit stage is LINEAR in those results up to the fog (see
Known deviations), so the twin writes the derivatives:

| lane | meaning |
|---|---|
| `N` | the shading normal handed to `CxClusteredLightLm` |
| `rough`, `spec`, `fresnel` | the loop's `rough`, `specularity`, and `cxFresnel` at the call |
| `coat`, `coatRough` | `cxCoat`, `cxCoatRough` |
| `specC` | `cxF0` under the modern model, the specular colour under the engine's: the one colour each model's lobe reads. The reader rebuilds `cxSpecScale` from it with the lit stage's own `CxSpecScaleOf(specC, N.V, rough, coat)` instead of storing the product. On a pixel of strands with a second band it is that band's colour, and the surface's F0 is `spec` in every channel |
| `slot` | the draw's ownership slot. The reader fetches what is per draw rather than per pixel by it: `cxSheen`/`cxSheenRough` (`CxSheenOf(uDraw[slot].ext1)`, where the pixel has no layer of its own), `lmTexel` and `lmPick` (`uChart[slot]`) |
| `flags` | `CX_GB_DEFERRED`; `CX_GB_BAKED` (the loop's `baked`); `CX_GB_ONMOVER` (`onMover`); `CX_GB_FILM` (the `CxFilmStatics` gate: `wxFilm > 0 && baked && cxCoat > 0 && !CxGlossy(rough)`, a glossy base's mirror pass taking every static itself); `CX_GB_NOSHADOW` (`cxRecvShadow == 0`); `CX_GB_STOCKLOBE` (`cxModern == 0`: the engine's grazing forms); `CX_GB_NORMALMAP` (`cxFragNormal`: a normal-mapped fragment, where the softened N.L stops at the terminator) |
| `diffT` (Wd) | d(final pixel) / d(`point`): albedo x matDiffuse x kd x coatT x wxTransmit x dirOcc, plus the couplings through `diffuse` (the legacy env pattern's `(ambient + diffuse) * pat`, the coat probe's `(ambient + diffuse) * cenv`), x keyhole x fog transmittance (`1 - CxFogRevealFactor`, the ramp the pixel took) |
| `specT` (P) | d(final pixel) / d(`pointSpec`) = d/d(film): dirOcc x the ghost divide (`1/partA`, the part's own alpha `rot.w`, never the texture's coverage) x keyhole x fog transmittance (`1 - CxFogRevealFactor`, the ramp the pixel took) |
| `lmLum` | luminance of the undimmed `lm` (the `lmSub.x` denominator); 0 on an unbaked pixel |
| `lmShare` (L) | the full contribution of `lm` to the final pixel (its diffuse through Wd and its lobe through P), so the debt is `final -= L * min(lmSub.x / lmLum + lmSub.y, 1)` |
| `lmMover` | `CxLightmapMover(chart.rec, vChart)` |
| `viewDepth` | the twin's linear view depth, `1 / gl_FragCoord.w` -- the record's ownership test |
| `ambT` (Wa, G2.y) | d(final pixel) / d(`cxAmbWalk`), the walk's ambient-class lights: they join `ambient` before matAmbient and the occlusion, so Wa is albedo x matAmbient x occl x kd x coatT x wxTransmit, plus the same couplings as Wd, x keyhole x fog transmittance. No dirOcc and no matDiffuse |
| `surfFade` (G2.x) | `cxSurfFade`: the geometric normal and stock's per-light surface fade (`fSurfaceFadeModifier`, `inc_lighting.shd:341`), which `CxPointLight` multiplies into each light's wrapped N.L; 0 on a surface with no normal or height map. The reader sets `cxSurfFade` from it before the walk and the mover debt |
| `water` (G3, bits 0..7) | `cxWxStand`: the water standing over the surface, 0 none to 1 the puddle-depth setting. Read by the rain splash, not the walk |
| `cxGbLayer` (G3, bits 8..31) | the pixel's own layer: its kind in two bits, then 22 bits of that kind's (below) |

### The pixel's own layer

A material's layers are its draw's: one record for the whole surface. A content stage may set them for each pixel, and G3
carries what the record then cannot say. It also carries what a material is marked as, skin or strands of hair, whether its
words say so or its stage does. A pixel is **one kind**, which is why the kinds share the word:

| kind | bits 10..31 |
|---|---|
| 0 none | the draw record's layers, as ever. A stage that sets none writes this, and a cleared pixel reads as it |
| 1 cloth | the sheen: linear colour, 5 sqrt-coded bits a channel, then perceptual roughness in 7 (`CxGbClothPack`, `CxGbClothOf`) |
| 2 skin | its strength, softness and thinness, 7 bits each (`CxGbMarkPack`, `CxGbMarkOf`). It has no sheen, whatever its record says |
| 3 strand | bits 10..18 the way the strands run, 512 steps of a whole turn; 19..22 their strength, 15ths; 23..28 the bands' perceptual roughness, 63 steps from 0.25 to 1; 29..31 the second band's strength, 7ths (`CxGbStrandPack`, `CxGbStrandOf`). No sheen either |

The clear coat needs no kind: G0 carries `coat` and `coatRough` per pixel already. A content stage sets either layer under
`CX_LAYERS` (`docs/shader-overrides.md`); its program is then built with `CX_CONTENT_SHEEN` or `CX_CONTENT_COAT`, and the
twin writes kind 1 only where the stage changed the sheen its material has. Under `CX_SKIN` it sets skin, its program is built
with `CX_CONTENT_SKIN`, and the twin writes kind 2 wherever `cxSkin` is over 0.

A material's own mark is in its draw record, in the four numbers that are the sheen's for cloth (`ext1`): the whole part of the
last is the kind, 2 or 3, which no sheen's roughness reaches, and the rest is the kind's numbers
(`cx_core::alloy::db::kind`, `CxGbMark`). `CxSheenOf` answers none for such a record. A material with the words of two kinds is
strands before skin and skin before cloth, and `cx.log` says so once. Strands keep strength, perceptual roughness and the angle as
a share of a turn in the first three and the second band past the 3. A stage that sets strands goes before the mark, and a pixel
whose strands have no strength, or no texture coordinates to run along, is kind 0.

Strands (`CX_STRANDS`, `CX_CONTENT_STRAND`) are lit by `cx_strand`: two bands across them, which take the round lobe's place by
their strength. The direction is an angle in the plane of `N`, on two axes worked out from G0's own normal word
(`CxGbStrandAxes`). The writer and the reader both start from that word, and which of the two forms the axes take is told from
its whole numbers, so they cannot fall on different sides of a seam; where the axes turn over, the angle turns with them. It
takes a whole turn and not half a one because the second band lies to one side of the first. A strand pixel has no sheen. Its
`rough` rises toward `light.hidden`'s ceiling with the strength, so no lamp's mirror image is looked for in it, and the walk's
cone around the mirror direction does not cut the bands short. Under a second band `specC` is the surface's colour: hair is no
metal, so its F0 is the one number `spec`, and the other colour reader, the twin's own reflection, runs before the word is written.
A blended surface with strands does not take the light record of the surface under it, whose highlight is that surface's.

The walk, the film pass and the sun fetch the word only while `uLayers.x` (`CxDeferred`) is 1, which a frame sets when the
G-buffer pass draws a marked material (`Batch.Kinds`) or a content pair whose fragment half sets a layer
(`ContentPrograms.Kinds`). `uLayers.y` is 1 when one of them may be skin and `uLayers.z` when one may be a strand. G3 is
attached on such a frame in any weather; on a dry frame without one it stays out of the pass, and `uGb3` binds a zero stand-in.

The light of skin and strands is not in the ordinary walk, whose registers every pixel of a frame pays for. `cx_deferred_cs`
compiled with `CX_KIND_WALK` has it, and a frame with `uLayers.y` or `.z` runs that program in the walk's place
(`cx_core::alloy::pass::deferred::pick`). It is asked for on the first such frame. Should it not build, the surfaces keep the
light they have without a mark. The in-loop escape (`CX_SH_INLOOP`) is slow already and always has both. The sun pass and the
forward stages have no such program: they carry both behind branches in every frame. What the branches cost a frame without skin or
strands, and what either costs one with it, is not measured.

**Skin** (`cx_skin.glsl`, `cx_skinsun.glsl`). Every surface has a grey soft term round its terminator, `uSss`. On a pixel of skin
its strength's share of that term is left out (`cxLeak`) and `CxSkinLamps` adds the same light with a reach for each colour, in a
second walk over the pixel's light list that no other pixel takes. Each colour is normalised over the sphere, so the three send
back what the grey one does. It weighs a faint light as the walk does (`light.relevance`, `light.fullmodel`).

The shadow is asked in two ways, by which side of the surface faces the lamp:

- the side that faces it takes the visibility the walk took;
- the side turned from it lies in the surface's own shadow in every map. It is asked again at a point nearer the lamp, by 3 cm
  and as much as 30 cm more the further the surface has turned (`CxSkinDepth`): past the part itself, and short of a wall behind it.
  It is moved across the light's way as well (`CxSkinAside`), a texel of the coarser cube map or two of the cascade. A tap is as
  wide as the map's texels, and by the part's outline it would take in the lit side and draw a dark band along the shade's edge.

Light through a thin part is asked 3 cm nearer the lamp, whatever the angle, and only where the lamp's maps hold the part
(`CxSkinHeld`): a creature with no page in the movers' map would glow through its whole head. The two strongest lamps on the turned
side have these taps. Any other with a cube counts as behind a wall, and a lamp with no cube lets nothing through.

The sun is lit by `CxSkinSun`, in `cx_defsun_cs` or inline, by the same rule over the cascades. `CxSunShadowGate` keeps its
width: what skin adds past it has a lookup of its own.

The forward stage and the blended one have the same functions (`CX_KIND_LIGHT`), with the mark off the record or the stage and not
off G3. Glass, glow, foliage in the transparency layer and GUI parts have none of it. What skin costs on the GPU, and what the
longer forward program costs a frame without any, is not measured.

The compute pass then adds, per pixel:

    hdr.rgb += Wd * (acc - amb) + Wa * amb + P * (spec + film) - L * min(lmSub.x / max(lmLum, 1e-5) + lmSub.y, 1)

where `acc`, `spec`, `lmSub` are what `CxClusteredLightLm` returns, `amb` the share of `acc` its ambient-class lights make up (`cxAmbWalk`), for (worldPos, N, V, viewDepth, onMover,
rough, spec, baked, lmTexel, lmMover, lmPick), and `film` is `CxFilmStatics(...)` when `CX_GB_FILM` is set.
The sum is taken in two dispatches of `cx_deferred_cs`: the walk adds every term but `P * film`, and the same
stage compiled with `CX_FILM_PASS` adds `P * film` on the `CX_GB_FILM` pixels alone, only while
`weather.filmlights` is on and the ground is wet. The split is exact (the term is linear) and is there for cost: with the
film's light loop in the walk's program the pass ran 2.1 ms slower on the test area (`/alloy bench`, 2026-10-08).
worldPos is reconstructed from the prepass depth with the inverse of the JITTERED view-projection. The prepass and every
other pass over the world's surfaces draw through the unjittered one and move their viewport by the same jitter
(`cx_alloy::world::kind::surfaces`), which puts them at the same place and keeps two surfaces of one plane from taking turns in
front; a device whose viewport keeps under 8 sub-pixel bits draws them through the jittered one; viewDepth is the linear view depth (the forward stage's `vDepth = gl_Position.w`). At the
cluster-list phase (step 2a) this is bit-for-bit the forward loop's arithmetic on the same inputs.

## The light volume (`light.tilevolume`)

An ambient-class light (a tile light) adds `colour x attenuation` to `acc` and `cxAmbWalk` alike: no N.L, no shadow, no
view term, and never a share in the lightmap pages (the feed marks no ambient-class light static). The sum of the ones
that hold still is therefore a function of world position alone, so it is added up once into a 3D texture and each pixel takes one
sample of it, scaled by `uDayDim`, in place of walking those lights.

- **Which lights**: `LightVolumeSet` (`cx_core::alloy::pass::lighting`) bakes an ambient-class light once its position,
  range and colour have held still for 30 frames. One that changes or leaves the feed is out the same frame and waits
  four times as long before its next bake, up to 3600 frames, so a flickering light stays in the walk. A negative light is never baked.
- **The grid**: 0.4 m cells over the baked lights' reach, coarser (to 1 m) where that passes 8M texels (64 MiB of
  RGBA16F). An area that needs coarser still, or a device that refuses the image, keeps every light in the walk.
- **The records**: `AlloyLights.Upload` packs the baked lights at the back of the light table. The walk and the film
  dispatch take the count in front of them; every other reader (forward surfaces, water, fog) sees the whole table.
- **Blended surfaces** read the volume too (`light.blendvolume`, on by default). The blended lit stage's walk
  (`CX_BLENDED_LIT` in `cx_lightfrag`) still reads the froxel table, which names every light, so it steps over each
  record at or past `uLightVolLive` and adds one sample of `uLightVol` instead, on a frame whose deferred walk did the
  same. A see-through part's soft edge then takes its tile light the way the solid texels of the same part do, and a
  fragment no longer adds every baked tile light once per overlapping layer. `cx_lightbuild` is given the first baked
  index (`uVolLive`) and moves the volume's entries to the end of each of a froxel's two live runs, with their two
  counts in the low bytes of the second header word, so the walk steps over both runs whole instead of testing each
  entry: from far out a froxel covers many tiles and its list is mostly baked lights. The measurements are in the
  2026-12-16 note below.
- **The fill** is `cx_lightvol_c`, through `CxPointLight` itself, when the set, its grid or a term of the light curve changes.
- **Deviations from the walk**: the sample is trilinear, so a light's rim is smoothed over a cell; `light.fardist` does
  not fade a baked light with distance, and `light.relevance` does not drop it beside a brighter one.

On 2026-12-16, in a play session in an outdoor area with 412 lights, 384 of them were in the volume and the deferred
walk took 28, while the blended stage cost 1 to 4 ms of GPU time a frame at 2290x1240 on an RTX 3070 (10.75 ms in its
worst period). In the `perf-forestnight` showcase the same day, with 59 lights, the blended stage's light loop was 1.7 ms
of the 2.4 ms its accumulation pass cost. With every tile of the `perf-forest` scene given its four tile lights (298 in
the volume, 7 walked), the blended stage's median went from 2.32 ms with `light.blendvolume` off to 1.24 ms with it on,
its accumulation pass from 2.01 ms to 0.93 ms; in `perf-forestnight`, where 12 of the 59 lights are tile lights, the two
settings measured the same (2.41 and 2.44 ms). With the camera pulled out over the whole area (484 trees, the same 298
lights in the volume), the stage measured 5.41 ms with the knob off, 3.11 ms stepping over each baked entry one at a
time, and 2.60 ms once the froxel build gathered them (below); with no light loop at all it measured 2.21 ms.

## Where `lmSub` comes from (step 4)

The deferred stage defines **`CX_NO_HOT`**, so `CxClusteredLightLm`'s HOT branch is not merely unbranched but
absent: no 16-sphere `uDynMovers` ray test, no dyn-page taps for a static light on a baked receiver, no hot tap
cap, and `lmSub` comes back `(0, 0, 0)`. A hot static light behaves there exactly as a cold one. The tile
cull's own `CxTileHot` goes with it, so a tile no longer runs a 16-sphere loop per static light either. The
registers that branch cost every pixel of the dispatch are the reason it is a macro and not a uniform -- the
same argument `CX_LIGHT_LITE` makes for the forward consumers.

The debt is taken instead by two compute dispatches that run after `DeferredLights` over the same G-buffer:
**`cx_moverdebt`** at half resolution, which finds what the movers owe, and **`cx_moverapply`** at full
resolution, which subtracts it.

- `cx_moverdebt` runs 16x16 groups over the half-resolution rect. Each group builds its own world-space
  bounding sphere from the depth slab its pixels span, then culls every static light's mover spheres
  (`uDynMovers`, the table the forward walk's ray test reads) against it: a sphere is kept when the truncated
  shadow cone it casts under its light reaches that sphere. A tile holds up to `CX_DEBT_TILE_CAP` (96) kept
  (slot, sphere) hits and drops the rest.
- A pixel then ray-tests the kept spheres from depth alone, and only one a sphere shadows reads the G-buffer
  at all. A baked pixel taps the light's dynamic cube page once per covering light and takes the two
  quantities from `CxMoverOwe`:

      ch = CxPickChan(light.set, lmPick)
      ch < 4:  lmSub.y += lmMover[ch] * dfade * uLocalFade[slot] * (1 - vis)
      else:    lmSub.x += lum * dfade * (1 - mix(1, 1 - CxLocalBakedVis(...) * (1 - vis), uLocalFade[slot]))
      lmSub.x *= 1 - uLocalFloor

  It stores `owe = min(lmSub.x / max(lmLum, 1e-5) + lmSub.y, 1)` and the view depth it was found at, as
  `rg16f`.
- `cx_moverapply` reads the four `cx_moverdebt` texels nearest each pixel, weighted 9/16, 3/16, 3/16, 1/16 and
  again by how near each texel's depth lies to the pixel's own (`CX_DEBT_DEPTH`, a share of the view depth),
  so a shadow on the ground does not bleed onto a creature or a wall in front of it. On a baked pixel it then
  takes `hdr.rgb -= lmShare * owe` and adds `owe` into the pixel's light record, so a blended fragment lying
  on that surface reads the debt as well.
- `lightmap.movers 0` is the feature's A/B; `light.deferred 0` is the forward path, which computes the debt per
  fragment per light instead.

## Known deviations

- **The mover debt is one page tap per covering light at half resolution, not the forward loop's per-fragment
  cap.** The forward walk ranks hot lights per fragment and gives the strongest `shadow.cap` of them the soft
  dyn filter and the rest one hard tap; the debt pass gives every covering light the dyn page's own four-tap
  disc, and one texel of it answers for a 2x2 block of pixels.
- **`light.relevance` is not applied to the debt.** The loop drops a light whose share of the fragment's
  brightest falls under the cut, and reproducing that per pixel needs the cluster walk the debt pass exists to
  avoid. A relevance-culled hot light therefore still owes its creature's shadow: slightly too dark, never
  missing.
- **A tile past `CX_DEBT_TILE_CAP` drops the hits over it**, and a dropped hit is that mover's shadow missing
  from that tile's pixels. The cap is 96 (static light, sphere) pairs over a 16x16 block of one surface slab.
- **A forward decal over a deferred surface** reads the light record (`acc`, the ambient class inside it) and
  lights a tile light through its own diffuse weight, as every light was lit before the ambient class had its own.
  The record has no lane for the split; a decal's material colours sit close to the surface's.
- **Fog** mixes in display space (cx_tail's own ponytail on `CxReflOut`), so the transmittance in Wd and P is
  the linear approximation `1 - CxFogRevealFactor` (the fog-of-war reveal ramp where it applies). Same approximation Ssr already takes.
- **Display overlays** (noir, racial vision, targeting shape) apply after the fog in the forward stage. They
  are not linear in the lit colour; under an active overlay the deferred contribution misses it. Rare states;
  the A/B knob is the check.
- **worldPos** is reconstructed from the depth buffer, not interpolated: it carries the window-depth
  quantisation into V, the attenuation distance and the cube-shadow geometry. "Bit-for-bit on the same inputs"
  holds for every input but this one.
- **Precision**: N is 12-bit snorm octahedral, `specC` sqrt-encoded unorm8, the coat and its alpha 7-bit (the
  alpha sqrt-encoded), Wd, Wa and L shared-exponent RGB (9-bit mantissas), P and `lmLum` half floats. `specC` is
  clamped to 1, so an engine-model specular colour a content body raised past 1 is held at 1. `cxSpecScale` is
  rebuilt on the reconstructed V rather than the interpolated one (the worldPos deviation below). A highlight off a near-mirror film is where it would show first. `rough` within 1/255 of the
  `light.hidden` ceiling can fall on the other side of `CxGlossy`/`CxGlossW` than it did forward.

### The shadow record (step 3)

Before the walk, `cx_defshadow_cs` ranks each deferred pixel's shadow-casting lights by their CONTRIBUTION there
-- `CxLightRank`, the luminance of the light's own unshadowed diffuse, the term the forward cap and the hot-light
cap rank by too (per PIXEL, never per tile: #336) -- and evaluates the strongest `shadow.perpixel` of them (default
4, the record's `CX_SH_MAX`) once into a record (`cx_shrec.glsl`: RGBA8 visibilities, RG32UI slots
plus a depth/normal key; key 0 = no record), at full or half resolution (`shadow.deferredres`, default half, with a
depth- and normal-aware upsample). The walk reads a light's visibility by slot match; **a shadowing light past the
budget lights the pixel unshadowed** -- that is the budget, and it is what the forward cap's evicted candidates
already did.

Membership is a step, so the record **dissolves its own edge**. The pre-budget path hid that step behind a
hardware tap for the (K+1)th light; nothing hides it now, and a full shadow ending at a hard contour would crawl
as the camera moves (no temporal trick is allowed to fix it -- see the TAA rule). So `cx_defshadow_cs` also tracks
`rDrop`, the best score that did **not** fit, and fades each lane's visibility toward 1 over
`[rDrop, CX_SH_FADE * rDrop]` (`cx_shrec.glsl`, an octave) before writing it. At the crossover the Kth and
(K+1)th scores are equal, the Kth lane's weight is exactly 0, and the light leaving the record has already
dissolved; a lane well clear of the edge -- every hero light -- is untouched. The weight is folded into the
visibility itself, so the reader needs no lane and the walk's own `dfade` still multiplies on top; a lane the
dissolve has taken to nothing is not filtered at all. `rDrop` is 0 when nothing was dropped and when the budget is
off, and then the record carries exactly the visibilities the filter returned.

Membership is therefore the **record's alone** -- the walk never re-ranks, which is what keeps the half-resolution
record's choice and the full-resolution walk's from disagreeing -- and the score itself (`CxLightRank`) is a
function of position only, with no surface term, so a half-resolution record's choice is right for the whole 2x2
block. `shadow.cap 0` stands the record and the budget down together (every light one hardware tap). A record
that fails to link stands `light.deferred` down for the session. Deviations from the forward look, all live-unverified:

- only the strongest light gets the blocker search; lights 2-4 sit at `shadow.soft`'s ceiling;
- the dyn page takes its centre tap alone, so a mover's shadow with no static cube under it has a one-texel edge;
- the static disc is 4 taps, rotated by a fixed 2x2 interleave (the half-res upsample mixes all four);
- half res shifts the shadow field by half a pixel;
- a light past `shadow.perpixel` is unshadowed, as the forward cap's evicted candidates are -- and the lane at
  the budget's edge is faded toward unshadowed with it, so a dense pixel keeps fewer than `shadow.perpixel`
  shadows at full strength. That is the price of the edge being invisible;
- one-pixel slivers at half res can find no usable record; those pixels take one hardware tap for each light
  the nearest record texel holds, so a missed record is a HARDER shadow and never a missing one (counted). A
  sliver with no record texel near it at all keeps its lights unshadowed;
- `shadow.cap 1` and `2` mean the same on the deferred path.

The SUN is not in the record at all. Its cascades are sampled in the lit fragment stage, and the deferred
twin IS that stage, so the sun's own blocker search and disc (`shadow.sunangle`, `cx_sunshadow.glsl`) are the
same code on both paths and need no deviation list of their own.

## The lighting budget

Alloy used to light every pixel as though every light were the hero light: each light reaching a pixel got the
whole model -- the engine curve, the near-field core, the sphere wrap, the subsurface leak, a source-sized
specular lobe -- *and* a cube-shadow lookup, out to its full authored radius. On the CX-188 test area that read
as ~1.1M hard cube taps a frame spent on a pixel's fifth-and-later shadowed light, with `light.bincap` at 0
(unlimited) above it. Every limit that exists after the budget work, what happens past it, and the knob that
sets it:

| limit | default | past it | knob |
|---|---|---|---|
| **lights a froxel can hold** (`CX_CLUSTER_CAP`) | 64, a build constant | the froxel drops the rest and counts the overflow on the `[alloy]` line | -- (`AlloyLights.ClusterCap`) |
| **lights a froxel KEEPS** | all of them | -- | `light.bincap` (0 = keep all; a cap keeps the N strongest per froxel and draws the cluster grid where more overlap) |
| **a light's binned + walked radius, as a share of its authored one** | 0.65 | not binned, and the walk's window fades it to 0 over the last 30% in f2 | `light.binreach` (a global share: a look change, not a perceptual cut) |
| **a light's binned + walked radius, as a BRIGHTNESS** | 0.0003 display-linear | same window, per light | `light.floor` |
| **a light's share of the pixel's brightest** | 0.01 | faded out over `[cut, full)` and skipped, per pixel, so no grid | `light.relevance` |
| **lights with the full model at a pixel** | every light (off) | the plain engine curve: no near-field core, lobe spread 0, no subsurface leak | `light.fullmodel` (a share of the brightest, faded in over the octave below it) |
| **lights a tile's list can hold** | 256 (`CX_TILE_CAP`, twice the froxel cap: a tile's list is the union of its froxels') | dropped, counted on the stats buffer's overflow words | -- (`light.deferredtiles 0` walks each pixel's froxel list instead) |
| **lights an area may hold for the tile lists** | 4096 (`CX_TILE_LIGHTS`, the gather's bitmasks) | the walk falls back to each pixel's froxel list | -- (`DeferredLights.TileLights`) |
| **lights a PIXEL may shadow** | 4 | lit **unshadowed**, counted as `lights unshadowed past the budget`; the lane at the budget's edge is faded toward unshadowed with it, so the boundary is continuous | `shadow.perpixel` (0 = no budget, and then every knob's off position is bit-identical to the pre-budget frame) |
| **lights a pixel's shadow record can hold** | 4 (`CX_SH_MAX`) | the format's ceiling, so `shadow.perpixel` cannot exceed it | -- (`cx_shrec.glsl`) |
| **lights a pixel BLOCKER-searches** (contact hardening) | 2 forward (`CX_CAP_MAX`); 1 deferred -- the record's strongest, the other lanes sitting at `shadow.soft`'s ceiling | the single hardware tap forward; the record's cheap 4-tap disc deferred | `shadow.cap` (0 = every light one hard tap, and it stands the record and the budget down with it) |
| **lights a pixel hardware-taps** | 0, unless it found no record | -- | implied: a pixel with no usable record keeps the pre-budget path, one tap per shadowing light, counted |
| **shadowed lights on a slim-walk receiver** (grass, blades, water, particles, weather) | every shadowing light, one hardware tap each | -- | none, deliberately: see the slim walk's own section |
| **view depth past which a pixel reads no cube** | 30 m | no shadow at all, faded out over the last quarter | `shadow.cubedist` |
| **lights that have a shadow cube at once** | 32 | no cube, so unshadowed everywhere | `shadow.cubes` |
| **movers with a dynamic page** | every cube rank | the combined bake | `shadow.dynranks`, `shadow.dyncount` |
| **mover spheres a hot light's ray test holds** | `CX_DYN_SPHERES` (`CasterPass.CubeDynSphere`) | a further mover folds into the box its extent grows least, so the test passes over a little more of the surface | -- |
| **static lights that cast a creature's shadow onto baked ground** | every one holding a dynamic page | baked surfaces take no shadow from creatures under static lights | `lightmap.movers` |
| **(static light, mover sphere) hits one debt tile keeps** | `CX_DEBT_TILE_CAP` (96) | dropped, so that mover owes nothing over that tile | -- |
| **mirror (`light.hidden`) taps a pixel pays** | 1, for the strongest glossy lobe over `CX_MIRROR_FLOOR` | unshadowed reflection of the light | `light.hidden` |

Three of those are per-pixel budgets on the SAME ranking -- `CxLightRank`: the light's **irradiance** at the
pixel, the engine curve times the linear colour's luminance. `shadow.perpixel` (what casts a shadow),
`shadow.cap` (what gets the soft filter) and the hot-light cap (what owes a mover's debt) all order their
candidates with it. A budget ranked one way and filled another does not hold what it says, which is why the
record stopped ranking by `f2`.

The score is a function of **position alone**, and deliberately so: N.L, the subsurface leak, the relevance
weight and the lighting LOD are all out of it, because a per-pixel *surface* term would hang the membership
contour off the normal map and make it speckle. It therefore has the spatial scale of a light's own falloff.
With the budget off (`shadow.perpixel 0`) the score is `-f2`; negation is exact, so `-f2 > -best` and
`f2 < best` are the same comparison, ties included, and the forward cap and the record order their candidates
exactly as they did before this work. The hot-light cap cannot take `-f2` (its accumulator starts at 0 and its
quantity is a luminance), so it orders by the shared score when the budget is on and by its own pre-budget
luminance when it is off -- bit-identical either way. That cap carries the debt luminance separately from the
score now: one number was doing both jobs, so a change of ranking silently changed the debt.

The hot, pair and mirror taps are separate budgets and keep their own semantics; they do NOT count against
`shadow.perpixel`. A pixel's worst case is therefore `shadow.perpixel` record lanes, plus one mirror tap, plus
the debt dispatch's own page tap per light covering it -- three budgets.

### What the counters hold

The walk and the record writer add four counters to the stats buffer: the tiles whose list overflowed, the lights
they dropped, the pixels that found no usable record (the record's reach), and the lights the budget left
unshadowed (its spend). The walk adds three more, reduced a tile (a wave, under
`light.deferredwave 1`) before one atomic each: the pixels it lit, the list entries they walked, and the most one pixel
walked. One frame in 300 counts from zero and is copied back, and the deferred lights' period line reads the
last of them as lights walked per pixel, on average and at most.

`/alloy bench` prices the passes from the outside: it steps the knobs that turn each one on and off and reads
every GPU term per step. There is no per-stage ladder — swapping a pass's program was a GL-renderer trick, and
Vulkan links its own pipelines.
