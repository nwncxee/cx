# The shader override contract

NWNCX:EE draws most of the world with its own GLSL. Every stage of that
pipeline ships **embedded in the extender binary**, and every one of them can be
replaced at runtime by a `.shd` resource of the same name — a customization surface
for people who want the look to be theirs.

Alloy renders through Vulkan, and that changes nothing about what you write: a stage is still GLSL text,
still overridden by a `.shd` of GLSL text. The extender translates it for Vulkan and compiles it with
shaderc at load, so the source you edit is the source the GPU runs.

This document is the contract that surface comes with: what an override is, what the
twenty-nine stages are, and precisely what the extender refuses and why.

## What an override is, and what it is not

An override is a **customization**. You take the stage this build compiles, edit it,
and place it where your client can see it. The extender picks it up instead of its own
copy.

A hak is a supported place for one. A module that wants Alloy to look its way ships
`cx_*.shd` in its hak (or NWSync) and every extended player gets that look; a stock client
ignores the files. See [ADR 0024](adr/0024-hak-shipped-alloy-overrides.md), which
supersedes 0012's ban.

What shipping costs is **drift**, and it is not hypothetical: when the per-draw record grew
in #120, every shipped copy went on reading each draw out of its neighbour's slot and the
world rendered black and streaked. Three things keep that in hand, and a shipped override
depends on all three:

- **Start from `/alloy shaderdump`, re-dump after each extender update.** The dump is what this
  build compiles, so the diff against your copy is exactly the drift.
- **Keep the sizing tokens.** They are expanded on load, so a size change on the C# side
  never stales a file that kept them.
- **The guards below.** A shipped stage that disagrees with the record, cutout, skin or
  linear contract is thrown away for the embedded one with a log line, not rendered wrong.
  What they cannot catch is a feature the embedded stage gained and your copy did not.

## Getting a starting point

