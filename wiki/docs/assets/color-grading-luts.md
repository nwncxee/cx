# Color Grading (3D LUTs)

!!! info "Good to know first"
    Requires **Alloy** (Vulkan renderer). Players can toggle or test LUTs in `/settings`; server owners and module builders can ship custom LUTs in a `.hak`, NWSync, or `override/` using standard vanilla NWN:EE resource types.

**Color grading with 3D LUTs** (`lut`) lets servers, module authors, and players remap the final look of the 3D scene — shifting mood between sunlit meadows, cold crypts, sepia flashbacks, poisoned dreamscapes, or stylized fantasy palettes — with smooth crossfades between areas and zero extra render passes.

## What is a LUT?

A **3D Look-Up Table (LUT)** is a small 3D cube of RGB colors (typically 16×16×16 or 33×33×33) stored on the GPU. For every pixel on screen, Alloy uses the pixel's red, green, and blue values as `(X, Y, Z)` coordinates inside that cube, reads the remapped RGB color with hardware trilinear filtering, and blends it with the ungraded pixel according to **LUT strength** (`lut.strength`).

Because a 3D LUT can encode almost any combination of curves, contrast, saturation, split-toning, hue shifts, and film-stock emulation in a single texture fetch:

- **Cost is negligible:** One 3D texture sample inside Alloy's resolve shader (and zero samples when no LUT is active).
- **Smooth transitions are built in:** Changing LUTs or moving between areas smoothly crossfades over `lut.fade` seconds (default `0.5 s`, or `0` for an instant cut).
- **UI stays untouched:** LUTs run on the 3D world resolve (including sky, fog, bloom, and glow), **after** tonemapping and sRGB encoding and **before** the player's stock Gamma/Vibrance options and 8-bit dithering. Menus, portraits, chat, and NUI windows keep their exact authored colors.

!!! tip "What a LUT can and cannot do"
    A LUT maps each pixel's input `(R, G, B)` to an output `(R', G', B')` independently of neighboring pixels. That makes it ideal for **exposure, contrast, S-curves, lift/gamma/gain, white balance, split toning, hue/saturation, and color palettes**, but it **cannot** represent spatial effects like blur, sharpen, film grain, chromatic aberration, or vignette.

## Supported formats & vanilla NWN:EE packaging

To stay 100% compatible with vanilla NWN:EE's HAK/ERF packers and the **NWSync manifest validator** (which rejects unrecognized resource types), CX uses only **stock vanilla NWN:EE resource types**:

| Format | Extension (ResType) | Dimensions / Size | Notes |
| --- | --- | --- | --- |
| **Adobe / Iridas `.cube` 3D LUT** | `.txt` (`ResType 10`) | `LUT_3D_SIZE` `2..65` (e.g. `17`, `33`, `65`) | Plain-text `.cube` file renamed to `.txt`. Supports `DOMAIN_MIN`, `DOMAIN_MAX`, `LUT_3D_INPUT_RANGE`, `TITLE`, `#` comments, and UTF-8 BOM. Preserves 16-bit floating-point precision on GPU (`Rgba16F`). |
| **2D Horizontal Strip** | `.tga` (`ResType 3`) | `N² × N` for `N` in `2..64` (e.g. `256×16`, `1024×32`, `4096×64`) | Standard Unreal / Unity / ReShade strip: `N` blue slices laid left-to-right, red across each slice, green top-to-bottom. Lossless 24-bit or 32-bit TGA (uncompressed or RLE). |
| **Hald CLUT Square** | `.tga` (`ResType 3`) | `L³ × L³` for `L` in `2..8` (e.g. `64×64` for 16³, `512×512` for 64³) | Standard ImageMagick / RawTherapee / GIMP Hald CLUT. Lossless 24-bit or 32-bit TGA (uncompressed or RLE). |
| **Per-area mapping table** | `.2da` (`ResType 2017`) | `cx_lut.2da` | Optional static table assigning LUTs per area resref (and optional `*` default). |

Good to know:

- **ResRef rules:** LUT names must be valid NWN resrefs — **1 to 16 lowercase ASCII letters, digits, or underscores (`a-z`, `0-9`, `_`)**, with no extension.
- **Lookup order:** Given a resref (e.g. `lut_crypt`), CX tries `lut_crypt.txt` first; if absent or not a `.cube` LUT, it falls through cleanly to `lut_crypt.tga`.
- **TGA origin:** Both bottom-up and top-down TGA headers are normalized automatically, so exports from Photoshop, GIMP, Krita, and Python all orient the green and blue axes identically.
- **Why no `.dds` or 1D LUTs:** DXT/BC block compression corrupts LUT color tables with blocky artifacts, so only lossless `.tga` and `.txt` (`.cube`) are accepted. 1D `.cube` files (`LUT_1D_SIZE`) are rejected with a clear message — export a 3D LUT (`LUT_3D_SIZE`) instead.
- **Size limit:** Individual LUT files are capped at 16 MiB (plenty for even verbose 65×65×65 `.cube` files).

