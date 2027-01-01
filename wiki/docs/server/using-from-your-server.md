# Using CX From Your Server

!!! info "Good to know first"
    Working knowledge of NWScript, JSON, and ordinary `NuiCreate` windows is helpful. If you haven't read [Server NUI Primitives](nui-primitives.md) yet, start there for the big picture.

You do **not** need a server extension to use CX's NUI features. Plain NWScript can drive rich tooltips, model views, held images, and window render keys by attaching a `"cx"` member to the NUI JSON you already send.

If you run a server plugin (Anvil or NWNX), you can also send the exact same settings directly as `key=value` policy lines. And if you want plain NWScript to apply session-wide graphics or control settings (like area fog) without opening a visible window, see [Server Settings (NWScript)](server-settings-nwscript.md).

## Driving CX from window JSON (NWScript)

Attach a `"cx"` JSON object to a window or element with `JsonObjectSet` before calling `NuiCreate`. Vanilla NWN:EE clients silently ignore `"cx"` and draw the window normally; CX reads it when the window opens and automatically cleans it up when the window closes.

```c
// A live player doll that turns via a NUI bind, plus a rich tooltip on a label.
json jModel = JsonObject();
jModel = JsonObjectSet(jModel, "target", JsonString("player"));
jModel = JsonObjectSet(jModel, "yaw", JsonObjectSet(JsonObject(), "bind", JsonString("doll_yaw")));

json jDoll = NuiDrawListImage(JsonBool(TRUE), JsonString("@model:doll"), NuiRect(0.0, 0.0, 300.0, 420.0),
    JsonInt(NUI_ASPECT_STRETCH), JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE));
jDoll = JsonObjectSet(jDoll, "cx", JsonObjectSet(JsonObject(), "model", jModel));

json jCard = JsonObjectSet(JsonObject(), "blocks", JsonArrayInsert(JsonArray(),
    JsonObjectSet(JsonObjectSet(JsonObject(), "type", JsonString("text")), "text", JsonString("A card"))));
json jLabel = NuiId(NuiLabel(JsonString("Hover me"), JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE)), "tip");
jLabel = JsonObjectSet(jLabel, "cx", JsonObjectSet(JsonObject(), "card", jCard));

// Update the doll's yaw at any time with a regular NUI bind:
// NuiSetBind(oPC, nToken, "doll_yaw", JsonInt(90));
```

### Where `"cx"` members go

| Attached to | `"cx"` member | Equivalent policy key |
| --- | --- | --- |
| An image named `@model:<key>` | `"model": {"target": "player", "yaw": 270}` | `model.<key>.<setting>` |
| Any element with a `NuiId` | `"card": [ ... ]` | `card.<id>` |
| Any element with a `NuiId` | `"pick": "<image>"` | `held.pick.<id>` |
| The window root | `"background": 0`, `"fadein"`, `"fadeout"`, `"opacity"` | `nui.<window id>.<member>` |
| The window root | `"cardstyle": { ... }` | `cardstyle` |
| The window root | `"held": {"size": 40, "image": {"bind": "held"}}` | `held.<member>` |

Good to know:

- **Dynamic updates with binds:** Any value inside `"cx"` can be `{"bind": "name"}` and updated live via `NuiSetBind` — even if no stock widget references that bind. *(Stock clients send an `unknown-bind` NUI event for binds only `"cx"` uses; simply ignore it in your event handler.)*
- **Error feedback:** If CX can't parse a `"cx"` member, it fires a NUI event with element ID `"cx"` and event type `"refused"` (provided the window has an event script).
- **Dynamic groups:** `NuiSetGroupLayout` keeps the window's existing CX settings, but CX does not parse new `"cx"` members inside layouts swapped in later.
- **Window IDs:** Stick to letters, digits, and underscores.
- **Item icon note:** `@item:<hex>` uses the item's `ObjectToString(oItem)` and requires the client to already know that item (NWN only sends backpack items while the inventory panel is open). For backpack items when inventory may be closed, use `@look:<hex>` instead.
- **Player opt-out:** A player can disable `"cx"` window JSON via `nui.cxjson` (their client still reports `cx_cap_*`, while drawing windows as stock). Server policy lines (`PolicySet`) remain authoritative regardless.

