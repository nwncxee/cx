# Server Settings (NWScript)

!!! info "Good to know first"
    Working knowledge of NWScript, JSON, `NuiCreate`, and player objects. For visual NUI elements inside a window (tooltips, paperdolls), use [Using CX From Your Server](using-from-your-server.md) instead.

Plain NWScript can apply session-wide CX settings — such as per-area volumetric fog, air & ground mist, or balance rules — **without a server extension** (Anvil or NWNX) and **without displaying any window**. Send a JSON object containing `"cx_policy"` to `NuiCreate`; CX recognizes it as a policy update and keeps it completely invisible.

Settings held this way:

- Last only for the current play session (and end when released or on logout).
- Never overwrite the player's `cx.cfg` — their personal choices return automatically once released.
- Appear greyed out in `/settings` and listed under `/policy`.

## Always check `cx_cap_policy` first

!!! danger "Mandatory guard for vanilla clients"
    Never send `"cx_policy"` without checking `cx_cap_policy >= 1` immediately beforehand. Because the payload has no NUI `"root"` layout, a vanilla client would try to open it as a window and show an `"Error"` popup.

```c
if (GetPlayerDeviceProperty(oPC, "cx_cap_policy") < 1)
    return;
```

- Vanilla NWN:EE clients (and older CX versions) return `-1` or `0` and receive nothing over the wire.
- Always pass the creature the player **currently controls** (any other object returns `-1`).
- Unlike optional `"cx"` window visuals, `cx_policy` holds are server-authoritative and cannot be switched off by the player.

## Ready-to-use helper

This function uses only stock `nwscript.nss` calls (no `#include` required):

```c
// Apply one or more CX policy settings to oPC if their client supports cx_policy.
// Vanilla clients and older CX builds are safely skipped.
void CxApplyPolicy(object oPC, json jSettings)
{
    if (GetPlayerDeviceProperty(oPC, "cx_cap_policy") < 1)
        return;

    json jMsg = JsonObjectSet(JsonObject(), "cx_policy", jSettings);
    int nTok = NuiCreate(oPC, jMsg, "cx_policy");
    NuiDestroy(oPC, nTok);
}
```

Destroying the carrier token immediately keeps the server's window list tidy. Unlike window-scoped `"cx"` JSON (which clears when its window closes), `"cx_policy"` holds persist for the session until you explicitly release them.

## Common recipes

### Set volumetric fog on area entry

Put this in an area's `OnEnter` script. Resetting `vfog.*` with `JsonNull()` (or `""`) in the same object clears any leftover fog dials from the previous area — CX always applies wildcard releases (`*` and `<prefix>.*`) before individual keys, regardless of JSON key order:

```c
void main()
{
    object oPC = GetEnteringObject();
    if (!GetIsPC(oPC))
        return;

    json jFog = JsonObject();
    jFog = JsonObjectSet(jFog, "vfog.*", JsonNull());
    jFog = JsonObjectSet(jFog, "vfog.enabled", JsonInt(1));
    jFog = JsonObjectSet(jFog, "vfog.haze", JsonFloat(0.30));
    jFog = JsonObjectSet(jFog, "vfog.sun", JsonFloat(0.70));
    jFog = JsonObjectSet(jFog, "vfog.lights", JsonFloat(0.45));
    jFog = JsonObjectSet(jFog, "vfog.top", JsonFloat(40.0));
    jFog = JsonObjectSet(jFog, "vfog.wind", JsonFloat(2.0));

    CxApplyPolicy(oPC, jFog);
}
```

### Release settings back to the player

When a player enters an unstyled area (or on area exit), release a group with `JsonNull()` or `""`:

```c
json jRelease = JsonObjectSet(JsonObject(), "vfog.*", JsonNull());
CxApplyPolicy(oPC, jRelease);
```

Use `"*"` instead of `"vfog.*"` to release every hold your server has set for that player.

### Disable balance-sensitive features on login

Servers can lock off features that conflict with gameplay or roleplay rules (for example hotkeys, photo mode, interact keys, tab-targeting, out-of-sight silhouettes, or see-through invisibility):

```c
void OnClientEnter()
{
    object oPC = GetEnteringObject();
    if (!GetIsPC(oPC))
        return;

    json jRules = JsonObject();
    jRules = JsonObjectSet(jRules, "hotkeys.enabled", JsonInt(0));
    jRules = JsonObjectSet(jRules, "photo.enabled", JsonInt(0));
    jRules = JsonObjectSet(jRules, "interact.enabled", JsonInt(0));
    jRules = JsonObjectSet(jRules, "tabtarget.enabled", JsonInt(0));
    jRules = JsonObjectSet(jRules, "silhouette.enabled", JsonInt(0));
    jRules = JsonObjectSet(jRules, "alloy.ghost", JsonFloat(1.0));

    CxApplyPolicy(oPC, jRules);
}
```

### Frequent updates with a bound carrier (optional)

If you update fog or weather smoothly over time and want to avoid creating and destroying a carrier every tick, keep one hidden carrier open and push updates through `NuiSetBind`:

```c
void CxPushLivePolicy(object oPC, json jChanges)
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
```

A bound carrier also delivers `"refused"` NUI events if your module handles `OnNuiEvent` (`NuiGetEventType() == "refused"`, `NuiGetEventElement() == "cx"`, payload `[kind, key, value, reason]`) whenever a key isn't holdable or a value is out of range.

*(You can also pass a newline-separated `PolicySet` string — such as `"vfog.*=\nvfog.enabled=1\nvfog.haze=0.3\n"` — instead of a JSON object.)*

Keys that take a JSON value of their own (`card.*`, `cardstyle`, `nameplatestyle` and the [Sky Engine](sky-engine.md)'s `sky.*`) accept a JSON object as it is, with no need to turn it into a string first.

## What settings can be held?

See [Holdable Settings Reference](holdable-settings.md) for the complete list of holdable groups, player-only exclusions, and the `vfog.*` and `air.*` key tables.

Running a C# server with Anvil? See [Server Settings (C# / Anvil)](server-settings-anvil.md) for the native message path.
