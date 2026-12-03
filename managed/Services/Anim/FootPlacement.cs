using System;
using System.Numerics;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Foot placement on uneven floors, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe class FootPlacement
{
    internal const float MinLift = 1e-4f;
    private const float ProbeReach = 0.1f;
    private const float ToeReach = ProbeReach, HeelReach = -0.5f * ProbeReach;
    internal const float StairWeight = 0.5f;
    internal const float MoveSpeed = 0.5f;
    private const float Recast = 0.03f, RecastHeight = 0.02f, RecastAge = 0.5f;

    internal static int Rays
    {
        get => RustHost.AnimFpRays();
        set => RustHost.AnimFpSetRays(value);
    }

    internal static int Tile
    {
        get => RustHost.AnimFpTile();
        set => RustHost.AnimFpSetTile(value);
    }

    internal static int Placeable
    {
        get => RustHost.AnimFpPlaceable();
        set => RustHost.AnimFpSetPlaceable(value);
    }

    internal static int Stairs
    {
        get => RustHost.AnimFpStairs();
        set => RustHost.AnimFpSetStairs(value);
    }

    internal struct Feet
    {
        public float OffR, OffL;
        public Quaternion TiltR, TiltL;
    }

    internal static void Cast(ref PoseService.Slot s, IntPtr scene, IntPtr gob, ref LegFrame f, in LegPose p)
    {
        if (!Legs.Placing(f)) return;
        float refZ = f.Origin.Z, max = AnimKnobs.Max.V, scale = f.Scale;
        float tol = FootFloor.Agree * scale;
        Sole(ref s.R, ref f.FloorR, scene, gob, p.FootR, p.LegFwdH, p.AheadR.Swing, refZ, max, scale, tol, f.Snap, f.Dt);
        Sole(ref s.L, ref f.FloorL, scene, gob, p.FootL, p.LegFwdH, p.AheadL.Swing, refZ, max, scale, tol, f.Snap, f.Dt);
        f.FloorR.Land = Landing(ref s.NextR, p.AheadR, scene, gob, refZ, max, scale, f.Snap, f.Dt);
        f.FloorL.Land = Landing(ref s.NextL, p.AheadL, scene, gob, refZ, max, scale, f.Snap, f.Dt);
        if (!Legs.Tilting(f)) return;
        Legs.Targets(f, p, out bool hr, out float tr, out bool hl, out float tl);
        float maxSlope = f.Knobs.MaxSlope, reach = ProbeReach * scale;
        switch (s.Phase++ & 3)
        {
            case 0: if (s.R.Slopes > 0) { s.R.Slopes--; f.FloorR.NewF = true; f.FloorR.SlopeF = Slope(scene, gob, p.FootR, p.LegFwdH, hr, refZ + tr, reach, maxSlope); } break;
            case 1: if (s.R.Slopes > 0) { s.R.Slopes--; f.FloorR.NewS = true; f.FloorR.SlopeS = Slope(scene, gob, p.FootR, p.LegRight, hr, refZ + tr, reach, maxSlope); } break;
            case 2: if (s.L.Slopes > 0) { s.L.Slopes--; f.FloorL.NewF = true; f.FloorL.SlopeF = Slope(scene, gob, p.FootL, p.LegFwdH, hl, refZ + tl, reach, maxSlope); } break;
            default: if (s.L.Slopes > 0) { s.L.Slopes--; f.FloorL.NewS = true; f.FloorL.SlopeS = Slope(scene, gob, p.FootL, p.LegRight, hl, refZ + tl, reach, maxSlope); } break;
        }
    }

    internal static void Ease(ref LegState s, in LegFrame f, in LegPose p, out Feet feet)
    {
        feet = default;
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
        fixed (Feet* pfeet = &feet)
            RustHost.AnimFpEase(ps, pf, pp, pfeet);
    }

    private static FloorSample Landing(ref FootCast cast, StrideWarp.Ahead next, IntPtr scene, IntPtr gob, float refZ, float max,
                                       float scale, bool snap, float dt)
    {
        if (!next.Swing) return default;
        bool hit = Floor(ref cast, scene, gob, new Vector3(next.At.X, next.At.Y, refZ), refZ, max, scale, snap, dt, out float land);
        return new FloorSample(hit, land);
    }

    internal static float SwingTarget(float under, float land, float u) => RustHost.AnimFpSwingTarget(under, land, u);

    internal struct FootCast
    {
        public Vector2 At;
        public float RefZ, FloorZ, ToeZ, HeelZ, Age;
        public bool Valid;
        public int Slopes, Count;
    }

    private static bool Stale(ref FootCast c, Vector3 ankle, float refZ, float scale, bool snap, float dt, bool force = false)
    {
        c.Age += dt;
        Vector2 at = new(ankle.X, ankle.Y);
        float move = Recast * scale;
        if (!(force || snap || !c.Valid || c.Age > RecastAge || Vector2.DistanceSquared(at, c.At) > move * move
              || MathF.Abs(refZ - c.RefZ) > RecastHeight * scale)) return false;
        c.At = at; c.RefZ = refZ; c.Age = 0f; c.Valid = true; c.Slopes = 2;
        return true;
    }

    private static FloorSample Sample(float z, float refZ, float max)
    {
        float off = float.IsNaN(z) ? 0f : z - refZ;
        return new FloorSample(!float.IsNaN(z) && MathF.Abs(off) <= max, off);
    }

    private static float CastZ(IntPtr scene, IntPtr gob, Vector3 at, float refZ, float max)
        => FloorOffset(scene, gob, at, refZ, max, out float cast) ? refZ + cast : float.NaN;

    private static bool Floor(ref FootCast c, IntPtr scene, IntPtr gob, Vector3 ankle, float refZ, float max,
                              float scale, bool snap, float dt, out float off)
    {
        if (Stale(ref c, ankle, refZ, scale, snap, dt)) c.FloorZ = CastZ(scene, gob, ankle, refZ, max);
        FloorSample s = Sample(c.FloorZ, refZ, max);
        off = s.Off;
        return s.Hit;
    }

    private static void Sole(ref FootCast c, ref FootFloor floor, IntPtr scene, IntPtr gob, Vector3 ankle, Vector3 fwd,
                             bool swinging, float refZ, float max, float scale, float tol, bool snap, float dt)
    {
        if (Stale(ref c, ankle, refZ, scale, snap, dt, force: !swinging && c.Count == 1))
        {
            c.FloorZ = CastZ(scene, gob, ankle, refZ, max);
            c.Count = 1;
            if (!swinging)
            {
                c.ToeZ = CastZ(scene, gob, ankle + fwd * (ToeReach * scale), refZ, max);
                c.Count = 2;
                if (FootFloor.Disagree(Sample(c.FloorZ, refZ, max), Sample(c.ToeZ, refZ, max), tol))
                {
                    c.HeelZ = CastZ(scene, gob, ankle + fwd * (HeelReach * scale), refZ, max);
                    c.Count = 3;
                }
            }
        }
        floor.Add(Sample(c.FloorZ, refZ, max));
        if (c.Count > 1) floor.Add(Sample(c.ToeZ, refZ, max));
        if (c.Count > 2) floor.Add(Sample(c.HeelZ, refZ, max));
    }

    internal static float Weight(ref float grade, ref float moving, Vector3 moved, float dt, float scale)
        => RustHost.AnimFpWeight(ref grade, ref moving, moved, dt, scale);

    private static float Slope(IntPtr scene, IntPtr gob, Vector3 ankle, Vector3 dir, bool hit, float z, float reach, float maxSlope)
    {
        if (!hit) return 0f;
        Vector3 at = ankle + dir * reach;
        return FloorOffset(scene, gob, at, z, reach * maxSlope, out float rise) ? Math.Clamp(rise / reach, -maxSlope, maxSlope) : 0f;
    }

    internal static Quaternion FootTilt(Vector3 fwd, Vector3 right, float f, float s)
        => RustHost.AnimFpTilt(fwd, right, f, s);

    private static bool FloorOffset(IntPtr scene, IntPtr self, Vector3 ankle, float refZ, float max, out float off)
        => RustHost.AnimFpFloorOffset(scene, self, ankle, refZ, max, out off);
}
