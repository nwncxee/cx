# Model Views & Paperdolls

!!! info "Good to know first"
    Be comfortable creating a NUI image or draw-list window and sending CX settings from [Using CX From Your Server](using-from-your-server.md).

A **model view** renders a live, lit, animated 3D model directly inside a NUI image. You can show a player paperdoll, any creature, an item, or a bare `.mdl` model — up to **8 live views** at once across your windows, rich tooltip cards, and held image.

![Eight model views at once: creatures, a bare model and an item](../images/dolls-gallery.webp)

!!! warning "Capability check & fallback"
    Only send `@model:<key>` images to clients with `cx_cap_modelview >= 7` (or `>= 8` for hex colors, `>= 9` for `vfx=all`, `>= 10` for `parts` and `colors`, `>= 11` for `still` and `fitface`). Give other clients a regular portrait or static image.

## Your first paperdoll

Name a NUI image `@model:<key>` (where `<key>` is any name you pick, like `me`), and configure it with `model.<key>.*` settings (either via the image's `"cx": {"model": ...}` JSON or policy lines):

```c
json jDoll = NuiDrawList(NuiHeight(NuiWidth(NuiSpacer(), 340.0), 460.0), JsonBool(FALSE),
    JsonArrayInsert(JsonArray(), NuiDrawListImage(JsonBool(TRUE), JsonString("@model:me"),
        NuiRect(0.0, 0.0, 340.0, 460.0), JsonInt(NUI_ASPECT_STRETCH),
        JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE))));
json jWin = NuiWindow(NuiCol(JsonArrayInsert(JsonArray(), jDoll)), JsonString("Doll"),
    NuiRect(20.0, 20.0, 380.0, 520.0), JsonBool(FALSE), JsonBool(FALSE), JsonBool(FALSE), JsonBool(FALSE), JsonBool(TRUE));
NuiCreate(oPC, jWin, "doll");
```

```text
model.me.target=player
model.me.size=340x460
model.me.yaw=270
model.me.bg=0.08,0.08,0.10,1
```

![The player's doll](../images/doll-player.webp)

- Match your NUI rect's aspect ratio to `size` and use `NUI_ASPECT_STRETCH` so the doll isn't distorted.
- `yaw=270` turns the model to face straight toward the viewer.
- The camera auto-frames the full model unless you set `dist` and `height` manually (or send `fit=0`).
- Live tracking: changes to the target's body, colors, armor, helmet, or equipped items appear on the doll on the very next frame.
- Until settings arrive, the image displays `standin` (for example a portrait texture), or transparent if omitted.

## Creatures, bare models, and items

`target` isn't limited to `player`. The gallery at the top of this page uses targets like these:

```text
model.hound.target=app:179
model.hound.anim=ctaunt
model.hound.fit=1.3
model.ogre.target=app:127
model.ogre.anim=creadyr
model.merc.target=<creature's ObjectToString>
model.wolf.target=model:c_hellhound
model.sword.target=item:@look:000100000001000100010000000000000000000000000000000000000000000000000000000000000000010101010101
```

- `app:<row>` — builds a creature from an `appearance.2da` row.
- `<object id>` — tracks a live creature the client knows, complete with its current gear.
- `model:<resref>` — renders any `.mdl` file by resource name.
- `item:<look>` — renders an item on its own from an `@look:` string or item ID.
- `anim` — plays any animation the model supports (tune with `animspeed` and `animloop`).
- `fit` — values above `1` pull the camera back for wide poses or weapons.

## Custom lighting

By default, a doll uses NWN's character-screen light. Under **Alloy**, set `light=server` to supply your own directional and ambient lighting (which you can even update live while the window stays open):

```text
model.hound.light=server
model.hound.lightcolor=2.2,1.4,0.9
model.hound.lightdir=0.6,0.5,0.7
model.hound.lightambient=0.7,0.55,0.5
model.hound.bg=0.10,0.04,0.03,1
```

- `lightdir` is the direction light comes **from**: `X` right, `Y` up, `Z` toward the viewer (negative `Z` puts the light behind the character for rim lighting).
- Numeric channels run from `0` to `4` (brighter than white for strong highlights). `#RRGGBB` hex colors also work, capped at `1.0`.
- When Alloy is off, the doll cleanly falls back to the engine's own light.

Compare the exact same character under four lighting setups (full showcases live in `tools/live/showcase/`):

| Engine default | Warm Key |
| --- | --- |
| ![The player under the engine's character-screen light](../images/light-engine.webp) | ![A doll lit by a warm key light from the front](../images/light-warm.webp) |
| **Cold Rim** | **Torchlit** |
| ![A doll lit by a cold light from behind, with a blue rim](../images/light-cold.webp) | ![A doll lit by a low orange torch light from the side](../images/light-torch.webp) |

=== "Warm Key"

    Strong amber front-right light over a dim blue fill:

    ```text
    model.recipe.light=server
    model.recipe.lightcolor=3.4,1.9,0.7
    model.recipe.lightdir=0.7,0.3,0.6
    model.recipe.lightambient=0.02,0.03,0.08
    model.recipe.bg=#14161C
    ```

=== "Cold Rim"

    Rear-left blue backlight over near-black ambient so only the silhouette glows:

    ```text
    model.recipe.light=server
    model.recipe.lightcolor=1.0,2.0,3.6
    model.recipe.lightdir=-0.5,0.3,-0.8
    model.recipe.lightambient=0.01,0.012,0.02
    model.recipe.bg=#0B0D12
    ```

=== "Torchlit"

    Low orange side light over warm darkness:

    ```text
    model.recipe.light=server
    model.recipe.lightcolor=2.4,1.2,0.4
    model.recipe.lightdir=-0.7,0.1,0.6
    model.recipe.lightambient=0.08,0.04,0.02
    model.recipe.bg=#0C0806
    ```

## Turning, zooming, and portrait framing

Let players spin a doll with left-click drag and zoom with the scroll wheel (both off by default):

```text
model.big.target=player
model.big.size=300x420
model.big.yaw=270
model.big.drag=1
model.big.dragrange=-60,60
model.big.zoom=1.5,6

model.small.target=player
model.small.size=120x160
model.small.yaw=270
model.small.fitzone=0.75,1
```

![A doll at two sizes, one turned and zoomed by the player](../images/doll-turn-zoom.webp)

- `drag` — degrees turned per pixel dragged (dragging continues smoothly even if the pointer leaves the window).
- `dragrange` — limits turning to `min,max` degrees either side of `yaw` (omit for full 360° spinning).
- `zoom` — nearest and farthest camera distance in metres (`zoomstep` sets distance per scroll notch).
- `fitzone` — frames a vertical slice of the creature (`0` = feet, `1` = head). `0.75,1` gives a crisp head-and-shoulders portrait.

## Previewing gear (`wear`)

`wear` equips preview items on the doll (armor, helmet, cloak, weapons, shield) without touching the player's actual inventory:

```text
model.me.wear=@look:0010000000050005000500050005000500050005000500050005000500050005000500050005000500000a141e28323c @look:001100000003000000000000000000000000000000000000000000000000000000000000000000000000010203040506
```

![A doll previewing armor, a helmet, a cloak and a weapon, beside the same doll with the preview released](../images/doll-wear.webp)

- Accepts up to **8** `@look:` strings or item IDs (separated by spaces, commas, or semicolons).
- Send `model.me.wear=` to restore the target's real equipment.
- If an item ID isn't on the client yet, CX retries every 0.5 s for up to 10 s before reporting it in `/policy`.
- An armor part number with no model file leaves a gap at that body part.

## Trying on a body (`parts` and `colors`)

On clients with `cx_cap_modelview >= 10`, show a creature with another head, body part or colour without touching the creature itself. Useful for a barber, a tailor or a character creator:

```text
model.me.target=player
model.me.parts=head=12,tail=0
model.me.colors=hair=40
```

- Everything you don't name still follows the target, and both settings go over `wear`.
- `parts` takes `head`, `wings`, `tail`, `phenotype`, `neck`, `torso`, `belt`, `pelvis`, `robe`, and `shoulder`, `bicep`, `forearm`, `hand`, `thigh`, `shin` and `foot` with an `l` or `r` in front (`lhand`, `rfoot`).
- `colors` takes `skin`, `hair`, `tattoo1` and `tattoo2`.
- A helmet still covers the head, so preview heads on a doll without one.
- Send `model.me.parts=` or `model.me.colors=` to go back to the target's own.

## Grids of thumbnails (`still`)

On clients with `cx_cap_modelview >= 11`, `still=1` turns a view into a picture. CX builds the doll, draws it once everything has loaded, and frees it, so you can show up to **32** of them beside the 8 live views. Useful for a page of heads, hairstyles, armors or creatures:

```text
model.head1.still=1
model.head1.target=player
model.head1.size=96x128
model.head1.yaw=270
model.head1.fitzone=0.75,1
model.head1.parts=head=1
model.head2.still=1
model.head2.target=player
model.head2.size=96x128
model.head2.yaw=270
model.head2.fitzone=0.75,1
model.head2.parts=head=2
```

- Tiles fill in one after another, so opening a full page doesn't stall the game.
- To turn the page, send new `parts` (or `target`, `wear` and so on) to the same keys. Each tile keeps its old picture until the new one is ready.
- Recent pictures are kept (up to 96, or 48 MB), so paging back is instant.
- When the target changes clothes or its held items, its stills are drawn again.
- A named `anim` is caught about half a second in, which suits poses and stances. `drag`, `zoom` and `vfx` do nothing on a still.
- Send the `still` line before the window, or in the image's `"cx": {"model": ...}` JSON. Older clients ignore it and draw a live view, so give them eight or fewer.

## Visual effects (`vfx`)

By default, dolls draw without visual effects. You can either list specific `visualeffects.2da` rows or mirror the target's active effects automatically:

```text
model.me.vfx=147,408
model.me.bg=0.04,0.035,0.03,1
```

![A doll wearing a fire ring](../images/doll-vfx.webp)

- Use `row:part` to attach an effect to a specific body part, and `vfxmute=1` to silence effect audio.
- A fire ring over a transparent `bg` renders just the flames (with Alloy on or off).

### Mirroring active buffs (`vfx=all`)

For creature targets (`player` or an object ID) on clients with `cx_cap_modelview >= 9`, set `vfx=all`:

```text
model.me.target=player
model.me.vfx=all
```

Persistent effects currently visible on the target appear on the doll within a frame and vanish when they expire. One-shot bursts and beams from other creatures are skipped automatically.

## Dolls inside cards and the held image

`@model:<key>` also works inside [rich tooltip images](rich-tooltips.md#card-images) and as `held.image`:

```text
held.image=@model:held
held.size=160
model.held.target=player
model.held.size=128x192
model.held.yaw=90
```

![Four dolls at once: two windows, a card and the held image](../images/doll-card-held.webp)

Cards and held images ignore `standin`, `drag`, and `zoom` (they don't receive pointer input) and automatically free their doll 1.5 s after the last frame they were drawn.

!!! tip "Want a full interactive example?"
    See the complete [Character Creation Screen](character-creator-example.md) tutorial for a full-screen paperdoll with body/face zoom buttons and live NWScript race, head, hair, and skin controls.

## Settings reference

All settings are `model.<key>.<setting>=<value>` (send an empty value to reset to default; use `.` for decimals). `bg`, `lightcolor`, and `lightambient` accept `#RRGGBB` / `#RRGGBBAA` hex colors as well as comma-separated floats (`cx_cap_modelview >= 8` required for hex; alpha is ignored on light colors).

| Setting | What it does | Default |
| --- | --- | --- |
| `target` | `player`, a creature's `ObjectToString`, `app:<row>`, `model:<resref>`, or `item:<look>` | none (`standin`) |
| `size` | Render pixel size `<w>x<h>` (`1`–`1024` each; read on load) | stand-in size, else `256x256` |
| `standin` | Placeholder TGA texture shown until ready | transparent |
| `standinrect` | `x,y,w,h` crop rect in stand-in pixels from top-left | full stand-in |
| `bg` | Background `r,g,b,a` (`0`–`1`) or `#RRGGBB` / `#RRGGBBAA` | `0,0,0,0` (transparent) |
| `yaw` | Camera orbit angle in degrees (`0` right, `90` back, `180` left, `270` front) | `0` |
| `pitch` | Camera pitch in degrees (`-89` to `89`; negative looks up) | `0` |
| `angle` | Field of view in degrees (`1`–`170`) | `30` |
| `dist` | Camera distance in metres (`0`–`1000`; starting distance when `zoom` is set) | auto-fitted |
| `height` | Camera height above feet in metres (`-1000` to `1000`) | auto-fitted |
| `fit` | Auto-framing margin (`0.1`–`10`; `0` disables auto-fit, defaulting `dist=4`, `height=0.9`) | `1` |
| `fitzone` | `lo,hi` vertical slice (`0` feet to `1` top; e.g. `0.75,1` for head & shoulders) | full model |
| `fitface` | `1` frames a creature's face, wherever its head is, with half as much again round it; one with no head is framed as usual (`cx_cap_modelview >= 11`) | `0` |
| `rot` | `x,y,z` degrees rotating the model itself | none |
| `clip` | `near,far` clip planes in metres (`near >= 0.001`, `far <= 100000`, `near < far`) | `0.1,2000` |
| `still` | `1` draws the view once as a picture, for grids (`cx_cap_modelview >= 11`) | `0` (live) |
| `drag` | Degrees turned per pixel of left drag (`0`–`10`; `0` off) | `0` |
| `dragrange` | `min,max` turn limits relative to `yaw` (`-360` to `360`) | unlimited |
| `zoom` | `min,max` scroll-wheel camera distance in metres (`0.01`–`1000`) | off |
| `zoomstep` | Metres per scroll notch (`0.01`–`10`) | `0.25` |
| `anim` | Animation name (`creadyr`, `ctaunt`, etc.); `0` freezes; anything else plays idle | `1` (idle) |
| `animspeed` | Playback speed multiplier (`0.05`–`8`) | `1` |
| `animloop` | `0` plays once; `1` loops | `1` |
| `wear` | Up to 8 preview items (`@look:` strings or item IDs) | none |
| `parts` | `name=number,...` body parts shown in place of the target's | the target's |
| `colors` | `skin=`, `hair=`, `tattoo1=`, `tattoo2=` palette rows (`0`–`255`) in place of the target's | the target's |
| `vfx` | Up to 16 `visualeffects.2da` `row[:part]` entries, or `all` | none |
| `vfxmute` | `1` mutes VFX sound effects | `0` |
| `light` | `engine` (character-screen light) or `server` (custom Alloy light) | `engine` |
| `lightcolor` | Custom light RGB (`0`–`4` each) or `#RRGGBB` | `1,1,1` |
| `lightdir` | Light direction `x,y,z` (normalized automatically) | `0.35,0.5,0.8` |
| `lightambient` | Ambient RGB (`0`–`4` each) or `#RRGGBB` | `0.25,0.25,0.25` |

## Limits

- **8 live views** total across all windows, cards, and held images (a 9th stays on its `standin`), and **32 still views** beside them.
- Keep `size` modest — each view allocates its own render target and creature instance.
- Unknown models or `appearance.2da` rows fall back to `standin`; unknown VFX rows are skipped.
- Cloaks appear only when the player's game cloak setting is enabled.

Full specification: [Model Views in the UI policy contract](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md#model-views).
