# Looks plugin

`plugins-src/looks` (id `looks`, library `cx_looks`): CX's optional surface looks, moved out of Alloy into a native
plugin. With the plugin off, every term below is gone and each slot keeps its do-nothing default. Self-check:
`/lookscheck`.

## What it draws

| term | slot | stage | parameter |
|---|---|---|---|
| foliage sway | `sway` | depth, cast, motion, lit vertex stages | none (the lanes carry it) |
| light through leaves, canopy shading, viz 55 | `leaf` | lit | none (the lanes carry it) |
| character rim light | `rim` | lit | `CX_PLUG_LOOKLIT.y` |
| tile-edge normals | `seam` | lit | `CX_PLUG_LOOKLIT.z` |
| surface detail on plain textures | `detail` | lit | `CX_PLUG_LOOKLIT.x` |
| contact shadows | `contact` | lit | `CX_PLUG_LOOKLIT.w` (reach, m) |
| water on painted water | `wlook` | lit | `CX_PLUG_LOOKPAINT.x`, `CX_PLUG_LOOKWATER.zw`, `icepaint` slot |
| clarity, shore and foam, fine ripples, shine | `water` | owned water | `CX_PLUG_LOOKWATER` (x, y, z, w) |
| ground blended across tile edges | `tblend` | reflection history (loose) | `CX_PLUG_LOOKLIT.z` |

`sway`, `leaf` and `wlook` include `glsl/decode.glsl`, which reads the look lanes; the plugin splices it in before
handing the text over.

## The look lanes (cx.look)

The plugin registers the cx.look classifier. Once per recipe it returns two lanes, which CX copies onto lit scenery
records as `CxDraw.leaf.xy`. `x` holds the canopy centre's model-space x and y as two halves. `y` holds its z and a
code as two halves:

| code | meaning |
|---|---|
| `> 0` | foliage that sways (the canopy radius) |
| `<= -10` | foliage that does not sway (radius `-10 - code`) |
| `-1` | a thin cut-out card |
| `-2`, `-3` | an alpha-tested part refused as a leaf: a content stage, another reason |
| `-5` | painted water |
| `0` | none |

**Foliage.** A thin card is a lit part in the cutout class that is alpha-tested (binary or graded coverage). It is not
a wash, an animated mesh, a true skin or an effect. Foliage is a thin card with two votes:

- a dangly mesh counts as two votes;
- a leafy word in its texture, node or model name counts as one;
- a leafy mean colour counts as one (green over red by 0.95 and over blue by 1.2, or warm over blue by 1.5).

**Painted water.** A part is painted water when all of these hold:

- it is lit and static (not skinned or dangly);
- it is not content and not already in the water class;
- at least 80 % of its normals face within 0.7 of up.

It must also meet one of these:

- it is a level sheet (rise at most 0.05 m, every normal within 0.98 of up) with at least half its faces on
  surfacemat rows 6, 11, 12 or 17;
- an arturo-ripple .txi;
- a water word in its texture or node name.

The first 20 finds are logged.

Leaves and leaf wind change the lanes, not a parameter, because the vertex stages bind no pass block. Changing either
knob calls `reclassify()`.

## Settings

Saved as `plugin_looks.<key>`; none was a per-server row.

| key | label | default | tier | was |
|---|---|---|---|---|
| `leaves` | Light through leaves | on | User | `light.leaves` |
| `leafwind` | Leaves move in the wind | on | Advanced | `light.leafwind` |
| `rim` | Character rim light | 0.25 | Advanced | `light.rim` |
| `detail` | Surface detail on plain textures | 0 | Advanced | `light.detail` |
| `contact` | Contact shadows | 0.3 | User | `shadow.contact` |
| `tileblend` | Blend ground across tile edges | 1 | Advanced | `alloy.tileblend` |
| `surfaces` | Water on painted water | 1 | Advanced | `water.surfaces` |
| `clarity` | Water clarity | 0.6 | Advanced | `water.clarity` |
| `shore` | Soft shorelines and foam | 0.5 | Advanced | `water.shore` |
| `ripples` | Fine ripples | 0.5 | Advanced | `water.ripples` |
| `shine` | Reflection strength | 0.35 | Advanced | `water.shine` |

## What CX keeps

- `uContactOk` gates the contact term. It requires shadows on, a depth prepass, no capture, and a full viewport.
- `uWxIce` is the shown ice (`cx.water`'s ice, set by a plugin), 0 in a capture. The looks `wlook` text freezes through the `icepaint` slot (`CxPlugIcePaintCover`/`CxPlugIcePaintSurface`/`CxPlugIcePaintAlbedo`), so painted water stays open unless the ice plugin is loaded.
- The reflection history pass's `uCapture` and `uCurVp`.
- The look lanes on lit scenery records only; a creature's, an effect's or an unlit part's lanes are 0.
