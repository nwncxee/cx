using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>What the light rig has to be told of a light (<see cref="LightRig.Fact"/>): whether it holds still, who holds it, and its flame's
/// pulse, which hang on models, on the runs of animations and on who is attached to whom.</summary>
internal static partial class DbInputs
{
    private sealed class FactState
    {
        /// <summary>Lights that would hold still, but whose object is still blending an animation in.</summary>
        public int Unsettled;
    }
    private static readonly FactState _facts = new();

    /// <summary>Of the lights the rig looks at each frame; how many of them are yet to settle.</summary>
    internal static int FactsOfRefs()
    {
        _facts.Unsettled = 0;
        int n = LightRig.Now.Refs;
        ReadOnlySpan<LightRig.Ref> refs = LightRig.LookedAt.Slice(0, n);
        Span<LightRig.Fact> to = LightRig.Facts.AsSpan(0, n);
        for (int k = 0; k < refs.Length; k++) to[k] = refs[k].Tile != 0 ? FactOfLit(refs[k].Index) : FactOfFiled(refs[k].Index);
        return _facts.Unsettled;
    }

    /// <summary>Of every light, those of <see cref="SceneDb.Lights"/> by row and behind them those that are filed; how many are yet to settle.</summary>
    internal static int FactsOfAll()
    {
        _facts.Unsettled = 0;
        int high = SceneDb.Lights.High;
        Span<LightRig.Fact> to = LightRig.Facts.AsSpan();
        for (int lit = 1; lit < high; lit++) to[lit] = FactOfLit(lit);
        to = to[high..];
        int n = Math.Min(LightCount, to.Length);
        for (int k = 0; k < n; k++) to[k] = FactOfFiled(k);
        return _facts.Unsettled;
    }

    private static LightRig.Fact FactOfLit(int lit)
    {
        if (!SceneDb.Lights.LiveAt(lit)) return default;
        int part = SceneDb.LitPart[lit];
        if (part >= 0 && !SceneDb.Parts.LiveAt(part)) part = -1;
        bool casts = SceneDb.LitShadow[lit] && !SceneDb.LitAmbientOnly[lit] && SceneDb.LitTile[lit].IsNull;
        return Fact(TileLitStatic(lit), casts && Carried(SceneDb.LitObj[lit], part), part);
    }

    private static LightRig.Fact FactOfFiled(int k)
    {
        int p = LightPart(k);
        if (p < 0 || !SceneDb.Parts.LiveAt(p) || NodeOf(p) is not { } nd) return default;
        int lit = LitOf(p);
        if (lit >= 0)
        {   // the light table has it, and all that is asked of it here is whether it is yet to settle
            TileLitStatic(lit);
            return new() { Flags = LightRig.Is.Known };
        }
        LightDef def = nd.Light ?? DefaultLight;
        return Fact(ObjLitStatic(p), def is { Shadow: true, AmbientOnly: false } && Carried(SceneDb.PartObj[p], p), p);
    }

    private static LightRig.Fact Fact(bool still, bool carried, int part)
    {
        var f = new LightRig.Fact { Flags = LightRig.Is.Known | (still ? LightRig.Is.Static : 0) | (carried ? LightRig.Is.Carried : 0) };
        if (!(Lighting.Flicker.V <= 0f) && part >= 0 && (SceneDb.PartLitAnim[part] & (DbAnim.LitRadius | DbAnim.LitMul)) != 0
            && SceneDb.PartModel[part] is { } m)
            (f.Reach, f.Strength) = PulseOf(part, SceneDb.PartObj[part].Value, m, SceneDb.PartNode[part]);
        return f;
    }

    private static LightRig.Rest RestOf(NodeDef nd)
    {
        LightDef def = nd.Light ?? DefaultLight;
        return new()
        {
            Colour = Rest3(nd, CtlColor, Vector3.One), Radius = Rest1(nd, CtlRadius, 1f), Multiplier = Rest1(nd, CtlMultiplier, 1f),
            Ambient = def.AmbientOnly, Shadow = def.Shadow,
        };
    }
}
