using System;
using System.Numerics;
using CX.Framework;

namespace CX.Services.Anim;

internal struct Footing
{
    public const byte Fresh = 0, Swing = 1, Held = 2, Stepping = 3;
    public byte Stage;
    public bool Aired;
    public Vector2 At, To, From, Landed;
    public float Heading;
    public Vector3 Off;
    public float Yaw;
    public Vector3 Off0;
    public float Yaw0, U0;
    public float Aimed, AimU;
    public bool Late;
    public float Far, T, T0, Most;
    public bool Set;
}

internal struct HoldLimits
{
    public Vector3 Hip;
    public float Reach, Cap, Sink, Hold, Lift;
}

internal static unsafe partial class Legs
{
    internal const float HoldShare = 0.12f;
    internal const float YawCap = 0.8f;
    internal const float HoldSink = 0.02f;
    internal const float StepTime = 0.2f, StepLead = 0.15f;
    internal const float StepLift = 0.04f;
    internal const float SwingEnd = 0.85f;
    internal const float YawEase = 0.3f;
    internal const float LeftTime = 0.15f;

    internal static Vector3 Hold(ref Footing f, bool on, float u, Vector3 p, float heading, in HoldLimits r, float dt,
                                 out float yaw, out bool down, out bool let, Vector3 aim = default)
    {
        fixed (Footing* pf = &f)
        fixed (HoldLimits* pr = &r)
            return RustHost.AnimLegsHold(pf, on, u, p, heading, pr, dt, aim, out yaw, out down, out let);
    }

    internal static Vector3 Aim(ref Footing f, Vector3 p, Vector3 origin, Vector2 vel, Vector3 legs, float u, float scale)
    {
        fixed (Footing* pf = &f)
            return RustHost.AnimLegsAim(pf, p, origin, vel, legs, u, scale);
    }

    internal static void Lift(ref Footing f, float u)
    {
        fixed (Footing* pf = &f) RustHost.AnimLegsLift(pf, u);
    }

    internal static bool FootCheck()
    {
        var r = new HoldLimits { Hip = new Vector3(0f, 0f, 0.85f), Reach = 0.873f, Cap = 0.108f, Sink = 0.018f, Hold = 0.1f, Lift = 0.04f };
        Footing f = default;
        Vector3 met = Hold(ref f, true, 1f, Vector3.Zero, 0f, r, 0.1f, out _, out bool seen, out _);
        bool fresh = !seen && met == Vector3.Zero && f.Stage == Footing.Held;
        f = default;
        f.Stage = Footing.Swing;
        f.Aired = true;
        Vector3 o = Hold(ref f, true, 1f, new Vector3(0f, 0f, 0.08f), 0f, r, 0.1f, out float yaw, out bool down, out bool let);
        bool lands = down && !let && o == Vector3.Zero && yaw == 0f && f.Stage == Footing.Held;
        o = Hold(ref f, true, 1f, new Vector3(0.05f, 0f, 0.08f), 0.3f, r, 0.1f, out yaw, out down, out let);
        bool holds = !let && !down && MathF.Abs(o.X + 0.05f) < 1e-6f && MathF.Abs(yaw + 0.3f) < 1e-6f;
        o = Hold(ref f, true, 1f, new Vector3(0.12f, 0f, 0.08f), 0.3f, r, 0.1f, out yaw, out _, out let);
        bool steps = let && MathF.Abs(o.X + 0.06f) < 1e-5f && MathF.Abs(o.Z - 0.04f) < 1e-5f && MathF.Abs(yaw + 0.15f) < 1e-5f;
        o = Hold(ref f, true, 1f, new Vector3(0.12f, 0f, 0.08f), 0.3f, r, 0.1f, out yaw, out down, out let);
        bool stepped = !down && !let && o.Length() < 1e-6f && yaw == 0f && f.At == new Vector2(0.12f, 0f);
        Hold(ref f, true, 1f, new Vector3(0.12f, 0f, 0.08f), -0.51f, r, 0f, out yaw, out _, out let);
        bool twists = let && MathF.Abs(yaw - 0.81f) < 1e-5f;

        bool Reaches(float hipY)
        {
            var w = r;
            w.Hold = 1f;
            w.Hip = new Vector3(0f, hipY, 0.85f);
            Footing g = default;
            Hold(ref g, true, 1f, new Vector3(0f, -0.4f, 0.08f), 0f, w, 0.1f, out _, out _, out bool first);
            Hold(ref g, true, 1f, new Vector3(0f, hipY, 0.08f), 0f, w, 0.1f, out _, out _, out bool second);
            return !first && second;
        }
        bool stretch = Reaches(0.1f) && !Reaches(0.03f);

        Footing h = default;
        h.Stage = Footing.Swing;
        h.Aired = true;
        Hold(ref h, true, 1f, Vector3.Zero, 0f, r, 0.1f, out _, out _, out _);
        Hold(ref h, true, 1f, new Vector3(0.05f, 0f, 0f), 0f, r, 0.1f, out _, out _, out _);
        Vector3 lift = Hold(ref h, false, 0f, new Vector3(0.1f, 0f, 0f), 0f, r, 0.1f, out _, out _, out _);
        Vector3 mid = Hold(ref h, false, 0.425f, new Vector3(0.3f, 0f, 0f), 0f, r, 0.1f, out _, out _, out _);
        Vector3 end = Hold(ref h, false, 0.85f, new Vector3(0.5f, 0f, 0f), 0f, r, 0.1f, out _, out _, out _);
        Vector3 land = Hold(ref h, true, 1f, new Vector3(0.6f, 0f, 0f), 0f, r, 0.1f, out _, out down, out _);
        bool swings = MathF.Abs(lift.X + 0.05f) < 1e-6f && MathF.Abs(mid.X + 0.025f) < 1e-6f && end == Vector3.Zero
                      && land == Vector3.Zero && down && h.At == new Vector2(0.6f, 0f);
        Footing a = default;
        Lift(ref a, 0f);
        Vector3 at = new(0f, 1f, 0f);
        Vector2 off = new(-MathF.Sin(0.4f), MathF.Cos(0.4f));
        float half = Aim(ref a, at, Vector3.Zero, off, Vector3.UnitY, 0.425f, 1f).X;
        float whole = Aim(ref a, at, Vector3.Zero, off, Vector3.UnitY, 0.85f, 1f).X;
        Footing b = default;
        Lift(ref b, 0f);
        float across = Aim(ref b, at, Vector3.Zero, new Vector2(-1f, 0f), Vector3.UnitY, 0.85f, 1f).Length();
        bool aims = MathF.Abs(half + MathF.Sin(0.2f)) < 1e-4f && MathF.Abs(whole + MathF.Sin(0.4f)) < 1e-4f && across < 1e-6f;

        LegState ls = default;
        LegFrame lf = default;
        lf.Dt = 0.1f;
        lf.Scale = 1f;
        lf.RThigh = lf.LThigh = new Vector3(0f, 0f, 0.85f);
        lf.RAnkle = lf.LAnkle = new Vector3(0f, 0f, 0.08f);
        LegPose lp = default;
        lp.Legs = Quaternion.Identity;
        lp.TiltR = lp.TiltL = Quaternion.Identity;
        lp.YawR = 0.3f;
        Place(ref ls, lf, ref lp);
        return fresh && lands && holds && steps && stepped && twists && stretch && swings && aims && lp.Ik;
    }
}
