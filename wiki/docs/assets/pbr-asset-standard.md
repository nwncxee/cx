# PBR & Asset Standard

!!! info "Good to know first"
    This page assumes you can open an ASCII `.mdl` in a text editor and know what a `.mtr` is. [MTR Additions](mtr-additions.md) holds the full CX `.mtr` parameter reference.

This is a shipping standard for physically based (PBR) textures, materials and models in *Neverwinter Nights: Enhanced Edition*. It covers map values, codecs, sizes, binary models, face counts, and the faults that keep coming back. It comes from a curated remaster of stock tilesets and creatures that was judged in game one map at a time. The numbers were measured on that work unless the text says otherwise.

The standard targets the **vanilla client first**. Alloy, the CX renderer, reads every stock map and parameter the way vanilla does, so one file set serves both. A fault in a map or a model shows in both renderers, and its fix belongs in the map or the model.

## The short version

| Area | Rule |
| --- | --- |
| Names | Lowercase resrefs, at most 16 characters. A material name is at most 14, so every map is the material plus `_d`, `_n`, `_s`, `_r`, `_h` or `_o`. |
| Colour | Holds no light and no shadow. DXT1, or DXT5 when it has alpha. Never DXT1 with alpha. |
| Normal | OpenGL, green up. BC5 (ATI2). |
| Spec, roughness, height, AO | One channel each, BC4 (ATI1), linear. |
| Mips | Every map has a full mip chain. |
| Sizes | Colour at full size. Normal and AO at 512 px. Spec, roughness and height at 256 px. |
| Height | White is the surface. Ramp every sharp step, or parallax flickers. |
| AO | In its own map, never baked into the colour. |
| Models | Edit in ASCII, ship in binary. Fix smoothing groups after every decompile. |
| Faces | No fixed budget. Count what you add against what the model already has. Hard limit: 65,535 unique GPU vertices per mesh. |
| Proof | Judge in game, at 1:1, beside the stock art. A clean render or a passing check is not a pass. |

## Materials (`.mtr`)

### A complete material

```text
customshadervs vslit_nm
customshaderfs fslit_nm
renderhint NormalAndSpecMapped
texture0 mywall01_d
texture1 mywall01_n
texture2 mywall01_s
texture3 mywall01_r
texture4 mywall01_h
// Read by CX only; vanilla ignores it
texture11 mywall01_o
```

