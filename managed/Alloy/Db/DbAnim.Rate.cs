using System;
using System.Numerics;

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
    /// <summary>The longest animation time one reduced step may carry. A reduced step is one slow frame to the
    /// queue wrap, the event window and the dangly clamp, so past this the stride gives way rather than hand
    /// them a frame longer than the engine itself would.</summary>
    private const float MaxHeld = 0.1f;
    /// <summary>Hard ceiling on held animation time past which an overdue reduced-rate object always flushes
    /// regardless of <see cref="MaxOverdueFlushesPerPass"/> so distant creatures never starve at very low fps.</summary>
    private const float MaxHeldHard = 0.25f;
    /// <summary>Maximum off-phase reduced-rate root objects flushed early for exceeding <see cref="MaxHeld"/> in a
    /// single world pass, preventing a single hitch frame from waking every throttled creature simultaneously.</summary>
    private const int MaxOverdueFlushesPerPass = 6;
    /// <summary>Active in-view creature count below which <c>alloy.animdist</c> stays at full range.</summary>
    internal const int CrowdSoftStart = 16;
    /// <summary>Active in-view creature count at which crowd scaling reaches <see cref="CrowdMinScale"/>.</summary>
    internal const int CrowdFullAt = 48;
    /// <summary>Minimum multiplier applied to <c>alloy.animdist</c> under heavy crowd pressure (PC always stays 1/1).</summary>
    internal const float CrowdMinScale = 0.45f;
    /// <summary>Closest-N non-PC creature rank caps for 1/1, 1/2, and 1/4 animation rates (remainder runs at 1/8).</summary>
    internal const int RankBand1Max = 12, RankBand2Max = 28, RankBand4Max = 48;
    /// <summary>Preallocated per-pass non-PC root creature distance buffer capacity (zero hot-path allocations).</summary>
    private const int RankCap = 256;
    /// <summary>Squared <see cref="BandHyst"/> multiplier so rank hysteresis operates directly on squared distances.</summary>
    private const float RankHystSq = (1f + BandHyst) * (1f + BandHyst);

    /// <summary>The band layer's whole state: the eye this pass bands against, the band and next-due pass of
    /// each object, the animation time each is holding, and the period counters.</summary>
    private sealed class RateState
    {
        internal readonly byte[] Band = new byte[SceneDb.MaxObjects];
        internal readonly int[] Due = new int[SceneDb.MaxObjects];
        internal readonly int[] OverduePass = new int[SceneDb.MaxObjects];
        internal readonly float[] Held = new float[SceneDb.MaxObjects];
        internal readonly float[] RootDistSq = new float[RankCap];
        internal Vector3 Eye, RankOrigin;
        internal bool On, WorldActive;
        /// <summary>World-scene animate passes, which is what a stride counts. NOT <see cref="_frame"/>: that
        /// counts every scene's animate, so with three panels open a stride of four would be one frame.</summary>
        internal int Pass, WorldPass, OverdueFlushes;
        /// <summary>Player creature's root object index (0 when unknown), exempt from rate throttling.</summary>
        internal int PlayerRoot;
        /// <summary>World scene handle last stepped; a change resets crowd rank carry-over across area edges.</summary>
        internal uint LastSceneId;
        /// <summary>In-view active root creatures counted across the world walk, and the latched count + scale.</summary>
        internal int SeenCreatures, LastCreatures, RootDistN;
        internal float CrowdScale = 1f;
        internal float Rank1MaxSq = float.PositiveInfinity;
        internal float Rank2MaxSq = float.PositiveInfinity;
        internal float Rank4MaxSq = float.PositiveInfinity;
        internal int Mid, Far, VeryFar, Deferred, Rigid, Walls, NoCamera;
    }

    private static RateState _rate = new();

    /// <summary>Monotonic world-scene animate pass counter (advances even when <c>alloy.animdist</c> is 0).</summary>
    internal static int RateWorldPass => _rate.WorldPass;
    /// <summary>Latched count of active in-view root creatures from the previous world animate pass.</summary>
    internal static int RateCrowdCreatures => _rate.LastCreatures;
    /// <summary>Player creature's root object index latched for the current world animate pass (0 when unknown).</summary>
    internal static int RatePlayerRoot => _rate.PlayerRoot;

    /// <summary>Adaptive distance multiplier for <c>alloy.animdist</c> based on active in-view creature count. Pure.</summary>
    internal static float ChooseCrowdScale(int activeCreatures)
    {
        if (activeCreatures <= CrowdSoftStart) return 1f;
        if (activeCreatures >= CrowdFullAt) return CrowdMinScale;
        float t = (activeCreatures - CrowdSoftStart) / (float)(CrowdFullAt - CrowdSoftStart);
        return 1f - t * (1f - CrowdMinScale);
    }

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
        int n = distSq.Length;
        if (n <= RankBand1Max)
        {
            rank1MaxSq = float.PositiveInfinity;
            rank2MaxSq = float.PositiveInfinity;
            rank4MaxSq = float.PositiveInfinity;
            return;
        }
        distSq.Sort();
        rank1MaxSq = distSq[RankBand1Max - 1];
        rank2MaxSq = n > RankBand2Max ? distSq[RankBand2Max - 1] : float.PositiveInfinity;
        rank4MaxSq = n > RankBand4Max ? distSq[RankBand4Max - 1] : float.PositiveInfinity;
    }

    /// <summary>Records one active in-view root creature for crowd scaling and the next pass's closest-N rank cutoffs.</summary>
    private static void RateRecordCreature(int i)
    {
        _rate.SeenCreatures++;
        if (!_rate.On || i == _rate.PlayerRoot) return;
        int n = _rate.RootDistN;
        if (n >= RankCap) return;
        float d2 = Vector3.DistanceSquared(SceneDb.ObjWorld[i].Translation, _rate.RankOrigin);
        if (!float.IsFinite(d2) || d2 < 0f) return;
        _rate.RootDistSq[n] = d2;
        _rate.RootDistN = n + 1;
    }

    /// <summary>Latch the eye the member walk bands against -- the WORLD view's, as <see cref="LodChoose"/>
    /// takes it, and only for the world scene, so a GUI panel's models are posed at full rate whatever the
    /// camera is doing. No knob, no world scene or no measured world view stands the whole band down.</summary>
    private static void RateBegin(int sceneIndex)
    {
        _rate.On = false;
        _view.On = false;
        _rate.WorldActive = false;
        if ((uint)sceneIndex >= SceneDb.MaxScenes || !SceneDb.SceneIsWorld[sceneIndex]) return;
        uint sceneId = SceneDb.Scenes.IdAt(sceneIndex).Value;
        if (sceneId != _rate.LastSceneId)
        {
            _rate.LastSceneId = sceneId;
            _rate.SeenCreatures = 0;
            _rate.LastCreatures = 0;
            _rate.RootDistN = 0;
            _rate.Rank1MaxSq = _rate.Rank2MaxSq = _rate.Rank4MaxSq = float.PositiveInfinity;
        }
        _rate.WorldActive = true;
        _rate.WorldPass++;
        _rate.LastCreatures = _rate.SeenCreatures;
        _rate.SeenCreatures = 0;
        _rate.CrowdScale = ChooseCrowdScale(_rate.LastCreatures);
        _rate.PlayerRoot = ResolvePlayerRoot(sceneIndex);
        int prevDistN = _rate.RootDistN;
        _rate.RootDistN = 0;
        if (!(Renderer.AnimDist.V > 0f))
        {
            _rate.Rank1MaxSq = _rate.Rank2MaxSq = _rate.Rank4MaxSq = float.PositiveInfinity;
            return;
        }
        ref readonly AlloyView wv = ref AlloyCamera.WorldView;
        if (!wv.Valid || !Matrix4x4.Invert(wv.View, out Matrix4x4 inv))
        {
            _rate.Rank1MaxSq = _rate.Rank2MaxSq = _rate.Rank4MaxSq = float.PositiveInfinity;
            _rate.NoCamera++;
            return;
        }
        _rate.Eye = inv.Translation;
        _rate.RankOrigin = _rate.PlayerRoot != 0
            ? SceneDb.ObjWorld[_rate.PlayerRoot].Translation
            : _rate.Eye;
        ComputeRankCutoffs(_rate.RootDistSq.AsSpan(0, prevDistN),
                           out _rate.Rank1MaxSq, out _rate.Rank2MaxSq, out _rate.Rank4MaxSq);
        _rate.Pass++;
        _rate.OverdueFlushes = 0;
        _rate.On = true;
        ViewBegin(in wv);
    }

    /// <summary>End of the member walk: nothing outside it bands, so an external animate of a world object
    /// (<see cref="AnimateOneExternal"/>) steps at full rate as it always did.</summary>
    private static void RateEnd()
    {
        _rate.On = false;
        _view.On = false;
        _rate.WorldActive = false;
    }

    /// <summary>The animation time object <paramref name="i"/> steps by this pass -- <paramref name="dt"/> plus
    /// what it has been holding -- or a NEGATIVE number when this is a pass it skips. The one writer of
    /// <see cref="RateState.Band"/>. A behaviour is never reduced: an attach solver WRITES the object's
    /// placement from its parent's part, and a rider moving every fourth frame stutters at any distance.</summary>
    private static float RateStep(int i, float dt)
    {
        DbId root = SceneDb.ObjRunRoot[i];
        int rootIdx = SceneDb.Objects.Valid(root) ? root.Index : i;
        if (!_rate.On || _behavior[i] != 0 || (_rate.PlayerRoot != 0 && rootIdx == _rate.PlayerRoot))
        {
            _rate.Band[i] = 0;
            // The held time is handed over, never dropped: a band that stands down mid-session must not cost
            // the object the frames it was already holding.
            float owed = _rate.Held[i];
            _rate.Held[i] = 0f;
            return dt + owed;
        }
        float near = Renderer.AnimDist.V * _rate.CrowdScale;
        bool isCreature = (SceneDb.ObjFlags[rootIdx] & ObjFlag.Creature) != 0;
        float rankDistSq = isCreature
            ? Vector3.DistanceSquared(SceneDb.ObjWorld[rootIdx].Translation, _rate.RankOrigin)
            : 0f;
        int band = ChooseEffectiveRateBand(
            RateDistance(rootIdx), near, near * FarBand, near * VeryFarBand,
            rankDistSq, _rate.Rank1MaxSq, _rate.Rank2MaxSq, _rate.Rank4MaxSq,
            isCreature, isPlayer: false, _rate.Band[i]);
        _rate.Band[i] = (byte)band;
        if (band == 1) _rate.Mid++;
        else if (band == 2) _rate.Far++;
        else if (band >= 3) _rate.VeryFar++;
        int stride = band >= 3 ? VeryFarStride : band == 2 ? FarStride : band == 1 ? MidStride : 1;
        float held = _rate.Held[i];
        bool phaseDue = ((_rate.Pass + rootIdx) & (stride - 1)) == 0;
        if (stride > 1 && _rate.Due[i] == 0 && !phaseDue && _rate.OverduePass[rootIdx] != _rate.Pass)
        {
            // Freshly spawned throttled roots pay their full first-frame compose/stitch/skin cost now; charge them
            // against the off-phase flush budget so spawn bursts do not also wake 6 extra distant creatures on the same frame.
            _rate.OverduePass[rootIdx] = _rate.Pass;
            _rate.OverdueFlushes++;
        }
        else if (stride > 1 && _rate.Due[i] != 0 && !phaseDue)
        {
            float total = held + dt;
            bool defer = total <= MaxHeld;
            if (!defer && total <= MaxHeldHard && _rate.OverduePass[rootIdx] != _rate.Pass)
            {
                if (_rate.OverdueFlushes < MaxOverdueFlushesPerPass)
                {
                    _rate.OverduePass[rootIdx] = _rate.Pass;
                    _rate.OverdueFlushes++;
                }
                else defer = true;
            }
            if (defer)
            {
                _rate.Held[i] = total;
                _rate.Deferred++;
                return -1f;
            }
        }
        _rate.Held[i] = 0f;
        _rate.Due[i] = _rate.Pass + 1;
        return dt + held;
    }

    /// <summary>How far object <paramref name="i"/>'s geometry is from the eye: its cull sphere's distance less
    /// its radius, because a 40 m tile gob whose origin is far off still has geometry at the camera. A record
    /// with no sphere yet has not composed once, so it reads as near and steps.</summary>
    private static float RateDistance(int i)
    {
        Vector4 s = SceneDb.ObjSphere[i];
        if (!(s.W > 0f)) return 0f;
        return (new Vector3(s.X, s.Y, s.Z) - _rate.Eye).Length() - s.W;
    }

    /// <summary>The band for <paramref name="dist"/>, from the current one, with hysteresis both ways and at
    /// most one band per call -- <see cref="ChooseLod"/>'s shape, for the same reason: popping on a boundary is
    /// the bug. Rising needs <c>dist &gt; E (1+h)</c>, falling needs <c>dist (1+h) &lt; E</c>. Pure.</summary>
    internal static int ChooseRateBand(float dist, float near, float far, int cur)
    {
        if (!(near > 0f) || !(far > near) || !(dist >= 0f)) return 0;
        if (cur < 0 || cur > 2) return 0;
        int plain = dist > far ? 2 : dist > near ? 1 : 0;
        if (plain == cur) return cur;
        float up = 1f + BandHyst;
        if (plain > cur) return dist > (cur == 0 ? near : far) * up ? cur + 1 : cur;
        return dist * up < (cur == 1 ? near : far) ? cur - 1 : cur;
    }

    /// <summary>Four-band rate ladder (1/1, 1/2, 1/4, 1/8) with single-step transitions and 15% hysteresis. Pure.</summary>
    internal static int ChooseRateBand4(float dist, float near, float far, float veryFar, int cur)
    {
        if (!(near > 0f) || !(far > near) || !(veryFar > far) || !(dist >= 0f)) return 0;
        if (cur < 0 || cur > 3) return 0;
        int plain = dist > veryFar ? 3 : dist > far ? 2 : dist > near ? 1 : 0;
        if (plain == cur) return cur;
        float up = 1f + BandHyst;
        if (plain > cur)
        {
            float edge = cur == 0 ? near : cur == 1 ? far : veryFar;
            return dist > edge * up ? cur + 1 : cur;
        }
        float downEdge = cur == 1 ? near : cur == 2 ? far : veryFar;
        return dist * up < downEdge ? cur - 1 : cur;
    }

    /// <summary>Four-band rank ladder over squared distances with single-step transitions and squared
    /// <see cref="BandHyst"/> hysteresis. Handles infinite and tied rank cutoffs cleanly. Pure.</summary>
    internal static int ChooseRankBand(
        float distSq, float rank1MaxSq, float rank2MaxSq, float rank4MaxSq, int cur)
    {
        if (!(distSq >= 0f)) return 0;
        if (cur < 0 || cur > 3) cur = 0;
        int plain = distSq > rank4MaxSq ? 3 : distSq > rank2MaxSq ? 2 : distSq > rank1MaxSq ? 1 : 0;
        if (plain == cur) return cur;
        if (plain > cur)
        {
            float upEdgeSq = cur == 0 ? rank1MaxSq : cur == 1 ? rank2MaxSq : rank4MaxSq;
            return distSq > upEdgeSq * RankHystSq ? cur + 1 : cur;
        }
        float downEdgeSq = cur == 1 ? rank1MaxSq : cur == 2 ? rank2MaxSq : rank4MaxSq;
        return distSq * RankHystSq < downEdgeSq ? cur - 1 : cur;
    }

    /// <summary>Combines distance and closest-N creature rank rate ladders: takes the stricter band for
    /// non-PC creatures, keeps non-creatures on the distance ladder, and stands down to band 0 for the PC
    /// or when <c>alloy.animdist</c> is off. Pure.</summary>
    internal static int ChooseEffectiveRateBand(
        float dist, float near, float far, float veryFar,
        float rankDistSq, float rank1MaxSq, float rank2MaxSq, float rank4MaxSq,
        bool isCreature, bool isPlayer, int cur)
    {
        if (isPlayer || !(near > 0f) || !(far > near) || !(veryFar > far)) return 0;
        int distBand = ChooseRateBand4(dist, near, far, veryFar, cur);
        if (!isCreature) return distBand;
        int rankBand = ChooseRankBand(rankDistSq, rank1MaxSq, rank2MaxSq, rank4MaxSq, cur);
        return Math.Max(distBand, rankBand);
    }

    /// <summary>Does object <paramref name="i"/> sit in the far band, where its dangly parts hang rigid at rest
    /// instead of being solved? Read by the part walk, after <see cref="RateStep"/> set the band.</summary>
    private static bool RateRestsDangly(int i) => _rate.On && _rate.Band[i] >= 2;

    /// <summary>Is <paramref name="part"/> near enough for its wall collision to be gathered and pushed
    /// against? Counted when it is not, because the push is a measurable share of the dangly solve.</summary>
    private static bool RateWallsNear(int part)
    {
        if (!_rate.On) return true;
        DbId o = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(o)) return true;
        DbId root = SceneDb.ObjRunRoot[o.Index];
        int rootIdx = SceneDb.Objects.Valid(root) ? root.Index : o.Index;
        if (_rate.PlayerRoot != 0 && rootIdx == _rate.PlayerRoot) return true;
        if (RateDistance(rootIdx) <= Renderer.AnimDist.V * _rate.CrowdScale * WallBand) return true;
        _rate.Walls++;
        return false;
    }

    /// <summary>Forget object <paramref name="i"/>'s band: a recycled index must not inherit a stride, and its
    /// next step is due at once (a tree change owes a stitch and a palette, which the tail only pays on a step).</summary>
    private static void RateForget(int i)
    {
        _rate.Band[i] = 0;
        _rate.Due[i] = 0;
        _rate.OverduePass[i] = 0;
        _rate.Held[i] = 0f;
    }

    /// <summary>The band layer's period numbers. Objects are counted per visit, so they divide by frames; the
    /// skipped step and the rigid part counts are the saving itself.</summary>
    private static string RatePeriod(int frames)
    {
        RateState r = _rate;
        if (!(Renderer.AnimDist.V > 0f)) return "rate off (alloy.animdist 0)";
        int f = frames > 0 ? frames : 1;
        string s = $"rate: {r.Mid / f} object(s)/frame posed at 1/{MidStride}, {r.Far / f} at 1/{FarStride}"
                 + (r.VeryFar != 0 ? $", {r.VeryFar / f} at 1/{VeryFarStride}" : "")
                 + (r.CrowdScale < 0.99f || float.IsFinite(r.Rank1MaxSq)
                    ? $" (crowd {r.LastCreatures} -> {r.CrowdScale:F2}x dist"
                      + (float.IsFinite(r.Rank1MaxSq) ? $", rank1 {MathF.Sqrt(r.Rank1MaxSq):F1}m" : "")
                      + ")"
                    : "")
                 + $", {r.Deferred} pose step(s) skipped, {r.Rigid / f} dangly part(s)/frame held at rest, "
                 + $"{r.Walls / f} wall push(es)/frame skipped";
        if (r.NoCamera != 0) s += $", {r.NoCamera} pass(es) with NO WORLD VIEW measured (every object at full rate)";
        r.Mid = r.Far = r.VeryFar = r.Deferred = r.Rigid = r.Walls = r.NoCamera = 0;
        return s;
    }
}
