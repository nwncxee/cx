# Server Settings (C# / Anvil)

!!! info "Good to know first"
    This is an optional path for servers already using [Anvil](https://github.com/nwn-dotnet/Anvil) (C#). Read [Server Settings (NWScript)](server-settings-nwscript.md) first to understand how session holds work.

An Anvil C# plugin can send CX policy settings directly over CX's native `PolicySet` wire message (`0x36` / `0x47`), with no NUI carrier window at all. Whereas stock NWScript's `cx_policy` requires `cx_cap_policy >= 1`, `PolicySet` works on every CX client that advertises `cx_enabled == 1`.

Like `cx_policy`, holds sent via `PolicySet`:

- Last only for the current session (cleared on login or explicit release).
- Never overwrite the player's `cx.cfg`.
- Show greyed out in `/settings` and appear under `/policy`.

You can mix both paths safely — NWScript's `cx_policy` and C#'s `PolicySet` update the exact same client policy state (last write wins).

## Keeping vanilla clients untouched

Always verify `cx_enabled == 1` on the player's **currently controlled creature** before sending any `PolicySet` message:

```csharp
if (player.ControlledCreature is not { } pc
    || NWScript.GetPlayerDeviceProperty(pc.ObjectId, "cx_enabled") != 1)
    return;
```

- Stock NWN:EE clients return `-1`, so they never receive custom packets.
- Always query `ControlledCreature` rather than `LoginCreature` — NWN resolves the client connection from the active creature, so after character swaps or DM possession other creatures answer `-1`.
- `PolicySet` holds are server-authoritative and cannot be opted out of via `nui.enabled` or `nui.cxjson`.

## Drop-in Anvil service

Drop this self-contained service into your plugin. It validates ASCII keys and values, chunks large batches safely under CX's 512-line limit, and sends the native `0x36` / `0x47` message:

```csharp
using System;
using System.Collections.Generic;
using System.Text;
using Anvil.API;
using Anvil.Services;
using NWN.Core;
using NWN.Native.API;

namespace MyServer.Services;

[ServiceBinding(typeof(CxPolicyService))]
public sealed class CxPolicyService
{
    private const byte Major = 0x36;
    private const byte PolicySetMinor = 0x47;
    private const int HeaderBytes = 3;
    private const int MaxLinesPerMessage = 512;
    private const int TargetPayloadBytes = 4096;

    /// <summary>True while the player's controlled creature advertises CX.</summary>
    public bool IsRunning(NwPlayer player)
        => player.IsValid
        && player.ControlledCreature is { } pc
        && NWScript.GetPlayerDeviceProperty(pc.ObjectId, "cx_enabled") == 1;

    /// <summary>True when a capability such as cx_cap_card meets <paramref name="minimum"/>.</summary>
    public bool HasCapability(NwPlayer player, string property, int minimum = 1)
        => player.IsValid
        && player.ControlledCreature is { } pc
        && NWScript.GetPlayerDeviceProperty(pc.ObjectId, property) >= minimum;

    /// <summary>Applies key=value holds (empty value releases). Vanilla clients are skipped.</summary>
    public bool Apply(NwPlayer player, params (string Key, string Value)[] lines)
        => Apply(player, (IEnumerable<(string Key, string Value)>)lines);

    public bool Apply(NwPlayer player, IEnumerable<(string Key, string Value)> lines)
    {
        if (!IsRunning(player))
            return false;

        var payload = new StringBuilder();
        int count = 0;

        foreach (var (key, value) in lines)
        {
            ValidateLine(key, value);
            string line = key + "=" + value;

            if (count > 0 && (count >= MaxLinesPerMessage || payload.Length + 1 + line.Length > TargetPayloadBytes))
            {
                if (!SendFrame(player, payload.ToString()))
                    return false;
                payload.Clear();
                count = 0;
            }

            if (count > 0)
                payload.Append('\n');
            payload.Append(line);
            count++;
        }

        return count == 0 || SendFrame(player, payload.ToString());
    }

    public bool Release(NwPlayer player, params string[] keys)
    {
        var lines = new (string, string)[keys.Length];
        for (int i = 0; i < keys.Length; i++)
            lines[i] = (keys[i], "");
        return Apply(player, lines);
    }

    public bool ReleasePrefix(NwPlayer player, string prefix)
        => Apply(player, (prefix.TrimEnd('.') + ".*", ""));

    public bool ReleaseAll(NwPlayer player)
        => Apply(player, ("*", ""));

    private static void ValidateLine(string key, string value)
    {
        if (string.IsNullOrEmpty(key))
            throw new ArgumentException("Policy key cannot be empty.", nameof(key));
        foreach (char c in key)
            if (c is < ' ' or > '~' or '=')
                throw new ArgumentException($"Policy key '{key}' contains invalid character '{c}'.", nameof(key));
        foreach (char c in value)
            if (c is < ' ' or > '~')
                throw new ArgumentException($"Policy value for '{key}' contains control or non-ASCII characters.", nameof(value));
    }

    private static unsafe bool SendFrame(NwPlayer player, string utf8Lines)
    {
        byte[] text = Encoding.UTF8.GetBytes(utf8Lines);
        byte[] frame = new byte[HeaderBytes + text.Length];
        text.CopyTo(frame, HeaderBytes);

        var message = NWNXLib.AppManager().m_pServerExoApp?.m_pcExoAppInternal?.m_pMessage;
        if (message == null)
            return false;

        fixed (byte* ptr = frame)
            message.SendServerToPlayerMessage(player.PlayerId, Major, PolicySetMinor, ptr, (uint)frame.Length);
        return true;
    }
}
```

## Examples

### Set volumetric fog when entering an area

`PolicySet` applies lines strictly in order, so put `("vfog.*", "")` first to clear any leftover fog dials from the previous area:

```csharp
using Anvil.API;
using Anvil.API.Events;
using Anvil.Services;

namespace MyServer.Services;

[ServiceBinding(typeof(AreaAtmosphereService))]
public sealed class AreaAtmosphereService
{
    private readonly CxPolicyService _policy;

    public AreaAtmosphereService(CxPolicyService policy)
    {
        _policy = policy;
        foreach (NwArea area in NwModule.Instance.Areas)
            area.OnEnter += OnAreaEnter;
    }

    private void OnAreaEnter(AreaEvents.OnEnter args)
    {
        if (args.EnteringObject is not NwCreature { IsPlayerControlled: true, ControllingPlayer: { } player })
            return;

        if (args.Area.Tag == "misty_woods")
        {
            _policy.Apply(player,
                ("vfog.*", ""),
                ("vfog.enabled", "1"),
                ("vfog.haze", "0.30"),
                ("vfog.sun", "0.70"),
                ("vfog.lights", "0.45"),
                ("vfog.top", "40.0"),
                ("vfog.wind", "2.0"));
        }
        else
        {
            _policy.ReleasePrefix(player, "vfog");
        }
    }
}
```

!!! tip "Use invariant decimal formatting"
    Always format floats with `CultureInfo.InvariantCulture` (e.g. `FormattableString.Invariant($"{haze:0.###}")`) so servers running under locales that use `,` as a decimal separator never emit invalid numbers.

### Disable balance-sensitive features on login

Because CX clears all holds on login and advertises `cx_enabled = 1` over the device-property channel as the player finishes entering, `cx_enabled` may not be populated at the exact instant `OnClientEnter` fires. Wait briefly until `IsRunning(player)` becomes true (or apply your server rules on first area entry):

```csharp
using System;
using System.Threading.Tasks;
using Anvil.API;
using Anvil.API.Events;
using Anvil.Services;

namespace MyServer.Services;

[ServiceBinding(typeof(ServerRulesPolicyService))]
public sealed class ServerRulesPolicyService
{
    private readonly CxPolicyService _policy;

    public ServerRulesPolicyService(CxPolicyService policy)
    {
        _policy = policy;
        NwModule.Instance.OnClientEnter += OnClientEnter;
    }

    private void OnClientEnter(ModuleEvents.OnClientEnter args)
    {
        _ = ApplyOnReadyAsync(args.Player);
    }

    private async Task ApplyOnReadyAsync(NwPlayer player)
    {
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(10);
        while (DateTime.UtcNow < deadline && player.IsValid)
        {
            if (_policy.IsRunning(player))
            {
                _policy.Apply(player,
                    ("hotkeys.enabled", "0"),
                    ("photo.enabled", "0"),
                    ("interact.enabled", "0"),
                    ("tabtarget.enabled", "0"),
                    ("silhouette.enabled", "0"),
                    ("alloy.ghost", "1.0"));
                return;
            }
            await NwTask.Delay(TimeSpan.FromMilliseconds(250));
        }
    }
}
```

If your server allows **character swaps**, track applied state per `NwPlayer` (clearing on `OnClientLeave`) and re-apply once the newly controlled creature is ready.

### Releasing holds & live updates

```csharp
_policy.Release(player, "vfog.wind", "vfog.noise"); // release specific keys
_policy.ReleasePrefix(player, "vfog");              // sends vfog.*=
_policy.ReleaseAll(player);                         // sends *=

// Push continuous updates directly (no carrier window needed):
_policy.Apply(player,
    ("vfog.haze", FormattableString.Invariant($"{haze:0.###}")),
    ("vfog.sun", FormattableString.Invariant($"{sun:0.###}")));
```

## Debugging & client events

- **`PolicySet` is fire-and-forget:** Errors are not sent back over `0x36` / `0x47`. On a test client with `general.commands=1`, type `/policy` to inspect held knobs beside your own values and see any rejected lines under `refused:`. `/knobs` marks held knobs `[server; yours ...]`.
- **Component events (`UiEvent`):** Interactive actions routed with `<action>.route=server` arrive back on major `0x36`, minor `0x48` (`action;arg;arg...`). Remember to strip the client bit (`& ~0x80000000u`) from object IDs before resolving them server-side.

See [Holdable Settings Reference](holdable-settings.md) for every holdable group, player-only exclusion, and the `vfog.*` and `air.*` key tables.