Type **`/alloy shaderdump`** in-game (chat commands need General → "Enable chat
commands" in `/settings`, i.e. `general.commands=1`). It writes every overridable stage as an editable `.shd`
into `cx_shader_dump/` inside the client's own user directory (next to `nwn.ini`).

What you get is the stage **this build compiles** — dumped from the same text the
renderer uses, so it is current by construction rather than by somebody remembering to
update it. Each file opens with a short header naming the constraints that stage carries
and pointing back here.

There is also a headless trigger for offline work: put `alloy.dumpshaders=1` in
`cx.cfg` in the same directory, and the dump runs at startup.

### The workflow

1. `/alloy shaderdump`.
2. Edit `cx_shader_dump/<resref>.shd`.
3. Place it where your client's resource chain will find it — an `override/` directory
   for local play, a hak for a module you control.
4. Restart the client and read `cx.log` in the game's `logs` folder. An override that loaded says so:
   `shader override: <resref>.shd from resman (N bytes)`.

### Sizing tokens

Dumped files contain `$CAP$`, `$SORT$`, `$DYNSPH$`, `$CUBES$`, `$GROUP$`, `$SRGB$`, `$AA$`, `$POSTMASK$`
and `$SQM$` unexpanded (the authoritative list is `rust/cx_core/src/alloy/shader/tokens.rs`). **Leave them
that way.** The extender expands them when it compiles, for an override exactly as for
its own embedded default, so a file that keeps the tokens stays correct when those sizes
change on the C# side. Freezing today's numbers into your copy is how it goes stale.

### SPIR-V stages

**Write GLSL unless you have a reason not to.** A `.shd` whose first four bytes are SPIR-V's magic word
(`0x07230203`) is a precompiled module, and Alloy can run one as the stage's module instead of compiling
anything. That is the whole of it: the module is what the GPU gets. None of the text machinery runs for it —
no sizing tokens (`$CAP$` and friends are C#-side sizes spliced into source), no library swap, no vanilla
bridge, and none of the guards below, which read source there is none of. You own the interface.

It is off until you ask for it. Put `alloy.spirv=1` in `cx.cfg` and restart; without it a module `.shd` is
named in the log and ignored, because a binary nobody can read is a bigger step than a text file.

#### Which stages take one

A module replaces exactly one compiled stage, so it is honoured only where the extender compiles that resref
once, unvaried:

| resref | stage |
| --- | --- |
| `cx_cluster_cs` | compute |
| `cx_deferred_cs` | compute — the plain walk only; the in-loop and film twins carry a `#define` |
| `cx_defshadow_cs` | compute |
| `cx_vfog_cs`, `cx_vfogsum_cs` | compute |
| `cx_ssao_fs`, `cx_ssaoblur_fs` | fragment |

Everywhere else the extender compiles a stage's text with transforms of its own — the bindless rewrite, the
deferred and decal twins, the vanilla splice, a content pair's spliced halves — and a module cannot carry
them. Ship GLSL for those; the log says which it is when a module turns up for one.

#### What the module has to match

Compile the **translated** stage, not the dumped one. The translator (`rust/cx_core/src/graphics/vk/glsl/`) rewrites
GL GLSL into Vulkan GLSL before shaderc sees it, and `compile_fresh` (`rust/cx_vk/src/toolchain/shaderc.rs`) is the exact
invocation: target environment Vulkan 1.3, locations auto-mapped, and GL's binding spaces shifted apart into
the one descriptor set — samplers from 0, uniform blocks from 48, storage blocks from 64, storage images from
80. Set 1 is the bindless sampler array, and the per-draw handle table (`uTexH`) is one `uint` per material
slot — a descriptor index, which `CxTexHandle` widens to the `uvec2` a `sampler2D(...)` construction takes, so
`CxConUnit`, `texUnit0`..`texUnit10` and a handle a stage carries itself read as they always have. Every loose (non-block) uniform the stage declared is gathered into
one std140 block the host fills by member name, so a module that drops it gets no uniforms — except the
scalars that stage names in the push block, which a few stages take per draw or per dispatch instead of
re-staging a block for. The entry point is `main`.

The practical route is therefore: edit the dumped `.shd`, let the extender translate and compile it once, and
compile your module from the same text with the same options. Reach for a module when you want a compiler
Alloy does not ship — your own optimiser pass, a language that targets SPIR-V — not to save load time; the
extender caches its own compiles beside `cx.cfg` already.

#### What is checked, and what happens when it fails

Alloy reads the module itself and refuses it on any of: the magic word absent, a length that is not a whole
number of words, a SPIR-V version past 1.6, a zero id bound or a non-zero schema word, a malformed
instruction stream, no `Shader` capability, no entry point, an entry point that is not `main`, an entry point
whose execution model is not the stage's, or a set-0 binding no descriptor the host writes answers for — that
last one hangs the device, which is why it is checked rather than found out.

A refused module is loud and costs nothing: one `cx.log` line naming the resref and the reason, and the stage
this extender ships compiles and runs in its place. That is what a GLSL override that will not compile does
too. Nothing is quietly substituted, and nothing is quietly skipped.

## The overridable stages

These are the stage resrefs. The libraries they include are listed by the dump; see
[Libraries](#libraries).

| resref | stage | what it does |
| --- | --- | --- |
| `cx_own_vs` | vertex | Unlit ("fullbright") Alloy geometry: projects the batch, reads the per-draw record. |
| `cx_own_fs` | fragment | Unlit shading — texture, per-draw tint, alpha cutout. The pair draws a part's environment map under `CX_UNLIT_ENV`, which is set only when both halves test it. |
| `cx_ownlit_vs` | vertex | Lit Alloy geometry, including the skinning branch for creature parts. |
| `cx_ownlit_fs` | fragment | The main lit shader: clustered local lights, sun cascades, PBR material synthesis, key light and fog. The big one. |
| `cx_water_vs` | vertex | Water surface. |
| `cx_water_fs` | fragment | Water shading: stock `fswater` on Alloy's lights, shadows, keyhole and fog. |
| `cx_grass_vs` | vertex | Grass drawn as the tileset's own cards (flowers, and all grass under `grass.style` textures), wind animation. |
| `cx_grass_fs` | fragment | The cards' shading. |
| `cx_gblade_vs` | vertex | Procedural grass blades. One instance is a tuft: the stage counts out its `uBlades` blades, and reads the tuft's light, ground colour and bend from what `cx_grasstuft_c` wrote. Under `CX_GRASS_FAR` it is the far blades' stage and lights them too. A stage that does not read `uBlades` was written for one blade an instance, and the shipped pair is drawn in its place. |
| `cx_gblade_fs` | fragment | The blades' shading. If either half has no `CX_GRASS_FAR` arm, the far blades are drawn with the near ones' program. |
| `cx_grass_c` | compute | The grass's scatter: places the tufts and cards on the walkmesh, culls and thins them. |
| `cx_grasstuft_c` | compute | One invocation for each tuft the scatter kept, every frame: the ground's colour, sun, lamps, fog and what bends it. |
| `cx_ground_f` | fragment | The ground's colour from above, drawn into the small map `cx_grasstuft_c` reads. |
| `cx_cluster_cs` | compute | Builds the light cluster grid the lit and water stages read. |
| `cx_deferred_cs` | compute | CX-188 (ADR 0029): the deferred point-light pass. One invocation per render pixel: reads the G-buffer the lit stage's `CX_DEFERRED` twin wrote (`cx_gbuf`), reconstructs the pixel's world position from the frame depth, walks the lights through the SAME `cx_lightfrag` the forward loop is, and adds the result into the HDR target. 16x16 groups, and `light.deferredtiles` picks its light list: one list per group gathered off the froxels its pixels read and bounded by their depth (the default), or each pixel's own froxel list, the one every forward stage reads. An override written before the ambient class had its own weight still draws tile lights, through the diffuse weight `Wd` as before: the walk keeps them inside its result and reports them apart in `cxAmbWalk`. |
| `cx_lightvol_c` | compute | The light volume's fill (`light.tilevolume`): every texel of a world-space grid holds the summed light of the tile lights that hold still, through `cx_lightfrag`'s own `CxPointLight`. `cx_deferred_cs` samples it as `uLightVol` and leaves those lights out of its walk; an override of that stage that declares no `uLightVolMap` is given every light in the walk instead. The blended lit stage's walk in `cx_lightfrag` samples it the same way (`light.blendvolume`); a `cx_lightfrag` override that declares no `uLightVolMap` adds every light itself. Runs only when the set, its grid or the light curve changes. Internal: not dumped, not a supported override. |
| `cx_defshadow_cs` | compute | CX-188 step 3 (ADR 0029): the shadow record. Per pixel of the G-buffer (half resolution under `shadow.deferredres`), the four strongest shadowed lights' visibility, filtered once, which `cx_deferred_cs` reads back instead of tapping a cube per light. A record that fails to link stands `light.deferred` down for the session. |
| `cx_moverdebt` | compute | CX-188 step 4 (ADR 0029): the mover debt, at half resolution. The deferred stage has the walk's hot branch compiled out, so this dispatch is where a creature's shadow comes back out of the baked term. Each 16x16 group culls the static lights' mover spheres (`uDynMovers`) against its own world-space bounding sphere; a pixel a kept sphere shadows reads the G-buffer, taps that light's dynamic cube page and writes what it owes -- `min(lmSub.x / lmLum + lmSub.y, 1)` -- with the view depth it was found at, as `rg16f`. `lightmap.movers 0` is its A/B. |
| `cx_moverapply` | compute | CX-188 step 4 (ADR 0029): the debt subtracted, at full resolution. It upsamples `cx_moverdebt`'s four nearest texels, each weighted by how near its depth lies to the pixel's own so a shadow does not bleed onto a surface in front of it, takes `hdr.rgb -= lmShare * owe` on a baked pixel and adds `owe` into the pixel's light record for the blended fragments that read it. |
| `cx_vfog_cs` | compute | The volumetric fog's lighting pass (`vfog.enabled`): one invocation per froxel of the main view's grid (`cx_vfogmed`). Writes the light the medium scatters toward the eye per unit of extinction (rgb, linear) and the haze's own extinction (a), at a point jittered inside the froxel and blended with last frame's answer re-projected onto it. The sun comes through `cx_sunshadow`, the lamps through `cx_lightfrag`'s cluster table: a lamp's curve sharpened toward an inverse square whose strength grows with its reach (`vfog.reach`), an ambient-class light (a tile's own) its surface curve with no direction or shadow. 8x8x1 groups. |
| `cx_vfogsum_cs` | compute | The volumetric fog's integration: one invocation per froxel column, marching the slices from the eye, adding the area's fog wall to the haze and storing the in-scattered light and transmittance to each slice's far edge. The wall thins exponentially above the fog bank (`vfog.top` above the player's feet) under a thin aerial layer (`vfog.aerial`), and the sky reads the last slice: the same air as the geometry in front of it. Every stage that fogs reads the result through `cx_vfog`. 8x8 groups. |
| `cx_cast_vs` | vertex | Shadow-map depth bake: projects casters into a cascade or cube face. |
| `cx_cast_fs` | fragment | The caster pass's fragment stage. Depth-only, and deliberately inert. |
| `cx_post_vs` | vertex | Fullscreen triangle shared by the whole post chain. |
| `cx_bloomdn_fs` | fragment | Bloom downsample. Overriding it, `cx_bloomup_fs` or a library inside either (`cx_bloom_lib` holds the taps) keeps the bloom as fragment passes: the stock chain runs as `cx_bloom_cs`. |
| `cx_bloomup_fs` | fragment | Bloom upsample. |
| `cx_bloom_cs` | compute | The stock bloom: one dispatch per level, the same taps as the two stages above through `cx_bloom_lib`, the upsample added onto the level it writes. The square tile one group covers arrives as `CX_BLOOM_GROUP` -- 16x16 texels where the device seats 256 threads a group, 8x8 where it seats only Vulkan's guaranteed 128 -- and the dispatch counts its groups by the same number, so the stage declares `layout(local_size_x = CX_BLOOM_GROUP, local_size_y = CX_BLOOM_GROUP) in;` and keeps the `#ifndef CX_BLOOM_GROUP` guard. A size of its own would cover a fraction of every level and leave the rest unwritten, so a fork that does not name the macro is refused: the embedded stage builds instead, and `cx.log` says so. The levels' own format arrives as `CX_BLOOM_PACKED`, defined where the device offers `R11G11B10F` every way the chain reaches a level and absent where the levels are four half floats, so a fork keeps the `#ifdef CX_BLOOM_PACKED` pair around the `uDst` declaration: a storage qualifier that disagrees with the image makes every store undefined. |
| `cx_resolve_fs` | fragment | The resolve: tonemap, dither, and the one stage that encodes to display space. |
| `cx_postgam_fs` | fragment | The post stack's gamma stage (#375): the client's gamma option as `pow(c, g/2.2)`, display space in and out. |
| `cx_smaaedge_fs` | fragment | The aa stage's first pass (#377): SMAA luma edges of the resolved frame. Carries the reference `SMAA.hlsl` under its GLSL port; `$AA$` is the preset the client's anti-aliasing option picked. |
| `cx_smaawgt_fs` | fragment | The aa stage's second pass: SMAA blend weights from the edges and the embedded area/search tables. |
| `cx_smaablend_fs` | fragment | The aa stage proper: SMAA neighbourhood blend of `uSrc` by the weights, display space in and out. |
| `cx_toon_fs` | fragment | The post stack's cel stage: the client's Toon video option and its three sliders -- a plane-fit depth and colour ink, and an opt-in luminance posterise. Display space in and out. |
| `cx_sharpen_fs` | fragment | CX-93: the post stack's sharpen stage -- the client's Sharpen video option. The stock effect's asymmetric edge darkening plus its global lift, without its own AA (the stack has SMAA/TAA ahead of it). Display space in and out. |
| `cx_vibrance_fs` | fragment | CX-93: the post stack's vibrance stage -- the client's Vibrance video option at the engine's own amount (`uVibrance`), saturating the greyest pixels hardest and restoring luminance. Display space in and out. |
| `cx_fbpost_fs` | fragment | #352: the hosted content post chain. Its `// $VANILLA-MAIN fsfbpostpr` region runs the resource chain's `fsfbpostpr.shd` whole, its `main()` and every include it reaches, so a hak or NWSync fork of that file or of `inc_postpr.shd` is what runs: a fork that draws over the frame from its own `main()` (a spell telegraph off the scriptable uniforms, a world position through `m_view_inv` and the depth) runs too. The stage stands down when nothing supplies it. Display space in and out. The region's `gl_FragColor` writes `CxVanOut`, which an override of this wrapper declares beside `FragmentColor` and returns; one that declares no `CxVanOut` gets the working colour. A native version of the chain (`cx_fsfbpostpr`, see "Native stages, images and passes") runs in this region in its place, built with `CX_NATIVE`. |
| `cx_taa_fs` | fragment | #389: the taa stage's copy-out of the history the accumulator resolved (`uHist`). The accumulator itself is embedded, not overridable. |
| `cx_ssao_fs` | fragment | Ambient occlusion (#379, ADR 0061): GTAO visibility times a view-angle grey from the prepass depth, R8, read by the lit stage's ambient and direct terms. Not a post stage: runs before the colour pass. The pass sets no sampler uniform: the depth is `layout(binding = 0) uniform sampler2D uDepth`, which `cx_ssaolib.glsl` declares. |
| `cx_ssaoblur_fs` | fragment | The depth-aware 4x4 blur that folds the AO pass's dither pattern away. Reads the raw visibility as `layout(binding = 1) uniform sampler2D uSrc`; a fork that drops the binding shares unit 0 with `uDepth`, and the device refuses it (logged; visibility ships unblurred). |
| `cx_halo_vs` | vertex | Light flares: one instanced billboard per authored flare element of every light vanilla would flare (`Halos.Flares`: lit, dynamic or affecting dynamics, near the scene focus, flare colour shifts and textures, outside fog of war). SSBO binding 8, three vec4 per element: position/occlusion softness, display colour + shift/flareradius, this element's flaresizes and flarepositions entries plus the occlusion-probe flag. The list is grouped by texture and drawn one range at a time with the group's start as the draw's `firstInstance`, so the stage indexes from `(gl_BaseInstance + gl_InstanceID) * 3` — drop that and every group past the first draws the wrong element. Sized and placed as vanilla's flare quad (screen-space size, cos² off the view axis, reach to zero at `flareradius`, each channel clamped before linearising), and it hands the fragment stage `vOcc`, the NDC step from the element to the light. |
| `cx_halo_fs` | fragment | The flare look: the element's own texture on unit 0 (`uFlare`, `uTextured` 0 where content named none that is resident, which falls back to a procedural gaussian core, soft skirt, faint streaks and chromatic spread), times the per-pixel occlusion against `uSceneDepth` sampled at the light (`vOcc`, soft over one radius). Additive over the linear frame, so no encode. |
| `cx_weather_vs` | vertex | Rain and snow on a device without mesh shaders: one instanced quad per drop or flake the compute cull (`cx_wx_cull_cs`) kept, read from its five records (`CxWxPlace`) by instance and built by `CxWxQuad`: a camera-facing bead a pixel or more across, stretched along the fall only by `weather.blur`, or a camera-facing flake. No attributes. |
| `cx_wx_task` | task | Rain and snow where the device offers `VK_EXT_mesh_shader`: one lane per lattice point, the compute cull's own decision (`CxWxPlace` -- on screen, in the thinned field, under open sky or a roof's lip, lit once), the kept drops packed for one mesh workgroup. Draws the same drops in the same places as the compute path. |
| `cx_wx_mesh` | mesh | The kept drops of one task workgroup as quads, four corners and two triangles each, built by `CxWxQuad` as `cx_weather_vs` builds them; the fragment stage is the same either way. |
| `cx_rain_fs` | fragment | The rain drop as a water bead (`cx_wx_drop`): the sky reflected round its rim by Fresnel, the sky behind it bent and turned over through its body, and one glint per light on the side facing it, faded where it meets geometry through `uSceneDepth` (`uSoft` = 1/m). Premultiplied over the linear frame, so no encode. `uViz` 1 paints the fade. |
| `cx_snow_fs` | fragment | The snowflake: a soft disc, the same contact fade. Alpha over the linear frame. |
| `cx_splash_vs` | vertex | CX-102: rain splashes -- one instanced quad per crown part, the crown's landing point read out of the cover map's own depth (`uCoverDepth`, the plain-depth view of the layer `cx_weather_vs` only compares against), so an impact lands on a roof, a ledge or the ground and never under shelter. A crown stands only on a plane: a landing point off the plane of its four neighbouring cover texels is an edge and draws nothing, nor does a face steeper than about 80 degrees, and the crown's ring, sheet and beads are laid out in that plane, along its normal. A footstep crown takes the plane under the foot the same way, unless the cover map's hit there is a roof over it. A landing point the frame shows nothing at (`uSceneDepth` lies well past it -- a wall the keyhole dissolved) draws nothing either. `gl_InstanceID / CX_SPLASH_PARTS` is the crown, the remainder its part: index 0 the ring, 1 the crown's sheet of water (an upright quad turned to the camera, the cup drawn in `cx_splash_fs`) or a puddle's rebound column, the rest round beads thrown off the lip. The ring is strictly world-sized and fades with its screen size; every part fades out inside the first metre from the lens (`CX_SPLASH_NEAR`), so a camera inside a wall does not smear the crowns landing on it; a sub-pixel sheet or bead widens to about a pixel and gives the area back as scatter. The water standing at the landing point (`uWxStand`, the deferred twin's G3) decides the crown (`CxSplashByWater`): a full crown off bare ground, a lower, thinner one as water stands deeper, and in a formed puddle a ring and a short, thick rebound column. Same per-vertex light rig as the drops. No buffer, no attributes. |
| `cx_splash_fs` | fragment | One crown part: a thin expanding ring as premultiplied scatter; the crown's sheet or a rebound column as water, its walls reflecting the sky brightest edge-on and see-through face-on (`CxCrownSheet`); or a lip bead as the falling drop's water bead (`CxWxBead`). No contact fade -- a splash sits ON the surface, and the depth test is what hides it behind an occluder. |
| `cx_sky_fs` | fragment | CX-88: the sky wrapper for translated sky stage pairs (`customShaderFS` and optional `customShaderVS`), supplied with the whole-stage `cx_skyenv_f` sky fragment environment (`texture0Bound..texture10Bound`, `texUnit0..texUnit10`, `texUnitNoise`, `lightAreaAmbient`/`lightAreaDiffuse`/`lightAreaDiffuseDirection` from `CxPass`, compatibility macros, and `.mtr` parameter uniforms `cxSkyP*`/`cxSkyOn*`). Its `// $VANILLA-MAIN $SKYFS$` region is rewritten to `// $VANILLA-SKY <fs> [<vs>]`, with `main` renamed to `CxVanMain` and `gl_FragColor`/custom `out vec4` writing `CxVanOut`. The wrapper samples the diffuse (`CxWholeTexel`), calls `CxVanMain`, and encodes display-space output to linear (omitted under `CX_NATIVE` for HDR `cx_<stage>` native stages). When `customShaderVS` is named, it is hosted in `cx_ownlit_vs` (`// $VANILLA-SKY-VS`) with bindless handles and custom varyings carried to the fragment stage; otherwise `cx_own_vs` draws the dome. |
| `cx_pass_cs` | compute | The wrapper a native stage's **pass** runs in: the whole-stage environment (`cx_stageenv`, the same one `cx_sky_fs` carries) plus the `// $VANILLA-MAIN $PASSCS$` region, replaced at build with the content compute stage a `#pragma cx_pass` line names, main renamed. `$PASSCS$` is expanded by the extender, so leave it a token. Overriding this replaces the environment a pass runs in, not the pass. |

One more file appears in the dump: `cx_ownlit_bl_ref.shd`. It is **reference
only** — the lit stage after the extender's own bindless rewrite. The extender never asks
for that resref, so shipping it changes nothing. Override `cx_ownlit_fs` and the rewrite is applied to whatever
you supply.

## Libraries

A stage is mostly `#include`s. Each library it includes (fog, the local and sun shadow
receivers, material synthesis, the keyhole, and so on) can be overridden **on its own**, as
`<resref>.shd`, and the replacement reaches every stage that includes it. The dump writes
every library next to the stages, unexpanded, under a short banner. Every embedded file is
named by a `cx_*` resref of at most 16 characters, because that is all a hak or NWSync
entry can carry. `ShaderSource.SelfCheck` refuses a longer name.

- A dumped stage brackets each library it spliced with `//@cx-lib <resref>` and
  `//@cx-end <resref>`. Keep the brackets and a library override still reaches your copy
  of the stage. Delete them and that library is frozen in your copy.
- A library override's own `#include` lines are expanded, and those libraries can be
  overridden in turn.
- A program that a library override breaks (compile or link) rebuilds from the embedded
  libraries with a log line, the same way a broken stage override does.
- The guards below read the text that actually ran, library overrides included. A stage
  they refuse is rebuilt from embedded stages **and** embedded libraries.
- **`cx_target` is the spell-targeting ground shape** (CX-93). With only the game's own
  `inc_target.shd` in play, Alloy draws its own version, with an outline that stays visible at any camera
  distance. **A content `inc_target.shd` wins** (#452): a server that ships one (from a hak, the module,
  NWSync or the override folder), to draw red danger zones or a metamagic-aware range, gets that copy in
  Alloy's lit stages, the same as it gets it under the stock renderer. Alloy calls what the winning
  `inc_standard.shd` calls. When it calls the split pair `GetTargetGroundHighlightStrength()` and
  `ApplyTargetGroundHighlight(inout vec4, float)`, Alloy calls that pair on display colour. Otherwise it calls the
  engine's `ApplyTargetGroundHighlighting(inout vec4)` on linear colour, as the stock `inc_standard.shd` does.
  Comments don't count, in either file. The copy may include files of its own and read the scriptable uniforms, as a
  server's area markers do. `inc_framebuffer` stands for nothing there: a lit stage has no finished frame to read, so a
  copy may include it but not call it. A copy that does not define what `inc_standard.shd` calls is ignored,
  with a log line. A copy that does not compile in Alloy's stages (one that defines its entry point only for
  `POSITION_VIEW`, say) gets a log line, and Alloy's own shape draws until the module changes. Every uniform
  the engine sets for the shape is uploaded under the engine's name (`targetShape`,
  `targetShapeHarmsEnemies`, `targetShapeSpellId`, `targetShapeColour`, …). Shipping `cx_target.shd` instead
  replaces Alloy's version outright. A `cx_target.shd` made for an earlier build must drop its
  `CxDisplayOverlays` and `CxDisplayContent` and must not call `CxDisplayHook`: Alloy's overlay stage defines
  those now.

### The lit stage on dry, rainy and snowy frames

`cx_ownlit_fs` has the code for everything that can lie on a surface, and a GPU gives a program the registers of its
longest path whether a pixel takes it or not. So the lit programs that fill the G-buffer (`CX_DEFERRED`) are also built
without the code a frame has no use for. They are built from the text in use, be it the extender's, yours or a server's
own shader pair, with these defines behind `#version`:

| Define | Set on frames that are | What is 0 whenever such a program draws |
| --- | --- | --- |
| `CX_NO_RAIN` | dry, snowy | `uWeather.x` (how wet), `uWeather.z` (puddles) and `uWeather.w` (the `/weather viz` view) |
| `CX_NO_SNOW` | dry, rainy | `uWeather.y` (snow) and `uWeather.w` |
| `CX_NO_STAINS` | dry, rainy, snowy | Spilled fluid (`uDecal` is under 5), and the water and blood on a draw (`uDraw[].ext2.y` is the material's own, 0 to 15) |

- **An override needs no change.** What it reads of these is 0 on the frames such a program draws, so its code for them
  changes no pixel there. That goes for a copy from before the defines too: it is right, and only as slow as it was.
- **To be as fast as the shipped stage**, keep the `#ifndef CX_NO_STAINS` blocks of `cx_wx_litsplice` and `cx_spill_lit`,
  and the lines under `uWeather` in `cx_wx_lib` that turn the parts it has none of into a plain 0. Code of your own that
  `uWeather` gates goes away with them.
- **Change nothing else under these defines.** The programs take turns in the middle of play, when the ground has dried or
  a barrel leaks, and what differs between them shows as a jump.
- The whole program draws a frame with rain on lying snow, with spilled fluid or with a `/weather viz` view, and whoever is
  wet from a swim or carries a bloody weapon.
- A program that does not build with the defines costs a log line (`NOT RUN (logged above) -- the whole program draws`)
  and nothing else.

### The silhouette look

A player who switches *Silhouettes for creatures out of sight* on (it is off by default) sees a creature their
character hears but does not see as a silhouette: stock, a solid dark grey shape. A server restyles it by shipping `cx_silhouette.shd`. The file is one function. It is handed the surface and
answers the look of a **whole** silhouette:

```glsl
struct CxSilhouetteSurface
{
    vec3 lit;      // the colour the creature would draw with, linear, its lighting on it
    vec3 albedo;   // the surface's own colour, linear, with no light on it
    vec3 normal;   // the way the surface faces, world space, unit length
    vec3 view;     // from the surface toward the camera, world space, unit length
    vec3 world;    // where the surface is
    float amount;  // how far into the silhouette, 0 to 1
    float time;    // seconds, wrapping every hour
};
struct CxSilhouetteLook { vec3 rgb; float own; };

CxSilhouetteLook CxSilhouetteShade(CxSilhouetteSurface s);
```

- `rgb` is the colour, linear. `own` is the share of the creature's own reflections and deferred light that
  still lands on it: 0 is a flat shape, 1 leaves it fully lit.
- CX does the half-second fade itself, from the creature's own look to the one you answer. `amount` is there
  to shape the look along the way, and a look that ignores it still fades.
- The function reads **nothing but the surface it is handed**: no uniforms, no samplers, no stage globals.
  Both structs are declared for you in `cx_silhouettein`. Do not declare them again.
- Two optional lines say what CX must know before it draws. `#pragma cx_silhouette opacity <0..100>` sets how
  solid a whole silhouette is, 100 when absent. `#pragma cx_silhouette glow` keeps the creature's glowing
  parts, such as a flame or an eye glow, which a silhouette otherwise does not draw.
- The player's switch wins: with *Silhouettes for creatures out of sight* off, the creature draws see-through
  as the stock client has it, whatever the file says.

A dark shape with a bright rim, half see-through, that pulses once a second:

```glsl
#pragma cx_silhouette opacity 50
CxSilhouetteLook CxSilhouetteShade(CxSilhouetteSurface s)
{
    float edge = 1.0 - max(dot(s.normal, s.view), 0.0);
    float beat = 0.75 + 0.25 * sin(s.time * 6.2831853);
    return CxSilhouetteLook(vec3(0.1, 0.4, 1.0) * edge * edge * beat, 0.0);
}
```

CX compiles the file on its own before the lit stage sees it. A file that does not compile, or carries a
`cx_silhouette` line it cannot read, is refused whole: silhouettes keep the stock look, and `cx.log` says
`Unseen: cx_silhouette.shd is refused` with the compiler's error, numbered from your file's first line.

### The area change

With *Area change effect* set (`ui.areaswap`, off by default, and a server may set it), CX draws its own picture in
place of the loading screen. The player picks the style:

| Value | Style | What it shows |
| --- | --- | --- |
| 1 | Mist | The old area breaks into flakes that stream past into drifting mist, and the new one gathers out of it. |
| 2 | Tiles | The areas come apart and go up slab by slab, over a floor of light. |
| 3 | Sketch | The old area loses its colour and stays as a drawing. The new one is drawn, then coloured. |
| 4 | Embers | The old area burns away and the new one burns through the ash. |
| 5 | Fade | The old area dims into its own colours and the new one brightens out of them. Nothing moves. |
| 6 | Just load | The old area stays still, a little darker, until the new one is there. |

A server replaces styles 1 to 5, all at once, by shipping `cx_areachange.shd`. *Just load* is for players whom motion
makes ill: it never runs your file, and a player who picked it keeps it whatever style a server sets. The file is one
function. It answers the colour of one pixel, in display space, for every frame between the two areas:

```glsl
struct CxAreaChange
{
    vec2 uv;         // where on the screen, 0 to 1 from the top left
    float aspect;    // the screen's width over its height
    float time;      // seconds since the old area was left
    float leave;     // 0 to 1 over the first half second
    float arrive;    // 0 until the new area can be drawn, then 0 to 1 in half a second
    float progress;  // the loading bar, 0 to 1; stays 0 where the game reports none
    float seed;      // 0 to 1, another number for every area change
    int style;       // the style set: CX_AREA_MIST, CX_AREA_TILES, CX_AREA_SKETCH, CX_AREA_EMBERS or CX_AREA_FADE
};

vec3 CxAreaChangeShade(CxAreaChange a);
```

Four functions read the two areas. `uv` is a screen position, and may be any, not just the pixel's own:

| Function | Answers |
| --- | --- |
| `vec3 CxAreaOld(vec2 uv)` | The area being left, as the player last saw it, without the interface. |
| `vec3 CxAreaNew(vec2 uv)` | The area being entered, as it is now. Black until `arrive` is above 0. |
| `vec4 CxAreaOldAt(vec2 uv)` | What that pixel of the old area shows: `xyz` is its place in metres from the player character, z up, and `w` is 1, or 0 for the sky. |
| `vec4 CxAreaNewAt(vec2 uv)` | The same for the new area. All 0 until `arrive` is above 0. |

- **The load decides how long it takes, and the look cannot change that.** `arrive` stays 0 for as long as the load
  lasts, so give the wait something that keeps moving with `time`. Once the new area comes, the interface is
  back on top within a tenth of a second and the effect is gone after half a second, whatever the function answers.
  CX fades the last quarter of `arrive` into the live area itself.
- **The new area comes once what is around the player is there.** With textures or shaders near the player still
  missing, `arrive` stays 0 while they keep coming, for the seconds the player gives it at most (*Wait for nearby
  textures*, `ui.loadwait`, 20 by default). After the first second CX writes over your picture what is missing and how
  much, and any key or click brings the area at once.
- **The picture keeps moving while the game is busy loading.** CX goes on drawing the look between the game's own
  frames, with only `time` and `leave` moving on, until it has something to write over it. The mouse pointer is hidden
  for as long if the game draws it itself.
- A player who set `CX_AREA_FADE` asked for a calm change. Give them one if your look moves a lot.
- The function runs for every pixel of every frame, on every player's machine. Keep loops short.
- The struct and the four functions are declared for you in `cx_areachangein`. Do not declare them again. Functions
  and constants of your own go in the same file, above the one CX calls.

A fade through black:

```glsl
vec3 CxAreaChangeShade(CxAreaChange a)
{
    return mix(CxAreaOld(a.uv) * (1.0 - a.leave), CxAreaNew(a.uv), a.arrive);
}
```

A ring that closes on the old area and opens on the new one, with a glow that breathes in between:

```glsl
vec3 CxAreaChangeShade(CxAreaChange a)
{
    float r = length((a.uv - 0.5) * vec2(a.aspect, 1.0));
    float open = a.arrive > 0.0 ? a.arrive : 1.0 - a.leave;
    vec3 area = a.arrive > 0.0 ? CxAreaNew(a.uv) : CxAreaOld(a.uv);
    vec3 wait = vec3(0.10, 0.16, 0.30) * exp(-r * 4.0) * (0.7 + 0.3 * sin(a.time * 2.0));
    return mix(wait, area, 1.0 - smoothstep(open * 1.2 - 0.05, open * 1.2, r));
}
```

A file that does not compile is ignored whole and the stock look draws. `cx.log` has the compiler's error, numbered
from your file's first line, and then `Alloy area change's shader override did not build`.

## Content shaders

The stages above are Alloy's own. A **content pair** is yours: the `customShaderVS` and `customShaderFS` a
`.mtr` names, written the way you write them for the stock renderer. Alloy runs any pair, translated into
its own pipeline. Nothing is recognised by name.

**When it runs.** The `.mtr` names both halves, as the engine requires before it builds a content program at
all. A pair whose halves both add nothing to their stock counterparts (`#define`s, the engine's own includes,
and a `main()` that is the stock opener, the two standard calls and the hand-off) is the stock shading
already, so it draws Alloy's own lit path and builds nothing. Every other pair gets programs of its own, a
forward one and a deferred twin, plus a depth twin and two caster twins when its parts' depth is its own (see
below). They compile in the background from the first time a part on the pair draws, and are saved to the
shader cache. Until then that part draws the plain lit path.

**Arithmetic.** A content fragment half, a sky's included, compiles with exact float arithmetic: every float
operation is marked `NoContraction`, so the driver evaluates an expression as you wrote it, which is what the stock
renderer's GL compile does. A hash such as `fract(p.x * p.y)` then gives one value for one input wherever it is
evaluated, and lattice noise built on it stays continuous across its cells. Alloy's own stages compile without it.

**The vertex half** runs after Alloy's own vertex work. The stock outputs (`gl_Position`, `vPosView`,
`vPosWorld`, `vVertexNormal`, `vVertexTangent`, `fTextureHandedness`, `vVertexTexCoords`) start out holding
Alloy's own values, so a half that never touches one hands Alloy's back. Whatever it leaves is what Alloy draws
and lights: a swaying plant sways, a roof that drops itself under the floor drops. The attributes (`vPos`,
`vTcIn`, `vNormal`, `vTangent`, `fHandedness`, `vColor`, `vIndex`, `vWeight`), `m_bones` and `skinmesh`, the
matrices and the stock transform helpers (`TransformMainCoordinates`, `SkinmeshTransformPosition`, …) are
there under the engine's names. A varying the half declares of its own reaches the fragment half by name, as
the engine's link does. `cx_content_v.glsl` is the full map and `cx_constd_v.glsl` the `inc_standard` stand-in.