Bind every map you have. Parallax runs only when `texture4` is bound. A model compiled without tangents draws with `fslit`, which reads no spec, roughness, height or glow map, so keep `renderhint NormalAndSpecMapped` in the material or the model. If a script puts this material on a model later, the hint has to be in the material that model ships with, or the game without CX draws it black ([why](mtr-additions.md#how-alloy-shades-stock-materials)).

Leave out `parameter float Roughness` and `parameter float Metallicness` when the maps are bound. A value above 0 replaces what the maps give.

### Slots

| Slot | Map | Channel read | Codec | Colour space |
| --- | --- | --- | --- | --- |
| `texture0` | colour (`_d`) | RGB, A | DXT1; DXT5 with any alpha | sRGB |
| `texture1` | normal (`_n`) | R, G (Z rebuilt) | BC5 / ATI2 | linear, OpenGL (green up) |
| `texture2` | specular (`_s`) | R | BC4 / ATI1 | linear |
| `texture3` | roughness (`_r`) | R: 0 smooth, 1 rough | BC4 / ATI1 | linear |
| `texture4` | height (`_h`) | R: 1 is the surface, lower is deeper | BC4 / ATI1 | linear |
| `texture5` | self-illumination | RGB, added to the lit colour | DXT1 | sRGB |
| `texture11` | AO (`_o`), or ORM with `CxOrm 1` | R (ORM: R, G, B) | BC4 for AO | linear; CX only |

`texture5` is added by day and by night alike. A window that glows only at night gets its glow from the model: a `selfillumcolor` key on the window mesh, off by day and on by night.

### Names

- A resref is lowercase and at most 16 characters before the extension. The game cuts a longer name and logs `Duplicate Resource ... Ignoring duplicate` in `nwengineLog.txt`. No such line for your files means every name fits.
- A map name is the material name plus a one-letter suffix: `_d`, `_n`, `_s`, `_r`, `_h`, `_o`. Never `_ao`: CX expects every map name of a material to be the same length.
- Give new materials a prefix no stock resource uses, so you never shadow a stock file by accident.

### How a material attaches

- A mesh's `bitmap` finds the `.mtr` of that name. A `.mtr` wins over a DDS, TGA or PLT of the same name.
- **To upgrade a stock texture without editing models**, ship a `.mtr` under the stock bitmap's name. Its `texture0` is the stock name, and its other slots name your maps. Every model that uses the bitmap picks it up, in every tileset, so check which tilesets use it first.
- **To upgrade it on some models only**, edit those models so their meshes name a new material.
- A sampler setting for a material's colour map (`clamp`, `proceduretype cycle`) goes in `<material>_d.txi`, named after the colour map. A `.txi` under the material's own name changes nothing. Water's `proceduretype arturo` is the exception: its `.txi` goes under the material's name only.
- A cut-out texture (fur cards, leaves, a mane, teeth) needs a `.txi` with `blending punchthrough` and `alphamean 0.5`. Without it the engine blends the alpha: the hover highlight traces every card and the body can draw see-through.
- A stock BioWare DDS keeps its mean alpha in its own header. A standard DDS has no place for it, so `alphamean` in the `.txi` carries it.
- Water takes no maps: the water shader uses only the texture's average colour. Minimap images (`mi_*`) take none either.

## Map values

General PBR guidance (Adobe's *PBR Guide*, Lagarde 2011), adjusted to what this engine's shaders do with each value.

### Colour (albedo)

- The colour holds the surface's own colour, with no light and no shadow in it. A dielectric stays between about 30–50 sRGB at the dark end and 240 sRGB at the bright end.
- Old painted art has light painted in, and some of that shading is detail. Removing all of it flattens the texture; a half-strength delight kept the look.
- Never paint grime, shadow or AO into the colour.

### Specular, and how the engine reads it as metal

With a spec map bound and no `Metallicness` line, the engine reads each spec pixel as partly metal: `metal = 25s² / (1 + 24s²)`, with *s* the spec value from 0 to 1.

| Surface | Spec (0–255) | Metal |
| --- | --- | --- |
| Stone, plaster, wood, cloth | about 15 at most (0.059) | about 8 % |
| Halfway | 51 (0.2) | about half |
| Bare metal | 136 and up (0.533) | 91 % and up |

- Keep matte surfaces near 0. Alloy adds scene reflections in proportion to spec, so a stray spec turns a wall into a mirror there.
- **Scale spec by the colour's brightness.** With a height map bound, the engine draws a non-metal's highlight white. A flat spec map then lays a white film over dark textures: grass, roofs, soot, dark wood and roads read washed out. Multiply each pixel's spec by the colour's brightest channel.
- Rust and paint on metal stay dielectric. Raise spec (up to about 0.55) only where the colour is bare grey metal.

### Roughness

0 is smooth and 1 is rough. These bands passed in game:

| Class | Roughness |
| --- | --- |
| Porous stone, brick, cobbles, plaster | 0.80–0.95 |
| Wood | 0.70–0.90 |
| Metal | 0.35–0.65 |
| Plants | 0.55–0.75 |
| Fabric | 0.85–0.98 |

Generated cobbles came out at a mean of about 0.5 and read as shiny plastic. A gloss map is inverted roughness. CC0 libraries ship roughness, which goes in `texture3` as it is. Stock roughness is not CX's `CxRoughness`: `CxRoughness 0.5` (perceptual, as in glTF) equals stock `Roughness 0.25`.

With no roughness map and no `Roughness` line, the engine derives roughness from spec, from 0.55 at s = 0 down to 0.125 at s = 1.

### Normal

- OpenGL, green up. ambientCG's `NormalGL` and Poly Haven's `nor_gl` are OpenGL. Some generators write DirectX normals: flip green.
- Only R and G are read; the engine rebuilds Z.
- Renormalize after any resize.

### Height and parallax

- White is the surface, and darker is deeper. Keep the large forms in the height map and leave fine detail to the normal map.
- Stock occlusion comes only from the height map, so a good height map gives vanilla players occlusion as well.
- The parallax shift reaches 0.05 UV, more at grazing angles: a ray can read texels about a twentieth of the texture away.
- Alloy fades parallax relief out below 4 march steps on distant, grazing surfaces (vanilla marches whenever step count exceeds 0.5).
- `DisplacementMultiplier` and `DisplacementOffset` take effect only when the `.mtr` names **both** `customShaderVS` and `customShaderFS`; a multiplier of `0` counts as `1`.
- **Depth.** Generator defaults were far too strong. These depths passed, in the authoring tool's units: cobbles 0.42 with a groove curve of 1.8, walls 0.35 with 1.5, plaster about 0.4 of the wall depth with half the normal slope, ground decals and plants 0.33, and masonry that must stand out up to 1.7 times the wall depth. Too deep reads "pillowy".
- **Parallax flicker.** The search marches the view ray in steps (32 at high shader quality, 16 below), fewer with distance and angle, rounded to a whole number. Where the height has a cliff (shingles, planks, slates, deep mortar), one step count lands the hit above the cliff and the next count below it, so rows jump as you walk toward them. Lowering the depth barely helps. Turn each cliff into a straight ramp on its low side, 8–16 px at 1024 px, and keep the faces flat. A blur also fixes it but rounds the faces.
  Measured on 1024 px maps with a CPU copy of the search: jumps of 11–14 px flickered, 2.8 px passed, and good walls sat at 0.3–0.4 px. Keep the worst jump under about 3 px.
- **Atlases.** The dark separator line between two bands of an atlas is a groove a grazing ray falls into, and then the shift reads the next band. Raise the separator rows to full height.
- **Cut-outs.** Fade the height out under the alpha, and fill the hidden pixels from their nearest visible neighbour, or the edge shows a rim.
- **Strands** (straw, hair, fur, thatch) take no height map. Parallax bends strands into curls and lumps at any depth. Let the normal carry them.
- **Plank gaps** that come out barely deeper than the planks need the gaps added to the height, as a soft ramp rather than a cliff.
- **Shingles** lap: ramp each row up to its bottom edge and drop over about 6 % of a row. A height that digs all four sides sinks them like bricks.

### Ambient occlusion

- AO darkens ambient light only, never a lamp, the sun or a highlight. It lives in its own map (`texture11`, read by CX only) and is never baked into the colour.
- `parameter int CxOrm 1` reads `texture11` as a glTF ORM map instead (R occlusion, G roughness, B metalness). See [MTR Additions](mtr-additions.md).

### Tiling and repetition

- A tiling texture's maps tile too.
- Sharper PBR detail shows a repeat that vanilla's blur hid. Check every set in a 2×2 view. One crack, knot or stone that repeats is a fail: heal it in every map at once.
- Keep texel density even with the neighbours. A jump in sharpness between neighbouring tiles is a fail.
- Remaster a building's textures together, so walls, roofs and trim stay one family.

## Texture formats and compression

### Codecs

- **Opaque colour: DXT1 (BC1). Colour with any alpha: DXT5 (BC3).** The engine draws BC1's one-bit alpha holes black. Never drop alpha by re-encoding a source that has it to a codec that lacks it.
- **Normals: BC5.** **Single-channel maps: BC4.**
- **Every map has a full mip chain.** Without one, a surface looks right up close and wrong at a distance.
- Use power-of-two sizes.

### DDS and TGA

- **A DDS beats a TGA of the same name, wherever each one sits.** Hak order doesn't change it. An override must use the same format as the file it overrides; when you change a texture's format, change its overrides too, or the old art comes back with no warning.
- **A shipped TGA has a bottom-left origin.** ImageMagick writes top-left by default: save with `-flip -orient BottomLeft`.
- **Ship TGAs RLE-compressed.** Run-length encoding is lossless and in practice always smaller than an uncompressed TGA (ImageMagick: `-compress RLE`).
- Stock BioWare DDS files use a compact header that common tools can't open. Decode them with a tool that reads it.

### Sizes

| Map | Working size | Shipped size |
| --- | --- | --- |
| Colour (`_d`) | 1024 px on the long side, or the stock size when that is bigger | unchanged |
| Normal (`_n`) | as the colour | 512 px, renormalized |
| AO (`_o`) | as the colour | 512 px |
| Spec (`_s`), roughness (`_r`), height (`_h`) | as the colour | 256 px |

Shrinking the support maps by role was "not noticeable" in game, on a whole tileset and on about 90 creatures. Measured savings:

- a 1024 px BC5 normal: 1.3 MiB down to about 341 KiB at 512 px;
- a 1024 px BC4 map: 683 KiB down to about 43 KiB at 256 px;
- one tileset: 1,396 MiB down to 566 MiB;
- about 90 creature sets: 849 MB down to 121 MB.

Small or very dark creatures kept their original colour map.

### Normalize on purpose

Run format conversion and resizing as one explicit command that a person runs and reviews. Read every result back. Never convert in an import step, a packaging step or CI, where a lossy change goes unseen. An unconverted texture is never a build error.

## Upscaling stock art

Most stock textures are small and heavily DXT-compressed. A 4× learned upscaler reads the 4×4 compression blocks as detail and invents structure from them. Look at every upscaled set at 1:1, beside the stock texture. These tells each showed up on a failed set:

- **Shards and spots.** Hard shards on stone, "leopard spots" on shingles. Stylized up close, fine at a distance.
- **Flakes.** Dithered speckle comes back as curled flakes of one size everywhere.
- **Freckles.** Green, purple and orange specks on near-black.
- **Height that ignores the structure.** Soft blobs, with joints, cracks and gaps barely deeper than the faces.
- **Even everywhere.** The same grain over the whole sheet, with no worn or smooth patches.

Darkness and low contrast hide all of them. No single metric separated failed sets from passed ones across 16 sets, and no pre-filter fixed the upscaler (four variants failed on one stone texture). Judge by eye. A plain resize, or replacement art, is the fix.

When a set fails, name the one thing that is wrong and change only that map. Replace the art only when no fix works. Then match a CC0 scan's feature size (shingle rows, stone size, planks per repeat) to the stock art's, tile it rather than crop it, and grade it to the stock colour. A scan's relief is deeper than generated maps; 0.6 of it matched.

Maps derived from the colour read the painting, not the surface. Painted stains become pits. Painted bars sink with the glass behind them. Near-black areas catch coloured light. Each needs a fix in that map: paint the spots out before you derive the maps, flatten the normal and height under painted darkness, or move painted bars onto a cut-out mesh of their own.

## Models

### ASCII to edit, binary to ship

- Keep a model in ASCII while you edit it, and compile it to binary when it is finished. Binary models are about half the size. The round trip is lossless, so a shipped binary model can be decompiled, edited and compiled again.
- [CleanModels](https://github.com/plenarius/cleanmodels) (MIT) checks, compiles and decompiles models: `cleanmodels check --recursive`, `cleanmodels compile <ascii dir> <bin dir>`, `cleanmodels decompile -r`.
- After a compile, decompile a sample and compare it with the ASCII copy. Face counts, material lines and bitmap names must match. Vertex counts grow because the compiler splits vertices at UV seams; that is expected.
- The compiler also writes a `.wok` for each tile. Stock tiles already have one, so ship only the `.mdl` unless you changed the walkmesh.
- Don't run a bulk "strip degenerate faces" repair over a finished tileset. On one tileset it rewrote 1,295 models, added 1,256 `.wok` files and grew the set by 30 MB, to remove 160 faces. Run repairs on a copy, and never over a rigged model in one sweep.

### ASCII structure that the game needs

- Insert new `node` blocks **before** `endmodelgeom <model>`. Other tools read on to `donemodel`, but the game stops at `endmodelgeom` and drops any node after it.
- Write `verts`, then `faces`, then `tverts`.
- `newmodel`, the root dummy, every `parent` that names it, and `donemodel` all use the file name without `.mdl`. A tile's main lights are exactly `<file>ml1` and `<file>ml2`. A leftover working name or a Blender `.001` suffix breaks this: one such tile ignored the area's tile lights and lit the whole room.
- A mesh with a `colors` block needs one colour row for every vertex, the new ones included.
- A node that doesn't render (a skin bone) says `bitmap NULL`.

### Smoothing groups

- **Decompiling puts every face in smoothing group 0, and the game lights an ASCII model from its smoothing groups.** It ignores a stored `normals` block.
- In one group, a two-sided card (foliage, ivy, reeds, rails, rope, a tarp) has front and back faces on the same corners. Their normals cancel, and the card draws black, or purple at some angles. Assign crease-angle groups after every decompile. The material is not the cause.
- A strip that wraps a corner (quoins, a band) in one group lets parallax run off the edge, and the bricks turn to spikes. Crease the corner. The height map is not the cause.
- Crease below the ridge angle of a peaked surface: 30° for a 37° ridge. The common 45° default smoothed the ridge into streaks.

### Winding, culling and tangents

- The game draws one side of each face. A mesh with reversed winding looks solid in a two-sided viewport and vanishes in game. Turn on backface culling when you check a model, and check that each closed part's signed volume is positive.
- Mirroring across an axis flips handedness: reverse every face's winding, `(v0, v2, v1)`, as well.
- **Swimming** (a texture that slides as the camera moves) comes from a vertex shared by a mirrored face and an unmirrored one. The engine keeps one tangent per vertex, so the two average. Split them into separate smoothing groups, or remove the mirror. Alloy's derivative tangent frame hides this, but only on meshes that supply no tangents of their own.
- A mesh tool that writes a new tvert for every face corner splits the tangents and shows chevrons. Keep one tvert per distinct UV.

### UVs

- **Map at true scale.** A big face that covers only a sliver of its texture smears it into stripes, often red and green in a dark band where DXT1 tints each block. Flag faces of 0.05 m² or more at under about 16 texels per metre.
- **Keep density even.** A small atlas island mapped at a fraction of its neighbours' density swims, because the 0.05 UV parallax shift then spans metres. Move such faces to a tiling material at the neighbours' density.
- **One repeat over many metres slides** like a shell over big roofs (3–14 m per repeat). Fix the UVs, not the depth.
- **Both triangles of a quad map alike.** If the two halves of a quad take different V gradients, faint diagonal streaks appear, worst at grazing angles.
- **Decals** map the whole texture. One mapped from part of its width stretches; flag a median stretch over 1.5. A flat decal over a parallax floor floats, because the floor's relief sinks under its edge: bake it into the floor's maps.
- Stagger groups of faces that map the same strip, 0.618 of a repeat apart, so the same stains don't sit side by side.

### Overlaps and gaps

- **Z-fighting.** Faces with matching normals within 5 mm of one plane, overlapping in plan, flicker. Offset or inset by 5–10 mm, or remove the duplicate.
- A placeable on a round coordinate can sit 1 mm behind a tile's wall face: the toolset shows it and the game hides it. Leave a clear gap between them.
- A ground mesh that meets wall feet is built from one smooth height field that clears every foot by 3 cm, so no slot opens along a sloping foot.
- Close T-junctions in the stock mesh before you lay a part over it. Where added parts meet, a boolean union of the joint pieces worked after hand-built joint rules failed.

## Face and triangle counts

No numeric face budget came out of this work, and a blind threshold is the wrong tool. Weigh each model against its screen size, the camera distance it is seen at, and what the model already costs.

- **Hard limit.** One mesh can hold at most 65,535 unique GPU vertices. CleanModels' `triangle_limit` check flags a mesh past it; split the mesh.
- **Stock baselines.** Stock tiles run from a few hundred faces (366 and 557 on two interior tiles) to about 2,500 on a busy city tile.
- **Count what you add.** Before a batch, count the faces it adds against the model's own. A first pass of roof-ridge caps took one 2,501-face tile to 16,453 faces. Rebuilt as triangular caps, the caps on another tile went from 1,248 faces to 464 with the same look. Rows of books added 2,508 faces to a 366-face tile. Keep added geometry as cheap as the look allows; cheap now makes optimization easier later.
- **Imported models** (CC0 libraries, scans) often arrive with very high counts. Decimate to the model's screen size, then check the silhouette, shading and UVs at the game's camera distance.
- **Draw calls.** Merge meshes and materials that have no reason to stay apart.
- **Walkmesh.** Keep `.pwk` geometry minimal and matched to the solid footprint, and leave it out for tabletop clutter and rugs.
- Check scale (metres, Z up), pivot (Z = 0 at the base of floor props) and bounding box.

## Common problems

| You see | Cause | Fix |
| --- | --- | --- |
| Shiny, plastic stone | Roughness near 0.5 | Roughness 0.80–0.95 |
| White film, washed-out colour on dark textures | Flat spec map with a height map bound | Scale spec by the colour's brightness |
| Rows flicker as you walk toward them | Cliffs in the height map | Ramp each cliff on its low side; keep the worst jump under ~3 px |
| Bumps look "pillowy" | Height too deep | Shallower depth, with a groove curve |
| Streak at an atlas band edge | Parallax reads the next band | Raise the separator rows to full height |
| Brick edges turn to spikes on a corner strip | One smoothing group across the corner | Crease the corner |
| Texture swims as the camera moves | Shared vertex between mirrored and unmirrored faces; or a sparse atlas island | Split the smoothing groups or remove the mirror; remap at the neighbours' density |
| Black card, purple at some angles | Smoothing group 0 on a two-sided card | Crease-angle smoothing groups |
| Black holes where a cut-out should be | BC1 with alpha | DXT5 |
| Hover highlight traces every card, body see-through | Cut-out alpha is blended | `.txi` with `blending punchthrough` |
| Rim or halo around a cut-out | Hidden pixels hold stray colour or height | Fill them from the nearest visible pixel; fade the height under the alpha |
| Thread-thin line past a cut-out card's edge | Alpha still opaque at the card's last UV row | Fade alpha to 0 just inside the card's UV edge |
| Coloured freckles on near-black | Derived maps read painted darkness | Flat normal and height there |
| Painted grille sinks with the glass | Derived height follows the painting | Move the grille to its own cut-out mesh |
| Your TGA change has no effect | A DDS of the same name somewhere | Ship the same format as the file you override |
| Upside-down texture | TGA written top-left | Save bottom-left |
| Red and green stripes in a dark band | Faces point-sample a sliver of a DXT1 texture | Remap the faces, or give them a plain dark material |
| Faint diagonal streaks in quads | The two triangles map differently, or the crease angle is above the ridge | One mapping per quad; crease below the ridge angle |
| Shards, flakes, "obviously upscaled" | Upscaler invented detail from DXT blocks | Fix the one faulty map; else replacement art at the stock's feature size |
| Obvious repeat | A distinctive feature in a tiling texture | Heal it in every map; check in 2×2 |
| Flat decal floats over the floor | Floor relief sinks under the decal | Bake the decal into the floor |
| Part missing in game, present in the toolset | Nodes after `endmodelgeom`, or reversed winding | Move the nodes before it; fix the winding |
| One tile lights the whole room | Model or light names don't match the file | Rename `newmodel`, the root and the lights |
| A long name loads the wrong file | The game cut it to 16 characters | Shorten it; look for "Duplicate Resource" in `nwengineLog.txt` |

After two failed fixes for the same fault, stop guessing: bisect between the last good set and the current one.

## Testing

- Stage work in `<UserDir>/development`. It overrides haks and `override`, so no build is needed, and the game reads it when a module loads: reload the module after each copy. Under CX, [Live Hot-Reload](live-hot-reload.md) skips the reload.
- Copy with a fresh modified time (`cp`, not `cp -p`). A file restored with an older time at the same size did not load again.
- The toolset is a poor material preview. Judge materials in game.
- The hover highlight redraws a model without its spec map. Take shots with the cursor away.
- Test in a module with no haks of its own, so no module shader override or unusual area light skews what you judge. Read the area's ambient colour and fog before you judge shade colour.
- Check orientation (text, arrows, left and right) against stock art, never against your own render: a render shares its renderer's mistakes.
- Show a texture choice on the models that will carry it, not as a flat swatch.
- Look at a remastered tile with each neighbour it joins. A sharp PBR stone shows a join that vanilla's blur hid.

## Licensing

Ship only art whose licence your release meets: CC0 libraries (Poly Haven, ambientCG, 3dtextures.me), your own work, maps derived from stock textures, and community releases whose terms allow it. Never ship assets ripped from other games. Keep each source's URL in a `source.txt` beside it.

## Related

- [MTR Additions](mtr-additions.md): the `Cx` lines CX adds and how every parameter combines.
- [Live Hot-Reload & Manifests](live-hot-reload.md): see a map change without reloading.
- [CleanModels](https://github.com/plenarius/cleanmodels): check, compile and decompile models.
- [The PBR Guide, part 2](https://www.adobe.com/learn/substance-3d-designer/web/the-pbr-guide-part-2), [Physically Based](https://physicallybased.info/) and the [nwn.wiki MTR page](https://nwn.wiki/display/NWN1/MTR): reference values and format.
