using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    // ---- PoseMath ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_smooth_cd(float* x, float* v, float target, float dt, float time);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_wobble(float* x, float* v, float omega, float zeta, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_soften(float c, float animated, float reach);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_arc(float* u3, float* v3, float* out4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_tip(float* right3, float* fwd3, float r, float f, float* out4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_log(float* q4, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_exp(float* r3, float* out4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_two_bone(
        float* h3, float* k3, float* a3, float* t3, float* fwd3, float* outR1_4, float* outR2_4);

    internal static void AnimSmoothCd(ref float x, ref float v, float target, float dt, float time)
    {
        fixed (float* px = &x, pv = &v) cxrs_anim_smooth_cd(px, pv, target, dt, time);
    }

    internal static void AnimWobble(ref float x, ref float v, float omega, float zeta, float dt)
    {
        fixed (float* px = &x, pv = &v) cxrs_anim_wobble(px, pv, omega, zeta, dt);
    }

    internal static float AnimSoften(float c, float animated, float reach) => cxrs_anim_soften(c, animated, reach);

    internal static Quaternion AnimArc(Vector3 u, Vector3 v)
    {
        Quaternion r = default;
        cxrs_anim_arc((float*)&u, (float*)&v, (float*)&r);
        return r;
    }

    internal static Quaternion AnimTip(Vector3 right, Vector3 fwd, float r, float f)
    {
        Quaternion q = default;
        cxrs_anim_tip((float*)&right, (float*)&fwd, r, f, (float*)&q);
        return q;
    }

    internal static Vector3 AnimLog(Quaternion q)
    {
        Vector3 r = default;
        cxrs_anim_log((float*)&q, (float*)&r);
        return r;
    }

    internal static Quaternion AnimExp(Vector3 r)
    {
        Quaternion q = default;
        cxrs_anim_exp((float*)&r, (float*)&q);
        return q;
    }

    internal static bool AnimTwoBone(Vector3 h, Vector3 k, Vector3 a, Vector3 t, Vector3 fwd, out Quaternion r1, out Quaternion r2)
    {
        Quaternion q1 = default, q2 = default;
        bool ok = cxrs_anim_two_bone((float*)&h, (float*)&k, (float*)&a, (float*)&t, (float*)&fwd, (float*)&q1, (float*)&q2) != 0;
        r1 = q1;
        r2 = q2;
        return ok;
    }

    // ---- Crossfade & KeyCurves ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_crossfade_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_crossfade_ease(float w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_crossfade_weight(float w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_key_curves_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_key_position(
        float* times, int timesLen, float* values, int valuesLen, int n, float t, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_key_turn(
        float* times, int timesLen, float* values, int valuesLen, int n, float t, float* out4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_key_slope(float* d0, float h0, float* d1, float h1, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_key_spin(float* back, float hb, float* on, float ho, float* out3);

    internal static bool AnimCrossfadeInit(HookService hooks)
        => cxrs_anim_crossfade_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static float AnimCrossfadeEase(float w) => cxrs_anim_crossfade_ease(w);
    internal static float AnimCrossfadeWeight(float w) => cxrs_anim_crossfade_weight(w);

    internal static bool AnimKeyCurvesInit(HookService hooks)
        => cxrs_anim_key_curves_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool AnimKeyPosition(ReadOnlySpan<float> times, ReadOnlySpan<float> values, int n, float t, out Vector3 v)
    {
        Vector3 res = default;
        fixed (float* pt = times, pv = values)
        {
            if (cxrs_anim_key_position(pt, times.Length, pv, values.Length, n, t, (float*)&res) != 0)
            {
                v = res;
                return true;
            }
        }
        v = default;
        return false;
    }

    internal static bool AnimKeyTurn(ReadOnlySpan<float> times, ReadOnlySpan<float> values, int n, float t, out Quaternion q)
    {
        Quaternion res = default;
        fixed (float* pt = times, pv = values)
        {
            if (cxrs_anim_key_turn(pt, times.Length, pv, values.Length, n, t, (float*)&res) != 0)
            {
                q = res;
                return true;
            }
        }
        q = default;
        return false;
    }

    internal static Vector3 AnimKeySlope(Vector3 d0, float h0, Vector3 d1, float h1)
    {
        Vector3 res = default;
        cxrs_anim_key_slope((float*)&d0, h0, (float*)&d1, h1, (float*)&res);
        return res;
    }

    internal static Vector3 AnimKeySpin(Vector3 back, float hb, Vector3 on, float ho)
    {
        Vector3 res = default;
        cxrs_anim_key_spin((float*)&back, hb, (float*)&on, ho, (float*)&res);
        return res;
    }

    // ---- SceneRay ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_scene_ray_init(byte alloyOn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_scene_ray_set_db(byte dbOn, nuint worldCb, nuint castCb, nuint isTileCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_scene_ray_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_anim_scene_ray_world_scene();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_scene_ray_cast(
        nint scene, float* from3, float* to3, nint ignore, byte statics, float* outHit3, nint* outGob);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_scene_ray_is_placeable(nint gob);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_scene_ray_is_tile(nint gob);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_scene_ray_release();

    internal static void AnimSceneRayInit(bool alloyOn) => cxrs_anim_scene_ray_init(alloyOn ? (byte)1 : (byte)0);

    internal static void AnimSceneRaySetDb(bool dbOn, nuint worldCb, nuint castCb, nuint isTileCb)
        => cxrs_anim_scene_ray_set_db(dbOn ? (byte)1 : (byte)0, worldCb, castCb, isTileCb);

    internal static bool AnimSceneRayArmed() => cxrs_anim_scene_ray_armed() != 0;
    internal static IntPtr AnimSceneRayWorldScene() => cxrs_anim_scene_ray_world_scene();

    internal static bool AnimSceneRayCast(
        IntPtr scene, Vector3 from, Vector3 to, IntPtr ignore, out Vector3 hit, out IntPtr gob, bool statics)
    {
        Vector3 h = default;
        nint g = 0;
        bool ok = cxrs_anim_scene_ray_cast(
            scene, (float*)&from, (float*)&to, ignore, statics ? (byte)1 : (byte)0, (float*)&h, &g) != 0;
        hit = h;
        gob = g;
        return ok;
    }

    internal static bool AnimSceneRayIsPlaceable(IntPtr gob) => cxrs_anim_scene_ray_is_placeable(gob) != 0;
    internal static bool AnimSceneRayIsTile(IntPtr gob) => cxrs_anim_scene_ray_is_tile(gob) != 0;
    internal static void AnimSceneRayRelease() => cxrs_anim_scene_ray_release();

    // ---- RigMap ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_rig_init();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_anim_rig_cache_gen();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_rig_set_db(byte dbOn, nuint keyCb, nuint chainCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_rig_appearance(nint creature);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_rig_key(byte* ptr, int len, ulong* outLo, ulong* outHi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_anim_rig_head(int row, byte* outBuf, nuint cap, byte* outCacheable);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_anim_rig_of(nint body, int row, byte db, byte* outBuf, nuint cap, byte* outCacheable);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_rig_swap_rows(
        byte* packedPtr, nuint packedLen, byte hasRows, byte** outPrevPtr, nuint* outPrevLen, byte* outHasPrev);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_free_bytes(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_rig_cell(
        nint table, int row, byte* colPtr, nuint colLen, byte** outPtr, nuint* outLen);

    internal static nuint AnimWriteLines(List<string> chain, byte* outBuf, nuint cap)
    {
        int pos = 0;
        for (int i = 0; i < chain.Count; i++)
        {
            byte[] b = Encoding.Latin1.GetBytes(chain[i]);
            if (i > 0 && pos < (int)cap) outBuf[pos++] = (byte)'\n';
            int take = Math.Min(b.Length, Math.Max(0, (int)cap - pos));
            Marshal.Copy(b, 0, (IntPtr)(outBuf + pos), take);
            pos += take;
        }
        return (nuint)pos;
    }

    internal static void AnimRigInit() => cxrs_anim_rig_init();
    internal static ulong AnimRigCacheGen() => cxrs_anim_rig_cache_gen();

    internal static void AnimRigSetDb(bool dbOn, nuint keyCb, nuint chainCb)
        => cxrs_anim_rig_set_db(dbOn ? (byte)1 : (byte)0, keyCb, chainCb);

    internal static int AnimRigAppearance(IntPtr creature) => cxrs_anim_rig_appearance(creature);

    internal static string? AnimRigCell(IntPtr table, int row, string column)
    {
        if (table == IntPtr.Zero || string.IsNullOrEmpty(column)) return null;
        byte[] col = Encoding.UTF8.GetBytes(column);
        byte* ptr = null;
        nuint len = 0;
        byte ok;
        fixed (byte* p = col)
            ok = cxrs_anim_rig_cell(table, row, p, (nuint)col.Length, &ptr, &len);
        if (ok == 0 || ptr == null || len == 0)
        {
            if (ptr != null) cxrs_anim_free_bytes(ptr, len);
            return null;
        }
        try { return Encoding.UTF8.GetString(ptr, (int)len); }
        finally { cxrs_anim_free_bytes(ptr, len); }
    }

    internal static (ulong Lo, ulong Hi) AnimRigKey(byte* s)
    {
        ulong lo = 0, hi = 0;
        cxrs_anim_rig_key(s, -1, &lo, &hi);
        return (lo, hi);
    }

    internal static (ulong Lo, ulong Hi) AnimRigKey(string s)
    {
        ulong lo = 0, hi = 0;
        byte* buf = stackalloc byte[16];
        int n = Math.Min(16, s.Length);
        for (int i = 0; i < n; i++) buf[i] = (byte)s[i];
        cxrs_anim_rig_key(buf, n, &lo, &hi);
        return (lo, hi);
    }

    internal static string AnimRigHeadText(int row, out bool cacheable)
    {
        byte* buf = stackalloc byte[128];
        byte c = 0;
        nuint n = cxrs_anim_rig_head(row, buf, 128, &c);
        cacheable = c != 0;
        if ((int)n <= 128) return Encoding.Latin1.GetString(buf, (int)n);
        byte[] big = new byte[(int)n];
        fixed (byte* p = big) cxrs_anim_rig_head(row, p, n, &c);
        cacheable = c != 0;
        return Encoding.Latin1.GetString(big);
    }

    internal static string AnimRigOfPacked(IntPtr body, int row, bool db, out bool cacheable)
    {
        byte dbFlag = db ? (byte)1 : (byte)0;
        byte* buf = stackalloc byte[512];
        byte c = 0;
        nuint n = cxrs_anim_rig_of(body, row, dbFlag, buf, 512, &c);
        cacheable = c != 0;
        if ((int)n <= 512) return Encoding.Latin1.GetString(buf, (int)n);
        byte[] big = new byte[(int)n];
        fixed (byte* p = big) cxrs_anim_rig_of(body, row, dbFlag, p, n, &c);
        cacheable = c != 0;
        return Encoding.Latin1.GetString(big);
    }

    internal static byte[]? AnimRigSwapRowsRaw(ReadOnlySpan<byte> packed, bool hasRows)
    {
        byte* prevPtr = null;
        nuint prevLen = 0;
        byte hasPrev = 0;
        fixed (byte* p = packed)
        {
            cxrs_anim_rig_swap_rows(
                hasRows ? p : null, (nuint)packed.Length, hasRows ? (byte)1 : (byte)0,
                &prevPtr, &prevLen, &hasPrev);
        }
        try
        {
            if (hasPrev == 0) return null;
            return prevLen == 0 ? Array.Empty<byte>() : new ReadOnlySpan<byte>(prevPtr, (int)prevLen).ToArray();
        }
        finally
        {
            if (prevPtr != null) cxrs_anim_free_bytes(prevPtr, prevLen);
        }
    }

    // ---- Diagonal / Footfall / UpperBody ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_set_callbacks(
        nuint swapsCb, nuint weatherFootstepCb, nuint upperHitCb, nuint gobOfCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_diagonal_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_diagonal_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_diagonal_swapped();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_diagonal_set_swapped(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ushort cxrs_anim_diagonal_straight(ushort anim);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_diagonal_played(int anim, byte swapped);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_diagonal_target(int anim, byte swapped, float fwd, float side);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_diagonal_lag(float turn, float step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_diagonal_walked(float step, byte moving, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_diagonal_step_time(byte present, float rate, float length);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_diagonal_ease(
        float* turn, float* v, float target, byte snap, float dt, float stepTime);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_footfall_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_footfall_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_footfall_steps();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_footfall_set_steps(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_footfall_due(float* since, byte touched, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_footfall_play(nint creature);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_upper_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_upper_ready();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_upper_looked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_set_looked(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_add_looked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_upper_aimed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_set_aimed(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_upper_hits();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_set_hits(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_upper_magnitude(int damage, byte crit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_launch(
        float* push3, float* fwd3, float* right3, float peak, float* out2);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_lean_target(
        float speed, float yawRate, float accel, float slope, byte moving, float* travel2, float* out2);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_rotations(
        float* lean2, float aimPitch, float aimW, float* hit2, byte gated, float* outTorso2, float* outNeck2);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_upper_look_excess(float* q4, float* outYaw, float* outPitch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_turn_quat(
        float* up3, float* side3, float yaw, float pitch, float* out4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_upper_is_attack(int anim);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_upper_aim_pitch_vanilla(
        nint creature, float* rootW3, float hip, float scale, float* outPitch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_upper_clamp_hit(float* hit2);

    internal static void AnimSetCallbacks(nuint swapsCb, nuint weatherFootstepCb, nuint upperHitCb, nuint gobOfCb)
        => cxrs_anim_set_callbacks(swapsCb, weatherFootstepCb, upperHitCb, gobOfCb);

    internal static bool AnimDiagonalInit(HookService hooks)
        => cxrs_anim_diagonal_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool AnimDiagonalHooked() => cxrs_anim_diagonal_hooked() != 0;
    internal static int AnimDiagonalSwapped() => cxrs_anim_diagonal_swapped();
    internal static void AnimDiagonalSetSwapped(int v) => cxrs_anim_diagonal_set_swapped(v);
    internal static ushort AnimDiagonalStraight(ushort anim) => cxrs_anim_diagonal_straight(anim);
    internal static int AnimDiagonalPlayed(int anim, bool swapped) => cxrs_anim_diagonal_played(anim, swapped ? (byte)1 : (byte)0);
    internal static float AnimDiagonalTarget(int anim, bool swapped, float fwd, float side)
        => cxrs_anim_diagonal_target(anim, swapped ? (byte)1 : (byte)0, fwd, side);
    internal static float AnimDiagonalLag(float turn, float step) => cxrs_anim_diagonal_lag(turn, step);
    internal static float AnimDiagonalWalked(float step, bool moving, float dt)
        => cxrs_anim_diagonal_walked(step, moving ? (byte)1 : (byte)0, dt);
    internal static float AnimDiagonalStepTime(bool present, float rate, float length)
        => cxrs_anim_diagonal_step_time(present ? (byte)1 : (byte)0, rate, length);

    internal static void AnimDiagonalEase(ref float turn, ref float v, float target, bool snap, float dt, float stepTime)
    {
        fixed (float* pt = &turn, pv = &v)
            cxrs_anim_diagonal_ease(pt, pv, target, snap ? (byte)1 : (byte)0, dt, stepTime);
    }

    internal static bool AnimFootfallInit(HookService hooks)
        => cxrs_anim_footfall_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;
    internal static bool AnimFootfallArmed() => cxrs_anim_footfall_armed() != 0;
    internal static int AnimFootfallSteps() => cxrs_anim_footfall_steps();
    internal static void AnimFootfallSetSteps(int v) => cxrs_anim_footfall_set_steps(v);

    internal static bool AnimFootfallDue(ref float since, bool touched, float dt)
    {
        fixed (float* ps = &since)
            return cxrs_anim_footfall_due(ps, touched ? (byte)1 : (byte)0, dt) != 0;
    }

    internal static bool AnimFootfallPlay(IntPtr creature) => cxrs_anim_footfall_play(creature) != 0;

    internal static bool AnimUpperInit(HookService hooks)
        => cxrs_anim_upper_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;
    internal static bool AnimUpperReady() => cxrs_anim_upper_ready() != 0;
    internal static int AnimUpperLooked() => cxrs_anim_upper_looked();
    internal static void AnimUpperSetLooked(int v) => cxrs_anim_upper_set_looked(v);
    internal static void AnimUpperAddLooked() => cxrs_anim_upper_add_looked();
    internal static int AnimUpperAimed() => cxrs_anim_upper_aimed();
    internal static void AnimUpperSetAimed(int v) => cxrs_anim_upper_set_aimed(v);
    internal static int AnimUpperHits() => cxrs_anim_upper_hits();
    internal static void AnimUpperSetHits(int v) => cxrs_anim_upper_set_hits(v);
    internal static float AnimUpperMagnitude(int damage, bool crit)
        => cxrs_anim_upper_magnitude(damage, crit ? (byte)1 : (byte)0);

    internal static Vector2 AnimUpperLaunch(Vector3 push, Vector3 fwd, Vector3 right, float peak)
    {
        Vector2 res = default;
        cxrs_anim_upper_launch((float*)&push, (float*)&fwd, (float*)&right, peak, (float*)&res);
        return res;
    }

    internal static Vector2 AnimUpperLeanTarget(float speed, float yawRate, float accel, float slope, bool moving, Vector2 travel)
    {
        Vector2 res = default;
        cxrs_anim_upper_lean_target(speed, yawRate, accel, slope, moving ? (byte)1 : (byte)0, (float*)&travel, (float*)&res);
        return res;
    }

    internal static void AnimUpperRotations(
        Vector2 lean, float aimPitch, float aimW, Vector2 hit, bool gated, out Vector2 torso, out Vector2 neck)
    {
        Vector2 t = default, n = default;
        cxrs_anim_upper_rotations((float*)&lean, aimPitch, aimW, (float*)&hit, gated ? (byte)1 : (byte)0, (float*)&t, (float*)&n);
        torso = t;
        neck = n;
    }

    internal static bool AnimUpperLookExcess(Quaternion q, out float yaw, out float pitch)
    {
        float y = 0, p = 0;
        bool ok = cxrs_anim_upper_look_excess((float*)&q, &y, &p) != 0;
        yaw = y;
        pitch = p;
        return ok;
    }

    internal static Quaternion AnimUpperTurnQuat(Vector3 up, Vector3 side, float yaw, float pitch)
    {
        Quaternion q = default;
        cxrs_anim_upper_turn_quat((float*)&up, (float*)&side, yaw, pitch, (float*)&q);
        return q;
    }

    internal static bool AnimUpperIsAttack(int anim) => cxrs_anim_upper_is_attack(anim) != 0;

    internal static bool AnimUpperAimPitchVanilla(IntPtr creature, Vector3 rootW, float hip, float scale, out float pitch)
    {
        float p = 0;
        bool ok = cxrs_anim_upper_aim_pitch_vanilla(creature, (float*)&rootW, hip, scale, &p) != 0;
        pitch = p;
        return ok;
    }

    internal static void AnimUpperClampHit(ref Vector2 hit)
    {
        fixed (Vector2* ph = &hit) cxrs_anim_upper_clamp_hit((float*)ph);
    }

    // ---- Slice 4B: Gait*, Weight, Mass, Skating, Transition, Follow, FootPlacement, Stride*, Settle, Legs* ----

    [StructLayout(LayoutKind.Sequential)]
    internal struct AnimLegLayoutInfo
    {
        public int LegKnobsSize;
        public int FloorSampleSize;
        public int FootFloorSize;
        public int LegWalkSize;
        public int LegFrameSize;
        public int AheadSize;
        public int LegPoseSize;
        public int FootingSize;
        public int HoldLimitsSize;
        public int LegStateSize;
        public int FeetSize;
        public int FrameWalkOff;
        public int FrameFloorROff;
        public int PoseYawROff;
        public int StateFootingROff;
        public int StateSettleStageOff;
        public int StateClimbAOff;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_gait_clip_analyse(
        float* r3, float* l3, float* hip3, int len, float legLength, float length, void* outData);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_gait_clip_contact(void* data, byte right, float phase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_gait_clip_swing(void* data, byte right, float phase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_gait_clip_has_footsteps(byte* packedPtr, nuint packedLen, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_gait_clip_synthetic(float hipZ, float floor, float speed, float lift, void* outData);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_gait_clip_synthetic_foot(
        float phase, float x, float floor, float speed, float lift, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_foot_floor_combine(void* ff, float tol, void* outSample);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_foot_floor_disagree(void* a, void* b, float tol);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_skating_is_shuffle(int anim);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_skating_speed_gap(float gap, uint ms, float measured);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_skating_speed_engine(nint creature, float measured);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_gait_accel(float speed, float was, uint ms);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_gait_rate(int anim, nint creature);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_gait_remaining(nint creature);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_gait_read_creature(
        nint creature, int anim, byte* outMode, float* outSpeed, float* outFactor, uint* outMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_weight_cue(byte gait, float accel, float gaitAccelVal, byte reset, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_mass_loaded();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_mass_set_loaded(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_mass_load(float accel, float lift);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_mass_settle(float* x, float* v, float target, float hz, float zeta, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_mass_chest(float* lean2, float* v2, float* target2, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_mass_advance(void* s, float cue, float rise, float scale, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_mass_step(
        void* s, float cue, float rise, float scale, byte on, byte gated, byte snap, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_transition_blends();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_transition_set_blends(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_transition_add_blend();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_transition_movement(int anim);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_transition_step_params(float blendT, float dt, float* outW, float* outDecay);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_transition_step_bone(
        byte blending, byte same, float dt, float w, float decay,
        float* eXyzw4, float* srcWxyz4, float* srcSpin3, float* outWxyz4, float* spin3, float* outWriteXyzw4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_follow_trailed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_follow_set_trailed(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_follow_add_trailed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_follow_advance(
        float* spin3, float* accel3, byte live, byte reset, float dt,
        float* torsoSpin3, float* armR3, float* armRv3, float* armL3, float* armLv3, float* followW, float* followWv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_follow_trail(
        float* x3, float* v3, float* dw3, float* accel3, float* pivot3, float* hang3, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_follow_steady(float* q4, float* v3, float* pose4, float dt, float* outLag3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_follow_in_world(float* lag3, float* fwd3, float* right3, float* out4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_fp_rays();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_fp_set_rays(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_fp_tile();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_fp_set_tile(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_fp_placeable();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_fp_set_placeable(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_fp_stairs();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_fp_set_stairs(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_fp_ease(void* s, void* f, void* p, void* outFeet);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_fp_swing_target(float under, float land, float u);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_fp_weight(float* grade, float* moving, float* moved3, float dt, float scale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_fp_tilt(float* fwd3, float* right3, float f, float s, float* out4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_fp_floor_offset(
        nint scene, nint selfGob, float* ankle3, float refZ, float max, float* outOff);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_locked_time(
        float own, float ownLength, float body, float bodyLength, float lead, byte looping);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_add_strided();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_add_synced();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_add_unlocked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_period(
        int frames, float* outStrided, float* outSynced, float* outUnlocked);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_dropped(float drop);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_add_matched();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_add_started();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_period(
        int frames, int walks, int others, byte** outPtr, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_step(void* s, void* f, void* p, float* outDr3, float* outDl3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_warp_ratio(byte paced, float speed, float clipSpeed, float rate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_stride_warp_begun(float time, float rate, float length);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_warp_played(byte on, float u, byte back);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_warp_matched(float phase, float oldDown, float newDown);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_warp_start(byte rightInFront, float downR, float downL);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_warp_start_back(byte rightInFront, float upR, float upL);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_warp_seconds_to(float phase, float down, float length, float rate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_stride_warp_rate_share(float k, float engine);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_pace(float k, float* outRate, float* outStride);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_ankle(
        float* a3, float* hip3, float* dir3, float floor, float stride, float w, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_stride_warp_rebase(void* f, float u);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_anim_settle_steps();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_settle_set_steps(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_settle_fade(float blend, float blendTime, byte isNull);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_settle_wants(void* s, byte loco, byte standing, float yawRate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_settle_feet(
        void* s, byte on, byte loco, float* rAnkle3, float* lAnkle3, float* rStance3, float* lStance3,
        float fade, byte standing, float yawRate, float scale, float dt, float* outDr3, float* outDl3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_settle_stop(void* s);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_settle_arc(float* from3, float* ankle3, float u, float lift, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_diagonal_step(void* s, void* f);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_layout_info(AnimLegLayoutInfo* outInfo);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_step(void* s, void* f, void* p);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_turn(void* s, void* f, void* p);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_stride(void* s, void* f, void* p);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_place(void* s, void* f, void* p);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_spread(float floor, float lift, float* offR, float* offL);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_legs_placing(void* f);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_legs_tilting(void* f);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_targets(
        void* f, void* p, byte* outHr, float* outTr, byte* outHl, float* outTl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_axes(float* adj4, float* outFwd3, float* outFwdH3, float* outRight3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_legs_gap(float unseen, float moved, float turned, float scale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_legs_stretch(void* f, void* p, byte right);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_legs_pelvis(void* s, void* f, void* p, float upR, float upL);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_anim_legs_need(float* d3, float reach, float cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_lift(void* f, float u);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_aim(
        void* f, float* p3, float* origin3, float* vel2, float* legs3, float u, float scale, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_legs_hold(
        void* f, byte on, float u, float* p3, float heading, void* r, float dt, float* aim3,
        float* outYaw, byte* outDown, byte* outLet, float* outOff3);

    internal static AnimLegLayoutInfo AnimLegsLayout()
    {
        AnimLegLayoutInfo info = default;
        cxrs_anim_legs_layout_info(&info);
        return info;
    }

    internal static void AnimGaitClipAnalyse(
        ReadOnlySpan<Vector3> r, ReadOnlySpan<Vector3> l, ReadOnlySpan<Vector3> hip,
        float legLength, float length, void* outData)
    {
        fixed (Vector3* pr = r, pl = l, ph = hip)
            cxrs_anim_gait_clip_analyse((float*)pr, (float*)pl, (float*)ph, r.Length, legLength, length, outData);
    }

    internal static bool AnimGaitClipContact(void* data, bool right, float phase)
        => cxrs_anim_gait_clip_contact(data, right ? (byte)1 : (byte)0, phase) != 0;

    internal static float AnimGaitClipSwing(void* data, bool right, float phase)
        => cxrs_anim_gait_clip_swing(data, right ? (byte)1 : (byte)0, phase);

    internal static bool AnimGaitClipHasFootsteps(byte* ptr, int len, int count)
        => cxrs_anim_gait_clip_has_footsteps(ptr, (nuint)len, (nuint)count) != 0;

    internal static void AnimGaitClipSynthetic(float hipZ, float floor, float speed, float lift, void* outData)
        => cxrs_anim_gait_clip_synthetic(hipZ, floor, speed, lift, outData);

    internal static Vector3 AnimGaitClipSyntheticFoot(float phase, float x, float floor, float speed, float lift)
    {
        Vector3 v = default;
        cxrs_anim_gait_clip_synthetic_foot(phase, x, floor, speed, lift, (float*)&v);
        return v;
    }

    internal static void AnimFootFloorCombine(void* ff, float tol, void* outSample)
        => cxrs_anim_foot_floor_combine(ff, tol, outSample);

    internal static bool AnimFootFloorDisagree(void* a, void* b, float tol)
        => cxrs_anim_foot_floor_disagree(a, b, tol) != 0;

    internal static bool AnimSkatingIsShuffle(int anim) => cxrs_anim_skating_is_shuffle(anim) != 0;
    internal static float AnimSkatingSpeed(float gap, uint ms, float measured) => cxrs_anim_skating_speed_gap(gap, ms, measured);
    internal static float AnimSkatingSpeed(IntPtr creature, float measured) => cxrs_anim_skating_speed_engine(creature, measured);

    internal static float AnimGaitAccel(float speed, float was, uint ms) => cxrs_anim_gait_accel(speed, was, ms);
    internal static float AnimGaitRate(int anim, IntPtr creature) => cxrs_anim_gait_rate(anim, creature);
    internal static float AnimGaitRemaining(IntPtr creature) => cxrs_anim_gait_remaining(creature);

    internal static bool AnimGaitReadCreature(
        IntPtr creature, int anim, out byte mode, out float speed, out float factor, out uint ms)
    {
        byte m = 0; float s = 0, f = 0; uint st = 0;
        bool valid = cxrs_anim_gait_read_creature(creature, anim, &m, &s, &f, &st) != 0;
        mode = m; speed = s; factor = f; ms = st;
        return valid;
    }

    internal static float AnimWeightCue(byte gait, float accel, float gaitAccelVal, bool reset, float dt)
        => cxrs_anim_weight_cue(gait, accel, gaitAccelVal, reset ? (byte)1 : (byte)0, dt);

    internal static int AnimMassLoaded() => cxrs_anim_mass_loaded();
    internal static void AnimMassSetLoaded(int v) => cxrs_anim_mass_set_loaded(v);
    internal static float AnimMassLoad(float accel, float lift) => cxrs_anim_mass_load(accel, lift);

    internal static void AnimMassSettle(ref float x, ref float v, float target, float hz, float zeta, float dt)
    {
        fixed (float* px = &x, pv = &v) cxrs_anim_mass_settle(px, pv, target, hz, zeta, dt);
    }

    internal static void AnimMassChest(ref Vector2 lean, ref Vector2 v, Vector2 target, float dt)
    {
        fixed (Vector2* pl = &lean, pv = &v) cxrs_anim_mass_chest((float*)pl, (float*)pv, (float*)&target, dt);
    }

    internal static float AnimMassAdvance(void* s, float cue, float rise, float scale, float dt)
        => cxrs_anim_mass_advance(s, cue, rise, scale, dt);

    internal static float AnimMassStep(
        void* s, float cue, float rise, float scale, bool on, bool gated, bool snap, float dt)
        => cxrs_anim_mass_step(s, cue, rise, scale, on ? (byte)1 : (byte)0, gated ? (byte)1 : (byte)0, snap ? (byte)1 : (byte)0, dt);

    internal static int AnimTransitionBlends() => cxrs_anim_transition_blends();
    internal static void AnimTransitionSetBlends(int v) => cxrs_anim_transition_set_blends(v);
    internal static void AnimTransitionAddBlend() => cxrs_anim_transition_add_blend();
    internal static bool AnimTransitionMovement(int anim) => cxrs_anim_transition_movement(anim) != 0;

    internal static void AnimTransitionStepParams(float blendT, float dt, out float w, out float decay)
    {
        float ww = 0, dd = 0;
        cxrs_anim_transition_step_params(blendT, dt, &ww, &dd);
        w = ww; decay = dd;
    }

    internal static bool AnimTransitionStepBone(
        bool blending, bool same, float dt, float w, float decay,
        Quaternion e, float* srcWxyz, Vector3* srcSpin, float* outWxyz, Vector3* spin, out Quaternion writeQ)
    {
        Quaternion q = default;
        bool write = cxrs_anim_transition_step_bone(
            blending ? (byte)1 : (byte)0, same ? (byte)1 : (byte)0, dt, w, decay,
            (float*)&e, srcWxyz, (float*)srcSpin, outWxyz, (float*)spin, (float*)&q) != 0;
        writeQ = q;
        return write;
    }

    internal static int AnimFollowTrailed() => cxrs_anim_follow_trailed();
    internal static void AnimFollowSetTrailed(int v) => cxrs_anim_follow_set_trailed(v);
    internal static void AnimFollowAddTrailed() => cxrs_anim_follow_add_trailed();

    internal static void AnimFollowAdvance(
        Vector3 spin, Vector3 accel, bool live, bool reset, float dt,
        ref Vector3 torsoSpin, ref Vector3 armR, ref Vector3 armRv, ref Vector3 armL, ref Vector3 armLv,
        ref float followW, ref float followWv)
    {
        fixed (Vector3* pts = &torsoSpin, par = &armR, parv = &armRv, pal = &armL, palv = &armLv)
        fixed (float* pfw = &followW, pfwv = &followWv)
        {
            cxrs_anim_follow_advance(
                (float*)&spin, (float*)&accel, live ? (byte)1 : (byte)0, reset ? (byte)1 : (byte)0, dt,
                (float*)pts, (float*)par, (float*)parv, (float*)pal, (float*)palv, pfw, pfwv);
        }
    }

    internal static void AnimFollowTrail(
        ref Vector3 x, ref Vector3 v, Vector3 dw, Vector3 accel, Vector3 pivot, Vector3 hang, float dt)
    {
        fixed (Vector3* px = &x, pv = &v)
            cxrs_anim_follow_trail((float*)px, (float*)pv, (float*)&dw, (float*)&accel, (float*)&pivot, (float*)&hang, dt);
    }

    internal static Vector3 AnimFollowSteady(ref Quaternion q, ref Vector3 v, Quaternion pose, float dt)
    {
        Vector3 lag = default;
        fixed (Quaternion* pq = &q)
        fixed (Vector3* pv = &v)
            cxrs_anim_follow_steady((float*)pq, (float*)pv, (float*)&pose, dt, (float*)&lag);
        return lag;
    }

    internal static Quaternion AnimFollowInWorld(Vector3 lag, Vector3 fwdH, Vector3 right)
    {
        Quaternion q = default;
        cxrs_anim_follow_in_world((float*)&lag, (float*)&fwdH, (float*)&right, (float*)&q);
        return q;
    }

    internal static int AnimFpRays() => cxrs_anim_fp_rays();
    internal static void AnimFpSetRays(int v) => cxrs_anim_fp_set_rays(v);
    internal static int AnimFpTile() => cxrs_anim_fp_tile();
    internal static void AnimFpSetTile(int v) => cxrs_anim_fp_set_tile(v);
    internal static int AnimFpPlaceable() => cxrs_anim_fp_placeable();
    internal static void AnimFpSetPlaceable(int v) => cxrs_anim_fp_set_placeable(v);
    internal static int AnimFpStairs() => cxrs_anim_fp_stairs();
    internal static void AnimFpSetStairs(int v) => cxrs_anim_fp_set_stairs(v);

    internal static void AnimFpEase(void* s, void* f, void* p, void* outFeet)
        => cxrs_anim_fp_ease(s, f, p, outFeet);

    internal static float AnimFpSwingTarget(float under, float land, float u) => cxrs_anim_fp_swing_target(under, land, u);

    internal static float AnimFpWeight(ref float grade, ref float moving, Vector3 moved, float dt, float scale)
    {
        fixed (float* pg = &grade, pm = &moving) return cxrs_anim_fp_weight(pg, pm, (float*)&moved, dt, scale);
    }

    internal static Quaternion AnimFpTilt(Vector3 fwd, Vector3 right, float f, float s)
    {
        Quaternion q = default;
        cxrs_anim_fp_tilt((float*)&fwd, (float*)&right, f, s, (float*)&q);
        return q;
    }

    internal static bool AnimFpFloorOffset(IntPtr scene, IntPtr selfGob, Vector3 ankle, float refZ, float max, out float off)
    {
        float o = 0;
        bool ok = cxrs_anim_fp_floor_offset(scene, selfGob, (float*)&ankle, refZ, max, &o) != 0;
        off = o;
        return ok;
    }

    internal static float AnimStrideLockedTime(float own, float ownLength, float body, float bodyLength, float lead, bool looping)
        => cxrs_anim_stride_locked_time(own, ownLength, body, bodyLength, lead, looping ? (byte)1 : (byte)0);

    internal static void AnimStrideAddStrided() => cxrs_anim_stride_add_strided();
    internal static void AnimStrideAddSynced() => cxrs_anim_stride_add_synced();
    internal static void AnimStrideAddUnlocked() => cxrs_anim_stride_add_unlocked();

    internal static (float Strided, float Synced, float Unlocked) AnimStridePeriod(int frames)
    {
        float a = 0, b = 0, c = 0;
        cxrs_anim_stride_period(frames, &a, &b, &c);
        return (a, b, c);
    }

    internal static void AnimStrideWarpDropped(float drop) => cxrs_anim_stride_warp_dropped(drop);
    internal static void AnimStrideWarpAddMatched() => cxrs_anim_stride_warp_add_matched();
    internal static void AnimStrideWarpAddStarted() => cxrs_anim_stride_warp_add_started();

    internal static string AnimStrideWarpPeriod(int frames, int walks, int others)
    {
        byte* ptr = null;
        nuint len = 0;
        cxrs_anim_stride_warp_period(frames, walks, others, &ptr, &len);
        if (ptr == null) return "";
        try { return Encoding.UTF8.GetString(ptr, (int)len); }
        finally { cxrs_anim_free_bytes(ptr, len); }
    }

    internal static void AnimStrideWarpStep(void* s, void* f, void* p, out Vector3 dR, out Vector3 dL)
    {
        Vector3 r = default, l = default;
        cxrs_anim_stride_warp_step(s, f, p, (float*)&r, (float*)&l);
        dR = r; dL = l;
    }

    internal static float AnimStrideWarpRatio(bool paced, float speed, float clipSpeed, float rate)
        => cxrs_anim_stride_warp_ratio(paced ? (byte)1 : (byte)0, speed, clipSpeed, rate);

    internal static bool AnimStrideWarpBegun(float time, float rate, float length)
        => cxrs_anim_stride_warp_begun(time, rate, length) != 0;

    internal static float AnimStrideWarpPlayed(bool on, float u, bool back)
        => cxrs_anim_stride_warp_played(on ? (byte)1 : (byte)0, u, back ? (byte)1 : (byte)0);

    internal static float AnimStrideWarpMatched(float phase, float oldDown, float newDown)
        => cxrs_anim_stride_warp_matched(phase, oldDown, newDown);

    internal static float AnimStrideWarpStart(bool rightInFront, float downR, float downL)
        => cxrs_anim_stride_warp_start(rightInFront ? (byte)1 : (byte)0, downR, downL);

    internal static float AnimStrideWarpStartBack(bool rightInFront, float upR, float upL)
        => cxrs_anim_stride_warp_start_back(rightInFront ? (byte)1 : (byte)0, upR, upL);

    internal static float AnimStrideWarpSecondsTo(float phase, float down, float length, float rate)
        => cxrs_anim_stride_warp_seconds_to(phase, down, length, rate);

    internal static float AnimStrideWarpRateShare(float k, float engine) => cxrs_anim_stride_warp_rate_share(k, engine);

    internal static (float Rate, float Stride) AnimStrideWarpPace(float k)
    {
        float r = 0, s = 0;
        cxrs_anim_stride_warp_pace(k, &r, &s);
        return (r, s);
    }

    internal static Vector3 AnimStrideWarpAnkle(Vector3 a, Vector3 hip, Vector3 dir, float floor, float stride, float w)
    {
        Vector3 o = default;
        cxrs_anim_stride_warp_ankle((float*)&a, (float*)&hip, (float*)&dir, floor, stride, w, (float*)&o);
        return o;
    }

    internal static void AnimStrideWarpRebase(void* f, float u) => cxrs_anim_stride_warp_rebase(f, u);

    internal static int AnimSettleSteps() => cxrs_anim_settle_steps();
    internal static void AnimSettleSetSteps(int v) => cxrs_anim_settle_set_steps(v);

    internal static float AnimSettleFade(float blend, float blendTime, bool isNull)
        => cxrs_anim_settle_fade(blend, blendTime, isNull ? (byte)1 : (byte)0);

    internal static bool AnimSettleWants(void* s, bool loco, bool standing, float yawRate)
        => cxrs_anim_settle_wants(s, loco ? (byte)1 : (byte)0, standing ? (byte)1 : (byte)0, yawRate) != 0;

    internal static void AnimSettleFeet(
        void* s, bool on, bool loco, Vector3 rAnkle, Vector3 lAnkle, Vector3 rStance, Vector3 lStance,
        float fade, bool standing, float yawRate, float scale, float dt, out Vector3 dr, out Vector3 dl)
    {
        Vector3 r = default, l = default;
        cxrs_anim_settle_feet(
            s, on ? (byte)1 : (byte)0, loco ? (byte)1 : (byte)0,
            (float*)&rAnkle, (float*)&lAnkle, (float*)&rStance, (float*)&lStance,
            fade, standing ? (byte)1 : (byte)0, yawRate, scale, dt, (float*)&r, (float*)&l);
        dr = r; dl = l;
    }

    internal static void AnimSettleStop(void* s) => cxrs_anim_settle_stop(s);

    internal static Vector3 AnimSettleArc(Vector3 from, Vector3 ankle, float u, float lift)
    {
        Vector3 o = default;
        cxrs_anim_settle_arc((float*)&from, (float*)&ankle, u, lift, (float*)&o);
        return o;
    }

    internal static bool AnimDiagonalStep(void* s, void* f) => cxrs_anim_diagonal_step(s, f) != 0;

    internal static void AnimLegsStep(void* s, void* f, void* p) => cxrs_anim_legs_step(s, f, p);
    internal static void AnimLegsTurn(void* s, void* f, void* p) => cxrs_anim_legs_turn(s, f, p);
    internal static void AnimLegsStride(void* s, void* f, void* p) => cxrs_anim_legs_stride(s, f, p);
    internal static void AnimLegsPlace(void* s, void* f, void* p) => cxrs_anim_legs_place(s, f, p);

    internal static void AnimLegsSpread(float floor, float lift, ref float offR, ref float offL)
    {
        fixed (float* pr = &offR, pl = &offL) cxrs_anim_legs_spread(floor, lift, pr, pl);
    }

    internal static bool AnimLegsPlacing(void* f) => cxrs_anim_legs_placing(f) != 0;
    internal static bool AnimLegsTilting(void* f) => cxrs_anim_legs_tilting(f) != 0;

    internal static void AnimLegsTargets(void* f, void* p, out bool hr, out float tr, out bool hl, out float tl)
    {
        byte r = 0, l = 0; float vr = 0, vl = 0;
        cxrs_anim_legs_targets(f, p, &r, &vr, &l, &vl);
        hr = r != 0; tr = vr; hl = l != 0; tl = vl;
    }

    internal static void AnimLegsAxes(Quaternion adj, out Vector3 fwd, out Vector3 fwdH, out Vector3 right)
    {
        Vector3 a = default, b = default, c = default;
        cxrs_anim_legs_axes((float*)&adj, (float*)&a, (float*)&b, (float*)&c);
        fwd = a; fwdH = b; right = c;
    }

    internal static bool AnimLegsGap(float unseen, float moved, float turned, float scale)
        => cxrs_anim_legs_gap(unseen, moved, turned, scale) != 0;

    internal static float AnimLegsStretch(void* f, void* p, bool right)
        => cxrs_anim_legs_stretch(f, p, right ? (byte)1 : (byte)0);

    internal static float AnimLegsPelvis(void* s, void* f, void* p, float upR, float upL)
        => cxrs_anim_legs_pelvis(s, f, p, upR, upL);

    internal static float AnimLegsNeed(Vector3 d, float reach, float cap)
        => cxrs_anim_legs_need((float*)&d, reach, cap);

    internal static void AnimLegsLift(void* f, float u) => cxrs_anim_legs_lift(f, u);

    internal static Vector3 AnimLegsAim(void* f, Vector3 p, Vector3 origin, Vector2 vel, Vector3 legs, float u, float scale)
    {
        Vector3 o = default;
        cxrs_anim_legs_aim(f, (float*)&p, (float*)&origin, (float*)&vel, (float*)&legs, u, scale, (float*)&o);
        return o;
    }

    internal static Vector3 AnimLegsHold(
        void* f, bool on, float u, Vector3 p, float heading, void* r, float dt, Vector3 aim,
        out float yaw, out bool down, out bool let)
    {
        float y = 0; byte d = 0, l = 0; Vector3 off = default;
        cxrs_anim_legs_hold(f, on ? (byte)1 : (byte)0, u, (float*)&p, heading, r, dt, (float*)&aim, &y, &d, &l, (float*)&off);
        yaw = y; down = d != 0; let = l != 0;
        return off;
    }

    // ---- Slice 4C: PartWorldVanilla & PoseService runtime ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_part_world_vanilla(nint part, float* outPos3, float* outQ4);

    internal static bool AnimPartWorldVanilla(IntPtr part, out Vector3 pos, out Quaternion rot)
    {
        Vector3 p = default;
        Quaternion q = default;
        bool ok = cxrs_anim_part_world_vanilla(part, (float*)&p, (float*)&q) != 0;
        pos = p;
        rot = ok ? q : Quaternion.Identity;
        return ok;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct PoseDbVtable
    {
        public delegate* unmanaged[Cdecl]<uint, nint> ObjectShell;
        public delegate* unmanaged[Cdecl]<nint, nint> Root;
        public delegate* unmanaged[Cdecl]<nint, byte**, nint*, void> FindBones;
        public delegate* unmanaged[Cdecl]<nint, float*, float*, void> World;
        public delegate* unmanaged[Cdecl]<nint, float*, void> LocalRot;
        public delegate* unmanaged[Cdecl]<nint, float*, void> SetLocalRot;
        public delegate* unmanaged[Cdecl]<nint, float*, void> Pos;
        public delegate* unmanaged[Cdecl]<nint, float*, void> SetPos;
        public delegate* unmanaged[Cdecl]<nint, nint> Parent;
        public delegate* unmanaged[Cdecl]<nint, float> Scale;
        public delegate* unmanaged[Cdecl]<nint, float*, void> Position;
        public delegate* unmanaged[Cdecl]<nint, byte> InView;
        public delegate* unmanaged[Cdecl]<nint, nint, byte> InScene;
        public delegate* unmanaged[Cdecl]<nint, byte> LookingAt;
        public delegate* unmanaged[Cdecl]<byte> TakeWrote;
        public delegate* unmanaged[Cdecl]<nint, int> RunCount;
        public delegate* unmanaged[Cdecl]<nint, int, float*, float*, float*, float*, uint*, float*, long*, byte*, byte> RunInfo;
        public delegate* unmanaged[Cdecl]<nint, int, float, void> RunSetRate;
        public delegate* unmanaged[Cdecl]<nint, int, byte, float, byte, float, float, void> RunSetClock;
        public delegate* unmanaged[Cdecl]<nint, int, nint, int, byte> RunSameName;
        public delegate* unmanaged[Cdecl]<nint, nint*, byte, float, float*, float*, void*, long*, nuint*, void*, int*, int*, void> StrideGather;
        public delegate* unmanaged[Cdecl]<nint, nint, nint, float*, float*, float, float*, float*, byte> SettleStance;
        public delegate* unmanaged[Cdecl]<nint, void*, void> RecordFrame;
        public delegate* unmanaged[Cdecl]<nint, nint*, int, int> RootChildren;
        public delegate* unmanaged[Cdecl]<nint, nint, float*, byte> AttachedToRoot;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_pose_init(nint hooks, nint frames, byte dbMode, PoseDbVtable* vtbl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_pose_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_pose_db_before(uint objId, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_pose_db_after(uint objId, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_anim_pose_swaps(nint gob);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_pose_kick(nint gob, float pushX, float pushY, float pushZ, float peak);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_anim_pose_gob_of(nint creature);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_pose_stats(int frames, int walks, int others, byte** outPtr, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_anim_pose_report(nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_anim_pose_motion(
        float* moved3, float* fwdH3, byte snap, float dt,
        float* speed, float* accel, float* yaw, float* yawRate,
        float* slope, float* pathRate, float* travelYaw, byte* travelKnown, float* vel2);

    internal static bool AnimPoseInit(HookService hooks, bool dbMode, in PoseDbVtable vtbl)
    {
        fixed (PoseDbVtable* pv = &vtbl)
            return cxrs_anim_pose_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, dbMode ? (byte)1 : (byte)0, pv) != 0;
    }

    internal static bool AnimPoseArmed() => cxrs_anim_pose_armed() != 0;
    internal static bool AnimPoseDbBefore(uint objId, float dt) => cxrs_anim_pose_db_before(objId, dt) != 0;
    internal static bool AnimPoseDbAfter(uint objId, float dt) => cxrs_anim_pose_db_after(objId, dt) != 0;
    internal static bool AnimPoseSwaps(IntPtr gob) => cxrs_anim_pose_swaps(gob) != 0;
    internal static void AnimPoseKick(IntPtr gob, Vector3 push, float peak) => cxrs_anim_pose_kick(gob, push.X, push.Y, push.Z, peak);
    internal static IntPtr AnimPoseGobOf(IntPtr creature) => cxrs_anim_pose_gob_of(creature);

    internal static string AnimPoseStats(int frames, int walks, int others)
    {
        byte* ptr = null;
        nuint len = 0;
        cxrs_anim_pose_stats(frames, walks, others, &ptr, &len);
        if (ptr == null || len == 0)
        {
            if (ptr != null) cxrs_anim_free_bytes(ptr, len);
            return "";
        }
        try { return Encoding.UTF8.GetString(ptr, (int)len); }
        finally { cxrs_anim_free_bytes(ptr, len); }
    }

    internal static string AnimPoseReport()
    {
        nuint len = 0;
        byte* ptr = cxrs_anim_pose_report(&len);
        return ptr != null && len > 0 ? Encoding.UTF8.GetString(ptr, (int)len) : "pose layer unhooked";
    }

    internal static void AnimPoseMotion(
        Vector3 moved, Vector3 fwdH, bool snap, float dt,
        ref float speed, ref float accel, ref float yaw, ref float yawRate,
        ref float slope, ref float pathRate, ref float travelYaw, ref bool travelKnown, ref Vector2 vel)
    {
        byte tk = travelKnown ? (byte)1 : (byte)0;
        fixed (float* sp = &speed, ac = &accel, y = &yaw, yr = &yawRate, sl = &slope, pr = &pathRate, ty = &travelYaw)
        fixed (Vector2* pv = &vel)
            cxrs_anim_pose_motion((float*)&moved, (float*)&fwdH, snap ? (byte)1 : (byte)0, dt,
                sp, ac, y, yr, sl, pr, ty, &tk, (float*)pv);
        travelKnown = tk != 0;
    }
}