**The fragment half** runs as a **surface modifier**. Alloy has done the stock setup by the time your `main()`
starts: `FragmentColor` holds the texel in working space, `vFragmentNormal` the shading normal, and
`fSpecularity`, `fRoughness`, `fMetallicness`, `SpecularColor` the synthesised material. Whatever you write to
those, Alloy then lights, deferred or forward. `fEnvMapLevel` holds the reflectivity Alloy read off the diffuse
alpha, and what you leave in it drives the legacy reflection. `SPECULAR_LIGHT` and `FRAGMENT_NORMAL` are derived
from your defines as `inc_common` derives them, and `SetupSpecularity(albedo)` rebuilds the four material terms
from your `fEnvMapLevel` and that albedo, as `inc_material`'s does. A stage that binds a placeholder diffuse and
works out its own colour calls it after it has both. Where the engine would light it, at your `ApplyStandardShader()`:

- the statements before the call are the surface body;
- the statements after it run on the **lit** colour, in display space, as the engine hands it back (a local
  they read is carried over);
- a stage that calls `ComputeLighting()` itself, as an inlined or renamed copy of `ApplyStandardShader()` does, is lit
  at that call. If all it does to the colour afterwards is add light while it is linear, convert it once with
  `RevertColorSpace()` and set the alpha, the light it adds becomes its self-illumination and it stays deferred.
  Any other edit runs its `main` a second time, with the call answering the lit colour, and draws forward only;
