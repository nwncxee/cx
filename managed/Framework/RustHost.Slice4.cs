using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustPointerTrack
{
    internal int LastX, LastY, W, H, TargetX, TargetY, FromX, FromY, ReleaseX, ReleaseY, ReleaseTtl, Cooldown, Stale, Lost, Warps, Dropped, LostTotal, Snapbacks;
    internal byte Phase, Awaiting, Late, Warping, ReleasePending, Reported;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCaptureEndPlan
{
    internal byte WarpBeforeRelease;
    internal byte ReleaseGrab;
    internal byte RestoreCursor;
    internal int ShowValue;
    internal byte WarpAfterRelease;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustPointerFeedResult
{
    internal byte Moved, Warp;
    internal int Dx, Dy, Wx, Wy;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCursorHold
{
    internal int Want;
    internal byte Held;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCursorKey
{
    internal int DownA, DownB;
    internal byte Free;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTabCandidate
{
    internal uint Id;
    internal float ScreenDist;
    internal float Range;
    internal byte Hostile;
    internal byte Kind;
    internal byte Party;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTabFrameRects
{
    internal float X, Y, W, H;
    internal float AccentX0, AccentX1;
    internal float PortraitX, PortraitY, PortraitW, PortraitH;
    internal float TextX, TextRight;
    internal float CloseX, CloseY, CloseSize;
    internal byte HasPortrait;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInteractThing
{
    internal uint Id;
    internal byte Kind;
    internal byte Attitude;
    internal ushort Flags;
    internal float PosX, PosY, PosZ;
    internal uint OutlineOffset;
    internal uint OutlineLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInteractQueuedAction
{
    internal ushort ActionType;
    internal ushort GroupId;
    internal uint TargetId;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInteractPickResult
{
    internal int PickedIndex;
    internal byte Refused;
    internal byte AlreadyQueued;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_track_init(RustPointerTrack* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_track_begin(
        RustPointerTrack* st, int x, int y, int w, int h, byte warped);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_track_size(RustPointerTrack* st, int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_track_arm_release_warp(RustPointerTrack* st, int rx, int ry);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_capture_plan_end(
        byte ownTrack, byte wasActive, byte hasRestorePos, byte stillHeldAfter, byte wasHeld, int wantShown,
        RustCaptureEndPlan* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_pointer_track_feed(
        RustPointerTrack* st, int x, int y, RustPointerFeedResult* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_cursor_hold_init(RustCursorHold* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_cursor_hold_begin(RustCursorHold* st, int shown);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_cursor_hold_ask(RustCursorHold* st, int toggle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_cursor_hold_end(RustCursorHold* st);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_cursor_key_init(RustCursorKey* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_cursor_key_reset(RustCursorKey* st);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cursor_key_feed(
        RustCursorKey* st, byte evKind, int code, byte repeat,
        byte gateOpen, byte modeValid, int boundA, int boundB, byte altToggle, byte isModifier);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cursor_key_freed(RustCursorKey* st, byte modeValid, byte altToggle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cursor_key_is_alt_name(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_click(
        byte kind, byte dead, byte hostile, byte party, byte filter, byte objects, byte alreadyLocked, byte doubleClick, byte actionHeld, byte clickAttack);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_effective_cast_mode(byte mode, byte selectKeyHeld);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_should_cycle_on_release(byte usedAsModifier, ulong heldMs, ulong holdThresholdMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_is_double_click_hit(uint lastId, uint id, ulong elapsedMs, ulong windowMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_should_drop(
        byte kind, byte dead, byte hostile, byte party, byte filter, byte inView, byte allowOffscreen, byte inCombat, long idleMs, float clearAfterSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_tab_target_cancel_mask_add(ulong mask, ushort row, byte* labelPtr, nuint labelLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_should_cancel_action(
        ushort actionType, ulong cancelMask, uint targetId, uint invalidTargetId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_tab_target_idle_remaining(byte inCombat, long idleMs, float clearAfterSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_tab_target_layout_frame(
        float vw, float vh, float scale, byte placed, float savedX, float savedY,
        byte hasPortrait, float portraitAspect, RustTabFrameRects* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_decide(byte mode, byte hasLock, byte takesObject, byte allowsGround, byte manualArea, byte ev);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_passes(
        RustTabCandidate* c, byte filter, byte objects, float maxRange);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_tab_target_cycle(
        RustTabCandidate* livePtr, nuint liveLen, byte filter, byte objects, float maxRange,
        uint held, byte reverse, uint* ringPtr, nuint ringCap, int* ringCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_tab_target_follow_attack(
        byte autoTarget, byte filter, byte objects, uint curLock, byte curLockAuto,
        uint prevAiTarget, uint aiTarget, byte aiTargetKind, byte aiTargetHostile);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_should_auto_retarget(
        byte autoTarget, byte dropReason, byte kind, byte hostile, byte filter);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_tab_target_pick_nearest_hostile(
        RustTabCandidate* livePtr, nuint liveLen, ulong combatMask, float maxRange, uint excludeId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_interact_reset();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_interact_conversation_opened(uint id);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_interact_area_loaded();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_interact_key_up(int code);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_interact_key_down_gate(int code, byte repeat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ushort cxrs_interact_action_type(
        byte kind, byte leadsAway, byte open, byte destroyed, byte dead, byte toggleDoor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_interact_encloses(Vector3* outlinePtr, nuint outlineLen, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_interact_nearest_on_outline(
        Vector3* outlinePtr, nuint outlineLen, float fx, float fy, float fz, Vector3* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_interact_walk_point(
        float posX, float posY, float posZ, Vector3* outlinePtr, nuint outlineLen,
        float px, float py, float pz, Vector3* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_interact_pick(
        byte key, byte ruleMask, float range, byte cycle, float px, float py, float pz,
        uint crosshair, uint @lock,
        RustInteractThing* thingsPtr, nuint thingsLen,
        Vector3* outlinesPtr, nuint outlinesLen,
        RustInteractQueuedAction* queuedPtr, nuint queuedLen,
        nint seesCb, nuint seesCtx, RustInteractPickResult* @out);

    internal static void PointerTrackInit(ref RustPointerTrack st)
    {
        fixed (RustPointerTrack* p = &st) cxrs_pointer_track_init(p);
    }

    internal static void PointerTrackBegin(ref RustPointerTrack st, int x, int y, int w, int h, bool warped)
    {
        fixed (RustPointerTrack* p = &st) cxrs_pointer_track_begin(p, x, y, w, h, warped ? (byte)1 : (byte)0);
    }

    internal static void PointerTrackSize(ref RustPointerTrack st, int w, int h)
    {
        fixed (RustPointerTrack* p = &st) cxrs_pointer_track_size(p, w, h);
    }

    internal static void PointerTrackArmReleaseWarp(ref RustPointerTrack st, int rx, int ry)
    {
        fixed (RustPointerTrack* p = &st) cxrs_pointer_track_arm_release_warp(p, rx, ry);
    }

    internal static RustCaptureEndPlan PointerCapturePlanEnd(
        bool ownTrack, bool wasActive, bool hasRestorePos, bool stillHeldAfter, bool wasHeld, int wantShown)
    {
        RustCaptureEndPlan plan = default;
        cxrs_pointer_capture_plan_end(
            ownTrack ? (byte)1 : (byte)0,
            wasActive ? (byte)1 : (byte)0,
            hasRestorePos ? (byte)1 : (byte)0,
            stillHeldAfter ? (byte)1 : (byte)0,
            wasHeld ? (byte)1 : (byte)0,
            wantShown,
            &plan);
        return plan;
    }

    internal static bool PointerTrackFeed(
        ref RustPointerTrack st, int x, int y, out int dx, out int dy, out bool warp, out int wx, out int wy)
    {
        RustPointerFeedResult r = default;
        byte moved;
        fixed (RustPointerTrack* p = &st) moved = cxrs_pointer_track_feed(p, x, y, &r);
        dx = r.Dx;
        dy = r.Dy;
        warp = r.Warp != 0;
        wx = r.Wx;
        wy = r.Wy;
        return moved != 0;
    }

    internal static void CursorHoldInit(ref RustCursorHold st)
    {
        fixed (RustCursorHold* p = &st) cxrs_cursor_hold_init(p);
    }

    internal static void CursorHoldBegin(ref RustCursorHold st, int shown)
    {
        fixed (RustCursorHold* p = &st) cxrs_cursor_hold_begin(p, shown);
    }

    internal static int CursorHoldAsk(ref RustCursorHold st, int toggle)
    {
        fixed (RustCursorHold* p = &st) return cxrs_cursor_hold_ask(p, toggle);
    }

    internal static int CursorHoldEnd(ref RustCursorHold st)
    {
        fixed (RustCursorHold* p = &st) return cxrs_cursor_hold_end(p);
    }

    internal static void CursorKeyInit(ref RustCursorKey st)
    {
        fixed (RustCursorKey* p = &st) cxrs_cursor_key_init(p);
    }

    internal static void CursorKeyReset(ref RustCursorKey st)
    {
        fixed (RustCursorKey* p = &st) cxrs_cursor_key_reset(p);
    }

    internal static bool CursorKeyFeed(
        ref RustCursorKey st, byte evKind, int code, byte repeat,
        bool gateOpen, bool modeValid, int boundA, int boundB, bool altToggle, bool isModifier)
    {
        fixed (RustCursorKey* p = &st)
            return cxrs_cursor_key_feed(
                       p, evKind, code, repeat,
                       gateOpen ? (byte)1 : (byte)0,
                       modeValid ? (byte)1 : (byte)0,
                       boundA, boundB,
                       altToggle ? (byte)1 : (byte)0,
                       isModifier ? (byte)1 : (byte)0) != 0;
    }

    internal static bool CursorKeyFreed(in RustCursorKey st, bool modeValid, bool altToggle)
    {
        fixed (RustCursorKey* p = &st)
            return cxrs_cursor_key_freed(p, modeValid ? (byte)1 : (byte)0, altToggle ? (byte)1 : (byte)0) != 0;
    }

    internal static bool CursorKeyIsAltName(string name)
    {
        if (name.Length == 0) return false;
        byte[] b = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = b) return cxrs_cursor_key_is_alt_name(p, (nuint)b.Length) != 0;
    }

    internal static byte TabTargetClick(
        byte kind, bool dead, bool hostile, bool party, byte filter, bool objects, bool alreadyLocked, bool doubleClick, bool actionHeld, bool clickAttack)
        => cxrs_tab_target_click(
               kind, dead ? (byte)1 : (byte)0, hostile ? (byte)1 : (byte)0,
               party ? (byte)1 : (byte)0, filter, objects ? (byte)1 : (byte)0,
               alreadyLocked ? (byte)1 : (byte)0, doubleClick ? (byte)1 : (byte)0,
               actionHeld ? (byte)1 : (byte)0, clickAttack ? (byte)1 : (byte)0);

    internal static byte TabTargetEffectiveCastMode(byte mode, bool selectKeyHeld)
        => cxrs_tab_target_effective_cast_mode(mode, selectKeyHeld ? (byte)1 : (byte)0);

    internal static bool TabTargetShouldCycleOnRelease(bool usedAsModifier, ulong heldMs, ulong holdThresholdMs)
        => cxrs_tab_target_should_cycle_on_release(usedAsModifier ? (byte)1 : (byte)0, heldMs, holdThresholdMs) != 0;

    internal static bool TabTargetIsDoubleClickHit(uint lastId, uint id, ulong elapsedMs, ulong windowMs)
        => cxrs_tab_target_is_double_click_hit(lastId, id, elapsedMs, windowMs) != 0;

    internal static byte TabTargetShouldDrop(
        byte kind, bool dead, bool hostile, bool party, byte filter, bool inView, bool allowOffscreen, bool inCombat, long idleMs, float clearAfterSec)
        => cxrs_tab_target_should_drop(
               kind, dead ? (byte)1 : (byte)0, hostile ? (byte)1 : (byte)0,
               party ? (byte)1 : (byte)0, filter, inView ? (byte)1 : (byte)0,
               allowOffscreen ? (byte)1 : (byte)0, inCombat ? (byte)1 : (byte)0, idleMs, clearAfterSec);

    internal static ulong TabTargetCancelMaskAdd(ulong mask, ushort row, string label)
    {
        if (label.Length == 0) return mask;
        byte[] b = Encoding.UTF8.GetBytes(label);
        fixed (byte* p = b) return cxrs_tab_target_cancel_mask_add(mask, row, p, (nuint)b.Length);
    }

    internal static bool TabTargetShouldCancelAction(
        ushort actionType, ulong cancelMask, uint targetId, uint invalidTargetId)
        => cxrs_tab_target_should_cancel_action(
               actionType, cancelMask, targetId, invalidTargetId) != 0;

    internal static float TabTargetIdleRemaining(bool inCombat, long idleMs, float clearAfterSec)
        => cxrs_tab_target_idle_remaining(inCombat ? (byte)1 : (byte)0, idleMs, clearAfterSec);

    internal static RustTabFrameRects TabTargetLayoutFrame(
        float vw, float vh, float scale, bool placed, float savedX, float savedY, bool hasPortrait, float portraitAspect)
    {
        RustTabFrameRects r = default;
        cxrs_tab_target_layout_frame(
            vw, vh, scale, placed ? (byte)1 : (byte)0, savedX, savedY,
            hasPortrait ? (byte)1 : (byte)0, portraitAspect, &r);
        return r;
    }

    internal static byte TabTargetDecide(byte mode, bool hasLock, bool takesObject, bool allowsGround, bool manualArea, byte ev)
        => cxrs_tab_target_decide(
               mode, hasLock ? (byte)1 : (byte)0, takesObject ? (byte)1 : (byte)0,
               allowsGround ? (byte)1 : (byte)0, manualArea ? (byte)1 : (byte)0, ev);

    internal static bool TabTargetPasses(RustTabCandidate c, byte filter, bool objects, float maxRange)
        => cxrs_tab_target_passes(&c, filter, objects ? (byte)1 : (byte)0, maxRange) != 0;

    internal static uint TabTargetCycle(
        ReadOnlySpan<RustTabCandidate> live, byte filter, bool objects, float maxRange,
        uint held, bool reverse, Span<uint> ring, ref int ringCount)
    {
        int rc = ringCount;
        fixed (RustTabCandidate* lp = live)
        fixed (uint* rp = ring)
        {
            uint next = cxrs_tab_target_cycle(
                lp, (nuint)live.Length,
                filter,
                objects ? (byte)1 : (byte)0,
                maxRange, held,
                reverse ? (byte)1 : (byte)0,
                rp, (nuint)ring.Length, &rc);
            ringCount = rc;
            return next;
        }
    }

    internal static uint TabTargetFollowAttack(
        bool autoTarget, byte filter, bool objects, uint curLock, bool curLockAuto,
        uint prevAiTarget, uint aiTarget, byte aiTargetKind, bool aiTargetHostile)
        => cxrs_tab_target_follow_attack(
            autoTarget ? (byte)1 : (byte)0,
            filter,
            objects ? (byte)1 : (byte)0,
            curLock,
            curLockAuto ? (byte)1 : (byte)0,
            prevAiTarget,
            aiTarget,
            aiTargetKind,
            aiTargetHostile ? (byte)1 : (byte)0);

    internal static bool TabTargetShouldAutoRetarget(
        bool autoTarget, byte dropReason, byte kind, bool hostile, byte filter)
        => cxrs_tab_target_should_auto_retarget(
            autoTarget ? (byte)1 : (byte)0,
            dropReason,
            kind,
            hostile ? (byte)1 : (byte)0,
            filter) != 0;

    internal static uint TabTargetPickNearestHostile(
        ReadOnlySpan<RustTabCandidate> live, ulong combatMask, float maxRange, uint excludeId)
    {
        fixed (RustTabCandidate* lp = live)
            return cxrs_tab_target_pick_nearest_hostile(lp, (nuint)live.Length, combatMask, maxRange, excludeId);
    }

    internal static void InteractReset() => cxrs_interact_reset();
    internal static void InteractConversationOpened(uint id) => cxrs_interact_conversation_opened(id);
    internal static void InteractAreaLoaded() => cxrs_interact_area_loaded();
    internal static void InteractKeyUp(int code) => cxrs_interact_key_up(code);
    internal static bool InteractKeyDownGate(int code, bool repeat)
        => cxrs_interact_key_down_gate(code, repeat ? (byte)1 : (byte)0) != 0;

    internal static ushort InteractActionType(byte kind, bool leadsAway, bool open, bool destroyed, bool dead, bool toggleDoor)
        => cxrs_interact_action_type(
               kind,
               leadsAway ? (byte)1 : (byte)0,
               open ? (byte)1 : (byte)0,
               destroyed ? (byte)1 : (byte)0,
               dead ? (byte)1 : (byte)0,
               toggleDoor ? (byte)1 : (byte)0);

    internal static bool InteractEncloses(Vector3[] outline, Vector3 p)
    {
        fixed (Vector3* op = outline) return cxrs_interact_encloses(op, (nuint)outline.Length, p.X, p.Y) != 0;
    }

    internal static Vector3 InteractNearestOnOutline(Vector3[] outline, Vector3 from)
    {
        Vector3 res = default;
        fixed (Vector3* op = outline)
            cxrs_interact_nearest_on_outline(op, (nuint)outline.Length, from.X, from.Y, from.Z, &res);
        return res;
    }

    internal static Vector3 InteractWalkPoint(Vector3 pos, Vector3[]? outline, Vector3 player)
    {
        Vector3 res = default;
        if (outline == null || outline.Length == 0)
        {
            cxrs_interact_walk_point(pos.X, pos.Y, pos.Z, null, 0, player.X, player.Y, player.Z, &res);
            return res;
        }
        fixed (Vector3* op = outline)
            cxrs_interact_walk_point(pos.X, pos.Y, pos.Z, op, (nuint)outline.Length, player.X, player.Y, player.Z, &res);
        return res;
    }

    internal static RustInteractPickResult InteractPick(
        byte key, byte ruleMask, float range, bool cycle, Vector3 player, uint crosshair, uint @lock,
        ReadOnlySpan<RustInteractThing> things, ReadOnlySpan<Vector3> outlines,
        ReadOnlySpan<RustInteractQueuedAction> queued, nint seesCb, nuint seesCtx)
    {
        RustInteractPickResult r = default;
        fixed (RustInteractThing* tp = things)
        fixed (Vector3* op = outlines)
        fixed (RustInteractQueuedAction* qp = queued)
            cxrs_interact_pick(
                key, ruleMask, range, cycle ? (byte)1 : (byte)0, player.X, player.Y, player.Z, crosshair, @lock,
                tp, (nuint)things.Length, op, (nuint)outlines.Length, qp, (nuint)queued.Length,
                seesCb, seesCtx, &r);
        return r;
    }
}