## How to create a LUT

The quickest way needs no other program: photo mode's [Color tab](../getting-started/photo-mode.md#the-color-tab) builds a LUT from sliders and curves over the running game and saves it in `override/` as a 33-point `.cube` in a `.txt` file. Open it from **`/settings` → Graphics → Post-Processing → Color grading (LUT) → Make your own look**. The file can go in a `.hak` or NWSync as it is. Its slider values are in `#` comments, which every LUT reader skips. If you edit the numbers by hand, the game still uses the file, but the Color tab then opens it as a finished LUT instead of with its sliders.

The workflows below are for grading in an image editor.

Because Alloy applies the LUT in **display-referred sRGB `[0, 1]` space** after tonemapping, any screenshot you take in-game with LUTs turned off is already in the exact color space your LUT will grade.

### Workflow A: DaVinci Resolve, Lightroom, Premiere, or Blender (`.cube` → `.txt`)

This is the highest-precision workflow (full 16-bit float precision on GPU, ideal for subtle film curves and smooth shadow roll-off):

1. Capture one or more representative in-game screenshots of your area with no LUT active (`/lut name none`, stock Gamma at `2.2` and Vibrance off so you grade the clean Alloy resolve).
2. Import the screenshot into **DaVinci Resolve** (free), **Photoshop**, **Blender**, or any grading tool that exports Adobe `.cube` 3D LUTs.
3. Build your grade using color-only adjustments (lift/gamma/gain, curves, hue-vs-hue, hue-vs-sat, color wheels, contrast, split toning). Avoid spatial nodes (blur, glow, sharpen, vignette, grain).
4. Export as a **33-point (33×33×33) `.cube` 3D LUT** (17×17×17 is also fine and smaller; 33×33×33 is the sweet spot for quality and size at ~1 MB uncompressed).
5. Rename the exported file from `.cube` to `.txt` with a valid ≤16-character resref — for example `lut_crypt.txt`.
6. Place it in `override/` to test locally, or pack it into your `.hak` / NWSync manifest for distribution.

### Workflow B: Photoshop, GIMP, or Krita (`.tga` strip or Hald CLUT)

If you prefer an image editor without `.cube` export, grade a **neutral identity LUT image** alongside your screenshot:

1. Generate a neutral identity `1024×32` (32³) TGA strip (or `64×64` / `512×512` Hald CLUT) using the Python snippet below:

    ```python
    import struct

    def write_neutral_strip_tga(path="lut_neutral.tga", n=32):
        w, h = n * n, n
        hdr = struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, w, h, 24, 0x20)
        buf = bytearray(w * h * 3)
        d = n - 1.0
        for b in range(n):
            for g in range(n):
                for r in range(n):
                    at = (g * w + b * n + r) * 3
                    buf[at] = round(b / d * 255)      # B
                    buf[at + 1] = round(g / d * 255)  # G
                    buf[at + 2] = round(r / d * 255)  # R
        with open(path, "wb") as f:
            f.write(hdr)
            f.write(buf)

    write_neutral_strip_tga()
    ```

2. Open an ungraded in-game screenshot in Photoshop, GIMP, or Krita, and paste `lut_neutral.tga` into the top-left corner (`0, 0`, exact 1:1 pixels — do not resize or resample it).
3. Add **adjustment layers** on top of both the screenshot and the neutral strip (Curves, Levels, Color Balance, Hue/Saturation, Selective Color, Channel Mixer, Photo Filter, Gradient Map). Again, skip spatial filters.
4. Once the screenshot looks right, flatten or copy-merged and crop to the exact `1024×32` rectangle of the LUT strip.
5. Export as **uncompressed (or RLE) 24-bit TGA** under a valid ≤16-character resref, e.g. `lut_swamp.tga`.

!!! tip "Practical grading tips for NWN:EE"
    - **Leave room for night & torches:** NWN areas vary widely between bright daylight and dark torchlit dungeons. Test your LUT in both day and night lighting before shipping.
    - **Dial back with `strength`:** Authoring a slightly stronger look and applying it at `strength = 0.65–0.85` makes it easy to tune mood per area without re-exporting.
    - **Avoid pure black crush:** Pushing near-black values all the way to `0.0` hides dungeon geometry. Keep a gentle shadow toe unless you specifically want high-contrast noir.