- a stage that calls neither, or defines its own `ComputeLighting()`, lights itself, so all of it runs on the lit
  colour and its result is drawn as it leaves it.

A pair whose statements after the call change the colour, or one that reads the engine's per-light arrays, draws forward only:
the deferred path has no lit colour to give it. Statements that only set the alpha and discard on it do not count, and
neither does the hand-off `gl_FragColor = FragmentColor;`, so such a pair stays deferred. These facts are read off the
branch Alloy compiles: a conditional on `CX_ALLOY` or a capability macro (`CX_SELFILLUM`, `CX_LAYERS`, `CX_STRANDS`, `CX_SKIN`) alone (`#ifdef`,
`#ifndef`, `#if defined(...)`, `#if !defined(...)`, with their `#else`, `#elif` and nesting) counts only its CX side,
so an edit after the call under `#ifndef CX_ALLOY` keeps the deferred twin. Any other conditional counts both ways,
which is how an older build reads a capability it does not have. The alpha you leave in
`FragmentColor` (or `gl_FragColor`) is the part's coverage. `#define KEYHOLING 0` keeps the part from dissolving, as it does in the engine.
Water that lies flat never dissolves, whatever its pair says; the engine cuts it.

**Its own depth.** A pair whose vertex half runs, or whose fragment half makes its own coverage (a discard, a
written alpha, `ENVIRONMENT_MAP 1` or `NO_TEXTURE 1`), places or cuts its own depth. Its parts go through the
pair's depth twin in the prepass and cast through its caster twins: the same vertex half and the same cut as
the colour draw, so a swaying hedge's shadow sways and a hair card's shadow keeps its gaps.

**The environment.** The engine's prologue defines are there (`SHADER_QUALITY_MODE 2`, `NO_DISCARD 0`,
`BUILD_VERSION`/`BUILD_REVISION` of the running client, `varying`, `texture2D`, `gl_FragColor`), and so is
`CX_ALLOY`, so a stage can specialise for Alloy with `#ifdef CX_ALLOY`. The engine's vocabulary maps onto
Alloy's values:

- the varyings (`vTexCoords`, `vPosWorld`, `vPosView`, `vVertexNormal`, the tangent pair);
- `texUnit0`..`texUnit10` with their `textureNBound` flags (`texture7`..`texture10` as bindless handles);
- `texUnitNoise` (the engine's `solid_noise`), `texUnitEnvCube` (the area probe);
- the material terms, the fog, camera, player and wind terms;
- the module calendar (`moduleYear`..`moduleTransitionTime`), `sceneCurrentFrame`, `areaWeatherType`, the
  mouse, the wind's point sources (`windPointSourcesCount` and its five arrays) and the engine's projection
  `m_proj`, under the engine's names — these live in the `CxEngine` uniform block (`cx_envblk.glsl`), and the
  engine's names are macros over its members, so a stage that declares one of them itself (as `inc_uniforms`
  declares the whole set and `vs_beamvol` an inline `m_proj`) has its declaration dropped rather than
  colliding. An **override** of an environment must not re-declare one as a loose uniform: it would expand to
  a redeclaration of the block member and fail the compile;
- the per-light arrays (`numLights`, `lightPosition`, `lightColor`), filled per fragment from the lights binned
  there, for a stage that lights itself;
- `inc_scriptable`'s block, set by name from the engine's own constants;
- the stock helpers (`ApplyColorSpace`, `ColorToBrightness`, `AlphaDiscard`, `SetupTSB`, the noise and hash
  functions and so on).

**Self-illumination.** A fragment half also has `vec3 cxSelfIllum`, a CX name the stock client does not declare.
Write it under `#ifdef CX_SELFILLUM`, the macro defined beside it, not `CX_ALLOY`: a build that predates the term
defines `CX_ALLOY` and would fail to compile the write, while under `CX_SELFILLUM` it compiles the stock branch. It is **linear** light: zero when your `main()` starts, and what you leave in it
when `ApplyStandardShader()` is called is added to the lit colour where the self-illumination map's is, after the
lights and before the dissolve and the fog, forward, deferred and on a GUI part alike. A glow the stock stage adds
after the call in display space moves ahead of it, with the stock add kept for the stock client:

```glsl
#ifdef CX_SELFILLUM
    cxSelfIllum = ApplyColorSpace(display * glow);
#endif
    ApplyStandardShader();
#ifndef CX_SELFILLUM
    FragmentColor.rgb += display * glow;
#endif
```

A write after the call comes too late to be added, and is itself an edit after the call. A stage that never names
`cxSelfIllum` compiles as if it did not exist, so an override of `cx_content_f.shd` that predates it still builds
those stages, and a stage guarded on `CX_SELFILLUM` takes its stock branch under it: Alloy settles a capability only
when the environment in use defines it.

**Ambient occlusion.** A fragment half also has `float cxAo`, a CX name the stock client does not declare. Write it
under `#ifdef CX_AO`, the macro defined beside it, not `CX_ALLOY`. Before your `main()` runs, Alloy seeds `cxAo` from
the material's AO map (`texture11` R, or `1.0` when unbound); after `ApplyStandardShader()` returns, the clamped
`[0, 1]` value replaces the map AO term in the ambient-only occlusion factor (deferred and forward alike), leaving
screen-space GTAO and direct light separate (ADR 0061) and `/ao map 0` able to turn it off cleanly. A write after the
call comes too late. Under an override of `cx_content_f.shd` that predates `CX_AO`, Alloy neither settles the guard
nor emits `cxAo` wiring, so guarded stages keep their stock branch.

```glsl
#ifdef CX_AO
    cxAo = mix(cxAo, layerAo, reveal);
#endif
    ApplyStandardShader();
```

