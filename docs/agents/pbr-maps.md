# Normal, height and roughness maps: vanilla and Alloy

Reference for agents who build, review or debug anything that makes, changes or draws a material's normal
(`texture1`), height (`texture4`) or roughness (`texture3`) map: map derivation, texture upscaling, parallax,
or the lit stage that reads them. Part 1 says where Alloy draws these maps the way vanilla does and where it
differs. Part 2 is field data from a curated PBR remaster of stock tilesets, built and judged map by map.

Labels, used throughout:

- **Same path**: Alloy runs the stock computation. The `origin/main` line is cited.
- **Differs**: Alloy departs from stock on purpose. The line is cited.
- **Vanilla only**: observed on the vanilla client. Not yet seen under Alloy, but every case below runs on
  a Same path row, so expect it there too until a test says otherwise.

Stock shader references are to the game's override data (`ovr.bif`), by file, line and constant.

## 1. What each renderer does

| Topic | Vanilla | Alloy | Label |
| --- | --- | --- | --- |
| When parallax runs | Only with `texture4` bound, on the tangent shader stage (`inc_standard.shd:213-217`). A model compiled without tangents draws with `fslit` and reads no height map. | The same rule ([`materials.md`](../spec/materials.md), "The maps follow the shader the engine picks"). | Same path |
| The march | `DisplaceTextureCoords` (`inc_displacement.shd`): base shift `fDisplacementBase` 0.05 UV, growing toward grazing angles. The step cap is `fDisplacementMaximumIterations` (32 at high shader quality, 16 below). It falls with view angle (0.5) and distance (0.125), is scaled by screen height over 1080, and is rounded to a whole number. | `CxDisplace` ([`cx_ownlit_synth.glsl:43`](../../managed/Alloy/Shaders/cx_ownlit_synth.glsl)) uses the same constants. The cap is in `CxDisplaceCap` ([`cx_ownlit_head.glsl:128`](../../managed/Alloy/Shaders/cx_ownlit_head.glsl)). A self-check oracle copies the stock march (`GpuGolden.Parallax.SelfCheck.cs`). | Same path |
| Few steps | Marches whenever the count exceeds 0.5. | Fades the relief out below 4 steps (`cx_ownlit_synth.glsl:66`). Only distant, grazing surfaces are affected. | Differs |
| `DisplacementMultiplier` / `DisplacementOffset` | Read only when the `.mtr` names both custom shaders. A multiplier of 0 or absent means 1.0 (`fDisplacementMultiplierDefault`). It scales the reach **and** the step count. | The same: 0 counts as 1 (`cx_ownlit_synth.glsl:45`; [`materials.md:39`](../spec/materials.md)). | Same path |
| Tangent frame | One tangent and handedness per vertex, from the mesh (`inc_transform.shd` `SetupTSB`). | Uses the mesh's tangent when it supplies one (`cx_ownlit_synth.glsl:197-210`). Otherwise it builds a per-pixel cotangent frame from screen derivatives, which handles mirrored UVs (`:211-224`). | Same path with tangents; Differs without |
| Normal decode | R and G only, Z rebuilt, green up (OpenGL). | The same (`cx_ownlit_synth.glsl:249-250`). Green unflipped was measured against vanilla frames. | Same path |
| Occlusion | Only from the height map: the height against a blurrier tap of itself (`inc_material.shd:307-311`). | The same height term (`cx_ownlit_synth.glsl:236`), plus an AO or ORM map in `texture11` (`:272`) and screen-space AO. All three shade ambient light only ([ADR 0061](../adr/0061-screen-space-occlusion-darkens-direct-light.md)). | Differs (adds) |

What follows from the table:

- **Map faults carry over.** Any fault caused by a height map's shape, or by a mesh's tangents and UVs, shows
  in Alloy as in vanilla. A Part 2 fix belongs in the map or the model, never in a renderer special case.
- **Mirrored-UV swimming is one exception.** Alloy's derivative frame removes it, but only on meshes that
  supply no tangents.

## 2. Field data from a curated remaster

Every verdict here was given on the **vanilla client**, in game, by a curator looking at each set. Depth
values are the authoring tools' height scales, not `DisplacementMultiplier`.

### Upscaling block-compressed stock art

Stock textures are mostly 512 px or smaller and heavily DXT-compressed. A 4x learned upscaler reads the 4x4
compression blocks as detail and invents structure from them:

- **Shards and spots**: hard shards on stone, "leopard spots" on shingles. "Stylized" up close, fine at a
  distance.
- **Flakes**: dithered speckle returns as curled flakes of one size. Stone reads as crinkled paper, wood
  as bark.
- **Freckles**: green, purple and orange specks on near-black surfaces, one 5-6-5 tint per BC block.
- **Specks on strands**: invented dark specks on straw and fur. Fine coat patterns (spots) became hard
  blobs.

