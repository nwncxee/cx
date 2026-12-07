# Replacing Game Tooltips

!!! info "Good to know first"
    Read [Rich Tooltips](rich-tooltips.md) for card block types, inline markup, and `cardstyle` theming, and [Server Settings (NWScript)](server-settings-nwscript.md) or [Server Settings (C# / Anvil)](server-settings-anvil.md) for how headless `cx_policy` and `PolicySet` deliver session settings.

Many NWN servers pack multi-line `<cRGB>` coloured stats into item names so vanilla players can inspect properties on hover. Starting with `cx_cap_card >= 10`, CX lets you replace those tooltips with structured **Rich Cards** directly on the game's own windows — **no custom NUI inventory needed**.

Vanilla NWN:EE players keep seeing the ordinary item name and built-in tooltip bubble untouched, while CX players get structured cards with headers, rarity tabs, icons, tinted sections, dividers, footers, and side-by-side comparisons.

## Where item cards work automatically

Once you declare a card for an item (`card.@item:<hex>` or `card.@item:*`), CX displays it automatically whenever the pointer rests on that item in any of these places:

- **Stock inventory** — backpack grid and equipped paperdoll slots
- **Stock item windows** — containers / bags, stores, barter windows, and stock quickbar item slots
- **CX windows** — CX Inventory (backpack, paperdoll, and container/loot pane) and CX Quickbar item slots
- **NUI windows** — any NUI element drawing an `@item:<hex>` image (or carrying a matching element ID card)

## Automatic tooltip suppression

On `cx_cap_card >= 10`, whenever a non-empty card matches the hovered item or NUI element, CX **automatically suppresses** the underlying tooltip:

- The vanilla game-window tooltip bubble
- CX's plain tooltip (including `ui.stocktips`, CX Inventory, and CX Quickbar plain tooltips)
- Stock NUI tooltips (`NuiTooltip`)

You do **not** need to strip vanilla item names or omit `NuiTooltip` for CX players — both client types stay clean with zero double tooltips.

!!! note "Older CX clients (`cx_cap_card <= 9`)"
    Clients advertising `cx_cap_card <= 9` only drew cards on NUI elements, did not match `card.@item:*`, and did not automatically hide `NuiTooltip` under a card. Gate game-window item cards on `cx_cap_card >= 10`.

## Key format & fallback order

Item cards use `@item:` keys matching the item's **server object ID**:

| Key | Purpose |
| --- | --- |
| `card.@item:<hex>` | Exact card for one item (`<hex>` is lowercase `ObjectToString(oItem)` with **no leading zeros**) |
| `card.@item:*` | Wildcard fallback for any hovered item that has no exact `card.@item:<hex>` entry |
| `card.@item:<hex>=[]` | Explicit opt-out: suppresses even `card.@item:*` for this item and lets the stock tooltip show |
| `card.@item:<hex>=` | Releases the key (use `JsonNull()` or `""` in `cx_policy`), freeing its slot when the item leaves inventory |
| `card.*=` | Clears every card key for the session (leaves `cardstyle` intact) |

!!! warning "Strip leading zeros from `ObjectToString` in NWScript"
    NWScript's `ObjectToString(oItem)` returns an 8-digit zero-padded hex string such as `"00001a2b"`, whereas CX looks up the unpadded lowercase hex ID (`card.@item:1a2b`). Strip leading zeros in NWScript before sending the key (shown in `CxItemCardKey` below). In C# / Anvil, `item.ObjectId.ToString("x")` already produces lowercase hex without leading zeros.

**Lookup order:** Exact `card.@item:<hex>` always beats `card.@item:*`. If you declare `card.@item:<hex>=[]`, CX stops searching and shows the stock tooltip instead of falling back to `card.@item:*`. If you **release** the key (`card.@item:<hex>=` or `JsonNull()`), the key is removed; if `card.@item:*` is still active, that item will match the wildcard again.

!!! tip "Instant placeholder cards with `{item.name}` and `{item.stack}`"
    A `card.@item:*` fallback can reference `{item.name}` and `{item.stack}` inside its text blocks — CX fills them in from what the client already knows about the item, with no round trip. When the server sends an exact `card.@item:<hex>` later, CX swaps it in seamlessly with no hide or re-delay.

## Plain NWScript example (`cx_policy`)

Plain NWScript can push `cardstyle` and item cards over headless `{"cx_policy": ...}` without any server plugin and without opening a visible window. On `cx_cap_card >= 10`, `cx_policy` accepts **raw JSON objects and arrays** directly under `card.*` and `cardstyle` keys — no manual stringifying or escaping required.

!!! danger "Always gate on both `cx_cap_policy` and `cx_cap_card`"
    Check `cx_cap_policy >= 1` immediately before calling `NuiCreate` with `"cx_policy"` — a vanilla client without `cx_cap_policy` would see no `"root"` layout and pop up an `"Error"` window. Check `cx_cap_card >= 10` before relying on stock/CX item cards and raw JSON card values.

```c
// Returns TRUE when oPC's client supports headless cx_policy and game-window item cards.
int CxSupportsItemCards(object oPC)
{
    return GetPlayerDeviceProperty(oPC, "cx_cap_policy") >= 1
        && GetPlayerDeviceProperty(oPC, "cx_cap_card") >= 10;
}

// Converts an item to its CX policy key: "card.@item:<hex>" (lowercase, no leading zeros).
string CxItemCardKey(object oItem)
{
    string sHex = GetStringLowerCase(ObjectToString(oItem));
    int nLen = GetStringLength(sHex);
    int i = 0;
    while (i < nLen - 1 && GetSubString(sHex, i, 1) == "0")
        i++;
    return "card.@item:" + GetSubString(sHex, i, nLen - i);
}

// Sends a headless cx_policy JSON object using a persistent bound carrier (or creates it once).
void CxPushPolicy(object oPC, json jChanges)
{
    if (GetPlayerDeviceProperty(oPC, "cx_cap_policy") < 1)
        return;

    int nTok = NuiFindWindow(oPC, "cx_policy");
    if (nTok == 0)
    {
        json jCarrier = JsonObjectSet(JsonObject(), "cx_policy",
            JsonObjectSet(JsonObject(), "bind", JsonString("policy")));
        nTok = NuiCreate(oPC, jCarrier, "cx_policy");
    }
    NuiSetBind(oPC, nTok, "policy", jChanges);
}

// Call once after the player enters to set a shared card theme and optional fallback card.
void CxInitItemCards(object oPC)
{
    if (!CxSupportsItemCards(oPC))
        return;

    json jStyle = JsonObject();
    jStyle = JsonObjectSet(jStyle, "bg", JsonString("#14171df2"));
    jStyle = JsonObjectSet(jStyle, "border", JsonString("#a58a52"));
    jStyle = JsonObjectSet(jStyle, "pad", JsonInt(12));
    jStyle = JsonObjectSet(jStyle, "color", JsonString("#e8dcc0"));
    jStyle = JsonObjectSet(jStyle, "dimcolor", JsonString("#9a9078"));
    jStyle = JsonObjectSet(jStyle, "tabcolor", JsonString("#a58a52"));
    jStyle = JsonObjectSet(jStyle, "tabtext", JsonString("#14171d"));

    // Optional fallback card for items that do not have a detailed card yet.
    json jFallbackBlocks = JsonArray();
    jFallbackBlocks = JsonArrayInsert(jFallbackBlocks,
        JsonObjectSet(JsonObjectSet(JsonObject(), "type", JsonString("text")),
            "text", JsonString("{item.name}")));
    json jFallback = JsonObjectSet(JsonObject(), "blocks", jFallbackBlocks);

    json jPolicy = JsonObject();
    jPolicy = JsonObjectSet(jPolicy, "cardstyle", jStyle);
    jPolicy = JsonObjectSet(jPolicy, "card.@item:*", jFallback);
    CxPushPolicy(oPC, jPolicy);
}

// Call when the player acquires an item (or when inventory / a container opens).
void CxSendItemCard(object oPC, object oItem)
{
    if (!CxSupportsItemCards(oPC))
        return;

    json jBlocks = JsonArray();

    json jTitle = JsonObject();
    jTitle = JsonObjectSet(jTitle, "type", JsonString("text"));
    jTitle = JsonObjectSet(jTitle, "size", JsonFloat(1.3));
    jTitle = JsonObjectSet(jTitle, "color", JsonString("#f2e6c8"));
    jTitle = JsonObjectSet(jTitle, "text", JsonString(GetName(oItem)));
    jBlocks = JsonArrayInsert(jBlocks, jTitle);

    jBlocks = JsonArrayInsert(jBlocks,
        JsonObjectSet(JsonObject(), "type", JsonString("divider")));

    json jStat = JsonObject();
    jStat = JsonObjectSet(jStat, "type", JsonString("status"));
    jStat = JsonObjectSet(jStat, "icon", JsonString("is_light"));
    jStat = JsonObjectSet(jStat, "text", JsonString("<c=#8fd0c0>+2 Enhancement Bonus</c>"));
    jBlocks = JsonArrayInsert(jBlocks, jStat);

    json jFooter = JsonObject();
    jFooter = JsonObjectSet(jFooter, "type", JsonString("footer"));
    jFooter = JsonObjectSet(jFooter, "left", JsonString("Weight " + FloatToString(IntToFloat(GetWeight(oItem)) / 10.0, 0, 1)));
    jFooter = JsonObjectSet(jFooter, "right", JsonString("<c=#e9c46a>" + IntToString(GetGoldPieceValue(oItem)) + " gp</c>"));
    jBlocks = JsonArrayInsert(jBlocks, jFooter);

    json jCard = JsonObject();
    jCard = JsonObjectSet(jCard, "width", JsonInt(300));
    jCard = JsonObjectSet(jCard, "tab", JsonString("Rare"));
    jCard = JsonObjectSet(jCard, "blocks", jBlocks);

    // Pass the raw JSON card object directly (or a JsonArray of up to 4 side-by-side cards).
    json jPolicy = JsonObjectSet(JsonObject(), CxItemCardKey(oItem), jCard);
    CxPushPolicy(oPC, jPolicy);
}

// Call in OnUnAcquireItem so dropped, sold, or destroyed items free their card key slot.
void CxClearItemCard(object oPC, object oItem)
{
    if (!CxSupportsItemCards(oPC))
        return;

    // JsonNull() releases the key. Use JsonArray() instead to opt an item out of card.@item:*.
    json jPolicy = JsonObjectSet(JsonObject(), CxItemCardKey(oItem), JsonNull());
    CxPushPolicy(oPC, jPolicy);
}
```

If you prefer not to keep a bound carrier open, you can also send one-shot `NuiCreate` + `NuiDestroy` calls using `CxApplyPolicy` from [Server Settings (NWScript)](server-settings-nwscript.md) — card keys live on the session and survive `NuiDestroy`.

!!! tip "Mind the 256-key budget"
    Each client holds at most **256 active card keys** at once (and 12,000 bytes per line, up to 4 side-by-side cards per key). Release item keys in `OnUnAcquireItem` (and when closing a store or container) so players never run out of slots on long sessions.

## C# / Anvil (`PolicySet`) example

On an **Anvil** server, send `cardstyle=...` and `card.@item:<hex>=...` lines over native `PolicySet` (`0x36` / `0x47`) using `CxPolicyService` from [Server Settings (C# / Anvil)](server-settings-anvil.md) (or the minimal `CxPolicy.Send` helper in [Using CX From Your Server](using-from-your-server.md)):

```csharp
using System.Text.Json;
using Anvil.API;

public sealed class ItemCardService
{
    private readonly CxPolicyService _policy;

    public ItemCardService(CxPolicyService policy) => _policy = policy;

    private static string ItemKey(NwItem item)
        => $"card.@item:{item.ObjectId:x}";

    public void SendTheme(NwPlayer player)
    {
        if (!_policy.HasCapability(player, "cx_cap_card", 10))
            return;

        string styleJson = JsonSerializer.Serialize(new
        {
            bg = "#14171df2",
            border = "#a58a52",
            pad = 12,
            color = "#e8dcc0",
            dimcolor = "#9a9078",
            tabcolor = "#a58a52",
            tabtext = "#14171d",
        });

        _policy.Apply(player, ("cardstyle", styleJson));
    }

    public void SendItemCard(NwPlayer player, NwItem item)
    {
        if (!_policy.HasCapability(player, "cx_cap_card", 10))
            return;

        string cardJson = JsonSerializer.Serialize(new
        {
            width = 300,
            tab = "Rare",
            blocks = new object[]
            {
                new { type = "text", size = 1.3, color = "#f2e6c8", text = item.Name },
                new { type = "divider" },
                new { type = "status", icon = "is_light", text = "<c=#8fd0c0>+2 Enhancement Bonus</c>" },
                new { type = "footer", left = $"Weight {item.Weight:0.#}", right = $"<c=#e9c46a>{item.GoldValue} gp</c>" },
            },
        });

        _policy.Apply(player, (ItemKey(item), cardJson));
    }

    // Opt a specific item out of card.@item:* (shows the stock tooltip instead).
    public void OptOutItem(NwPlayer player, NwItem item)
    {
        if (_policy.HasCapability(player, "cx_cap_card", 10))
            _policy.Apply(player, (ItemKey(item), "[]"));
    }

    // Release the key when the item leaves the player's inventory.
    public void ClearItemCard(NwPlayer player, NwItem item)
    {
        if (_policy.HasCapability(player, "cx_cap_card", 10))
            _policy.Release(player, ItemKey(item));
    }
}
```

Note that `PolicySet` lines must stay on one line in UTF-8 (`JsonSerializer.Serialize` produces single-line JSON by default). If your item text can include non-ASCII characters (for example accented letters), keep `ValidateLine` UTF-8 safe or rely on `JsonSerializer`'s default Unicode escaping.

## Plain tooltip styling for stock windows (`ui.stocktips`)

Rich Cards replace item tooltips with custom layouts you author. For ordinary, non-card tooltips on stock game windows — inventory, containers, stores, spellbook, character sheet, quickbar, and HUD buttons — CX also offers a separate setting: **`ui.stocktips`** (*Use CX tooltips for game windows*, off by default).

When `ui.stocktips` is enabled:

- Stock game tooltips are rendered using CX's typeface, inline `<cRGB>` color decoding, wrapped multi-line layout, active UI look and palette (`ui.look` / `ui.palette`), and tooltip fade timings (`ui.tipfadein` / `ui.tipfadeout`) instead of the game's built-in bubble.
- Rich Cards still take priority whenever a card matches the hovered item — CX hides the `ui.stocktips` tooltip automatically while the card is active.

Players can toggle `ui.stocktips` themselves in **Settings → Interface → Tooltips**, and servers can also hold it per session via `cx_policy` or `PolicySet` (`ui.stocktips=1`). See [Holdable Settings Reference](holdable-settings.md) for `ui.stocktips` and the related `ui.tip*` timing keys.

Next: see [Rich Tooltips](rich-tooltips.md) for every card block type, inline tag, and `cardstyle` option, or [Holdable Settings Reference](holdable-settings.md) for session-held UI settings.