**Sheen and clear coat.** A fragment half may set both layers for each pixel, so one material can be velvet on its trim and
lacquer on its buttons. Write them under `#ifdef CX_LAYERS`, ahead of `ApplyStandardShader()`:

| Global | Range | What it is |
| --- | --- | --- |
| `vec3 cxSheenColor` | 0..1 each, **linear** | the cloth rim's colour; black is no sheen |
| `float cxSheenRoughness` | 0..1, perceptual | how wide the rim spreads |
| `float cxClearcoat` | 0..1 | the clear coat's strength; 0 is none |
| `float cxClearcoatRoughness` | 0..1, perceptual | the coat's own roughness |

Each starts as the material's own `CxSheenColor`, `CxSheenRoughness`, `CxClearcoat` or `CxClearcoatRoughness`, or that
parameter's default, so a stage changes the pixels it means to and leaves the rest:

```glsl
#ifdef CX_LAYERS
    vec4 mask = texture(texUnit7, vTexCoords);   // the .mtr's texture7: r = velvet, g = lacquer
    cxSheenColor *= mask.r;
    cxClearcoat *= mask.g;
#endif
    ApplyStandardShader();
```

- Values outside the range are clamped. A write after the call comes too late, and is itself an edit after the call.
- Standing water is a coat too: in the rain the thicker of the two shows.
- The layers need the modern lighting model (`light.brdf`), as the parameters do. Glass and GUI parts have neither.
- Deferred, a sheen the stage changed keeps 5 bits a channel and 7 bits of roughness in the G-buffer. One it left alone is
  read off the material whole.
- A stage that names none of the four compiles to the program it had before.

**Strands.** Hair, satin and brushed thread do not shine in a round spot but in bands across their strands. A fragment half
gives the pixels it picks such a highlight under `#ifdef CX_STRANDS`, ahead of `ApplyStandardShader()`. Each global starts as
the material's own `CxStrand`, `CxStrandRoughness`, `CxStrandAngle` or `CxStrandSecond`, which need no shader, or as that
parameter's default:

| Global | Range | Default | What it is |
| --- | --- | --- | --- |
| `float cxStrandStrength` | 0..1 | 0 | how far the bands take the round highlight's place; 0 is the highlight the surface has today |
| `float cxStrandRoughness` | 0.25..1, perceptual | 0.35 | how wide the bands are |
| `float cxStrandAngle` | degrees | 0 | which way the strands run in the texture: 0 along u, 90 along v |
| `float cxStrandSecond` | 0..1 | 0 | the second band, in the surface's own colour: 1 for hair, 0 for satin |

```glsl
#ifdef CX_STRANDS
    vec4 mask = texture(texUnit7, vTexCoords);   // the .mtr's texture7: r = satin
    cxStrandStrength = mask.r;
    cxStrandAngle = 90.0;                        // the weave's shiny threads run up the texture
#endif
    ApplyStandardShader();
```

- The second band lies a little to the side the strands come from. Hair runs from its root to its tip, so give the angle the
  texture goes that way in: 270 where the roots are at the top of it. Half a turn more puts the band on the other side.
- How bright the bands are is the surface's own `Specularity`, as it is for the round highlight. The second one also takes the
  colour of the surface, so it is strong on blond hair and hardly there on black.
- A normal map that tips the surface along its strands moves the bands, which breaks them up as real hair does.
- The direction comes from the mesh's tangents, or from its texture coordinates where it has none. A surface with no texture
  coordinates keeps its round highlight.
- A pixel has strands, or a sheen, or is skin: strands of any strength switch the other two off. A material with `CxStrand` in its
  `.mtr` has no sheen anywhere. The clear coat and standing water lie over either.
- It is the lights' highlight alone: what the surface reflects of its surroundings stays as it was. Strands need the modern
  lighting model (`light.brdf`). Glass and GUI parts, the character sheet's figure among them, have none and keep the round highlight.
- It works on opaque, cut out, blended and `NWN_ALPHA_MODE 2` surfaces, and on both sides of a two-sided one. Deferred, the
  G-buffer keeps the angle in steps of 0.7 degrees and the strength in steps of a 15th.

**Skin.** A fragment half may say for each pixel how much of it is skin, so one body texture can hold skin and armour. Write it
under `#ifdef CX_SKIN`, ahead of `ApplyStandardShader()`:

| Global | Range | What it is |
| --- | --- | --- |
| `float cxSkin` | 0..1 | how much of the surface's soft light is skin's; 0 is the light it has without a mark, to the bit |
| `float cxSkinSoftness` | 0..1 | how far light reaches past the shaded side's edge, in red further than green and green further than blue |
| `float cxThinness` | 0..1 | how thin the part is there: an ear or a nostril lets light through from behind, warm in colour |

They start at the material's `CxSkin`, `CxSkinSoftness` and `CxThinness`, or at 0, 0.5 and 0:

```glsl
#ifdef CX_SKIN
    vec4 mask = texture(texUnit7, vTexCoords);   // the .mtr's texture7: r = skin, g = thin
    cxSkin = mask.r;
    cxThinness = mask.g;
#endif
    ApplyStandardShader();
```

- Values outside the range are clamped, and the G-buffer keeps each in 7 bits. A write after the call comes too late.
- A pixel is one of cloth, skin and hair. A pixel of skin has no sheen, whatever `cxSheenColor` holds, and keeps its clear coat.
  Strands go first: where a pixel has any, from the stage or from the material's `CxStrand`, these globals do nothing.
- The colour is softened round the edge of the shade alone. There is no blur, so a shadow's edge on skin and the skin's own
  relief are as sharp as on any surface.
- What comes through a thin part needs a shadow map that holds the part, or light would shine through a whole head. So it is there
  for the sun, and for the two strongest lamps behind the pixel that cast shadows and lie within the shadow distance; not for a
  lamp without shadows, and not for the light baked into a lightmap. A wall between the lamp and the part stops it, but a part
  within 3 cm of a wall can still catch the light behind it.
- It needs the modern lighting model (`light.brdf`) and `light.sss` above 0. Glass and GUI parts, the character sheet's doll among
  them, have no skin, as they have no layers.
- A stage that names none of the three leaves every pixel with its material's own numbers.

"View space" is world space with the eye at the origin, so `normalize(vPosView)` is the view direction and
`m_view_inv * vPosView` is the world position, as they are in the engine. The full map is `cx_content_f.glsl`,
and like every library it is overridable as `cx_content_f.shd`. `cx_constd_f.glsl` is the stand-in for
`inc_standard`.

**Parameters.** A uniform either half declares reads its `.mtr` `parameter` line under the engine's own upload
rules:

- the name is case-sensitive, and a name both halves declare is one parameter;
- one value feeds a `float`, two to four values feed a `vec4`, and `parameter int` feeds an `int`;
- a `vec2` or `vec3` is never fed (the engine's `glUniform4fv` does not fit one), so it keeps its GLSL
  default;
- a uniform no line states keeps its GLSL initialiser;
- `SetMaterialShaderUniformInt/Vec4` on an object overrides a parameter its `.mtr` declares, for that
  object only, and an empty value resets them all;
- up to 1024 parameters per pair; one past that keeps its GLSL default, and `Alloy content pair` says so.

**What differs from the engine.**

- UV sets 1 to 3 (`vTcIn1`..`vTcIn3`): meshes with authored `tverts1`..`tverts3` upload them via
  `MeshArena.Fmt.StaticUv`; meshes without extra UV sets read `(0, 0)`, matching vanilla GL's disabled-attribute
  default (verified by `GpuGolden.ContentUvSets.SelfCheck.cs`).
- A ground decal on a content pair draws in the decal layer off its texel, so its fragment half does not run
  there; one whose vertex half runs stays out of the layer.
- The point sources are Alloy's own wind's (`view.wind`), so with Alloy's wind off they read none.
- With `alloy.a2cmask` on, a part in the antialiased coverage layer still draws its pair's own program, which
  writes no per-sample mask: its edges cover every sample its cut keeps, rather than the mask's dithered ones.
- The stock helpers the stand-ins supply (`NoiseSimplex2D`/`3D`, `Random`, …) are Alloy's own, with the same
  contract but not the same values. A stage that includes the engine's own file gets the engine's.
- A map a material leaves out, or names and no resource holds, has `textureNBound` 0 and reads opaque black. The engine
  leaves whatever texture the draw before put on that unit. A stage that discards and reads one channel of
  `texUnit1`..`texUnit5` without naming its `textureNBound` reads white there instead, so a missing mask cuts nothing.
- A vertex half reads `texUnit0`..`texUnit10`. The probe and noise units reach the fragment half only.

**On a GUI part.** A pair on a model in a GUI scene, such as a character panel's doll, runs one of three ways:

- A pair that samples only `texUnit0` compiles as the engine compiles it, fed `m_mvp`, `m_mv`, `m_texture`, `globalColor`,
  `screenParams` and `texUnit0`. A load screen runs this way.
- A pair with a stock vertex half that samples any later unit runs its fragment half inside the GUI's own program. It
  reads the same parameters, object values and `texUnit1`..`texUnit10` as in an area, and lights by the GUI's light.
  When it sets its own material or calls `SetupSpecularity`, it also gets stock's specular highlight from that light
  and its reflection weighted by its shine; one that does neither shades as a stock GUI part does. It has no fog, keyhole, area light or probe, and a stage's own light loop finds no lights. `texUnitNoise` samples the
  diffuse there.
- A pair that samples past `texUnit0` with its own vertex half draws its baked texture. `GuiContent` says so in the log.

A model view's doll is a creature of the client's own, so the server's object values land on the creature it copies. The
doll follows that creature's values, and its helmet follows the real helmet's. Send values to the source and the doll shows them.

**Checking it.**

- `grep "mtr shader:" cx.log` lists every pair a material named and what Alloy did with it.
- `grep "Alloy content pair" cx.log` says, per pair, which halves run, how many parameter lanes it took, which
  twins it built, and what the translation could only approximate. A pair that cannot run says why, as NOT RUN.
- `grep "ContentTable:" cx.log` shows, for a material with an object override, each parameter's value or `off`, its palette
  handles, and the pool running out, which leaves a further row on its uniforms' defaults.
- Offline, `CX_CONTENT_STAGES=<dir> ./check-shaders.py` builds every material stage under `<dir>` the way the
  engine does (from the game's own shaders, `ovr.bif` over `base_shaders.bif` as the client resolves them) and as Alloy runs it, paired with its partner by name
  where the tree has one, twins included. It fails when Alloy cannot run a stage the engine can.

**Depth.** Alloy stores the world's depth reversed: 1 at the near plane, 0 at the far plane and the sky. A content
stage still sees GL's depth. Its `gl_FragCoord.z` and its reads of `texFBDepth` give GL's window depth in every
program, the world's and the shadow casters' alike, so stock's `nearClip / (1.0 - d * fDepthToLinearModifier)` holds as it always
has. `m_proj` is the folded projection, the one that puts a vertex at the same depth as the world around it. A
fragment half that linearises depth through `m_proj` instead of `clipParams` gets the wrong distance.

## Native stages, images and passes

Wherever Alloy hosts a content stage, a module may ship an **Alloy-native version** of it: a file named `cx_` +
the stage's resref, beside the stage. Where the resource chain answers for that name, Alloy runs it in the
stage's place. A vanilla client never asks for it, so the module keeps one version that works under both
renderers. The hosts:

| host | the stage | its native version |
| --- | --- | --- |
| the sky | the `customShaderFS` a sky material names | runs in `cx_sky_fs`, in linear HDR |
| a material pair | either half of the `customShaderVS`/`customShaderFS` pair a `.mtr` names | runs in the lit stages' content region, translated like any half (above); the other half is its own native version, the plain half, or stock |
| the post chain | `fsfbpostpr` | runs in the region of the EMBEDDED `cx_fbpost_fs` (an override of that wrapper names the chain's own stage); display space, as the chain is |

Nothing is recognised by name beyond the `cx_` prefix. A resref that is one of Alloy's own stages or libraries
(`cx_sky_fs`, for a content stage called `sky_fs`) is an override of Alloy, never a native stage. `alloy.native 0`
runs the plain stages everywhere, which is the A/B; the edit drops every spliced program, and they rebuild.

A native stage differs from the stage it replaces in three ways:

- **It is built with `CX_NATIVE`** defined, so a library both versions include can tell them apart. In the sky's
  host it also means **linear HDR out**: neither the clamp to one nor the display encode applies, so a sun can be
  40 and bloom. NaN and half-float overflow are still kept out of the frame and the probe cube. A material half
  keeps its host's output convention.
- **It may declare GPU images and compute passes of its own**, on `#pragma` lines in its own top-level text. An
  include is a library, not a place to declare. GLSL ignores an unknown pragma, so the lines cost the stage's
  own compile nothing.
- **It may name a fog colour and an overlay**, which the extender's own passes consume.

The `#pragma cx_` lines of a plain stage, one the engine also compiles, are not read.

A native stage may be a **shim**: it `#include`s the stage it stands in for and replaces one part of it. The stage
marks the part with a hook, its stock code under `#ifdef <macro>`'s `#else` and a prototype under the `#ifdef`; the
shim declares its images and passes, defines the macro, includes the stage and defines the replacement after the
include, where everything the stage declares is in scope. The stage's `main()` is the program's, so the shim declares
none: each host renames the `main()` of the text with its includes in place. A sky shim still hands back linear
light, so the stage converts its display colour under `#ifdef CX_NATIVE`, `pow(c, 2.2)` as the plain sky host does.

### The declarations

```
#pragma cx_image   <name> tex2d <W> <H> <format> [flag ...]
#pragma cx_image   <name> tex3d <W> <H> <D> <format> [flag ...]
#pragma cx_image   <name> view <N> <format> [flag ...]
#pragma cx_pass    <once|frame|probe> <resref> <image>
#pragma cx_fog     <image> <x> <y>
#pragma cx_overlay <image>
#pragma cx_shade   <image>
```

Every token is a **GLSL identifier or a decimal integer**, and nothing else: a GLSL preprocessor tokenises the
line, and NVIDIA's refuses `3d:128x128x128` and `128x128` outright (`invalid char 'd' in integer constant
suffix`, `type suffix 'x' on constant literals`) — so a shape written that way would cost the stage its own
compile. Tokens are whitespace-separated and case-sensitive; a malformed line, or an unknown `cx_` verb, fails
the stage.

- `<name>` is the GLSL identifier a program reads the image by: at most 31 characters, unique among the stage's
  images, and not in the reserved `gl_` space.
- `tex2d` / `tex3d` take their extent in texels. `view <N>` is the **main view's render size** divided by `N`
  (rounded up, `N` in 1..8), so it follows the window and `post.scale`; a view image is always
  `CLAMP_TO_EDGE`.
- `<format>` is one of `rgba8`, `rgba16f`, `rgba32f`, `rg16f`, `rg8`, `r16f`, `r32f`, `r8`,
  `r11f_g11f_b10f`.
- Flags: `history` makes a second image, which a program reads as **last frame's** contents through the
  uniform `<name>_prev`; `mips` gives a full mip chain, regenerated after every pass that writes the image
  through an `image2D`/`image3D` uniform; `clamp` is `CLAMP_TO_EDGE` (`tex2d`/`tex3d` default to `REPEAT`).
  A `history` image needs a `frame` pass that writes it — only such an image's two halves swap, and a
  `history` flag on one nothing rewrites each frame is refused, since swapping it would alternate its name
  between the baked texture and a zeroed one, every frame, with nothing to see but the flicker.
- A pass's `<resref>` is a content compute stage in the chain, hosted in `cx_pass_cs`. It is dispatched
  over the named image's extent divided by the pass's **own** `local_size` (each axis rounded up), so the
  work-group size is declared once, in the GLSL, and read back off the program.
- A `probe` pass runs just before an environment-probe capture's first face, and not at all on other frames: for an
  image only the capture's faces read, such as a panorama standing in for a screen-space image. The view's own draw
  must not read it. A `probe` pass counts as no `frame` pass, so it cannot keep a `history` image or an overlay.
- `cx_fog` names the texel that holds **the colour the area's fog converges to**, linear: one texel of a
  `tex2d` image, inside it. See "The fog colour" below.
- `cx_shade` names the **clouds' shadow on the ground**: a `tex2d 32 33 r32f` image a `frame` pass writes. See "The
  cloud shadow" below.
- `cx_overlay` names an image the resolve adds **over the whole frame**, sky and scene alike: a lens flare,
  frost on the glass, a vignette. A `tex2d` or `view` image that a `frame` pass writes as an image. See "The
  overlay" below.

Budgets, refused loudly past the edge: 32 native stages a module; per stage, 32 images, 32 passes, 2d sides up to
4096, 3d sides up to 256;
512 MiB of image memory across every native stage, taken at build over the fixed-size images and again with the
measured sizes whenever the view-sized ones are made. A module has **one** fog colour, **one** overlay and **one** cloud shadow: a stage
naming any while another live stage holds it is refused. Passes run in **declaration order**.

### Binding, by name

Every program built from a native stage — the stage's own programs and each pass program — gets the stage's
images where it declares a uniform of that name. The uniform's **type** decides how:

- `sampler2D` / `sampler3D` → the image's own texture unit. Every image, and its `_prev` half, takes a
  unit of its own from **36** up (`TextureSlots.ResourceBase`), past any unit the program's own text names, for the whole
  frame, and a sampler is bound to
  it once, when its program is built. So an image reads the same from every pass that draws the program: the
  colour pass, the depth prepass, a shadow caster, a probe face, a reflection. `LINEAR` magnification, `LINEAR`
  or `LINEAR_MIPMAP_LINEAR` minification, wrap per the flags.
- `image2D` / `image3D` → an image binding of the program's own, read back off the compiled module and filled
  from the frame's descriptor set each time the host binds the program (the declared format, read-write,
  layered for a `tex3d`): bindings 0..5 in a drawing program (the lit stage's decal images
  hold 6 and 7), 0..7 in a pass. The GLSL `layout(<format>)` qualifier has to be the format the `#pragma` line declared: a
  mismatch is undefined loads and stores, so `check-shaders.py` reconciles the two and fails on a disagreement.

A material pair's two halves link into one program, so an image either half declares reads in both; a name
both halves declare is refused. Declare an image whose shape and type disagree (`sampler3D` on a `tex2d`, say),
or `<name>_prev` for an image with no `history` flag, and the stage is refused by name. Every pointed uniform is
read back once it is set, and one the driver did not take refuses the stage too. A stage's samplers count
against the driver's per-stage limit (32 on every driver Alloy has met) only where it actively reads them; a
material half sits beside the lit stage's own samplers and has few to spare, and a link that runs out says so.

A drawing program may store into an image too: with `layout(early_fragment_tests) in;` it runs only where the
scene leaves its surface visible, so a store says "this pixel showed". The next frame's passes read it: before
them, the extender issues an image-access barrier.

### The frame

Every program Alloy hosts — native or not, sky, material or post chain — gets these set by name where it
declares them. No environment declares them, so a stage declares the ones it reads, and a stage the engine also
compiles may declare them too and reads 0 there.

| uniform | what it carries |
| --- | --- |
| `int cxFrame` | the frame counter, one per presented frame |
| `int cxMain` | 1 while the program draws into the main view, 0 into an env-probe cube face or a reflection |
| `int cxFresh` | 1 when this stage's history is not one frame old: its images were (re)made this frame, or its passes resumed after a frame they did not run |
| `mat4 cxInvVp` | the main view's UNJITTERED inverse view-projection: GL clip -> world, so a `uDepth` sample goes in as `1.0 - d` |
| `mat4 cxPrevVp` | that view-projection one frame ago; equal to the current one after a frame Alloy did not draw |
| `vec3 cxEye` | the main view's eye, world space |
| `ivec2 cxView` | the main view's render size, in pixels |
| `int cxOverlay` | 1 on a frame a native stage's overlay is added, else 0 |

Every pass of a frame and every view a program is drawn into sees the **main view's** camera. A frame whose
stage did not run its passes on the frame before is a gap — indoors, out of view, `effects.sky 0`, a loading
screen — and reprojecting against a camera from minutes ago is worse than not reprojecting, which is what
`cxFresh` is for. Beside these, a pass gets every engine term the sky's fragment stage gets — the calendar and
weather scalars (`moduleYear`, `moduleTimeIntoTransition`, `areaWeatherDensity`, …) and `m_proj` out of the
same `CxEngine` block the content pairs read, plus the scriptable block, fog, time of day and the camera —
from the whole-stage environment `cx_stageenv`, one upload for both.

### When things run

- At the frame's **head**, after everything is staged and before the depth prepass, on the main view only:
  every live native stage's images are made if they are not, or remade when a view resize changed a view-sized
  one, and its `once` passes run over them. They re-run after a device loss, after a module change, and
  whenever a resize remade any image.
- Before that, once for the module, its passes are compiled. While a loading picture covers the screen that happens off the
  frame, and the picture waits for them. A sky's are compiled off the frame on one that is seen, too: the area's dome draws
  plainly until the stage, its passes, its pipelines and its textures are all there, and the stage then takes the sky over
  on one frame. The plain dome wears its `texture0` when that is the mesh's own picture (the `.mtr` names none, or one of its
  own name), and the fog's colour when it is anything else, since a hosted stage's first texture is often a table or a mask.
  A material's have nothing to stand in for them: drawn on a seen frame before they are made, they are compiled there and
  then, and that frame is late.
- Then each stage drawn in the previous frame, or staged in this one, swaps its history images and runs its
  `frame` passes. The sky and the material pairs are staged ahead of the head, so their passes run before the
  frame draws them. A stage nothing draws — a sky indoors, a material none of the frame's batches use — stops costing
  anything a frame after it leaves, and comes back with `cxFresh` 1.
- After every dispatch: an image-access and texture-fetch memory barrier, then a mip regeneration for each
  image the pass bound as an image and declared `mips`.
- `/alloy` prints the passes' GPU time as `native passes …`, and the `native stages:` clause of the `[alloy]`
  period line names each stage, how many passes ran this period, how many frames ran with no history (`cxFresh`
  1; a steady view has none) and how much image memory it holds.
- `/alloy snap` writes the frame's finished scene colour into `cx_snap/` in the game's `logs` folder as one `<set>_vkscene.pfm` (float
  RGB, rows bottom-up; `tools/snap/snap_stats.py` reads it), and every live stage's images, level 0, beside it as
  `<set>_native_<image>.cxi`: a `CXI <w> <h> <d>` line, then float RGBA, rows bottom-up. `cx.log` gets a
  `[snap]` line per pass and per program a host draws, with what its frame uniforms, samplers and images hold at
  that moment beside what they should. Each pass's plain-value uniforms go to `<set>_native_<pass>.uni` (the
  dome's to `<set>_native_<stage>_<program>.uni`), a `name f|i values…` line each, and
  `tools/sky/preview.py --uniforms <cx_snap>/<set> --size <view>` replays them, so the game's exact frame renders
  offline. A uniform a pass does not read is not in its file: pin one that a patched copy reads with `--scene`.

### The fog colour

A plain dome feeds the fog its texture's mean colour, and `fog.sky` pulls fully fogged geometry, the skyfade
band and the horizon band (`fog.skyband`) toward it, so the fog meets the sky without a seam. A hosted stage's
textures say nothing about its colour, so without a `cx_fog` texel the fog keeps the area's flat colour —
which, against a sky drawn by a shader, is a wall of the wrong colour along the horizon.

With one, the extender copies that texel back every frame its stage runs, without waiting on the GPU: the
colour arrives two frames late and is the colour total fog converges to from then on, in place of any dome's
mean. A frame pass should write it, since a sky changes over the day; any native stage may name it, a sky's being
the usual one. The area's own colour still owns the near and middle of the ramp.

### The cloud shadow

A sky that grows clouds can shade the world under them. Its `cx_shade` image is a grid of 32 x 32 cells on the ground,
each the share of the area's sunlight that reaches it (0 none, 1 all), and a 33rd row whose first five texels place it:
the world x and y of cell (0, 0)'s centre, the cells per metre, and how many metres the light walks sideways (x, y) for
each metre it climbs. A cell size of 0 casts nothing. Put the cells on whole multiples of their size in the world: a
grid that moves with the eye by less than a cell makes the shadows' edges crawl.

It is copied back as the fog's colour is, two frames late, and goes into the `CxPass` block (`uCloudMap`,
`uCloudSlope`, `uCloudShade`), so it costs no texture. `CxSunShadow` (`cx_sunshadow`) multiplies it in, and with it
every surface, blade, wave, particle and wisp of fog the area's sun lights; a stage that asks `CxSunCast` instead gets
the scene's own shadows alone. Past the grid the nearest cell stands. Interiors take none.

### The volumetric fog

With `vfog.enabled` on, the fog a stage takes through `CxFog`, `CxFogFactor` and `CxFogReveal` (`cx_fog`), and the
sky's through `CxFogSky` (`cx_fogmix`), is the volume's: in-scattered light and transmittance between the main
view's eye and the fragment, `lin * T + S`, out of the 3D texture `uVFogVol` on unit 32. `CxVFogAt(world)` and
`CxVFogSkyAt(world)` (`cx_vfog`) are the lookups themselves, for a stage that fogs by its own expression. `uVFog.x`
is 1 while the pass reads the volume -- the main view only; a probe face or a reflection reads the ramp -- and a
stage that branches on it keeps both paths, since the switch is the player's (or the server's) and moves live.
The volume is built from the area's fog colour, start and end; a native stage's `cx_fog` texel still feeds the
sky colour it is pulled toward (`vfog.sky`). The resolve grades the share of a sky pixel's light the volume put there
(`S` over the pixel) the way it grades the fogged geometry beside it, so the two meet without a seam whatever the exposure;
with no dome at all, it covers the bare clear colour with the volume's whole ray (`CxVFogSkyUv`) itself.