What was tried:

- Four variants failed on one stone texture: two upscale models, a median pre-filter and a softening
  pre-filter.
- Some textures could not take the upscale at all and had to use a plain resize or replacement art:
  strands, fine coat patterns, small or dark creatures.
- No single number told failing sets from passing ones (tested on 16 sets: fine-detail share, neighbour
  correlation, block-grid energy, gain over bicubic). Detection needs a 1:1 look beside the source.

### Maps derived from the colour read the painting

Derived normal, height and roughness maps follow brightness, so they encode what was painted, not what is
there. Each case below needed a per-texture fix:

- **Pits and grooves.** Painted stains became pits in plaster. Painted coat spots became grooves and rings
  until they were painted out before derivation.
- **Wrong relief.** Plank gaps and mortar joints came out barely deeper than the faces. A plank floor's
  height was near-white, so it had no gaps. Painted crevice shading also deepened what was already dark.
- **Bars sank with the glass.** Painted window bars sank with the glass behind them once the glass had
  depth. They had to become a separate cut-out mesh.
- **Painted darkness caught coloured light.** Upscaler relief on a near-black painted shaft did this.
  The fix was a flat normal and height there.
- **Cut-outs moved.** Alpha-cut textures need the height faded out under the alpha, or parallax shifts
  the cut-out edge.
- **Strands bent.** Straw and hair bent into curls, swelled into lumps, or read as bark at any depth or
  blur. Strands ship with no height map at all, and the normal carries the strands.

### Parallax faults, and where each was fixed

These are Vanilla only observations; each runs on a Same path row above.

| Symptom | Cause | Fixed in |
| --- | --- | --- |
| Rows flicker while walking toward them | A sharp step (cliff) in the height. As the rounded step count changes, the hit point jumps across the cliff. A CPU copy of the march measures the jump: 11-14 px (at 1024) flickered, 2.8 px passed, typical walls and cobbles 0.3-0.4 px. Lowering depth barely helped. | Height map: ramp each cliff on its low side |
| Streak or slide at an atlas band edge | At grazing angles the shift reads the neighbouring band | Height map: raise band separator rows to full height |
| Brick edges turn to spikes on a strip that wraps a corner | The strip is smoothed across the corner in one smoothing group, so parallax runs off the edge | Model: crease groups. Never the height map |
| Texture swims (slides with the camera) | A vertex shared by mirrored and unmirrored faces averages their tangents | Model: unmirror, or keep the two apart |
| Swim on a small atlas island | The island is mapped at a fraction of its neighbours' texel density, so the 0.05 UV shift covers metres | Model: move the faces to their own tiling material at the neighbours' density |
| A "shell" sliding over a big roof | One repeat spread over many metres (3-14 m) | Model: the UVs, not a shallower map |
| Flat decal floats over the floor | The floor's relief sinks below the decal's plane | Model or bake the decal in |
| Bumps "pillowy", the surface "rolls" | Height too deep | Height map: shallower depth with a groove curve (in the tools' units: cobbles 0.42, walls 0.35, plaster 0.4 of the wall depth, ground decals 0.33). Off-the-shelf generator defaults were "far too strong" |

### Size and compression of authored sets

Authored sets ship block-compressed with a full mip chain. The curated pipeline's codec table is:

- colour: DXT1, or DXT5 with alpha;
- normal: BC5;
- spec, roughness and height: BC4.

That table's source standard was not checked for this doc.

Support maps shrink well:

- **Tileset.** Normals 1024→512 px and spec, roughness and height 1024→256 px read as "not noticeable" in
  game. A full tileset dropped from 1,396 to 566 MiB raw.
- **Creatures.** 90 creature sets dropped from 849 to 121 MB.

These figures are disk sizes, not video memory. Runtime frame cost of authored against derived maps was
never measured: there is no data either way.

## 3. Checklist for a feature that derives or upscales maps

1. **Scope.** Which meshes does it touch? Can a content author opt a texture, model or module out? The
   field data says many textures need to.
2. **Authored maps.** Does an authored map, and its authored depth, always win?
3. **Upscaler input.** Is the input block-compressed stock art? If so, expect shards, flakes and
   freckles. Look at it 1:1 beside the source; no metric replaces that.
4. **Derived height cliffs.** Run the march at every step count from 4 to 32 and report the worst jump.
5. **Model faults.** Atlases, wrapped strips, mirrored UVs and sparse UVs are model faults that a
   derived map cannot see. Name who fixes them.
6. **Codecs.** Normals need BC5. BC1 shares 5:6-bit endpoints across a 4x4 block.
7. **Cost.** Benchmark with `/alloy bench` on and off. Count video memory, not disk.
