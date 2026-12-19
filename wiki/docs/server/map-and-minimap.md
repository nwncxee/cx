# Area Map & Minimap (Server Policy)

!!! info "Good to know first"
    Read [Server Settings (NWScript)](server-settings-nwscript.md) (for stock NWScript `cx_policy`) or [Server Settings (C# / Anvil)](server-settings-anvil.md) (for `PolicySet` plugins) first. For the player-facing guide, see [Area Map & Persistent Minimap](../getting-started/map.md).

When a player enables the CX Area Map & Minimap (`map.enabled`), their client advertises `cx_cap_map = 1`. CX-aware servers can then push synchronized server time, custom markers and quest zones, illustrated area map overlays, transient sonar pings, header titles, and gameplay rules — all without breaking stock NWN:EE map-pin networking or affecting vanilla clients.

## Checking client support

Always check `cx_cap_map >= 1` before relying on CX map features (and check `cx_cap_policy >= 1` before calling `NuiCreate` with `"cx_policy"`):

```c
int HasCxMap(object oPC)
{
    return GetPlayerDeviceProperty(oPC, "cx_cap_map") >= 1
        && GetPlayerDeviceProperty(oPC, "cx_cap_policy") >= 1;
}
```

- Vanilla NWN:EE clients — and CX clients with `map.enabled` turned off — return `-1` or `0`.
- Remember: in NWScript `cx_policy` JSON objects, keys whose payload is itself JSON (`map.time`, `map.marker.*`, `map.overlay`, `map.ping`) must be passed as a **JSON string** via `JsonString(JsonDump(jObj))` (or as a plain shorthand string like `JsonString("14:30@30")`). Over `PolicySet` (`0x36 / 0x47`), pass the JSON directly after `=`.

## Synchronizing server time (`map.time`)

Many persistent worlds keep their own IC or real-world clock instead of relying on the NWN module hour. Instead of polling the server every minute, push a **single anchor** on login (and whenever time jumps) with the current time and a **timescale**. CX advances the minimap clock locally with zero extra network traffic.

### Accepted forms

| Form | Example | Notes |
| --- | --- | --- |
| JSON `time` | `{"time":"14:30","scale":30,"label":"IC"}` | Accepts `"HH:MM"` or `"HH:MM:SS"`. |
| JSON `hour` / `minute` / `second` | `{"hour":23,"minute":50,"second":0,"scale":60}` | `hour` `0..23`, `minute`/`second` `0..59`. Wraps cleanly past midnight. |
| JSON `unix` + `tz` | `{"unix":1700000000,"tz":-300,"scale":1}` | Unix timestamp in seconds plus optional UTC offset `tz` in minutes (`-840..840`). |
| Shorthand string | `"14:30"` or `"14:30@30"` | `HH:MM[:SS][@scale]`. |
| Clear | `""` or `null` | Clears the server clock anchor (`map.clock=server` then falls back to module time). |

- **`scale` / `timescale`:** Progression multiplier (`0` to `3600`, default `1.0` = real-time). For example, `30` advances 30 in-game seconds per real second (2 real minutes per in-game hour), and `0` freezes the clock.
- **`label`:** Optional short tag (up to 20 characters, such as `"UTC"`, `"EST"`, or `"IC"`) shown beside the time and on the pill hover tooltip.
- **Showing server time by default:** The player's `map.clock` defaults to `local`. If your server wants players to see server time automatically during their session, hold `map.clock=server` alongside `map.time` (players can still hover the label bar to see Local, Server, and Module time together).

=== "NWScript (`cx_policy`)"

    ```c
    void PushServerClock(object oPC)
    {
        if (GetPlayerDeviceProperty(oPC, "cx_cap_policy") < 1)
            return;

        json jClock = JsonObject();
        jClock = JsonObjectSet(jClock, "hour", JsonInt(GetTimeHour()));
        jClock = JsonObjectSet(jClock, "minute", JsonInt(GetTimeMinute()));
        jClock = JsonObjectSet(jClock, "second", JsonInt(GetTimeSecond()));
        jClock = JsonObjectSet(jClock, "scale", JsonFloat(30.0)); // 2 real min = 1 game hour
        jClock = JsonObjectSet(jClock, "label", JsonString("IC"));

        json jPol = JsonObject();
        jPol = JsonObjectSet(jPol, "map.time", JsonString(JsonDump(jClock)));
        jPol = JsonObjectSet(jPol, "map.clock", JsonString("server"));

        int nTok = NuiCreate(oPC, JsonObjectSet(JsonObject(), "cx_policy", jPol), "cx_policy");
        NuiDestroy(oPC, nTok);
    }
    ```

=== "C# / Anvil (`PolicySet`)"

    ```csharp
    // Push once on client enter (and again if an admin/script jumps time).
    policy.Apply(player,
        ("map.time", "{\"time\":\"14:30\",\"scale\":30,\"label\":\"IC\"}"),
        ("map.clock", "server"));
    ```

## Custom map markers (`map.marker.<id>`)

Place up to **128** named markers per client (quest givers, dynamic events, boss radii, faction flags, clickable points of interest):

| JSON field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `area` | string | `"*"` | Target area resref (case-insensitive), or `"*"` for all areas. |
| `x`, `y` | number | *(required)* | World coordinates in metres. |
| `label` | string | `<id>` | Short marker title (up to 96 characters). |
| `note` | string | `""` | Tooltip / sidebar detail text (up to 512 characters). |
| `icon` | string | `""` | Optional texture resref (up to 16 chars) drawn in place of a vector shape. |
| `shape` | string | `"diamond"` | Vector shape when `icon` is empty: `diamond`, `circle`, `star`, `triangle`, `flag`, or `skull`. |
| `color` | string | `"#F2C747"` | `#RRGGBB` or `#RRGGBBAA` tint for shape, zone radius, and rim pip. |
| `radius` | number | `0` | Optional translucent world-metre zone circle (`0`–`320` m), ideal for quest or danger zones. |
| `pulse` | bool | `false` | Animated expanding pulse ring around the marker. |
| `reveal` | bool | `true` | `true` draws above fog of war; `false` hides the marker until its tile is explored. |
| `edge` | bool | `true` | Shows an off-screen directional pip along the minimap rim when out of view. |
| `clickable` | bool | `false` | Clicking the marker emits `UiEvent` `map;marker;<id>` (`0x36 / 0x48`). |

Send an empty value (`map.marker.<id>=` or `JsonNull()`) to remove one marker, or `map.marker.*=` to clear all markers.

=== "NWScript (`cx_policy`)"

    ```c
    json jMark = JsonObject();
    jMark = JsonObjectSet(jMark, "area", JsonString(GetResRef(GetArea(oPC))));
    jMark = JsonObjectSet(jMark, "x", JsonFloat(42.5));
    jMark = JsonObjectSet(jMark, "y", JsonFloat(18.0));
    jMark = JsonObjectSet(jMark, "label", JsonString("Lich Phylactery"));
    jMark = JsonObjectSet(jMark, "note", JsonString("Search inside the marked ruins."));
    jMark = JsonObjectSet(jMark, "shape", JsonString("skull"));
    jMark = JsonObjectSet(jMark, "color", JsonString("#FF3344"));
    jMark = JsonObjectSet(jMark, "radius", JsonFloat(15.0));
    jMark = JsonObjectSet(jMark, "pulse", JsonBool(TRUE));
    jMark = JsonObjectSet(jMark, "clickable", JsonBool(TRUE));

    json jPol = JsonObjectSet(JsonObject(), "map.marker.boss1", JsonString(JsonDump(jMark)));
    CxApplyPolicy(oPC, jPol);
    ```

=== "C# / Anvil (`PolicySet`)"

    ```csharp
    policy.Apply(player,
        ("map.marker.boss1", "{\"area\":\"ar_crypt\",\"x\":42.5,\"y\":18.0,\"label\":\"Lich Phylactery\",\"shape\":\"skull\",\"color\":\"#FF3344\",\"radius\":15,\"pulse\":true,\"clickable\":true}"));
    ```

## Custom illustrated map overlays (`map.overlay`)

Replace an area's tile mosaic with hand-drawn or painted parchment map artwork (`map.overlay.<area_resref>`, or `map.overlay` for a global default; up to 32 active overlays):

- **Bare resref:** `map.overlay.ar_crypt=map_crypt_art` (defaults to `alpha: 1.0`, `fog: true`).
- **JSON form:** `{"resref": "map_crypt_art", "alpha": 0.9, "fog": true}`
  - When `fog` is `true` *(default)*, your custom artwork reveals tile-by-tile using the player's fog-of-war state and discovery wavefront animation.
  - When `fog` is `false`, the full artwork renders immediately over the area bounds.

## Sonar pings, header overrides & click routing

| Key | Value | Meaning |
| --- | --- | --- |
| `map.ping` | JSON object | Plays an animated sonar ping (`area` or `"*"`, numeric `x`/`y`, optional `label`, `color`, `duration` `1`–`15` s). |
| `map.title` | string | Overrides the area name displayed on the full map header and minimap label bar. |
| `map.subtitle` | string | Adds a region, faction, or status subtitle beside the exploration percentage on the full map. |
| `map.click.route` | `engine` \| `deny` \| `server` | When `server`, clicking the map emits `UiEvent` `map;click;<area_resref>;<x>;<y>` instead of local walk/DM jump. |

### Outbound `UiEvent`s (`0x36 / 0x48`)

For Anvil / NWNX servers listening to CX `UiEvent` packets:

- **`map;marker;<id>`** — Player clicked a `clickable: true` custom marker.
- **`map;ping;<area_resref>;<x>;<y>`** — Player pinged a point on the map (`Alt+Click` or right-click *Ping Location*), allowing your server to relay the ping to party members via `map.ping`.
- **`map;click;<area_resref>;<x>;<y>`** — Player clicked the map while `map.click.route=server` is held.

## Controlling exploration assists & disabling maps

CX distinguishes between **server map denial** and **optional gameplay assists**:

1. **Stock `SetGuiPanelDisabled(oPC, GUI_PANEL_MINIMAP, TRUE)`:**
   - Continues to work identically to vanilla NWN:EE: the full map refuses to open and sends `GUIEVENT 14` (`GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN`). An open full map, its pin editor and its menu close.
   - The persistent minimap is hidden too, whether or not you also hold `map.minimap=0`. It comes back when you enable the panel again.
   - Pass an area as `oTarget` to disable the map in that area only. CX hides the map and minimap while the player is in that area and shows them again in the next one. (The stock map button only honours a disable with no target.)
   - CX reads the engine's own record of the disable, so it holds from the moment the client receives it: across load screens and area changes, and however early in the login you send it.
   - `PopUpGUIPanel(oPC, GUI_PANEL_MINIMAP)` still opens the full map over your own disable, as it does on a stock client.
2. **Disable-only exploration knobs:** Servers may hold `map.minimap=0`, `map.coords=0`, `map.transitions=0`, `map.trail=0`, or `map.clickwalk=0` off (for example, in a maze, stealth zone, or hardcore dungeon) — and release them on area exit — without ever forcing them on against a player's preference.
3. **Holdable look/UX knobs:** `map.enabled`, `map.shape`, `map.label`, `map.rotate`, `map.clock`, `map.anim`, `map.grid`, `map.edgeindicators`, `map.minimapsize`, `map.minimapzoom`, `map.opacity`, `map.movefade`, and `map.abovenui` are server-holdable for session theming or server defaults.
4. **Player-only knobs:** `map.lock`, `map.clickthrough`, `map.minimapkey`, and saved window positions stay strictly the player's own.

## Vanilla & legacy map-pin compatibility

CX Map preserves the stock NWN:EE map-pin wire contract (`0x20/0x02` Add, `0x20/0x05` Change, `0x20/0x03` Remove, plus `GUIEVENT` `7`, `8`, `9`, and `14`). Servers that repurpose player map pins as long free-text input fields work out of the box with CX's 64 KiB multiline pin editor — no server changes needed.

For exact key limits and protocol details, see [`docs/ui-policy-contract.md`](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md#area-map--minimap) and [Holdable Settings Reference](holdable-settings.md).