### The overlay

The resolve samples the `cx_overlay` image across the frame (bilinear, so a `view 2` image is upsampled) and adds
it, as display-linear light, **after** the tone curve and before the encode — over a sky pixel, which the
resolve does not tone-map (`post.skyraw`), and over the scene, which it does, alike, so a lens ghost that crosses
a ridgeline stays one ghost. It is added only on frames its stage's `frame` passes ran, which is the main view
of a frame that stage is drawn in; in a probe face or after a gap there is none.

A content post chain with an effect of its own can stand aside for it: where the hosted `fsfbpostpr`
(`cx_fbpost_fs`) declares `uniform int cxOverlay;`, the extender sets it to 1 on a frame an overlay is added
and 0 otherwise. The chain declares it, under `#ifdef CX_ALLOY` so the stock client never sees it, and an
extender build that predates overlays leaves it 0.

### When it fails

A native stage that fails **anywhere** — a malformed declaration, a budget, an image that cannot be made, a
pass that is not in the chain or will not build as a compute pipeline, a stage that will not translate or
will not compile, a program whose images disagree with it, or a block a pass has no buffer for — is logged
once by name with the reason, and its host runs the
**plain stage** instead. That fallback is the module's own: a real picture, not a stub. The refusal is a latch.
A native sky that gives up mid-frame moves that one sky stage onto the plain program and stays there; a material
pair rebuilds from its plain halves the next frame that asks. A module change, a device loss or an
`alloy.native` edit is what clears it. `grep StageResources cx.log` is the whole story, and the `native stages:`
clause names each stage with what it runs, or `FELL BACK:` and the reason.

The native stages, their images and their passes have a **module** lifetime — a module change drops them, and
they die with the device.

Offline, `./check-shaders.py` always compiles the fixture under `tools/native/fixture/` — a
native sky, its fallback stage and its three passes; a native material pair whose vertex half reads the image its
fragment half declares, with its pass; a shim of a material half; and a native post chain with its pass — and does the
same for every native stage it finds under `CX_CONTENT_SHD` and `CX_CONTENT_STAGES`, each the way its host
builds it, and fails a material half whose image uniform the translation turned into anything else. It reads a stage's
host and half off its text with its includes in place, so a shim checks as the material half it is. It mirrors
the pragma grammar — and pins that mirror to the extender's own parser by running the
accept/refuse lines out of `StageResources.SelfCheck.cs` through it — so a stage whose declarations the extender
would refuse fails the gate instead of a player's first frame. A pass stage missing from the chain, an image
uniform whose `layout` format or 2D/3D-ness disagrees with its declaration, and a `history` image or an overlay
no frame pass writes all fail there too. `tools/sky/preview.py` renders a native sky offline through that same
parser.

### The sky engine

CX's own sky (`cx_skyengine`, with its libraries `cx_se_*`) is a native sky stage like any content one, with
two differences. Its text is embedded in the extender: `VanillaShader.Owned` answers those names from
`ShaderSource` whatever `alloy.vanillabridge` and `alloy.native` say and whether or not the module ships a sky,
and a content `.shd` of the same name still wins (ADR-0024). And its stage is declared with `embedded`: its
name is one of Alloy's own embedded files, which `StageResources.Reserved` refuses for a content stage.

It draws no dome. One triangle covers the view (`cx_skycover_v`, which is not an override point), under the depth test
that keeps a dome where nothing was drawn, and `vPosWorld` is a point far along the pixel's own ray from the eye. The
area's skybox model only says that there is a sky: many servers' models are open at the top, and an engine drawn over one
had a flat hole of the fog's colour there. A `.shd` that replaces the engine gets the screen's 0 to 1 in `vTexCoords` and no
textures, not the dome's.

It takes the sky over whole. Its passes, its program and the pipelines that draw it are built off the frame, side by side, and
until the last of them is there the area's own sky draws on, the module's native one with its fog colour, overlay and cloud
shadow or the game's. On the frame that finds everything built the engine takes them all over; a server that turns it on in
the middle of play stops no frame. The same goes for switching it back on, when only the passes are to be built.

Its values arrive in one std140 block, `CxSky` at binding 7 (`vec4 cxSkyV[716]`, 11456 bytes), packed each frame by
Rust (`cx_core::alloy::sky`) and uploaded through the colour pass's buffer table. The block is declared through the
`CX_SKY_DECL` macro in `cx_se_block.glsl`, not written out: the content translator rewrites a `uniform` declaration
it sees, and a macro it does not expand is the one form that reaches the compiler as written. Which field is which
vec4 lane is generated from `tools/sky/schema.tsv` by `tools/sky/gen.py`, into the GLSL, the Rust table and the
wiki's field reference; the `sky-schema` gate fails when any of the three is stale.

