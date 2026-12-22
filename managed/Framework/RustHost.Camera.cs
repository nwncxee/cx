using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustCameraUiBridgeConfig
{
    public nuint HitTestCb;
    public nuint AnyKbOwnerCb;
    public nuint AnySuppressCb;
    public nuint AnyBlocksActionCamCb;
    public nuint ChatWantsKeyCb;
    public nuint CameraCutCb;
    public nuint DbFacadeCb;
    public nuint DbReadCb;
    public nuint DbPlaceCb;
    public nuint DbSetFovCb;
    public nuint FreeSpeedSyncCb;
    public byte AlloyOn;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustPointerCaptureStats
{
    public int Warps;
    public int Dropped;
    public int LostTotal;
    public int Snapbacks;
    public int RawEvents;
    public byte OwnTrack;
    public byte Active;
    public byte Held;
    public byte RawReady;
    public byte RawActive;
    public int WantShown;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCameraReportStats
{
    public float PosX, PosY, PosZ;
    public float Yaw, Pitch, OutPitch, Dist, SDist, FovRead, RecenterVel;
    public byte Gate, Hold;
    public int Mode;
    public byte OffsetOn, Live, ProbeOk;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCameraPeriodStats
{
    public int CallsMin, CallsMax, Frames;
    public float FovFirst;
    public int FovRewrites;
    public byte Gate;
    public int Mode;
    public float Yaw, Pitch, Dist;
    public byte OffsetOn;
    public int PullIns, PullInsOffset, YawJumps;
    public float YawMaxStep;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustFreeCamStats
{
    public byte Active, Leashed, Armed;
    public float PosX, PosY, PosZ;
    public float Yaw, Pitch, Roll, Fov, LeashR;
    public int Entries, LeashHits;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustFreeCamToggleResult
{
    public byte Outcome, RefusalKind, Gate;
    public float LeashR, ServerMax;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustMouseLookReportStats
{
    public byte DragState, Action, CrosshairVisible, ActionAllowed, MouselookOn, RightDrag, Invert;
    public byte AssistReady, AssistOn, AutoTarget, FeedbackReady, FeedbackOn, FbAttacking;
    public float Sens;
    public int Threshold, AssistPx, Looks, Clicks, Actions, WalksRefused, SelfHidden;
    public int Hits, Scanned, Fires, FbSent;
    public byte FbKind;
    public uint FbTarget;
    public long FbAgeMs;
    public int FbQueued;
    public uint FbAiTarget;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustActionFeedbackSample
{
    public byte Ready, Enabled, Attacking;
    public int Queued;
    public uint AiTarget;
    public long AtMs, NowMs;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHeadTrackStats
{
    public byte Armed, Rot, Enabled;
    public int Drives, Writes;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTabTargetStats
{
    public byte Ready, Enabled, Active, Aim, Pending, InCombat;
    public int CastMode;
    public uint Lock;
    public float IdleRemaining;
    public int Cycles, Clicks, PartyLocks, AttackKeys, Clears, Drops, OutOfCombatDrops, LockFires, CursorFires, ReleaseFires, QueueCancels, AutoRetargets;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInteractInitResult
{
    public byte Ready, LoadedHooked;
}

public static unsafe partial class RustHost
{
    // ---- Bridge ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_bridge_configure(RustCameraUiBridgeConfig* cfg);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_bridge_set_alloy_on(byte on);

    // ---- PointerCapture ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_pointer_capture_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_capture_begin(int x, int y, byte warped);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_capture_end();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_capture_end_at(int x, int y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_pointer_capture_delta(nint ev, int* outDx, int* outDy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_pointer_capture_stats(RustPointerCaptureStats* @out);

    // ---- CameraService ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_camera_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_db_before(nint selfPtr, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_db_after(nint selfPtr, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_camera_app();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_camera_module();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_camera_player_creature();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_camera_area_creatures();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_camera_gate();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_camera_gate_up();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_camera_live();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_camera_mode();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_rendered(float* outPos3, float* outYaw, float* outPitch, float* outFov);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_settle_collision(nint modPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_settle_flag(int* flags, byte rigWantsOff, byte* weSet);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_pose(float yaw, float pitch, float* outXyzw4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_forward(float* xyzw4, float* outXyz3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_right(float* xyzw4, float* outXyz3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_rig(float* pos3, float* xyzw4, float offX, float offY, float* outPos3, byte* outOn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_report(RustCameraReportStats* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_take_period(byte offsetOn, RustCameraPeriodStats* @out);

    // ---- PhotoModeService (photo mode's camera, formerly the free camera) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_free_cam_init(nint hooks, nint frames, nuint noticeCb, nuint toggleCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_set_toggle_key(int code);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_set_flight_keys(int up, int down, int rollL, int rollR);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_free_cam_active();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_set_panel_key(int code);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_free_cam_panel_shown();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_set_panel_hidden(byte hidden);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_toggle(RustFreeCamToggleResult* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_fov_changed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_enabled_changed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_roll_changed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_stats(RustFreeCamStats* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_free_cam_pose_roll(float yaw, float pitch, float roll, float* outXyzw4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_free_cam_wrap(float deg);

    // ---- MouseLook / AimAssist / TargetFire / ActionFeedback ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mouse_look_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mouse_look_action_held();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mouse_look_crosshair_visible();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mouse_look_picks_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_mouse_look_toggle_code_in(int m);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mouse_look_action_allowed_in(int m);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_mouse_look_action_toggle_wants(int toggle, int key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_set_toggle_code(int code);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_set_cursor_keys(int modeIdx, int a, int b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_reset_cursor_keys();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_action_changed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_master_changed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_sync_action();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_centre(int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_mouse_look_walk_past(nint app, float x, float y, float z, int flags, uint obj, int extra);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mouse_look_report(RustMouseLookReportStats* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_aim_assist_ready();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_aim_assist_target();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_aim_assist_point(int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_aim_assist_cursor_id();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_aim_assist_resolve(nint selfPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_aim_assist_takes_object(nint selfPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_target_fire_ready();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_target_fire_in_flight();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_target_fire_set_cover(nuint cb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_target_fire_exec(nint modePtr, nint objPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_target_fire_override_pick(nint* obj, nint point, int* outVerdict);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_action_feedback_sample(RustActionFeedbackSample* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_test_mouse_look_win_msg(nint ev);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_test_mouse_look_feed_cursor(nint ev, byte gateOpen, int mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_test_mouse_look_cursor_freed(int mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_test_mouse_look_walk(nint appInternal, float x, float y, float z, int flags, uint obj, int extra);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint* cxrs_test_mouse_look_swap_next_win(nint* slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_test_mouse_look_swap_walk_orig(nuint fnPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_test_mouse_look_set_state(byte action, byte crosshair, byte dragState, int walksRefused);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_test_mouse_look_get_state(byte* outAction, byte* outCrosshair, byte* outDrag, int* outWalksRefused);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_test_target_fire_set_state(byte grading, nint at);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_test_target_fire_get_state(byte* outGrading, nint* outAt, nuint* outCover);

    // ---- HeadTrack ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_head_track_init(nint hooks, nint frames, nuint rigCb, nuint dbMeasCb, nuint dbAimCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_head_track_stats(RustHeadTrackStats* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_head_track_yaw_of(float* xyzw4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_head_track_y_axis(float* xyzw4, float* outXyz3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_head_track_rotation_arc(float* a3, float* b3, float* outXyzw4);

    // ---- TabTarget ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_active();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_tab_target_lock();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_locked_on();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_tab_target_live_idle_remaining();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_tab_target_clear_from_ui();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_tab_target_resolve_target(nint app, uint id, byte* outKind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_dead(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_on_activate(nint selfPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_tab_target_vanilla_default_action(nint selfPtr, nint objPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_tab_target_set_keys(int cycle, int ally, int attack, int clear, int lockCode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tab_target_consume_select_hold();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_tab_target_master_changed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_tab_target_set_frame_dragging(byte dragging);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_tab_target_stats(RustTabTargetStats* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_test_tab_target_swap_default_action_orig(nuint fnPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_test_tab_target_set_lock(uint id);

    // ---- Interact ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_interact_init(nint hooks, nint frames, nuint keyDownCb, nuint keyUpCb, nuint areaLoadedCb, RustInteractInitResult* @out);

    // ---- HotkeyInput ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_input_init(nint hooks, nint frames, byte chatEnabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_input_typing();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_input_wants_key(int key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_input_emit(int code);

    // ---- Managed API wrappers ----

    internal static void CameraBridgeConfigure(in RustCameraUiBridgeConfig cfg)
    {
        fixed (RustCameraUiBridgeConfig* p = &cfg) cxrs_camera_bridge_configure(p);
    }

    internal static void CameraBridgeSetAlloyOn(bool on) => cxrs_camera_bridge_set_alloy_on(on ? (byte)1 : (byte)0);

    internal static bool PointerCaptureInit(HookService hooks)
        => cxrs_pointer_capture_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void PointerCaptureBegin(int x, int y, bool warped)
        => cxrs_pointer_capture_begin(x, y, warped ? (byte)1 : (byte)0);

    internal static void PointerCaptureEnd() => cxrs_pointer_capture_end();

    internal static void PointerCaptureEndAt(int x, int y) => cxrs_pointer_capture_end_at(x, y);

    internal static bool PointerCaptureDelta(nint ev, out int dx, out int dy)
    {
        int lx = 0, ly = 0;
        bool ok = cxrs_pointer_capture_delta(ev, &lx, &ly) != 0;
        dx = lx; dy = ly;
        return ok;
    }

    internal static RustPointerCaptureStats PointerCaptureStats()
    {
        RustPointerCaptureStats s = default;
        cxrs_pointer_capture_stats(&s);
        return s;
    }

    internal static byte CameraInit(HookService hooks)
        => cxrs_camera_init(hooks.RustHandle, FrameRegistry.Global.RustHandle);

    internal static void CameraDbBefore(nint selfPtr, float dt) => cxrs_camera_db_before(selfPtr, dt);
    internal static void CameraDbAfter(nint selfPtr, float dt) => cxrs_camera_db_after(selfPtr, dt);
    internal static nint CameraApp() => cxrs_camera_app();
    internal static nint CameraModule() => cxrs_camera_module();
    internal static nint CameraPlayerCreature() => cxrs_camera_player_creature();
    internal static int CameraAreaCreatures() => cxrs_camera_area_creatures();
    internal static byte CameraGate() => cxrs_camera_gate();
    internal static bool CameraGateUp() => cxrs_camera_gate_up() != 0;
    internal static bool CameraLive() => cxrs_camera_live() != 0;
    internal static int CameraMode() => cxrs_camera_mode();

    internal static void CameraRendered(out Vector3 pos, out float yaw, out float pitch, out float fov)
    {
        float* p = stackalloc float[3];
        float y = 0f, pt = 0f, f = 0f;
        cxrs_camera_rendered(p, &y, &pt, &f);
        pos = new Vector3(p[0], p[1], p[2]);
        yaw = y; pitch = pt; fov = f;
    }

    internal static void CameraSettleCollision(nint modPtr) => cxrs_camera_settle_collision(modPtr);

    internal static void CameraSettleFlag(ref int flags, bool rigWantsOff, ref bool weSet)
    {
        int lf = flags;
        byte lw = weSet ? (byte)1 : (byte)0;
        cxrs_camera_settle_flag(&lf, rigWantsOff ? (byte)1 : (byte)0, &lw);
        flags = lf;
        weSet = lw != 0;
    }

    internal static Quaternion CameraPose(float yaw, float pitch)
    {
        float* q = stackalloc float[4];
        cxrs_camera_pose(yaw, pitch, q);
        return new Quaternion(q[0], q[1], q[2], q[3]);
    }

    internal static Vector3 CameraForward(in Quaternion q)
    {
        float* inq = stackalloc float[4];
        inq[0] = q.X; inq[1] = q.Y; inq[2] = q.Z; inq[3] = q.W;
        float* outv = stackalloc float[3];
        cxrs_camera_forward(inq, outv);
        return new Vector3(outv[0], outv[1], outv[2]);
    }

    internal static Vector3 CameraRight(in Quaternion q)
    {
        float* inq = stackalloc float[4];
        inq[0] = q.X; inq[1] = q.Y; inq[2] = q.Z; inq[3] = q.W;
        float* outv = stackalloc float[3];
        cxrs_camera_right(inq, outv);
        return new Vector3(outv[0], outv[1], outv[2]);
    }

    internal static Vector3 CameraRig(Vector3 pos, Quaternion q, float offX, float offY, out bool offsetOn)
    {
        float* inp = stackalloc float[3];
        inp[0] = pos.X; inp[1] = pos.Y; inp[2] = pos.Z;
        float* inq = stackalloc float[4];
        inq[0] = q.X; inq[1] = q.Y; inq[2] = q.Z; inq[3] = q.W;
        float* outp = stackalloc float[3];
        byte on = 0;
        cxrs_camera_rig(inp, inq, offX, offY, outp, &on);
        offsetOn = on != 0;
        return new Vector3(outp[0], outp[1], outp[2]);
    }

    internal static RustCameraReportStats CameraReport()
    {
        RustCameraReportStats s = default;
        cxrs_camera_report(&s);
        return s;
    }

    internal static RustCameraPeriodStats CameraTakePeriod(bool offsetOn)
    {
        RustCameraPeriodStats s = default;
        cxrs_camera_take_period(offsetOn ? (byte)1 : (byte)0, &s);
        return s;
    }

    internal static bool FreeCamInit(HookService hooks, nuint noticeCb, nuint toggleCb)
        => cxrs_free_cam_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb, toggleCb) != 0;

    internal static void FreeCamSetToggleKey(int code) => cxrs_free_cam_set_toggle_key(code);

    internal static void FreeCamSetFlightKeys(int up, int down, int rollL, int rollR)
        => cxrs_free_cam_set_flight_keys(up, down, rollL, rollR);

    internal static bool FreeCamActive => cxrs_free_cam_active() != 0;

    /// <summary>Binds <c>photo.panelkey</c>, the key that hides the photo mode toolset; 0 unbinds it.</summary>
    internal static void PhotoSetPanelKey(int code) => cxrs_free_cam_set_panel_key(code);

    /// <summary>Photo mode is on and its toolset is not hidden. Hot: once per frame and per hit test.</summary>
    internal static bool PhotoPanelShown => cxrs_free_cam_panel_shown() != 0;

    /// <summary>The toolset's own hide button (true); the next entry shows it again.</summary>
    internal static void PhotoSetPanelHidden(bool hidden) => cxrs_free_cam_set_panel_hidden(hidden ? (byte)1 : (byte)0);

    internal static RustFreeCamToggleResult FreeCamToggle()
    {
        RustFreeCamToggleResult r = default;
        cxrs_free_cam_toggle(&r);
        return r;
    }

    internal static void FreeCamFovChanged() => cxrs_free_cam_fov_changed();
    internal static void FreeCamEnabledChanged() => cxrs_free_cam_enabled_changed();
    internal static void FreeCamRollChanged() => cxrs_free_cam_roll_changed();

    internal static RustFreeCamStats FreeCamStats()
    {
        RustFreeCamStats s = default;
        cxrs_free_cam_stats(&s);
        return s;
    }

    internal static Quaternion FreeCamPoseRoll(float yaw, float pitch, float roll)
    {
        float* q = stackalloc float[4];
        cxrs_free_cam_pose_roll(yaw, pitch, roll, q);
        return new Quaternion(q[0], q[1], q[2], q[3]);
    }

    internal static float FreeCamWrap(float deg) => cxrs_free_cam_wrap(deg);

    internal static bool MouseLookInit(HookService hooks)
        => cxrs_mouse_look_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool MouseLookActionHeld => cxrs_mouse_look_action_held() != 0;
    internal static bool MouseLookCrosshairVisible => cxrs_mouse_look_crosshair_visible() != 0;
    internal static bool MouseLookPicksHooked => cxrs_mouse_look_picks_hooked() != 0;
    internal static int MouseLookToggleCodeIn(int m) => cxrs_mouse_look_toggle_code_in(m);
    internal static bool MouseLookActionAllowedIn(int m) => cxrs_mouse_look_action_allowed_in(m) != 0;
    internal static bool MouseLookActionToggleWants(int toggle, int key) => cxrs_mouse_look_action_toggle_wants(toggle, key) != 0;
    internal static void MouseLookSetToggleCode(int code) => cxrs_mouse_look_set_toggle_code(code);
    internal static void MouseLookSetCursorKeys(int modeIdx, int a, int b) => cxrs_mouse_look_set_cursor_keys(modeIdx, a, b);
    internal static void MouseLookResetCursorKeys() => cxrs_mouse_look_reset_cursor_keys();
    internal static void MouseLookActionChanged() => cxrs_mouse_look_action_changed();
    internal static void MouseLookMasterChanged() => cxrs_mouse_look_master_changed();
    internal static void MouseLookSyncAction() => cxrs_mouse_look_sync_action();

    internal static void MouseLookCentre(out int x, out int y)
    {
        int lx = 0, ly = 0;
        cxrs_mouse_look_centre(&lx, &ly);
        x = lx; y = ly;
    }

    internal static int MouseLookWalkPast(nint app, float x, float y, float z, int flags, uint obj, int extra)
        => cxrs_mouse_look_walk_past(app, x, y, z, flags, obj, extra);

    internal static RustMouseLookReportStats MouseLookReport()
    {
        RustMouseLookReportStats s = default;
        cxrs_mouse_look_report(&s);
        return s;
    }

    internal static bool AimAssistReady => cxrs_aim_assist_ready() != 0;
    internal static uint AimAssistTarget => cxrs_aim_assist_target();

    internal static bool AimAssistPoint(out int x, out int y)
    {
        int lx = 0, ly = 0;
        bool ok = cxrs_aim_assist_point(&lx, &ly) != 0;
        x = lx; y = ly;
        return ok;
    }

    internal static int AimAssistCursorId() => cxrs_aim_assist_cursor_id();
    internal static void AimAssistResolve(nint selfPtr) => cxrs_aim_assist_resolve(selfPtr);
    internal static bool AimAssistTakesObject(nint selfPtr) => cxrs_aim_assist_takes_object(selfPtr) != 0;

    internal static bool TargetFireReady => cxrs_target_fire_ready() != 0;
    internal static bool TargetFireInFlight => cxrs_target_fire_in_flight() != 0;
    internal static void TargetFireSetCover(nuint cb) => cxrs_target_fire_set_cover(cb);
    internal static bool TargetFireExec(nint modePtr, nint objPtr) => cxrs_target_fire_exec(modePtr, objPtr) != 0;

    internal static bool TargetFireOverridePick(nint* obj, nint point, out int verdict)
    {
        int v = 0;
        bool ok = cxrs_target_fire_override_pick(obj, point, &v) != 0;
        verdict = v;
        return ok;
    }

    internal static RustActionFeedbackSample ActionFeedbackSample()
    {
        RustActionFeedbackSample s = default;
        cxrs_action_feedback_sample(&s);
        return s;
    }

    internal static int TestMouseLookWinMsg(nint ev) => cxrs_test_mouse_look_win_msg(ev);
    internal static bool TestMouseLookFeedCursor(nint ev, bool gateOpen, int mode)
        => cxrs_test_mouse_look_feed_cursor(ev, gateOpen ? (byte)1 : (byte)0, mode) != 0;
    internal static bool TestMouseLookCursorFreed(int mode) => cxrs_test_mouse_look_cursor_freed(mode) != 0;
    internal static int TestMouseLookWalk(nint appInternal, float x, float y, float z, int flags, uint obj, int extra)
        => cxrs_test_mouse_look_walk(appInternal, x, y, z, flags, obj, extra);
    internal static nint* TestMouseLookSwapNextWin(nint* slot) => cxrs_test_mouse_look_swap_next_win(slot);
    internal static nuint TestMouseLookSwapWalkOrig(nuint fnPtr) => cxrs_test_mouse_look_swap_walk_orig(fnPtr);
    internal static void TestMouseLookSetState(bool action, bool crosshair, byte dragState, int walksRefused)
        => cxrs_test_mouse_look_set_state(action ? (byte)1 : (byte)0, crosshair ? (byte)1 : (byte)0, dragState, walksRefused);

    internal static void TestMouseLookGetState(out bool action, out bool crosshair, out byte dragState, out int walksRefused)
    {
        byte a = 0, c = 0, d = 0;
        int w = 0;
        cxrs_test_mouse_look_get_state(&a, &c, &d, &w);
        action = a != 0; crosshair = c != 0; dragState = d; walksRefused = w;
    }

    internal static void TestTargetFireSetState(bool grading, nint at)
        => cxrs_test_target_fire_set_state(grading ? (byte)1 : (byte)0, at);

    internal static void TestTargetFireGetState(out bool grading, out nint at, out nuint cover)
    {
        byte g = 0;
        nint a = 0;
        nuint c = 0;
        cxrs_test_target_fire_get_state(&g, &a, &c);
        grading = g != 0; at = a; cover = c;
    }

    internal static bool HeadTrackInit(HookService hooks, nuint rigCb, nuint dbMeasCb, nuint dbAimCb)
        => cxrs_head_track_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, rigCb, dbMeasCb, dbAimCb) != 0;

    internal static RustHeadTrackStats HeadTrackStats()
    {
        RustHeadTrackStats s = default;
        cxrs_head_track_stats(&s);
        return s;
    }

    internal static float HeadTrackYawOf(in Quaternion q)
    {
        float* inq = stackalloc float[4];
        inq[0] = q.X; inq[1] = q.Y; inq[2] = q.Z; inq[3] = q.W;
        return cxrs_head_track_yaw_of(inq);
    }

    internal static Vector3 HeadTrackYAxis(in Quaternion q)
    {
        float* inq = stackalloc float[4];
        inq[0] = q.X; inq[1] = q.Y; inq[2] = q.Z; inq[3] = q.W;
        float* outv = stackalloc float[3];
        cxrs_head_track_y_axis(inq, outv);
        return new Vector3(outv[0], outv[1], outv[2]);
    }

    internal static Quaternion HeadTrackRotationArc(Vector3 a, Vector3 b)
    {
        float* av = stackalloc float[3];
        av[0] = a.X; av[1] = a.Y; av[2] = a.Z;
        float* bv = stackalloc float[3];
        bv[0] = b.X; bv[1] = b.Y; bv[2] = b.Z;
        float* q = stackalloc float[4];
        cxrs_head_track_rotation_arc(av, bv, q);
        return new Quaternion(q[0], q[1], q[2], q[3]);
    }

    internal static bool TabTargetInit(HookService hooks)
        => cxrs_tab_target_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool TabTargetActive => cxrs_tab_target_active() != 0;
    internal static uint TabTargetLock => cxrs_tab_target_lock();
    internal static bool TabTargetLockedOn => cxrs_tab_target_locked_on() != 0;
    internal static float TabTargetIdleRemaining() => cxrs_tab_target_live_idle_remaining();
    internal static void TabTargetClearFromUi() => cxrs_tab_target_clear_from_ui();

    internal static nint TabTargetResolveTarget(nint app, uint id, out byte kind)
    {
        byte k = 0;
        nint r = cxrs_tab_target_resolve_target(app, id, &k);
        kind = k;
        return r;
    }

    internal static bool TabTargetDead(nint obj) => cxrs_tab_target_dead(obj) != 0;
    internal static bool TabTargetOnActivate(nint selfPtr) => cxrs_tab_target_on_activate(selfPtr) != 0;
    internal static bool TabTargetConsumeSelectHold() => cxrs_tab_target_consume_select_hold() != 0;
    internal static int TabTargetVanillaDefaultAction(nint selfPtr, nint objPtr) => cxrs_tab_target_vanilla_default_action(selfPtr, objPtr);
    internal static void TabTargetSetKeys(int cycle, int ally, int attack, int clear, int lockCode)
        => cxrs_tab_target_set_keys(cycle, ally, attack, clear, lockCode);
    internal static void TabTargetMasterChanged() => cxrs_tab_target_master_changed();
    internal static void TabTargetSetFrameDragging(bool dragging) => cxrs_tab_target_set_frame_dragging(dragging ? (byte)1 : (byte)0);

    internal static RustTabTargetStats TabTargetStats()
    {
        RustTabTargetStats s = default;
        cxrs_tab_target_stats(&s);
        return s;
    }

    internal static nuint TestTabTargetSwapDefaultActionOrig(nuint fnPtr) => cxrs_test_tab_target_swap_default_action_orig(fnPtr);
    internal static void TestTabTargetSetLock(uint id) => cxrs_test_tab_target_set_lock(id);

    internal static RustInteractInitResult InteractInit(HookService hooks, nuint keyDownCb, nuint keyUpCb, nuint areaLoadedCb)
    {
        RustInteractInitResult r = default;
        cxrs_interact_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, keyDownCb, keyUpCb, areaLoadedCb, &r);
        return r;
    }

    internal static bool HotkeyInputInit(HookService hooks, bool chatEnabled)
        => cxrs_hotkey_input_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, chatEnabled ? (byte)1 : (byte)0) != 0;

    internal static bool HotkeyInputTyping => cxrs_hotkey_input_typing() != 0;
    internal static bool HotkeyInputWantsKey(int key) => cxrs_hotkey_input_wants_key(key) != 0;
    internal static bool HotkeyInputEmit(int code) => cxrs_hotkey_input_emit(code) != 0;
}