## Checking what the client supports

At login, a CX client advertises `cx_enabled`, `cx_version`, and one `cx_cap_<feature>` device property per capability. Read them in lowercase with `GetPlayerDeviceProperty`:

```c
// Build enhanced tooltips only for clients that support them.
if (GetPlayerDeviceProperty(oPC, "cx_enabled") == 1
    && GetPlayerDeviceProperty(oPC, "cx_cap_card") >= 6)
{
    // Attach element IDs and card definitions
}
else
{
    // Build the standard NUI window
}
```

Always check with `>=` (capability numbers increase as new fields are added), and pass the creature the player **currently controls** (any other object returns `-1`). Check again before pushing new features to an open window, since a player can toggle features mid-session.

| Property | Current version | Enables |
| --- | --- | --- |
| `cx_cap_itemicon` | `1` | `@item:<hex>` images |
| `cx_cap_lookicon` | `1` | `@look:<hex>` images |
| `cx_cap_card` | `11` | Rich tooltip cards and `cardstyle` (`10` adds stock/CX item cards via `@item:<hex>`/`@item:*`, automatic tooltip suppression, and raw JSON card values in `cx_policy`; `11` adds keys for one window, cards sent on demand and `{timer.<id>}`) |
| `cx_cap_colortext` | `1` | NWN colour tokens (`<cRGB>text</c>`) in NUI text. Without it, send plain text |
| `cx_cap_palette` | `1` | Custom `cxpal_<id>.txt` palette files offered as `ui.palette` choices |
| `cx_cap_nuirender` | `1` | Per-window `nui.<id>.*` render keys (only advertised while Alloy is drawing NUI) |
| `cx_cap_modelview` | `11` | `@model:<key>` 3D views (`8` adds hex colors; `9` adds `vfx=all`; `10` adds `parts` and `colors`; `11` adds `still` and `fitface`) |
| `cx_cap_heldimage` | `4` | `held.image` (`3` adds `@model:<key>`; `4` adds the resref of a PNG) |
| `cx_cap_heldpick` | `3` | `held.pick.*` and `held.confirm` (`3` adds keys for one window) |
| `cx_cap_menu` | `2` | Server-driven context menus (`menu.open`, `menu.row.<n>` → `menu;<row id>`; `2` adds `card.@menu:<row id>` cards beside a row) |
| `cx_cap_drag` | `2` | Server-driven NUI drag-and-drop (`drag.<id>` → `drop;<pressed id>;<target id>;<pressed window>;<target window>`, with an empty target id over no element and `!cancel` as the target window on Escape; `1` sent no window ids) |
| `cx_cap_timer` | `1` | [Countdowns over elements](nui-primitives.md#overlays-on-elements) (`timer.<id>`) |
| `cx_cap_flipbook` | `1` | Flipbooks and flashes over elements (`flip.<id>`) |
| `cx_cap_filter` | `1` | Elements that fade as the player types in a text field (`filter.<input id>`) |
| `cx_cap_press` | `1` | Press feedback off for an element or a window (`press.<id>=0`, `nui.<window id>.press=0`) |
| `cx_cap_textwrap` | `1` | Multi-line text fields that wrap by the rows on the screen (`wrap.<id>`) |
| `cx_cap_windowkeys` | `2` | [Keys for your windows](nui-primitives.md#keys-for-your-windows) (`nui.<window id>.key.<chord>`, and `capture.<id>` → `keycapture;<window id>;<element id>;<chord>;<code>`; `1` knew fewer keys and sent no code) |
| `cx_cap_photomode` | `1` | The player has CX's own [photo mode](../getting-started/photo-mode.md) and it is switched on |
| `cx_cap_place` | `1` | A ghost model the player places on the ground (`place.open` → `place;<x>;<y>;<z>;<yaw>`, `place;` when cancelled; only advertised while Alloy is drawing) |
| `cx_cap_policy` | `1` | Headless `{"cx_policy": ...}` session settings via `NuiCreate` |
| `cx_cap_map` | `1` | [Area Map & Minimap](map-and-minimap.md): custom markers (`map.marker.*`), illustrated overlays (`map.overlay`), sonar pings (`map.ping`), zero-polling server clock sync (`map.time`), title overrides, and click/marker/ping events |
| `cx_cap_lut` | `1` | [Color Grading (3D LUTs)](../assets/color-grading-luts.md): server-shipped `.txt` (Adobe `.cube`) and `.tga` (strip / Hald CLUT) LUTs via `lut.*`, per-area `lut.area.<area_resref>` policy rules, and `cx_lut.2da` |
| `cx_cap_snow` | `1` | [Snow Cover](../assets/snow-cover.md): how much snow lies, its drifts, wind, roads, hardness and melt time, per area or wherever the player is (`snow.ground`, `snow.area.<area_resref>`), and `cx_snow.2da` |
| `cx_cap_nameplate` | `1` | CX overhead nameplates & chat bubbles (`nameplatestyle` JSON policy and holdable `nameplate.*` styling knobs) |
| `cx_cap_sky` | `1` | [Sky Engine](sky-engine.md): CX's own sky (atmosphere, clouds and weather, sun, moon, stars) driven by `sky.*` policy lines |

## One window for both CX and vanilla players

Start by building an ordinary NUI window that works on the stock client. Because stock clients ignore `"cx"` JSON members, you only need per-player branching for three things:

1. **Special image names (`@model:`, `@item:`, `@look:`):** Stock clients show a missing-texture placeholder for `@model:` names. Give non-CX clients a normal portrait or item icon instead.
2. **Tooltips:** Starting with `cx_cap_card >= 10`, CX **automatically suppresses** `NuiTooltip` whenever a matching card is active, so you can attach both a card and a vanilla `NuiTooltip` to the same element without double tooltips. Only omit `NuiTooltip` if you also want to avoid double tooltips on older CX clients (`cx_cap_card <= 9`). To replace tooltips directly on stock or CX inventory, container, store, barter, and quickbar items without a custom NUI window, see [Replacing Game Tooltips](replacing-game-tooltips.md).
3. **Policy lines:** Only send `PolicySet` or `cx_policy` to clients that advertise support.

```c
// Returns TRUE if this player's client supports sCapability at nVersion or newer.
int CxDraws(object oPC, string sCapability, int nVersion = 1)
{
    return GetPlayerDeviceProperty(oPC, sCapability) >= nVersion;
}

json DollOrPortrait(object oPC)
{
    string sPortrait = GetPortraitResRef(oPC) + "h";
    int bDoll = CxDraws(oPC, "cx_cap_modelview", 9);

    json jImage = NuiImage(JsonString(bDoll ? "@model:doll" : sPortrait),
        JsonInt(NUI_ASPECT_FIT), JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE));
    jImage = NuiId(jImage, "doll");

    // Shows the portrait while the 3D doll initializes.
    json jModel = JsonObjectSet(JsonObject(), "target", JsonString("player"));
    jModel = JsonObjectSet(jModel, "standin", JsonString(sPortrait));
    return JsonObjectSet(jImage, "cx", JsonObjectSet(JsonObject(), "model", jModel));
}

json CardOrTooltip(object oPC, json jElement, json jCard, string sTooltip)
{
    int nCap = GetPlayerDeviceProperty(oPC, "cx_cap_card");
    if (nCap >= 10)
    {
        // CX 10+ suppresses NuiTooltip automatically while a card matches; vanilla ignores "cx".
        jElement = NuiTooltip(jElement, JsonString(sTooltip));
        return JsonObjectSet(jElement, "cx", JsonObjectSet(JsonObject(), "card", jCard));
    }
    if (nCap >= 1)
        // Older CX clients (<= 9) do not hide NuiTooltip under a card.
        return JsonObjectSet(jElement, "cx", JsonObjectSet(JsonObject(), "card", jCard));
    return NuiTooltip(jElement, JsonString(sTooltip));
}
```

## Sending policy lines from a server extension (Anvil / NWNX)

The other pages in this section show settings as concise `key=value` lines. If you use **Anvil** (C#), you can send those lines directly over CX's `PolicySet` message (major `0x36`, minor `0x47`, payload starting at byte 3):

```csharp
using System.Text;
using Anvil.API;
using NWN.Native.API;

public static class CxPolicy
{
    private const byte Major = 0x36;
    private const byte PolicySet = 0x47;

    /// Sends key=value lines to one player. Only call for clients with cx_enabled == 1.
    public static unsafe bool Send(NwPlayer player, params string[] lines)
    {
        var payload = Encoding.UTF8.GetBytes(string.Join('\n', lines));
        var frame = new byte[3 + payload.Length];
        payload.CopyTo(frame, 3);

        var message = NWNXLib.AppManager().m_pServerExoApp?.m_pcExoAppInternal?.m_pMessage;
        if (message == null)
            return false;

        fixed (byte* p = frame)
            message.SendServerToPlayerMessage(player.PlayerId, Major, PolicySet, p, (uint)frame.Length);
        return true;
    }
}
```

For a full production-ready Anvil service (with validation, automatic chunking, and area/login recipes), see [Server Settings (C# / Anvil)](server-settings-anvil.md). On **NWNX**, send the same frame via `CNWSMessage::SendServerToPlayerMessage` with major `0x36` and minor `0x47`.

Limits to keep in mind:

- Maximum **512 lines per message** (larger messages are rejected whole). You can send multiple messages; their lines combine.
- Maximum **4,096 active properties** per client.
- All policy lines clear on the next login, so re-send session settings when the player enters.
- Send card and model definitions when the window opens — never wait for a hover event.

### Receiving component events (`UiEvent`)

When you route a component action to the server with `<action>.route=server`, the client replies via a `UiEvent` message (major `0x36`, minor `0x48`) containing ASCII text formatted as `action;arg;arg...`.

- Object IDs in `UiEvent` are client IDs (the server ID with bit `0x80000000` set). Clear `0x80000000` before resolving the object server-side.
- Always validate ownership and permissions on every incoming event, just like any other player input.

For servers implementing per-server consented custom hotkeys (major `0x36`, minors `0x40`–`0x46`), see the [Hotkeys server contract](https://github.com/nwncxee/cx/blob/main/docs/hotkeys-server-contract.md).

## Disabling stock panels (`SetGuiPanelDisabled`)

CX replaces some stock panels with its own windows, and those windows obey the same switch. You do not send CX anything:

```nwscript
SetGuiPanelDisabled(oPC, GUI_PANEL_MINIMAP, TRUE);          // no map and no minimap
SetGuiPanelDisabled(oPC, GUI_PANEL_MINIMAP, TRUE, oArea);   // ... in this area only
SetGuiPanelDisabled(oPC, GUI_PANEL_SPELLBOOK, TRUE);        // no spellbook window
SetGuiPanelDisabled(oPC, GUI_PANEL_INVENTORY, TRUE);        // no inventory window
SetGuiPanelDisabled(oPC, GUI_PANEL_GOLD_INVENTORY, TRUE);   // no dropping gold from the inventory
```

The CX window closes and stays hidden until you enable the panel again. A player who tries to open it fires
`GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN` in your `OnPlayerGuiEvent` script, as on a stock client, and `PopUpGUIPanel`
still opens a panel you have disabled. The same goes for examines: with a `GUI_PANEL_EXAMINE_*` panel disabled, show your
own window for some objects and call `ActionExamine` on the player for the rest. The engine drops every disable when the
player leaves, so set them at each login.

## Debugging refused lines

Policy lines sent over `PolicySet` are fire-and-forget. To see why a line didn't apply, enable chat commands (`general.commands`) on your test client and type `/policy` in chat.

The `refused:` block at the bottom lists up to 64 rejected entries with the exact key, value, and reason (for example an unparseable hex color, a malformed `zoom` range, or a non-holdable setting). Once you send a valid value for that key, the refusal disappears. Note that model and card settings are parsed when a window actually reads them, so bad model lines appear after the image loads.

Next: dive into [Rich Tooltips](rich-tooltips.md), [Replacing Game Tooltips](replacing-game-tooltips.md), [Model Views & Paperdolls](model-views.md), or [Area Map & Minimap](map-and-minimap.md).
