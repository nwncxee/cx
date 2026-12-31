using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>How often an object's POSE is advanced, by its distance from the world eye. Beyond <c>alloy.animdist</c> a step
/// runs every second, fourth, or eighth pass with the time between handed over in one piece, which is one slow frame to
/// everything downstream; placement still composes every frame, so a creature walks where it walked.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Passes between pose steps in the three reduced bands.</summary>
    private const int MidStride = 2, FarStride = 4, VeryFarStride = 8;
    /// <summary>The far band begins at this multiple of the detail distance. It is also where the dangly solve
    /// goes rigid: that solve costs what it SIMULATES, so a stride cannot make it cheaper -- only not solving
    /// can -- and the trade is only worth taking where a whole swing is a pixel of motion.</summary>
    private const float FarBand = 2f;
    /// <summary>The very-far band (1/8 stride) begins at this multiple of the detail distance.</summary>
    private const float VeryFarBand = 3f;
    /// <summary>Wall collision for hanging cloth is kept within this fraction of the detail distance: a cloak
    /// that does not swing through the wall behind it is a near-camera read.</summary>
    private const float WallBand = 0.5f;
    /// <summary>Band-edge hysteresis, as a fraction of the edge distance, so an object pacing an edge does not
    /// take its dangly parts down to rest and back every pass.</summary>
    private const float BandHyst = 0.15f;
    /// <summary>Active in-view creature count below which <c>alloy.animdist</c> stays at full range.</summary>
    internal const int CrowdSoftStart = 16;
    /// <summary>Active in-view creature count at which crowd scaling reaches <see cref="CrowdMinScale"/>.</summary>
    internal const int CrowdFullAt = 48;
    /// <summary>Minimum multiplier applied to <c>alloy.animdist</c> under heavy crowd pressure (PC always stays 1/1).</summary>
    internal const float CrowdMinScale = 0.45f;
    /// <summary>Closest-N non-PC creature rank caps for 1/1, 1/2, and 1/4 animation rates (remainder runs at 1/8).</summary>
    internal const int RankBand1Max = 12, RankBand2Max = 28, RankBand4Max = 48;
    /// <summary>The band layer's whole state, which is Rust's: the eye this pass bands against, the band and next-due pass of
    /// each object, the animation time each is holding, and the period counters.</summary>
    private sealed class RateState
    {
        internal readonly struct Bands { public ref byte this[int i] => ref _stepRows[i].Band; }
        internal readonly struct Dues { public ref int this[int i] => ref _stepRows[i].Due; }
        internal readonly struct Overdues { public ref int this[int i] => ref _stepRows[i].Overdue; }
        internal readonly struct Owed { public ref float this[int i] => ref _stepRows[i].Held; }
        internal readonly Bands Band = default;
        internal readonly Dues Due = default;
        internal readonly Overdues OverduePass = default;
        internal readonly Owed Held = default;
        internal static ref StepRate It => ref *_steps.Rate;
    }

    private static readonly RateState _rate = new();

    /// <summary>Player creature's root object index latched for the current world animate pass (0 when unknown).</summary>
    internal static int RatePlayerRoot => RateState.It.Player;

    /// <summary>Adaptive distance multiplier for <c>alloy.animdist</c> based on active in-view creature count. Pure.</summary>
    internal static float ChooseCrowdScale(int activeCreatures)
        => RustHost.P18DbAnimRateCrowdScale(activeCreatures);

    private static int ResolvePlayerRoot(int sceneIndex)
    {
        uint sceneVal = SceneDb.Scenes.IdAt(sceneIndex).Value;
        int high = SceneDb.Cameras.High;
        for (int ci = 1; ci < high; ci++)
        {
            if (!SceneDb.Cameras.LiveAt(ci) || !(SceneDb.CamViewAngle[ci] > 0f)) continue;
            DbId follow = SceneDb.CamFollow[ci];
            if (!SceneDb.Objects.Valid(follow)) continue;
            if (SceneDb.ObjScene[follow.Index].Value == sceneVal) return follow.Index;
        }
        return 0;
    }

    /// <summary>Sorts one world pass's non-PC creature squared distances in-place and latches the 1/1, 1/2,
    /// and 1/4 rank cutoffs (<see cref="RankBand1Max"/>, <see cref="RankBand2Max"/>, <see cref="RankBand4Max"/>).
    /// Cutoffs stay <see cref="float.PositiveInfinity"/> for any band the crowd count does not exceed. Pure.</summary>
    internal static void ComputeRankCutoffs(
        Span<float> distSq, out float rank1MaxSq, out float rank2MaxSq, out float rank4MaxSq)
    {
        RustP18RateRankCutoffs c = RustHost.P18DbAnimRateComputeRankCutoffs(distSq);
        rank1MaxSq = c.Rank1MaxSq;
        rank2MaxSq = c.Rank2MaxSq;
        rank4MaxSq = c.Rank4MaxSq;
    }

    /// <summary>How far object <paramref name="i"/>'s geometry is from the eye: its cull sphere's distance less
    /// its radius, because a 40 m tile gob whose origin is far off still has geometry at the camera. A record
    /// with no sphere yet has not composed once, so it reads as near and steps.</summary>
    private static float RateDistance(int i)
    {
        Vector4 s = SceneDb.ObjSphere[i];
        if (!(s.W > 0f)) return 0f;
        return (new Vector3(s.X, s.Y, s.Z) - RateState.It.Eye).Length() - s.W;
    }

    /// <summary>The band for <paramref name="dist"/>, from the current one, with hysteresis both ways and at
    /// most one band per call -- <see cref="ChooseLod"/>'s shape, for the same reason: popping on a boundary is
    /// the bug. Rising needs <c>dist &gt; E (1+h)</c>, falling needs <c>dist (1+h) &lt; E</c>. Pure.</summary>
    internal static int ChooseRateBand(float dist, float near, float far, int cur)
        => RustHost.P18DbAnimRateChooseBand3(dist, near, far, cur);

    /// <summary>Four-band rate ladder (1/1, 1/2, 1/4, 1/8) with single-step transitions and 15% hysteresis. Pure.</summary>
    internal static int ChooseRateBand4(float dist, float near, float far, float veryFar, int cur)
        => RustHost.P18DbAnimRateChooseBand4(dist, near, far, veryFar, cur);

    /// <summary>Four-band rank ladder over squared distances with single-step transitions and squared
    /// <see cref="BandHyst"/> hysteresis. Handles infinite and tied rank cutoffs cleanly. Pure.</summary>
    internal static int ChooseRankBand(
        float distSq, float rank1MaxSq, float rank2MaxSq, float rank4MaxSq, int cur)
        => RustHost.P18DbAnimRateChooseRankBand(distSq, rank1MaxSq, rank2MaxSq, rank4MaxSq, cur);

    /// <summary>Combines distance and closest-N creature rank rate ladders: takes the stricter band for
    /// non-PC creatures, keeps non-creatures on the distance ladder, and stands down to band 0 for the PC
    /// or when <c>alloy.animdist</c> is off. Pure.</summary>
    internal static int ChooseEffectiveRateBand(
        float dist, float near, float far, float veryFar,
        float rankDistSq, float rank1MaxSq, float rank2MaxSq, float rank4MaxSq,
        bool isCreature, bool isPlayer, int cur)
        => RustHost.P18DbAnimRateChooseEffectiveBand(
            dist, near, far, veryFar, rankDistSq, rank1MaxSq, rank2MaxSq, rank4MaxSq,
            isCreature, isPlayer, cur);

    /// <summary>Does object <paramref name="i"/> sit in the far band, where its dangly parts hang rigid at rest
    /// instead of being solved? Read by the part walk, after the step set the band.</summary>
    private static bool RateRestsDangly(int i) => RustHost.P18DbAnimRateRestsDangly(RateState.It.On, _rate.Band[i]);

    /// <summary>Is <paramref name="part"/> near enough for its wall collision to be gathered and pushed
    /// against? Counted when it is not, because the push is a measurable share of the dangly solve.</summary>
    private static bool RateWallsNear(int part)
    {
        ref StepRate r = ref RateState.It;
        if (!r.On) return true;
        DbId o = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(o)) return true;
        DbId root = SceneDb.ObjRunRoot[o.Index];
        int rootIdx = SceneDb.Objects.Valid(root) ? root.Index : o.Index;
        if (r.Player != 0 && rootIdx == r.Player) return true;
        if (RateDistance(rootIdx) <= Renderer.AnimDist.V * r.CrowdScale * WallBand) return true;
        r.Walls++;
        return false;
    }

    /// <summary>The band layer's period numbers. Objects are counted per visit, so they divide by frames; the
    /// skipped step and the rigid part counts are the saving itself.</summary>
    private static string RatePeriod(int frames)
    {
        ref StepRate r = ref RateState.It;
        if (!(Renderer.AnimDist.V > 0f)) return "rate off (alloy.animdist 0)";
        int f = frames > 0 ? frames : 1;
        string s = $"rate: {r.Mid / f} object(s)/frame posed at 1/{MidStride}, {r.Far / f} at 1/{FarStride}"
                 + (r.VeryFar != 0 ? $", {r.VeryFar / f} at 1/{VeryFarStride}" : "")
                 + (r.CrowdScale < 0.99f || float.IsFinite(r.Rank1)
                    ? $" (crowd {r.LastSeen} -> {r.CrowdScale:F2}x dist"
                      + (float.IsFinite(r.Rank1) ? $", rank1 {MathF.Sqrt(r.Rank1):F1}m" : "")
                      + ")"
                    : "")
                 + $", {r.Deferred} pose step(s) skipped, {r.Rigid / f} dangly part(s)/frame held at rest, "
                 + $"{r.Walls / f} wall push(es)/frame skipped";
        if (r.NoCamera != 0) s += $", {r.NoCamera} pass(es) with NO WORLD VIEW measured (every object at full rate)";
        r.Mid = r.Far = r.VeryFar = r.Deferred = r.Rigid = r.Walls = r.NoCamera = 0;
        return s;
    }
}
