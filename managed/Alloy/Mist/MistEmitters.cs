using System;
using System.Collections.Generic;
using System.Numerics;

namespace CX.Alloy;

/// <summary>Which emitters Alloy draws as ground mist: every emitter of a stock fog model, picked by model resref, and
/// in any other model a node whose name starts with <c>cxmist</c>, any case.</summary>
internal static class MistEmitters
{
    /// <summary>The stock models whose emitters are fog banks on the ground.</summary>
    private static readonly HashSet<string> Stock = new(StringComparer.OrdinalIgnoreCase)
    {
        "tnp_gmist", "dag_fog_lrg", "dag_fog_lrg_hvy", "dag_fog_med",
        "silm_fog_50_lo", "silm_fog_50_mi", "silm_fog_50_hi", "silm_fog_50_vl", "silm_fog_50_sp",
        "silm_ifog_50_lo", "silm_ifog_50_mi", "silm_ifog_50_hi", "silm_ifog_50_vl", "silm_ifog_50_sp",
    };

    /// <summary>The node name prefix a hak marks a mist emitter with.</summary>
    private const string Mark = "cxmist";

    /// <summary>True when <paramref name="node"/> of <paramref name="model"/> is a ground-mist emitter by name.
    /// Static per (model, node) and safe to cache on <c>EmitterDef</c> regardless of per-frame capacity or placement.</summary>
    internal static bool Matches(string model, string node)
        => Stock.Contains(model) || node.StartsWith(Mark, StringComparison.OrdinalIgnoreCase);

    /// <summary>One frame of the emitter <paramref name="node"/> of <paramref name="model"/> at <paramref name="at"/>:
    /// true when the fog takes it as mist, which it then feeds, and its sprites do not draw; false lets vanilla
    /// sprites draw when the mist field is full or has no floor under the emitter.</summary>
    internal static bool Take(string model, string node, Vector3 at, float reach)
        => AirScene.On() && Matches(model, node) && GroundMist.TrySource(at, reach);

    /// <summary>Feed an emitter already known to satisfy <see cref="Matches"/> into <see cref="GroundMist"/>.</summary>
    internal static bool TakeMatched(Vector3 at, float reach)
        => AirScene.On() && GroundMist.TrySource(at, reach);
}