## Testing a LUT locally

1. Copy your `.txt` or `.tga` LUT file into your client's `override/` folder.
2. Launch NWN:EE with CX and Alloy active.
3. Open **`/settings` → Graphics → Post-Processing → Color grading (LUT)** (enable **Advanced** to edit **Active LUT** and **LUT transition**), or with `general.commands=1` use `/lut` in chat:

    ```text
    /lut name lut_crypt       # load lut_crypt.txt or lut_crypt.tga
    /lut strength 0.8         # blend 80% LUT over 20% ungraded
    /lut fade 1.25            # 1.25 second smooth crossfade on changes
    /lut name none            # smoothly fade back to ungraded
    /lut                      # print current LUT, format, cube size, area resref, and source
    ```

## Assigning LUTs per area

CX supports **four ways** to assign LUTs, from zero-code static tables to full runtime server control.

### Precedence (highest to lowest)

When deciding which LUT applies in the player's current area, CX checks in this exact order:

1. **Per-area server policy** (`lut.area.<current_area_resref>`)
2. **Server-held global knob** (`lut.name` via `PolicySet`, `cx_policy`, or single-player `.git` `cx.lut.name`)
3. **Static content table** (`cx_lut.2da` exact area row, then `*` wildcard row)
4. **Player's own local setting** (`lut.name` in `/settings` or `cx.cfg`)

Setting `none` at any higher level explicitly disables LUT grading for that area instead of falling through to a lower level. Turning `lut.enabled` off (`0`) disables all LUT grading.

While a player is in photo mode, a look they are building on its Color tab shows in place of levels 3 and 4. It never replaces a LUT the server sets (levels 1 and 2), and ends when they leave photo mode.

### 1. Static table: `cx_lut.2da` (zero scripting)

Ship a `cx_lut.2da` file in your `.hak`, NWSync manifest, module, or `override/`. Works in both **multiplayer** and **single-player** with no scripts required:

```text
2DA V2.0

   Area        Lut         Strength  Fade
0  ar_crypt    lut_crypt   0.85      1.0
1  ar_forest   lut_warm    0.75      0.5
2  ar_tavern   none        ****      ****
3  *           lut_base    0.50      ****
```

- **`Area`:** Area resref (case-insensitive), or `*` for the module/server default.
- **`Lut`:** LUT resref (without extension), or `none` / `****` to disable LUTs in that area (overriding `*`).
- **`Strength`** *(optional)*: Float `0.0`–`1.0`. `****` or omitted uses the active `lut.strength` knob.
- **`Fade`** *(optional)*: Crossfade seconds `0.0`–`10.0`. `****` or omitted uses the active `lut.fade` knob.

### 2. Per-area server policy (`lut.area.<area_resref>`)

Check `GetPlayerDeviceProperty(oPC, "cx_cap_lut") >= 1` on client enter, then push your per-area map once at login (up to 256 area rules per session). Each value accepts a bare resref, `none`, or a JSON object `{"resref": "...", "strength": 0.85, "fade": 1.0}` (`strength` and `fade` are optional):

=== "NWScript (`cx_policy`)"

    ```c
    // Call in OnClientEnter (requires cx_cap_policy >= 1 and cx_cap_lut >= 1).
    if (GetPlayerDeviceProperty(oPC, "cx_cap_policy") >= 1
        && GetPlayerDeviceProperty(oPC, "cx_cap_lut") >= 1)
    {
        json jPol = JsonObject();
        jPol = JsonObjectSet(jPol, "lut.enabled", JsonInt(1));
        jPol = JsonObjectSet(jPol, "lut.area.ar_crypt",
            JsonString("{\"resref\":\"lut_crypt\",\"strength\":0.85,\"fade\":1.0}"));
        jPol = JsonObjectSet(jPol, "lut.area.ar_forest", JsonString("lut_warm"));
        jPol = JsonObjectSet(jPol, "lut.area.ar_tavern", JsonString("none"));

        json jWin = JsonObjectSet(JsonObject(), "cx_policy", jPol);
        NuiCreate(oPC, jWin, "cx_policy");
    }
    ```

=== "C# / Anvil (`PolicySet`)"

    ```csharp
    // Call on client enter when cx_cap_lut >= 1:
    CxPolicy.Send(player,
        "lut.enabled=1",
        "lut.area.ar_crypt={\"resref\":\"lut_crypt\",\"strength\":0.85,\"fade\":1.0}",
        "lut.area.ar_forest=lut_warm",
        "lut.area.ar_tavern=none");
    ```

