using System;
using System.Collections.Generic;

namespace CX.Framework;

/// <summary>Area settings (<c>wiki/docs/server/holdable-settings.md</c>): an area's local variables named <c>cx.&lt;knob key&gt;</c>, kept in
/// its <c>.git</c>'s <c>VarTable</c>, hold those knobs while the player is in it, through <see cref="ServerPolicy"/>.</summary>
public static partial class AreaSettings
{
    /// <summary>The variable-name prefix that marks an area setting; matched case-insensitively.</summary>
    public const string Prefix = "cx.";

    /// <summary>Every <see cref="Prefix"/> variable of a GIT in file order: the knob key (lower-case, prefix dropped) and
    /// its value as knob text. Variables of other names, and ones with no scalar value, are skipped.</summary>
    public static List<(string Key, string Value)> Read(Gff git) => RustHost.AreaSettingsReadGit(git.RawBytes);

    /// <summary>The holds <paramref name="named"/> makes: each key at its value, and every other knob of a holdable group
    /// it names at its default -- the master on -- so no dial of that feature is left to the player.</summary>
    public static List<(string Key, string Value)> Holds(List<(string Key, string Value)> named, Func<string, Knob?> find)
    {
        var groups = new List<KnobGroup>();
        foreach (var (key, _) in named)
            if (find(key) is { } k && ServerPolicy.Holdable(k) && !groups.Contains(k.Group)) groups.Add(k.Group);
        var dials = new List<(string Key, string DefaultVal, bool Persisted, bool OnLadder, bool IsMaster)>();
        foreach (KnobGroup g in groups)
            foreach (Knob k in g.Knobs)
                if (ServerPolicy.Holdable(k))
                    dials.Add((k.Key, k.FormatDefault(), k.Persisted, k.OnLadder, k == g.Master));
        return RustHost.AreaSettingsExpandHolds(named, dials);
    }
}
