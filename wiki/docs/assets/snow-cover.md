# Snow Cover

!!! info "Good to know first"
    Requires **Alloy**. Players need nothing from this page. It is for module builders and server owners who want a say in how snow lies.

When it snows in an outdoor area, snow settles on the ground, the roofs and the ledges. Every player in the area sees the same snow, whoever came first: how much lies, where the drifts are and how the wind laid them all come from the area and the module's date.

- **How much:** between about a third and almost all of full cover, most days around two thirds. The date decides most of it, so neighbouring areas nearly match, and the amount changes slowly from one day to the next.
- **Building up and melting:** it builds up while snow falls and melts within a few minutes once it stops, three times as fast in rain. A player who enters an area where it is already snowing finds the snow lying.
- **Powder and crust:** fresh snow is loose powder. Once it stops falling, what is left slowly hardens into crust.

You can set any of this yourself, and leave the rest automatic.

## Where roads and fires are

CX works this out from the area itself, once, when snow first lies there. No one has to mark anything.

**Roads stay clear** apart from some snow in the ruts, with a low bank along each side. CX looks at each tile in this order:

1. **The material.** A floor whose `.mtr` sets [`CxSnowCover`](mtr-additions.md) below `1` holds that share of the snow.
2. **The walkmesh.** A surface whose name in `surfacemat.2da` says road, street, path, trail or lane is a road. So is a strip of dirt or stone in a tile that is otherwise grass, sand, snow or leaves. A tile that is all dirt or all stone counts as a field or a square, and snow lies on it as anywhere else.
3. **The tileset.** If the walkmesh shows nothing, but the `.set` names a side of the tile road, street, path, trail or lane, a way 3 m wide runs between those sides.

CX does not look at the picture on the ground. A road that is only painted on grass, with a grass walkmesh, is buried like the grass: give its material a `CxSnowCover`.

**Fires melt a ring** about 1 to 2 m wide. A fire is a particle emitter whose texture has `flame` or `fire` in its name, on a tile or on a **static** placeable, no more than about 2.5 m above the ground. A lamp on a tall post melts nothing, and neither does a fire that a script places later.

## What you can set

| Field | Range | What it sets |
| --- | --- | --- |
| `cover` | `0`–`1` | How much snow lies, as a share of full cover |
| `seed` | whole number from `0` | Which pattern the drifts follow. The same number always gives the same drifts |
| `wind` | degrees | Where the wind that laid the drifts blew **from**, clockwise from north (`0` north, `90` east), as in `sky.wind` |
| `roads` | `0`–`1` | How clear roads are kept: `1` always shows the road, `0` buries it like the field beside it. Automatic is `1` |
| `condition` | `0`–`1` | `0` loose powder, `1` hard crust that breaks into lumps |
| `melt` | `10`–`86400` seconds | How long a full cover takes to melt once nothing keeps it there |

The player's own **Snow cover** slider still scales what they see, and players without CX, or with Alloy off, see the game's own snow.

## In your content: `cx_snow.2da`

Put a `cx_snow.2da` in a hak, in NWSync or in `override/`. It works in multiplayer and single player with no scripts:

```text
2DA V2.0

   Area         Cover  Seed  Wind  Roads  Condition  Melt
0  *            ****   ****  ****  0.6    ****       ****
1  tti01        0.9    ****  ****  0      ****       600
2  ar_glacier   1.0    12    315   0      0.8        ****
3  ar_village   ****   ****  ****  1      ****       ****
```

- **`Area`:** an area's resref, a tileset's resref, or `*` for everywhere. Upper and lower case are the same.
- **The other columns** are the fields above. `****`, or a column you leave out, stays automatic. A number out of range is brought into it.
- **Each field is looked up on its own:** first in the area's row, then the tileset's, then `*`. In the example the village has clear roads and the day's own amount of snow. Of two rows with the same name the later one counts.

A module without the table is fully automatic.

## From your server

Check `GetPlayerDeviceProperty(oPC, "cx_cap_snow") >= 1` first, then send one or both of these keys with `cx_policy` or `PolicySet`. The value is a JSON object with any of the fields above:

| Key | Where it applies |
| --- | --- |
| `snow.ground` | Wherever the player is |
| `snow.area.<area_resref>` | In that area only (up to 256 areas) |

=== "NWScript (`cx_policy`)"

    ```c
    // A week of blizzards has buried the pass.
    json jPol = JsonObjectSet(JsonObject(), "snow.area.ar_pass",
        JsonString("{\"cover\":0.95,\"roads\":0,\"wind\":315}"));
    NuiCreate(oPC, JsonObjectSet(JsonObject(), "cx_policy", jPol), "cx_policy");
    ```

=== "C# / Anvil (`PolicySet`)"

    ```csharp
    CxPolicy.Send(player, "snow.area.ar_pass={\"cover\":0.95,\"roads\":0,\"wind\":315}");
    ```

- **A new line replaces the last one** for the same key. A field you leave out goes back to automatic.
- **Changes ease in** over some seconds while the player watches. A line sent as the player enters an area is simply there.
- **To let go**, send an empty value (`snow.ground=`), `snow.area.*=` for every area, or `snow.*=` for everything.
- **The order**, field by field: `snow.area.<area_resref>`, `snow.ground`, the rows of `cx_snow.2da`, automatic.
- Send the same lines to everyone in an area, or they will not see the same snow.

In single player, give an area a string variable `cx.snow.ground` with the same JSON.

## Snow without snowfall

A `cover` in `snow.area.<area_resref>`, in `snow.ground` or in the row that names the area keeps that much snow on the ground **even when none is falling**: a mountain pass that is white all year. Take the cover away and it melts.

- `snow.ground` leaves interiors alone, so an inn does not fill with snow. To put snow in a roofless ruin that is marked as an interior, name the area.
- A `cover` in a tileset's row or in `*` only says how much settles while it snows.
- A `cover` of `0` keeps the ground bare while it snows.

To keep snow off one material, such as a hot spring's edge, see [MTR Additions](mtr-additions.md).