Send an empty value (`lut.area.ar_crypt=`) to release one area, or `lut.area.*=` to release all per-area rules.

### 3. Dynamic server overrides (spells, cutscenes, area enter)

To change a player's LUT live at any moment (on `OnAreaEnter`, when poisoned, entering a dream sequence, or shifting mood at dusk), hold `lut.name`, `lut.strength`, and `lut.fade`:

=== "NWScript (`cx_policy`)"

    ```c
    // Smoothly fade into a dream LUT over 2 seconds:
    json jPol = JsonObject();
    jPol = JsonObjectSet(jPol, "lut.name", JsonString("lut_dream"));
    jPol = JsonObjectSet(jPol, "lut.strength", JsonFloat(0.9));
    jPol = JsonObjectSet(jPol, "lut.fade", JsonFloat(2.0));
    NuiCreate(oPC, JsonObjectSet(JsonObject(), "cx_policy", jPol), "cx_policy");

    // Later, release back to cx_lut.2da / player defaults:
    json jClear = JsonObjectSet(JsonObject(), "lut.name", JsonNull());
    NuiCreate(oPC, JsonObjectSet(JsonObject(), "cx_policy", jClear), "cx_policy");
    ```

=== "C# / Anvil (`PolicySet`)"

    ```csharp
    // Switch live:
    CxPolicy.Send(player, "lut.name=lut_dream", "lut.strength=0.9", "lut.fade=2.0");

    // Release back to cx_lut.2da / ungraded:
    CxPolicy.Send(player, "lut.name=");
    ```

!!! note "Mixing `lut.area.*` and `lut.name`"
    `lut.area.<area_resref>` has higher priority than `lut.name` so you can set a global default with `lut.name` and specialize specific areas with `lut.area.<area_resref>`. If you want a temporary spell/cutscene LUT to override an active `lut.area.<current_area>` rule, update `lut.area.<current_area>` (or use `cx_lut.2da` for static per-area defaults and `lut.name` for runtime overrides).

### 4. Single-player area local variables (`cx.lut.*`)

In single-player or locally hosted modules, set local variables on the area (**Area Properties → Advanced → Variables**):

- `cx.lut.name` (`string`): LUT resref or `none`
- `cx.lut.strength` (`float`): `0.0` to `1.0`
- `cx.lut.fade` (`float`): `0.0` to `10.0`
- `cx.lut.enabled` (`int`): `0` or `1`

Because `lut` is its own knob group, naming any `cx.lut.*` variable holds only the `lut` group and never locks `post.*` settings like anti-aliasing, render scale, exposure, or bloom.

!!! warning "Single-player only for area variables"
    Just like `cx.vfog.*` and `cx.air.*`, `.git` area local variables do not reach remote multiplayer clients. Use `cx_lut.2da`, `lut.area.<area_resref>`, or `lut.name` policy lines on multiplayer servers.

## Settings reference (`cx.cfg` and `/settings`)

| Key | Label | Kind | Default | Tier | What it does |
| --- | --- | --- | --- | --- | --- |
| `lut.enabled` | Color grading (LUT) | Toggle | `on` | User | Master switch for 3D LUT grading. |
| `lut.name` | Active LUT | Text | `""` | Advanced | Active LUT resref (`.txt` or `.tga`), or `none`/blank for ungraded. |
| `lut.strength` | LUT strength | Slider | `1.0` (`0`–`1`, step `0.05`) | User | Blend weight between ungraded (`0`) and fully graded (`1`). |
| `lut.fade` | LUT transition | Slider | `0.5` (`0`–`10 s`, step `0.25`) | Advanced | Smooth crossfade duration when switching LUTs or entering another area (`0` = instant). |

## Troubleshooting

- **Check `/lut` in chat:** Prints whether LUT grading is enabled, the active LUT resref, format (`cube`, `tga-strip`, or `tga-hald`), cube size, strength, current area resref, and which source won (`policy:area`, `policy:global`, `cx_lut.2da:area`, `cx_lut.2da:*`, `player`, or `none`).
- **Check `/policy` in chat:** Any malformed `lut.area.*` JSON, invalid resref, missing file, or unparseable LUT sent by the server is listed under `refused:` with the exact reason.
- **Check `cx.log`:** Look for `LutPass:` lines — successful loads log `LutPass: loaded '<resref>' (<format>, <N>³)` and parse/format errors name the exact line or dimension mismatch.
- **Nothing changes:** Confirm Alloy is active (`/alloy`), `lut.enabled` is on, `lut.strength > 0`, and the file sits in `override/`, a loaded `.hak`, or NWSync under a valid lowercase resref ending in `.txt` or `.tga`.
