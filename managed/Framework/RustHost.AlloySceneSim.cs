using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18DepartedLightRec
{
    public ulong Id;
    public Vector4 PosRange;
    public Vector3 Color;
    public byte Ambient, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GhostLightRec
{
    public ulong Id;
    public Vector4 PosRange;
    public Vector3 Color;
    public int Left;
    public byte Ambient, _p0, _p1, _p2;
    public uint _padEnd;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18FocusUpdateOut
{
    public Vector3 Focus;
    public int Source, PrevSource;
    public uint PrevFrames, CurFrames;
    public float PrevZ;
    public byte Transitioned, Jumped, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18TileFadePlaneOut
{
    public byte Valid, _p0, _p1, _p2;
    public float Nx, Ny, D;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18TileFadeStepOut
{
    public float Fade, Acc;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18UnseenLookParsed
{
    public byte Valid, Glow, OpacityPct, _pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18EmitRoomOut
{
    public int Admitted, Lost;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18EmitDeferOut
{
    public byte Defer, _p0, _p1, _p2;
    public float NextWait;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18EmitBasisOut
{
    public Vector3 Bx, By, Bz;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18EmitBounceOut
{
    public Vector3 Pos, Vel;
    public RustP17QuatWxyz Quat;
    public Vector3 SplatNormal;
    public byte Landed, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18ViewportScaleOut
{
    public float XScale, YScale;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18DepthRangeOut
{
    public float Near, Far;
    public byte IsGui, IsFront, Clear, _pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18WindSourceRec
{
    public Vector3 Pos;
    public float Radius, Life, Strength, Duration;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18WindClockOut
{
    public float Accum, T;
    public byte Swapped, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AirQualityBudgetOut
{
    public uint KeepPerLamp, PollenBucket, AmbientBucket, RibbonTargetMax, DriftStride, DriftKeepMod;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AirGroundParamsOut
{
    public float DustScale, WallGather, RestHeight;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18MistDirtySlice
{
    public int Offset, Length;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GuiStreamOffsets
{
    public int Pos, PosN, Uv, Color, Normal;
    public byte Valid, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GuiLayerOrderKey
{
    public uint OrigIndex;
    public byte Overlay, Clear, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GuiPartitionOut
{
    public uint Panels, Front;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GuiStagePlanOut
{
    public byte Ok, _p0, _p1, _p2;
    public uint VtxAlignedOffset, VtxCopyBytes, NewVtxN, NewIdxN, MinIdx, VertCount;
}

/// <summary>Phase 18 Slice 3 (<c>alloy_scene_sim</c>) thin P/Invoke bridge for Alloy scene services,
/// particle/air/mist planners, camera/wind math, and GUI capture staging.</summary>
public static unsafe partial class RustHost
{
    // ---- 1. SceneInputsRustService ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_scene_inputs_init(
        nint hooks, nint frames, byte enabled, int stage, nuint frameEdgeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_scene_inputs_revoke();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_inputs_has_fading();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_scene_inputs_ghost_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_scene_inputs_stage();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_scene_inputs_try_begin_pass();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_scene_inputs_mark_pass_done();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_inputs_update_focus(
        byte hasFollow, Vector3* followPos, Vector3* groundPos, RustP18FocusUpdateOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_scene_inputs_fade_departed(
        RustP18DepartedLightRec* curPtr, nuint curLen, int fadeFrames,
        RustP18GhostLightRec* outPtr, nuint outCap);

    internal static bool P18SceneInputsInit(HookService hooks, bool enabled, int stage, nint frameEdgeCb)
        => cxrs_p18_scene_inputs_init(
            hooks.RustHandle, FrameRegistry.Global.RustHandle,
            enabled ? (byte)1 : (byte)0, stage, unchecked((nuint)frameEdgeCb)) != 0;

    internal static void P18SceneInputsRevoke() => cxrs_p18_scene_inputs_revoke();
    internal static bool P18SceneInputsHasFading() => cxrs_p18_scene_inputs_has_fading() != 0;
    internal static int P18SceneInputsGhostCount() => (int)cxrs_p18_scene_inputs_ghost_count();
    internal static int P18SceneInputsStage() => cxrs_p18_scene_inputs_stage();
    internal static int P18SceneInputsTryBeginPass() => cxrs_p18_scene_inputs_try_begin_pass();
    internal static void P18SceneInputsMarkPassDone() => cxrs_p18_scene_inputs_mark_pass_done();

    internal static RustP18FocusUpdateOut P18SceneInputsUpdateFocus(
        bool hasFollow, Vector3 followPos, Vector3 groundPos)
    {
        RustP18FocusUpdateOut res = default;
        cxrs_p18_scene_inputs_update_focus(hasFollow ? (byte)1 : (byte)0, &followPos, &groundPos, &res);
        return res;
    }

    internal static int P18SceneInputsFadeDeparted(
        ReadOnlySpan<RustP18DepartedLightRec> cur, int fadeFrames, Span<RustP18GhostLightRec> outGhosts)
    {
        fixed (RustP18DepartedLightRec* cp = cur)
        fixed (RustP18GhostLightRec* op = outGhosts)
            return (int)cxrs_p18_scene_inputs_fade_departed(
                cp, (nuint)cur.Length, fadeFrames, op, (nuint)outGhosts.Length);
    }

    // ---- 2. FrameDelta, FrameRead, PlaceableHold, TileFadeRamp, Unseen, Target*, AreaGrid ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_frame_delta(float dt, float floor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_view_forward(Quaternion* rot, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_p11(float fovyDegrees);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_placeable_holdable(
        int retired, int expire, uint holdMs, byte visible, float dist);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_placeable_retire_elapsed(
        long now, long nearSince, long retireTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_tile_fade_plane(
        Vector3* target, Vector3* camPos, RustP18TileFadePlaneOut* outPl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_tile_fade_box_above(
        float minX, float minY, float maxX, float maxY, float nx, float ny, float d);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_tile_fade_step(
        float fade, float acc, byte fadingOut, float dt, RustP18TileFadeStepOut* outSt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_tile_fade_live(int mode, byte planeOk);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_unseen_silhouetted(byte marks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_unseen_alpha(
        float amount, byte headingIn, float engineAlpha, byte lit, float opacity, byte glow);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_scene_unseen_slot_mask(float amount, int levels, int shift);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_unseen_fade_step(float amount, byte headingIn, float seconds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_unseen_parse_look(
        byte* srcPtr, nuint srcLen, RustP18UnseenLookParsed* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_scene_target_override_classify(
        byte* textPtr, nuint textLen, byte hasStd, byte* stdPtr, nuint stdLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_target_shape_sd_box(Vector3* p, Vector3* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_target_shape_sd_cone(Vector2* w, float sinA, float cosA, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_target_shape_distance(
        int shape, Vector3* world, Vector3* caster, Vector3* cursor,
        float sizeX, float sizeY, float range, byte onSelf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_target_shape_classify(
        int shape, Vector3* world, Vector3* caster, Vector3* cursor,
        float sizeX, float sizeY, float range, byte onSelf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_scene_area_grid_cell(float x, float y);

    internal static float P18SceneFrameDelta(float dt, float floor)
        => cxrs_p18_scene_frame_delta(dt, floor);

    internal static Vector3 P18SceneViewForward(Quaternion rot)
    {
        Vector3 res = default;
        cxrs_p18_scene_view_forward(&rot, &res);
        return res;
    }

    internal static float P18SceneP11(float fovyDegrees) => cxrs_p18_scene_p11(fovyDegrees);

    internal static bool P18ScenePlaceableHoldable(int retired, int expire, uint holdMs, byte visible, float dist)
        => cxrs_p18_scene_placeable_holdable(retired, expire, holdMs, visible, dist) != 0;

    internal static bool P18ScenePlaceableRetireElapsed(long now, long nearSince, long retireTicks)
        => cxrs_p18_scene_placeable_retire_elapsed(now, nearSince, retireTicks) != 0;

    internal static bool P18SceneTileFadePlane(Vector3 target, Vector3 camPos, out float nx, out float ny, out float d)
    {
        RustP18TileFadePlaneOut pl = default;
        cxrs_p18_scene_tile_fade_plane(&target, &camPos, &pl);
        nx = pl.Nx; ny = pl.Ny; d = pl.D;
        return pl.Valid != 0;
    }

    internal static bool P18SceneTileFadeBoxAbove(
        float minX, float minY, float maxX, float maxY, float nx, float ny, float d)
        => cxrs_p18_scene_tile_fade_box_above(minX, minY, maxX, maxY, nx, ny, d) != 0;

    internal static void P18SceneTileFadeStep(ref float fade, ref float acc, bool fadingOut, float dt)
    {
        RustP18TileFadeStepOut st = default;
        cxrs_p18_scene_tile_fade_step(fade, acc, fadingOut ? (byte)1 : (byte)0, dt, &st);
        fade = st.Fade; acc = st.Acc;
    }

    internal static bool P18SceneTileFadeLive(int mode, bool planeOk)
        => cxrs_p18_scene_tile_fade_live(mode, planeOk ? (byte)1 : (byte)0) != 0;

    internal static bool P18SceneUnseenSilhouetted(byte marks)
        => cxrs_p18_scene_unseen_silhouetted(marks) != 0;

    internal static float P18SceneUnseenAlpha(
        float amount, bool headingIn, float engineAlpha, bool lit, float opacity, bool glow)
        => cxrs_p18_scene_unseen_alpha(
            amount, headingIn ? (byte)1 : (byte)0, engineAlpha,
            lit ? (byte)1 : (byte)0, opacity, glow ? (byte)1 : (byte)0);

    internal static int P18SceneUnseenSlotMask(float amount, int levels, int shift)
        => cxrs_p18_scene_unseen_slot_mask(amount, levels, shift);

    internal static float P18SceneUnseenFadeStep(float amount, bool headingIn, float seconds)
        => cxrs_p18_scene_unseen_fade_step(amount, headingIn ? (byte)1 : (byte)0, seconds);

    internal static RustP18UnseenLookParsed P18SceneUnseenParseLook(string src)
    {
        RustP18UnseenLookParsed res = default;
        byte[] utf8 = string.IsNullOrEmpty(src) ? [] : Encoding.UTF8.GetBytes(src);
        fixed (byte* p = utf8)
            cxrs_p18_scene_unseen_parse_look(p, (nuint)utf8.Length, &res);
        return res;
    }

    internal static byte P18SceneTargetOverrideClassify(string text, string? standard)
    {
        byte[] tb = string.IsNullOrEmpty(text) ? [] : Encoding.UTF8.GetBytes(text);
        byte[] sb = string.IsNullOrEmpty(standard) ? [] : Encoding.UTF8.GetBytes(standard);
        fixed (byte* tp = tb)
        fixed (byte* sp = sb)
            return cxrs_p18_scene_target_override_classify(
                tp, (nuint)tb.Length, standard != null ? (byte)1 : (byte)0, sp, (nuint)sb.Length);
    }

    internal static float P18SceneTargetShapeSdBox(Vector3 p, Vector3 b)
        => cxrs_p18_scene_target_shape_sd_box(&p, &b);

    internal static float P18SceneTargetShapeSdCone(Vector2 w, float sinA, float cosA, float h)
        => cxrs_p18_scene_target_shape_sd_cone(&w, sinA, cosA, h);

    internal static float P18SceneTargetShapeDistance(
        int shape, Vector3 world, Vector3 caster, Vector3 cursor,
        float sizeX, float sizeY, float range, bool onSelf)
        => cxrs_p18_scene_target_shape_distance(
            shape, &world, &caster, &cursor, sizeX, sizeY, range, onSelf ? (byte)1 : (byte)0);

    internal static byte P18SceneTargetShapeClassify(
        int shape, Vector3 world, Vector3 caster, Vector3 cursor,
        float sizeX, float sizeY, float range, bool onSelf)
        => cxrs_p18_scene_target_shape_classify(
            shape, &world, &caster, &cursor, sizeX, sizeY, range, onSelf ? (byte)1 : (byte)0);

    internal static int P18SceneAreaGridCell(float x, float y) => cxrs_p18_scene_area_grid_cell(x, y);

    // ---- 3. EmitterSim ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_scene_emit_select_mover(int flags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_emit_room(int cap, int live, int births, RustP18EmitRoomOut* outRm);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_scene_emit_want(int mode, float rate, float life, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_emit_view_radius(
        float mass, float life, float vel, float randVel, float wind,
        float sx0, float sx1, float sy0, float sy1, float smx, float smy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_emit_radius_arm(
        byte effect, byte aimed, float targetDist, float ballistic, float chunkReach);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_emit_defer_explosion(
        byte chunk, byte asked, int birthRate, float modeClock, byte texPending,
        float dt, float texWait, RustP18EmitDeferOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_emit_basis(RustP17QuatWxyz* orient, RustP18EmitBasisOut* outBasis);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_emit_roll_step(float roll, float rate, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_emit_blur_lerp(
        Vector3* prevPos, Vector3* pos, float blurLen, float dt, Vector3* outPos);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_emit_land_standard(
        float co, byte chunk, float sizeStart, Vector3* pos, Vector3* vel, Vector3* n, float dt,
        RustP18EmitBounceOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_emit_land_p2p(
        float co, byte chunk, float sizeStart, Vector3* pos, Vector3* vel, Vector3* n,
        RustP18EmitBounceOut* outRes);

    internal static int P18SceneEmitSelectMover(int flags) => cxrs_p18_scene_emit_select_mover(flags);

    internal static RustP18EmitRoomOut P18SceneEmitRoom(int cap, int live, int births)
    {
        RustP18EmitRoomOut rm = default;
        cxrs_p18_scene_emit_room(cap, live, births, &rm);
        return rm;
    }

    internal static int P18SceneEmitWant(int mode, float rate, float life, float dt)
        => cxrs_p18_scene_emit_want(mode, rate, life, dt);

    internal static float P18SceneEmitViewRadius(
        float mass, float life, float vel, float randVel, float wind,
        float sx0, float sx1, float sy0, float sy1, float smx, float smy)
        => cxrs_p18_scene_emit_view_radius(mass, life, vel, randVel, wind, sx0, sx1, sy0, sy1, smx, smy);

    internal static float P18SceneEmitRadiusArm(
        bool effect, bool aimed, float targetDist, float ballistic, float chunkReach)
        => cxrs_p18_scene_emit_radius_arm(
            effect ? (byte)1 : (byte)0, aimed ? (byte)1 : (byte)0, targetDist, ballistic, chunkReach);

    internal static bool P18SceneEmitDeferExplosion(
        bool chunk, bool asked, int birthRate, float modeClock, bool texPending, float dt, ref float texWait)
    {
        RustP18EmitDeferOut res = default;
        cxrs_p18_scene_emit_defer_explosion(
            chunk ? (byte)1 : (byte)0, asked ? (byte)1 : (byte)0, birthRate, modeClock,
            texPending ? (byte)1 : (byte)0, dt, texWait, &res);
        texWait = res.NextWait;
        return res.Defer != 0;
    }

    internal static RustP18EmitBasisOut P18SceneEmitBasis(float w, float x, float y, float z)
    {
        RustP17QuatWxyz q = new() { W = w, X = x, Y = y, Z = z };
        RustP18EmitBasisOut res = default;
        cxrs_p18_scene_emit_basis(&q, &res);
        return res;
    }

    internal static float P18SceneEmitRollStep(float roll, float rate, float dt)
        => cxrs_p18_scene_emit_roll_step(roll, rate, dt);

    internal static Vector3 P18SceneEmitBlurLerp(Vector3 prevPos, Vector3 pos, float blurLen, float dt)
    {
        Vector3 res = default;
        cxrs_p18_scene_emit_blur_lerp(&prevPos, &pos, blurLen, dt, &res);
        return res;
    }

    internal static RustP18EmitBounceOut P18SceneEmitLandStandard(
        float co, bool chunk, float sizeStart, Vector3 pos, Vector3 vel, Vector3 n, float dt)
    {
        RustP18EmitBounceOut res = default;
        cxrs_p18_scene_emit_land_standard(co, chunk ? (byte)1 : (byte)0, sizeStart, &pos, &vel, &n, dt, &res);
        return res;
    }

    internal static RustP18EmitBounceOut P18SceneEmitLandP2p(
        float co, bool chunk, float sizeStart, Vector3 pos, Vector3 vel, Vector3 n)
    {
        RustP18EmitBounceOut res = default;
        cxrs_p18_scene_emit_land_p2p(co, chunk ? (byte)1 : (byte)0, sizeStart, &pos, &vel, &n, &res);
        return res;
    }

    // ---- 4. AlloyCamera & AlloyWind ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_cam_perspective(
        float fovyDeg, float aspect, float near, float far, Matrix4x4* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_cam_ortho(
        float l, float r, float b, float t, float near, float far, Matrix4x4* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_cam_view_of(
        Vector3* pos, Quaternion* rot, float xScale, float yScale, Matrix4x4* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_cam_viewport_scales(
        int x, int y, int w, int h, int screenW, int screenH, RustP18ViewportScaleOut* outSc);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_cam_depth_range(
        byte* namePtr, nuint nameLen, float fovy, byte* latch, RustP18DepthRangeOut* outDr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_cam_after_nui(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_wind_fill_field(ulong* rng, float* fieldPtr, nuint fieldLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_scene_wind_cell(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_wind_clock_tick(
        float accum, float period, float dt, RustP18WindClockOut* outClk);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_wind_source_valid(
        Vector3* pos, float radius, float life, float strength);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_wind_point(
        Vector3* at, RustP18WindSourceRec* srcPtr, nuint srcLen, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_wind_eval(
        Vector3* at, float dt, float* faPtr, float* fbPtr, nuint fieldLen, float t,
        Vector3* baseWind, float maxYaw, float maxPitch,
        RustP18WindSourceRec* srcPtr, nuint srcLen, Vector3* outV);

    private static nuint CStrLen(byte* s, nuint cap = 128)
    {
        if (s == null) return 0;
        nuint n = 0;
        while (n < cap && s[n] != 0) n++;
        return n;
    }

    internal static Matrix4x4 P18SceneCamPerspective(float fovyDeg, float aspect, float near, float far)
    {
        Matrix4x4 m = default;
        cxrs_p18_scene_cam_perspective(fovyDeg, aspect, near, far, &m);
        return m;
    }

    internal static Matrix4x4 P18SceneCamOrtho(float l, float r, float b, float t, float near, float far)
    {
        Matrix4x4 m = default;
        cxrs_p18_scene_cam_ortho(l, r, b, t, near, far, &m);
        return m;
    }

    internal static Matrix4x4 P18SceneCamViewOf(Vector3 pos, Quaternion rot, float xScale, float yScale)
    {
        Matrix4x4 m = default;
        cxrs_p18_scene_cam_view_of(&pos, &rot, xScale, yScale, &m);
        return m;
    }

    internal static void P18SceneCamViewportScales(
        int x, int y, int w, int h, int screenW, int screenH, out float xScale, out float yScale)
    {
        RustP18ViewportScaleOut sc = default;
        cxrs_p18_scene_cam_viewport_scales(x, y, w, h, screenW, screenH, &sc);
        xScale = sc.XScale; yScale = sc.YScale;
    }

    internal static void P18SceneCamDepthRange(byte* sceneName, float fovy, out float near, out float far)
    {
        RustP18DepthRangeOut dr = default;
        cxrs_p18_scene_cam_depth_range(sceneName, CStrLen(sceneName), fovy, null, &dr);
        near = dr.Near; far = dr.Far;
    }

    internal static void P18SceneCamDepthOf(
        byte* sceneName, ref bool latch, out float near, out float far, out bool clear, float fovy)
    {
        byte l = latch ? (byte)1 : (byte)0;
        RustP18DepthRangeOut dr = default;
        cxrs_p18_scene_cam_depth_range(sceneName, CStrLen(sceneName), fovy, &l, &dr);
        latch = l != 0;
        near = dr.Near; far = dr.Far; clear = dr.Clear != 0;
    }

    internal static bool P18SceneCamAfterNui(byte* sceneName)
        => cxrs_p18_scene_cam_after_nui(sceneName, CStrLen(sceneName)) != 0;

    internal static void P18SceneWindFillField(ref ulong rng, Span<float> field)
    {
        ulong r = rng;
        fixed (float* fp = field)
            cxrs_p18_scene_wind_fill_field(&r, fp, (nuint)field.Length);
        rng = r;
    }

    internal static int P18SceneWindCell(float v) => cxrs_p18_scene_wind_cell(v);

    internal static RustP18WindClockOut P18SceneWindClockTick(float accum, float period, float dt)
    {
        RustP18WindClockOut clk = default;
        cxrs_p18_scene_wind_clock_tick(accum, period, dt, &clk);
        return clk;
    }

    internal static bool P18SceneWindSourceValid(Vector3 pos, float radius, float life, float strength)
        => cxrs_p18_scene_wind_source_valid(&pos, radius, life, strength) != 0;

    internal static Vector3 P18SceneWindPoint(Vector3 at, ReadOnlySpan<RustP18WindSourceRec> sources)
    {
        Vector3 res = default;
        fixed (RustP18WindSourceRec* sp = sources)
            cxrs_p18_scene_wind_point(&at, sp, (nuint)sources.Length, &res);
        return res;
    }

    internal static Vector3 P18SceneWindEval(
        Vector3 at, float dt, ReadOnlySpan<float> fieldA, ReadOnlySpan<float> fieldB,
        float t, Vector3 baseWind, float maxYaw, float maxPitch,
        ReadOnlySpan<RustP18WindSourceRec> sources)
    {
        Vector3 res = default;
        int len = Math.Min(fieldA.Length, fieldB.Length);
        fixed (float* fa = fieldA)
        fixed (float* fb = fieldB)
        fixed (RustP18WindSourceRec* sp = sources)
            cxrs_p18_scene_wind_eval(&at, dt, fa, fb, (nuint)len, t, &baseWind, maxYaw, maxPitch, sp, (nuint)sources.Length, &res);
        return res;
    }

    // ---- 5. AirScene & GroundMist.Db ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_air_quality_budget(byte quality, RustP18AirQualityBudgetOut* outB);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_air_ground_params(byte place, RustP18AirGroundParamsOut* outP);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_air_ground_tint(byte place, Vector4* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_air_ribbon_tint(byte place, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_air_drift_tint(byte place, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_air_leaf_tint(float seed, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_air_profile(float depth, float z, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_air_turn_wrap(float v, float span);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_air_settle_keep(float hold, float speed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_scene_air_mote_glow(float clock, float born, float dist, float reach);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_scene_air_ribbon_advance(float accum, float moved, float* outRem);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_scene_air_leaf_advance(float due, float dt, float speed, float* outRem);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_scene_mist_db_add_slice(
        int offset, int length, RustP18MistDirtySlice* slicesPtr, nuint cap, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_scene_mist_db_collapse_wide(
        int baseOff, int fullLen, RustP18MistDirtySlice* slicesPtr, nuint cap, nuint count);

    internal static RustP18AirQualityBudgetOut P18SceneAirQualityBudget(byte quality)
    {
        RustP18AirQualityBudgetOut b = default;
        cxrs_p18_scene_air_quality_budget(quality, &b);
        return b;
    }

    internal static void P18SceneAirGroundParams(byte place, out float dustScale, out float wallGather, out float restHeight)
    {
        RustP18AirGroundParamsOut p = default;
        cxrs_p18_scene_air_ground_params(place, &p);
        dustScale = p.DustScale; wallGather = p.WallGather; restHeight = p.RestHeight;
    }

    internal static Vector4 P18SceneAirGroundTint(byte place)
    {
        Vector4 v = default;
        cxrs_p18_scene_air_ground_tint(place, &v);
        return v;
    }

    internal static Vector3 P18SceneAirRibbonTint(byte place)
    {
        Vector3 v = default;
        cxrs_p18_scene_air_ribbon_tint(place, &v);
        return v;
    }

    internal static Vector3 P18SceneAirDriftTint(byte place)
    {
        Vector3 v = default;
        cxrs_p18_scene_air_drift_tint(place, &v);
        return v;
    }

    internal static Vector3 P18SceneAirLeafTint(float seed)
    {
        Vector3 v = default;
        cxrs_p18_scene_air_leaf_tint(seed, &v);
        return v;
    }

    internal static float P18SceneAirProfile(float depth, float z, float h)
        => cxrs_p18_scene_air_profile(depth, z, h);

    internal static float P18SceneAirTurnWrap(float v, float span)
        => cxrs_p18_scene_air_turn_wrap(v, span);

    internal static float P18SceneAirSettleKeep(float hold, float speed)
        => cxrs_p18_scene_air_settle_keep(hold, speed);

    internal static float P18SceneAirMoteGlow(float clock, float born, float dist, float reach)
        => cxrs_p18_scene_air_mote_glow(clock, born, dist, reach);

    internal static int P18SceneAirRibbonAdvance(ref float accum, float moved)
    {
        float rem = 0f;
        uint shifts = cxrs_p18_scene_air_ribbon_advance(accum, moved, &rem);
        accum = rem;
        return (int)shifts;
    }

    internal static int P18SceneAirLeafAdvance(ref float due, float dt, float speed)
    {
        float rem = 0f;
        uint spawns = cxrs_p18_scene_air_leaf_advance(due, dt, speed, &rem);
        due = rem;
        return (int)spawns;
    }

    internal static int P18SceneMistDbAddSlice(
        int offset, int length, Span<RustP18MistDirtySlice> slices, int count)
    {
        fixed (RustP18MistDirtySlice* sp = slices)
            return (int)cxrs_p18_scene_mist_db_add_slice(
                offset, length, sp, (nuint)slices.Length, count > 0 ? (nuint)count : 0);
    }

    internal static int P18SceneMistDbCollapseWide(
        int baseOff, int fullLen, Span<RustP18MistDirtySlice> slices, int count)
    {
        fixed (RustP18MistDirtySlice* sp = slices)
            return (int)cxrs_p18_scene_mist_db_collapse_wide(
                baseOff, fullLen, sp, (nuint)slices.Length, count > 0 ? (nuint)count : 0);
    }

    // ---- 6. GuiCapture & GuiStream ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_gui_is_lit_scene(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_gui_stream_layout(
        uint fmt, int stride, RustP18GuiStreamOffsets* outOff);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_scene_gui_grow_cap(nuint cur, nuint want, nuint maxCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_gui_plan_stage(
        nuint vtxN, nuint idxN, int stride, int count, int first, byte indexed,
        ushort* idxPtr, nuint idxLen, RustP18GuiStagePlanOut* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_scene_gui_partition_layers(
        RustP18GuiLayerOrderKey* layersPtr, nuint len, nuint nui,
        RustP18GuiLayerOrderKey* scratchPtr, nuint scratchLen, RustP18GuiPartitionOut* outPart);

    internal static bool P18SceneGuiIsLitScene(byte* name)
        => cxrs_p18_scene_gui_is_lit_scene(name, CStrLen(name)) != 0;

    internal static RustP18GuiStreamOffsets P18SceneGuiStreamLayout(uint fmt, int stride)
    {
        RustP18GuiStreamOffsets o = default;
        cxrs_p18_scene_gui_stream_layout(fmt, stride, &o);
        return o;
    }

    internal static int P18SceneGuiGrowCap(int cur, int want, int maxCap)
        => (int)cxrs_p18_scene_gui_grow_cap(
            cur > 0 ? (nuint)cur : 0, want > 0 ? (nuint)want : 0, maxCap > 0 ? (nuint)maxCap : 0);

    internal static RustP18GuiStagePlanOut P18SceneGuiPlanStage(
        int vtxN, int idxN, int stride, int count, int first, bool indexed, ReadOnlySpan<ushort> idx)
    {
        RustP18GuiStagePlanOut plan = default;
        fixed (ushort* ip = idx)
            cxrs_p18_scene_gui_plan_stage(
                vtxN > 0 ? (nuint)vtxN : 0, idxN > 0 ? (nuint)idxN : 0,
                stride, count, first, indexed ? (byte)1 : (byte)0,
                ip, (nuint)idx.Length, &plan);
        return plan;
    }

    internal static RustP18GuiPartitionOut P18SceneGuiPartitionLayers(
        Span<RustP18GuiLayerOrderKey> layers, int nui, Span<RustP18GuiLayerOrderKey> scratch)
    {
        RustP18GuiPartitionOut res = default;
        fixed (RustP18GuiLayerOrderKey* lp = layers)
        fixed (RustP18GuiLayerOrderKey* sp = scratch)
            cxrs_p18_scene_gui_partition_layers(
                lp, (nuint)layers.Length, nui > 0 ? (nuint)nui : 0,
                sp, (nuint)scratch.Length, &res);
        return res;
    }
}
