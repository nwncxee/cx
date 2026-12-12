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
    /// <summary>Active in-view creature count below which <c>alloy.animdist</c> stays at full range.</summary>
    internal const int CrowdSoftStart = 16;
    /// <summary>Active in-view creature count at which crowd scaling reaches <see cref="CrowdMinScale"/>.</summary>
    internal const int CrowdFullAt = 48;
    /// <summary>Minimum multiplier applied to <c>alloy.animdist</c> under heavy crowd pressure (PC always stays 1/1).</summary>
    internal const float CrowdMinScale = 0.45f;

    /// <summary>The band layer's whole state: the eye this pass bands against, the band and next-due pass of
    /// each object, the animation time each is holding, and the period counters.</summary>
    private sealed class RateState
    {
        internal readonly byte[] Band = new byte[SceneDb.MaxObjects];
        internal readonly int[] Due = new int[SceneDb.MaxObjects];
        internal readonly float[] Held = new float[SceneDb.MaxObjects];
        internal Vector3 Eye;
        internal bool On, WorldActive;
        /// <summary>World-scene animate passes, which is what a stride counts. NOT <see cref="_frame"/>: that
        /// counts every scene's animate, so with three panels open a stride of four would be one frame.</summary>
        internal int Pass, WorldPass;
        /// <summary>Player creature's root object index (0 when unknown), exempt from rate throttling.</summary>
        internal int PlayerRoot;
        /// <summary>In-view active root creatures counted across the world walk, and the latched count + scale.</summary>
        internal int SeenCreatures, LastCreatures;
        internal float CrowdScale = 1f;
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

    /// <summary>Latch the eye the member walk bands against -- the WORLD view's, as <see cref="LodChoose"/>
    /// takes it, and only for the world scene, so a GUI panel's models are posed at full rate whatever the
    /// camera is doing. No knob, no world scene or no measured world view stands the whole band down.</summary>
    private static void RateBegin(int sceneIndex)
    {
        _rate.On = false;
        _view.On = false;
        _rate.WorldActive = false;
        if ((uint)sceneIndex >= SceneDb.MaxScenes || !SceneDb.SceneIsWorld[sceneIndex]) return;
        _rate.WorldActive = true;
        _rate.WorldPass++;
        _rate.LastCreatures = _rate.SeenCreatures;
        _rate.SeenCreatures = 0;
        _rate.CrowdScale = ChooseCrowdScale(_rate.LastCreatures);
        _rate.PlayerRoot = ResolvePlayerRoot(sceneIndex);
        if (!(Renderer.AnimDist.V > 0f)) return;
        ref readonly AlloyView wv = ref AlloyCamera.WorldView;
        if (!wv.Valid || !Matrix4x4.Invert(wv.View, out Matrix4x4 inv)) { _rate.NoCamera++; return; }
        _rate.Eye = inv.Translation;
        _rate.Pass++;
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
        int band = ChooseRateBand4(RateDistance(rootIdx), near, near * FarBand, near * VeryFarBand, _rate.Band[i]);
        _rate.Band[i] = (byte)band;
        if (band == 1) _rate.Mid++;
        else if (band == 2) _rate.Far++;
        else if (band >= 3) _rate.VeryFar++;
        int stride = band >= 3 ? VeryFarStride : band == 2 ? FarStride : band == 1 ? MidStride : 1;
        float held = _rate.Held[i];
        bool phaseDue = ((_rate.Pass + rootIdx) & (stride - 1)) == 0;
        if (stride > 1 && _rate.Due[i] != 0 && !phaseDue && held + dt <= MaxHeld)
        {
            _rate.Held[i] = held + dt;
            _rate.Deferred++;
            return -1f;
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
                 + (r.CrowdScale < 0.99f ? $" (crowd {r.LastCreatures} -> {r.CrowdScale:F2}x dist)" : "")
                 + $", {r.Deferred} pose step(s) skipped, {r.Rigid / f} dangly part(s)/frame held at rest, "
                 + $"{r.Walls / f} wall push(es)/frame skipped";
        if (r.NoCamera != 0) s += $", {r.NoCamera} pass(es) with NO WORLD VIEW measured (every object at full rate)";
        r.Mid = r.Far = r.VeryFar = r.Deferred = r.Rigid = r.Walls = r.NoCamera = 0;
        return s;
    }
}