It fails like any native stage (above): logged once, then the area's own sky draws. The latch is the session's
(`cxrs_sky_failed`), cleared by a module change, a device loss or an `alloy.native` edit, and while it is held the
client stops advertising `cx_cap_sky` at its next login. `tools/sky/preview.py --engine` renders the embedded
engine offline, with `--profile` taking a `sky.profile` JSON object; the server side is in
[the policy contract](ui-policy-contract.md#sky-engine).

The engine's looks are data beside its shaders and fall back the same way: `cx_skylooks.2da` from the game's
resources wins whole, and with none the copy embedded in the extender (`tools/sky/cx_skylooks.2da`) is held. A file
that is there but will not read, or is not a 2DA, does not fall back to CX's copy: it leaves only the look `default`,
so a broken module file shows as a plain sky and a logged reason rather than as CX's looks passing for the module's.
`preview.py --engine --look <id>` draws a look from CX's copy, or from a file given with `--looks`.

## The guards

An override that fails to compile or link costs you a log line and nothing else: the
extender rebuilds from its embedded default.

The dangerous overrides are the ones that build **perfectly** and are still wrong,
because they were written against an older version of a contract the C# side still
holds. Those failures are silent — a black world, missing shadows, a washed-out frame,
and an empty log. The guards exist to turn each of them into a log line.

Every guard works the same way: it inspects the text that **actually compiled**, and if
it disagrees, the program is thrown away and rebuilt from the embedded stage. The frame
is then correct and merely un-restyled, and you get a line naming what to fix.

Guards match **named terms**, not whole files. You can restyle, reformat and rename
freely around them; what you cannot do is drop the term the rest of the pipeline is
built on.

### Record — the per-draw SSBO layout

**Applies to:** `cx_own_vs`, `cx_ownlit_vs`, `cx_ownlit_fs`, both `cx_water_*`, `cx_deferred_cs`
(as `CxDraw`); `cx_cast_vs` (as `CxCaster` *and* `CxDraw`).

**Rejects:** a `struct CxDraw` declaring a different number of trailing `vec4` fields
than the C# stride stages. Counted, not compared, so renaming or reformatting the fields
is fine. A stage that declares no record at all cannot disagree and passes.

`cx_cast_vs` (#302) carries three terms of its own: `struct CxCaster` must be exactly
two `vec4`s and no `mat4` (the 2026-08-30 misrender was precisely a leftover `mat4` --
a 96-byte GPU stride over a 32-byte stage, every caster baking at a random part's
matrix); the stage must read Alloy's record through the ownership slot, spelled
`uDraw[int(uCaster[gl_BaseInstance].aux.x)]` verbatim; and it must keep the skinning
branch (`uBone`). Lose the branch and every creature casts its bind pose while it
animates -- it links fine and says nothing.

**Why:** the record is a contract with a C# constant. Declare too few fields and every
draw reads its neighbour's model matrix and material — a black, streaked world, silent.

**You see:** `OwnedDrawService: a content .shd for the <program> program disagrees with
the pass ... Ignoring it and building the embedded stages, which agree.` The caster pass
prints its own equivalent.

### Cutout — per-draw alpha

**Applies to:** the `cx_own_*` and `cx_ownlit_*` pairs.

**Rejects:** a fragment stage without `uAlphaCut`, or one that reads `vAlpha` without a
vertex stage that supplies it.

**Why:** a stage written before per-draw alpha links cleanly — a uniform the block lacks
has location `-1` and the write lands nowhere — and renders every cutout and blended
surface solid.

**You see:** the same `RebuildEmbedded` line as Record; it names both possibilities.

### Skin — creature skinning

**Applies to:** `cx_own_vs`, `cx_ownlit_vs`, and only while skinned parts are armed.

**Rejects:** a vertex stage with no `CX_FEAT_SKIN` branch.

**Why:** a vertex stage predating skinning links perfectly and the missing bone
attributes are simply disabled — so a robe renders in its **bind pose** at the node
matrix, silently.

### Linear — do not encode

**Applies to:** every Alloy fragment stage except the resolve — `cx_own_fs`,
`cx_ownlit_fs`, `cx_water_fs`, `cx_grass_fs`, `cx_bloomdn_fs`, `cx_bloomup_fs`.

**Rejects:** any use of `CxRevert` or `CxSoftClip`.

**Why:** the Alloy frame is linear end to end and the resolve encodes it once. A stage
that encodes as well hands display-space values to a target that gets encoded a second
time. The whole frame washes out, and nothing says so.

**You see:** the rebuild line from the owning pass — `PostChain: the <what> override is
refused ...` for the bloom stages, `GrassField: grass override still encodes to display
space ...` for grass.

### Resolve — the same guard from the other end

**Applies to:** `cx_resolve_fs`, the one stage that must encode.

**Rejects:** a stage that calls `CxLinear` (decoding a target that is already linear —
the frame comes out a gamma dark), or one with no `CxEncode` at all (the frame stays
linear and washes out).

Tonemap and dither around those terms as you like. The colour-space decision is not
yours to change; the rest of the pipeline is built on it.

### Post stack stages — neither end of the guard

**Applies to:** `cx_postgam_fs`, `cx_toon_fs`, `cx_smaablend_fs`, `cx_taa_fs`, and every stage the display-space post stack grows (ADR 0020). The aa stage's two own passes (`cx_smaaedge_fs`, `cx_smaawgt_fs`) are plain fullscreen programs: no `uSrc` contract, but they must keep the sampler names the C# side binds units to.

**Rejects:** a stage that calls `CxEncode` (a second encode, a gamma too bright) or `CxLinear`
(the frame goes linear, a gamma dark), or one that dropped the `uSrc` sampler the stack binds the
previous output to.

The contract a stage keeps: declare `vec4 CxStage(vec4 c)` over the display-space input and hand
display space on; the shared main dithers after it. `uDepth` carries the frame's depth for a stage
that wants it; take its size from `textureSize(uDepth, 0)`, which is not always `uSrc`'s. Under FSR the colour a stage
reads is whole and still, but the frame's depth moves by a sub-pixel jitter every frame. `cx_toon_fs` is handed a
depth averaged over the frames at the display's size instead, so an outline drawn from it holds still; the other stages
read the jittered one. The depth is reversed: 1 at the near plane, 0 at the far plane and the sky. Under the projection the stack hands
a stage, that depth is the NDC z itself, so it linearises as `uProj[3].z / (d + uProj[2].z)` (`CxDepthViewZ` in
`cx_depthlin`), not through GL's `d * 2.0 - 1.0`. A stage whose override AND embedded text both fail is dropped from the stack with
`PostStack: the <name> stage did not build -- DROPPED`, and the frame resolves without it.

### Depth decode

**Applies to:** `cx_depthlin`, the one decode from world depth to view distance.

**Rejects:** nothing. Every Alloy reader of the scene's depth calls `CxDepthViewZ`, so an override changes
the distance ambient occlusion, reflections, fog, decals, the deferred lights and the soft particles all see.
The world's depth is reversed and its projection folded, so the stored depth is the NDC z: an override that
decodes it as GL's `d * 2.0 - 1.0` puts every one of them wrong at once.

### Caster inertness

**Applies to:** `cx_cast_fs`.

**Rejects:** `discard` or a written `gl_FragDepth`.

**Why:** the caster pass renders into a depth-only FBO, so those two are its entire
silent-failure surface — a `discard` means the caster casts no shadow at all, and a
written `gl_FragDepth` displaces the depth the map is compared against into acne or
peter-panning. Neither errors, neither logs.

`cx_cast_vs` additionally must keep `uBone`: without the skinning branch every creature
casts its bind pose.

### Depth — the prepass expression

**Applies to:** `cx_own_vs` and `cx_ownlit_vs`. Water is exempt — it tessellates,
so its evaluation stage is what projects, and it does not take the prepass.

**Requires, character for character:**

```glsl
invariant gl_Position;
...
gl_Position = uVP * d.model * vec4(aPos, 1.0);
```

**Why:** the depth prepass writes these depths and the colour pass re-tests them with
`LEQUAL`. `invariant gl_Position` only guarantees a bit-identical result for the *same
sequence of operations* — `uVP * (d.model * pos)` is a different sequence, and a ULP of
drift the wrong way punches speckled holes in lit surfaces.

**This one does not rebuild.** An override that rewrites the expression is accepted and
the **depth prepass is turned off** for the session, which is correct but slower. You
see:

```
OwnedDrawService: a content vertex .shd does not carry `gl_Position = uVP * d.model *
vec4(aPos, 1.0);` under `invariant gl_Position;` -- no depth prepass
```

If you want the prepass back, keep the expression.

### Pass block — the shared scene terms

**Applies to:** `cx_pass`, the library every Alloy lighting stage includes for the `CxPass`
uniform block.

**Rejects:** a copy whose member list is not the embedded one, member for member and in
order — and, from the C# side, a block whose std140 offsets no longer match the ones
`AlloyRenderer`'s `Pb*` constants stage. The block is a byte layout filled once per pass, so a
member added, removed or moved in an override reads every term after it out of its
neighbour's bytes: a silent frame, not a link error. `RendererContract.PassCheck` computes the
layout from the GLSL itself, so reformatting and comment changes are free and a reorder is not.

The block grows at the end, never in the middle. A copy taken before one of these lanes was added is
missing it and all that follow:

| lane | what it carries |
|---|---|
| `uShBudget` | `shadow.perpixel` — lights a PIXEL may shadow at all; the rest light it unshadowed. 0 = no budget, which is also the pre-budget ranking (`-f2`) in every walk that reads it. |
| `uLightFloor` | `light.floor` — the absolute display-linear brightness a light's reach ends at, as against `light.binreach`'s share of the authored radius. 0 = the authored radius. |
| `uFullModel` | `light.fullmodel` — the share of the pixel's brightest light above which a light keeps the near-field core, the source-sized lobe and the subsurface leak. 0 = every light keeps all three. |
| `uLocalDynNear` | The near plane each slot's moving-caster page was baked with, four slots to a `vec4`. 0 = the still cubes', `uLocalPlane.x`. |

A caller that fills the block itself (the lightmap bake) leaves all of them zero, which is why
zero has to mean "as before" in each of them.

### Lanes — the G-buffer's last target

**Applies to:** every stage and library an override reaches.

**Rejects:** a text that declares `out float oGb3` (an older `cx_gbuf`) or `sampler2D uWxStand` (an older
`cx_wx_sphead`). The target held the standing water as a float; it is an integer word now, whose low byte is the
water and whose rest is the pixel's own layer.

**Why:** a float written to an integer target, or sampled from one, builds and links, and has no defined value.

**You see:** `... declares the G-buffer's water as a float -- using the embedded libraries` (or `building the
embedded default`, when it is a stage).

### Not guarded

`cx_post_vs`, `cx_grass_vs`, `cx_cluster_cs`, `cx_defshadow_cs`, `cx_vfog_cs` and `cx_vfogsum_cs` carry no guard.
`cx_deferred_cs`, `cx_moverdebt` and `cx_moverapply` carry one: they read a G-buffer pixel's draw by its slot -- the lightmap record
(`CxChart`), and for `cx_deferred_cs` the sheen in `CxDraw` too -- so each is held to those records' counts, and a
stale one stands its pass down for the session.

The first two read no per-draw record and write no colour; an interface break in them
fails the **link**, which the build-failure fallback already refuses with a log line.
`cx_cluster_cs` does read a C#-strided record, but as a bare `vec4 uLights[]` with the
stride open-coded on both sides rather than as a struct — the counting guard cannot reach
it, and a text match on the indexing arithmetic would forbid restyling. It is stated here
rather than guessed at: an override of the cluster build that gets the stride wrong will
fail silently.

Past that record, `cx_deferred_cs` is the same case from the other end: it reads `uLights` and the cluster
table through the shared `cx_lightfrag` library rather than restating either, so what an
override of it can get wrong is the lane decode (`cx_gbuf`, a library of its own) or the
arithmetic that turns the walk's result into the pixel. Neither is a text match away. The
guard that does exist is the knob: `light.deferred 0` puts the whole frame back on the
forward loop, which is the A/B to reach for when an override of this stage looks wrong.

`cx_moverdebt` and `cx_moverapply` are the same case again, and the same two A/Bs bound them:
`lightmap.movers 0` takes both passes out of the frame entirely, and `light.deferred 0` puts the
mover debt back inside the forward light loop, where it is computed per fragment per light
instead. An override that gets the subtraction wrong shows as creature shadows that are too
dark, too light or in the wrong place on baked ground -- never as a missing draw.

`cx_vfog_cs` and `cx_vfogsum_cs` write only the fog volume, so an override that gets them wrong shows as wrong fog and
nothing else, and `vfog.enabled 0` is the A/B: the fog group's ramp draws the fog again.

`cx_defshadow_cs` is bounded by the same knob: an override that writes a wrong record shows as
point-light shadows in the wrong place on deferred pixels only, and `light.deferred 0` takes the
forward loop's own taps instead. One that fails to link stands `light.deferred` down for the session.

## Where this is enforced

The guard predicates live in `managed/Alloy/Core/ShaderContract.cs`
(`RecordSafe`, `CutoutSafe`, `SkinSafe`, `LinearSafe`, `ResolveSafe`, `DisplaySafe`), `managed/Alloy/Core/RendererContract.cs`
(`DepthSafe`, `SlotSafe`), `rust/cx_core/src/alloy/shader/overrides.rs` (`blocks_safe`) and
`managed/Alloy/Pass/CasterPass.cs` (`CastVsSafe`, `CastFsSafe`). Each is asserted
in both directions by the SelfCheck suites — the embedded stages pass, and deliberately
broken text is refused — and `run-demo.sh` fails the build if any suite fails. The one
exception is Skin, whose refusing direction cannot be asserted there: it short-circuits
on an arming flag that is set after SelfCheck runs.

`managed/Alloy/Shaders/<resref>.glsl` is each stage's composition: a list of `#include`
lines naming the libraries it is built from, spliced by `ShaderSource` when the stage is
compiled or dumped. `managed/Alloy/Core/ShaderStages.cs` keeps the rest of the contract --
which resrefs are overridable, and the header each dumped file carries. The offline checker
`check-shaders.py` compiles those same files rather than restating them.
