using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Keyframe curves (<c>anim.curves</c>), backed by Rust (`cx_host::services::crossfade` / `cx_core::anim_curves`).
/// </summary>
public sealed class KeyCurveService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _ = AnimKnobs.G;
        SelfCheckGuard.Run("KeyCurves.SelfCheck", log, () => SelfCheck(log));
        _ = RustHost.AnimKeyCurvesInit(hooks);
    }

    internal static bool Position(ReadOnlySpan<float> times, ReadOnlySpan<float> values, int n, float t, out Vector3 v)
        => RustHost.AnimKeyPosition(times, values, n, t, out v);

    internal static bool Turn(ReadOnlySpan<float> times, ReadOnlySpan<float> values, int n, float t, out Quaternion q)
        => RustHost.AnimKeyTurn(times, values, n, t, out q);

    internal static Vector3 Slope(Vector3 d0, float h0, Vector3 d1, float h1) => RustHost.AnimKeySlope(d0, h0, d1, h1);

    internal static Vector3 Spin(Vector3 back, float hb, Vector3 on, float ho) => RustHost.AnimKeySpin(back, hb, on, ho);

    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        Span<float> t = stackalloc float[8];
        Span<float> p = stackalloc float[8 * 3];
        Span<Quaternion> qk = stackalloc Quaternion[8];
        ReadOnlySpan<float> q = MemoryMarshal.Cast<Quaternion, float>(qk);

        Keys(t, 0f, 1f, 2f, 3f);
        Along(p, 0f, 1f, 1f, 0f);
        bool held = true;
        for (float x = 0.01f; x < 3f; x += 0.01f)
        {
            if (!Position(t, p, 4, x, out Vector3 v)) { held = false; break; }
            held &= v.X <= 1f + 1e-5f && v.X >= -1e-5f && (x < 1f || x > 2f || MathF.Abs(v.X - 1f) < 1e-5f);
        }
        check.Expect(held, "positions: a hold between two equal keys stays put, and the curve never passes it");

        Keys(t, 0f, 0.3f, 0.5f, 1.4f, 2f);
        Along(p, 0f, 2f, 2.1f, 5f, 5.2f);
        bool through = true, rising = true;
        float last = 0f;
        for (int k = 1; k < 5; k++) through &= Position(t, p, 5, t[k], out Vector3 v) && MathF.Abs(v.X - p[3 * k]) < 1e-5f;
        for (float x = 0.005f; x < 2f; x += 0.005f)
        {
            if (!Position(t, p, 5, x, out Vector3 v)) { rising = false; break; }
            rising &= v.X >= last - 1e-5f;
            last = v.X;
        }
        check.Expect(through && rising, "positions: the curve passes through every key, and rising keys at uneven times give a curve that only rises");

        Keys(t, 0f, 0.5f, 1f, 1.5f, 2f);
        for (int k = 0; k < 5; k++) { p[3 * k] = k; p[3 * k + 1] = -2f * k; p[3 * k + 2] = 0.5f * k; }
        bool straight = true;
        for (float x = 0.01f; x < 2f; x += 0.01f)
            straight &= Position(t, p, 5, x, out Vector3 v) && Vector3.Distance(v, new Vector3(2f * x, -4f * x, x)) < 1e-4f;
        check.Expect(straight, "positions: evenly paced keys in a line give the engine's own straight segment");

        Keys(t, 0f, 1f, 2f, 3f, 4f);
        Along(p, 0f, 2f, 0f, -1f, 0f);
        bool seam = Position(t, p, 5, 3.999f, out Vector3 end) && Position(t, p, 5, 0.001f, out Vector3 start)
                    && MathF.Abs((0f - end.X) / 0.001f - start.X / 0.001f) < 0.01f;
        check.Expect(seam, "positions: a loop leaves its last key at the speed it enters its first");

        Keys(t, 0f, 1f, 2f, 3f);
        Spun(qk, 0f, 0.5f, 0.5f, 0f);
        bool turnHeld = true;
        for (float x = 0.01f; x < 3f; x += 0.01f)
        {
            if (!Turn(t, q, 4, x, out Quaternion r)) { turnHeld = false; break; }
            if (r.W < 0f) r = Quaternion.Negate(r);
            float a = 2f * MathF.Atan2(r.Z, r.W);
            turnHeld &= MathF.Abs(r.Length() - 1f) < 1e-4f && a <= 0.5f + 1e-4f && a >= -1e-4f
                         && (x < 1f || x > 2f || MathF.Abs(a - 0.5f) < 1e-4f);
        }
        check.Expect(turnHeld, "rotations: stay unit, hold between two equal keys, and never turn past the hold");

        Keys(t, 0f, 0.4f, 0.6f, 1.5f, 2f);
        Spun(qk, 0f, 0.3f, 1.1f, 1.2f, 2f);
        Span<Quaternion> flip = stackalloc Quaternion[5];
        for (int k = 0; k < 5; k++) flip[k] = k % 2 == 1 ? Quaternion.Negate(qk[k]) : qk[k];
        bool keysHit = true, signFree = true;
        for (int k = 1; k < 5; k++)
            keysHit &= Turn(t, q, 5, t[k], out Quaternion r) && MathF.Abs(Quaternion.Dot(r, qk[k])) > 1f - 1e-5f;
        for (float x = 0.01f; x < 2f; x += 0.01f)
            signFree &= Turn(t, q, 5, x, out Quaternion a) && Turn(t, MemoryMarshal.Cast<Quaternion, float>(flip), 5, x, out Quaternion b)
                        && MathF.Abs(Quaternion.Dot(a, b)) > 1f - 1e-5f;
        check.Expect(keysHit && signFree, "rotations: squad passes through every key and does not care which sign a key is stored with");

        Keys(t, 0f, 0.5f, 1f, 1.5f, 2f);
        Spun(qk, 0f, 0.3f, 0.6f, 0.9f, 1.2f);
        bool slerped = true;
        for (float x = 0.01f; x < 2f; x += 0.01f)
            slerped &= Turn(t, q, 5, x, out Quaternion r) && MathF.Abs(Quaternion.Dot(r, Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 0.6f * x))) > 1f - 1e-6f;
        check.Expect(slerped, "rotations: an even spin about one axis gives the engine's own slerp");

        check.Expect(!Position(t, p, 2, 0.5f, out _) && !Position(t, p, 5, 0f, out _) && !Position(t, p, 5, 3f, out _),
                     "a track under three keys, and a time at or past an end key, keep the engine's value");

        check.Expect(VerifyPrecomputed(),
                     "precomputed Hermite/SQUAD curves match Rust KeyCurveService across all test tracks within 1e-4");
        log.Info(check.Ok ? "KeyCurves.SelfCheck: passed" : "KeyCurves.SelfCheck: FAILED");
    }

    private static bool VerifyPrecomputed()
    {
        bool ok = true;
        ok &= MatchPos([0f, 1f, 2f, 3f], [0f, 1f, 1f, 0f], 0.01f);
        ok &= MatchPos([0f, 0.3f, 0.5f, 1.4f, 2f], [0f, 2f, 2.1f, 5f, 5.2f], 0.005f);
        ok &= MatchPosVec([0f, 0.5f, 1f, 1.5f, 2f],
                          [new(0f, 0f, 0f), new(1f, -2f, 0.5f), new(2f, -4f, 1f), new(3f, -6f, 1.5f), new(4f, -8f, 2f)], 0.01f);
        ok &= MatchPos([0f, 1f, 2f, 3f, 4f], [0f, 2f, 0f, -1f, 0f], 0.01f);

        ok &= MatchTurn([0f, 1f, 2f, 3f], [0f, 0.5f, 0.5f, 0f], flipOdd: false);
        ok &= MatchTurn([0f, 0.4f, 0.6f, 1.5f, 2f], [0f, 0.3f, 1.1f, 1.2f, 2f], flipOdd: false);
        ok &= MatchTurn([0f, 0.4f, 0.6f, 1.5f, 2f], [0f, 0.3f, 1.1f, 1.2f, 2f], flipOdd: true);
        ok &= MatchTurn([0f, 0.5f, 1f, 1.5f, 2f], [0f, 0.3f, 0.6f, 0.9f, 1.2f], flipOdd: false);

        var shortTrack = new ControllerTrack { Type = Ctl.Position, Columns = 3, Times = [0f, 1f], Values = new float[6] };
        ok &= PrecomputedCurve.For(shortTrack) == null;
        return ok;
    }

    private static bool MatchPos(float[] times, float[] x, float step)
    {
        var pts = new Vector3[x.Length];
        for (int k = 0; k < x.Length; k++) pts[k] = new Vector3(x[k], 0f, 0f);
        return MatchPosVec(times, pts, step);
    }

    private static bool MatchPosVec(float[] times, Vector3[] pts, float step)
    {
        float[] vals = MemoryMarshal.Cast<Vector3, float>(pts.AsSpan()).ToArray();
        var track = new ControllerTrack { Type = Ctl.Position, Columns = 3, Times = times, Values = vals };
        PrecomputedCurve? c = PrecomputedCurve.For(track);
        if (c == null) return false;
        int n = times.Length;
        if (c.EvalPosition(times, times[0], out _) || c.EvalPosition(times, times[n - 1] + 1f, out _)) return false;
        for (int k = 1; k < n; k++)
            if (!Position(times, vals, n, times[k], out Vector3 r) || !c.EvalPosition(times, times[k], out Vector3 g)
                || Vector3.Distance(r, g) > 1e-4f) return false;
        for (float t = times[0] + step; t < times[n - 1]; t += step)
            if (!Position(times, vals, n, t, out Vector3 r) || !c.EvalPosition(times, t, out Vector3 g)
                || Vector3.Distance(r, g) > 1e-4f) return false;
        return true;
    }

    private static bool MatchTurn(float[] times, float[] angles, bool flipOdd)
    {
        int n = times.Length;
        var qk = new Quaternion[n];
        for (int k = 0; k < n; k++)
        {
            Quaternion q = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, angles[k]);
            qk[k] = flipOdd && (k & 1) == 1 ? Quaternion.Negate(q) : q;
        }
        float[] vals = MemoryMarshal.Cast<Quaternion, float>(qk.AsSpan()).ToArray();
        var track = new ControllerTrack { Type = Ctl.Orientation, Columns = 4, Times = times, Values = vals };
        PrecomputedCurve? c = PrecomputedCurve.For(track);
        if (c == null) return false;
        if (c.EvalQuat(times, times[0], out _) || c.EvalQuat(times, times[n - 1] + 1f, out _)) return false;
        for (int k = 1; k < n; k++)
            if (!Turn(times, vals, n, times[k], out Quaternion r) || !c.EvalQuat(times, times[k], out Quaternion g)
                || MathF.Min((r - g).Length(), (r + g).Length()) > 1e-4f) return false;
        for (float t = times[0] + 0.01f; t < times[n - 1]; t += 0.01f)
            if (!Turn(times, vals, n, t, out Quaternion r) || !c.EvalQuat(times, t, out Quaternion g)
                || MathF.Min((r - g).Length(), (r + g).Length()) > 1e-4f) return false;
        return true;
    }

    private static void Keys(Span<float> t, params ReadOnlySpan<float> at) => at.CopyTo(t);

    private static void Along(Span<float> p, params ReadOnlySpan<float> x)
    {
        for (int k = 0; k < x.Length; k++) { p[3 * k] = x[k]; p[3 * k + 1] = p[3 * k + 2] = 0f; }
    }

    private static void Spun(Span<Quaternion> q, params ReadOnlySpan<float> a)
    {
        for (int k = 0; k < a.Length; k++) q[k] = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, a[k]);
    }
}
