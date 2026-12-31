using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat;
using CX.Services.Dialog;
using CX.Ui;

namespace CX.Services.Camera;

/// <summary>Bridge callbacks for shared Slice 3 Rust camera, free-cam, and mouse-look services (0 mutable statics).</summary>
internal static unsafe class CameraBridge
{
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte HitTest(int x, int y) => UiHost.HitTest(x, y) != null ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte AnyKbOwner() => UiHost.AnyKeyboardOwner ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte AnySuppress() => UiHost.AnySuppressChords ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte AnyBlocksActionCam() => UiHost.AnyBlocksActionCamera ? (byte)1 : (byte)0;

    /// <summary>With the HUD hidden only the conversation still draws, so only it counts.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte AnyFreesCursor()
        => (GameGate.InGame ? UiHost.AnyFreesCursor : DialogService.SnapRectOut(out _)) ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte ChatWantsKey() => ChatService.WantsKey ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CameraCut() => AlloyRenderer.CameraCut();

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte DbFacade(nint camPtr, uint* outDb)
    {
        if (outDb == null) return 0;
        DbId id = Facade.CameraId(camPtr);
        if (!SceneDb.Cameras.Valid(id)) return 0;
        *outDb = id.Value;
        return 1;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void DbRead(uint dbVal, float* outPos3, float* outFov)
    {
        var db = new DbId(dbVal);
        if (outPos3 != null)
        {
            Vector3 p = DbCamera.PosOf(db);
            outPos3[0] = p.X; outPos3[1] = p.Y; outPos3[2] = p.Z;
        }
        if (outFov != null) *outFov = DbCamera.ViewAngleOf(db);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void DbPlace(uint dbVal, float* pos3, float* rotXyzw4)
    {
        if (pos3 == null || rotXyzw4 == null) return;
        var db = new DbId(dbVal);
        DbCamera.SetOrientation(db, new Quaternion(rotXyzw4[0], rotXyzw4[1], rotXyzw4[2], rotXyzw4[3]));
        DbCamera.SetPosition(db, new Vector3(pos3[0], pos3[1], pos3[2]));
        DbCamera.Publish(db);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void DbSetFov(uint dbVal, float fov) => DbCamera.SetViewAngle(new DbId(dbVal), fov);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void FreeSpeedSync(float speed) => PhotoMode.Speed.Set(speed);

    internal static void Configure()
    {
        var cfg = new RustCameraUiBridgeConfig
        {
            HitTestCb = (nuint)(delegate* unmanaged[Cdecl]<int, int, byte>)&HitTest,
            AnyKbOwnerCb = (nuint)(delegate* unmanaged[Cdecl]<byte>)&AnyKbOwner,
            AnySuppressCb = (nuint)(delegate* unmanaged[Cdecl]<byte>)&AnySuppress,
            AnyBlocksActionCamCb = (nuint)(delegate* unmanaged[Cdecl]<byte>)&AnyBlocksActionCam,
            AnyFreesCursorCb = (nuint)(delegate* unmanaged[Cdecl]<byte>)&AnyFreesCursor,
            ChatWantsKeyCb = (nuint)(delegate* unmanaged[Cdecl]<byte>)&ChatWantsKey,
            CameraCutCb = (nuint)(delegate* unmanaged[Cdecl]<void>)&CameraCut,
            DbFacadeCb = (nuint)(delegate* unmanaged[Cdecl]<nint, uint*, byte>)&DbFacade,
            DbReadCb = (nuint)(delegate* unmanaged[Cdecl]<uint, float*, float*, void>)&DbRead,
            DbPlaceCb = (nuint)(delegate* unmanaged[Cdecl]<uint, float*, float*, void>)&DbPlace,
            DbSetFovCb = (nuint)(delegate* unmanaged[Cdecl]<uint, float, void>)&DbSetFov,
            FreeSpeedSyncCb = (nuint)(delegate* unmanaged[Cdecl]<float, void>)&FreeSpeedSync,
            DbStandingHeadCb = (nuint)(delegate* unmanaged[Cdecl]<nint, int, float>)&StandingHead.Of,
            AlloyOn = Renderer.On ? (byte)1 : (byte)0,
        };
        RustHost.CameraBridgeConfigure(in cfg);
    }
}

/// <summary>The camera layer: thin wrapper backed by <c>cx_host::services::camera</c>.</summary>
public sealed unsafe class CameraService : IExtenderService
{
    internal enum Gate { Active, NoModule, NotWorldCamera, Dialog, Cutscene, ClearView, Attached, Locked, Mode, Off }

    internal static readonly string[] GateNames =
        { "active", "no module", "not the world camera", "dialog camera", "cutscene", "clear-view pending",
          "attached elsewhere", "server lock", "unknown camera mode", "CX camera off for this mode" };

    private static readonly string[] HoldNames =
        { "recentering", "off for this mode", "no player creature", "orbiting", "orbit grace", "strafing or backing", "in the dead-zone", "idle", "centered",
          "in combat, moved by the game" };

    private const float JumpDeg = 30f, EaseGain = 3f;
    internal const byte CreatureType = 5;   // not-an-offset: CNWCObject::Type for a creature

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        CameraKnobs.Declare();
        CameraBridge.Configure();
        StandingHead.Init(log);
        SelfCheckGuard.Run("CameraService", log, () =>
        {
            CameraKnobs.SelfCheck(log);
            SelfCheck(log);
        });
        byte kind = RustHost.CameraInit(hooks);
        if (kind == 0) return;
        SceneRay.Init();
        if (kind == 2)
        {
            DbAnimCamera.FeelBefore = &DbBefore;
            DbAnimCamera.FeelAfter = &DbAfter;
        }
        KnobSurface.Note(Report);
    }

    private static void DbBefore(IntPtr self, float dt) => RustHost.CameraDbBefore(self, dt);
    private static void DbAfter(IntPtr self, float dt) => RustHost.CameraDbAfter(self, dt);

    internal static void SettleFlag(ref int flags, bool rigWantsOff, ref bool weSet)
        => RustHost.CameraSettleFlag(ref flags, rigWantsOff, ref weSet);

    internal static IntPtr PlayerCreature() => RustHost.CameraPlayerCreature();
    internal static IntPtr App() => RustHost.CameraApp();
    internal static void Rendered(out Vector3 pos, out float yaw, out float pitch, out float fov)
        => RustHost.CameraRendered(out pos, out yaw, out pitch, out fov);
    internal static int Mode => RustHost.CameraMode();
    internal static IntPtr Module() => RustHost.CameraModule();
    internal static int AreaCreatures() => RustHost.CameraAreaCreatures();

    internal static Quaternion Pose(float yawDeg, float pitchDeg) => RustHost.CameraPose(yawDeg, pitchDeg);
    internal static Vector3 Forward(in Quaternion q) => RustHost.CameraForward(in q);
    internal static Vector3 Right(in Quaternion q) => RustHost.CameraRight(in q);
    internal static Vector3 Rig(Vector3 pos, Quaternion q, float offX, float offY, out bool offsetOn)
        => RustHost.CameraRig(pos, q, offX, offY, out offsetOn);

    private static float Wrap(float deg) => RustHost.FreeCamWrap(deg);
    private static float FacingYaw(float x, float y) => x == 0f && y == 0f ? 0f : MathF.Atan2(-x, y) / (MathF.PI / 180f);
    private static bool Locomotion(short anim) => anim is 2 or 3 or 4 or 0x4e or 0x4f or (>= 0x54 and <= 0x57);

    private static float SmoothDamp(float cur, float target, ref float vel, float smooth, float dt)
    {
        float omega = 2f / MathF.Max(smooth, 1e-4f);
        float x = omega * dt;
        float exp = 1f / (1f + x + 0.48f * x * x + 0.235f * x * x * x);
        float change = cur - target;
        float temp = (vel + omega * change) * dt;
        vel = (vel - omega * temp) * exp;
        return target + (change + temp) * exp;
    }

    internal static string PeriodLine(bool offsetOn)
    {
        RustCameraPeriodStats p = RustHost.CameraTakePeriod(offsetOn);
        string gate = GateNames[Math.Clamp(p.Gate, 0, GateNames.Length - 1)];
        return Inv($"[camera] Control {p.CallsMin}..{p.CallsMax} call(s)/present over {p.Frames} presents; ")
             + Inv($"view angle first read {p.FovFirst:0.##}, {p.FovRewrites} rewrite(s) between ours; gate: {gate}, ")
             + Inv($"mode {p.Mode}, yaw {p.Yaw:0.#} pitch {p.Pitch:0.#} dist {p.Dist:0.#}, offset {(p.OffsetOn != 0 ? "on" : "off")}; ")
             + Inv($"engine pull-ins {p.PullIns} (offset off) / {p.PullInsOffset} (offset on); ")
             + Inv($"yaw jumps {p.YawJumps} (largest step {p.YawMaxStep:0.#} deg)");
    }

    private static string Inv(FormattableString f) => FormattableString.Invariant(f);

    private static string Report()
    {
        RustCameraReportStats r = RustHost.CameraReport();
        return Report(r.Mode, r.OffsetOn != 0, in r);
    }

    internal static string Report(int mode, bool offsetOn)
    {
        RustCameraReportStats r = RustHost.CameraReport();
        return Report(mode, offsetOn, in r);
    }

    private static string Report(int mode, bool offsetOn, in RustCameraReportStats r)
    {
        _ = offsetOn;
        CameraModeKnobs? m = mode is >= 0 and < 3 ? CameraModes.ByMode[mode] : null;
        string knobs = m == null ? "" :
            Inv($"; {m.G.Name}: fov {m.Fov.V:0.#} lag {m.LagPos.V:0.##}/{m.LagRot.V:0.##}/{m.LagZoom.V:0.##} pitchcurve {m.PitchCurve.V:0.##}@{m.PitchRef.V:0.#}")
          + Inv($" offset {m.OffsetX.V:0.##} {m.OffsetY.V:0.##}")
          + (r.Head > 0f ? Inv($" ({r.Lift:+0.##;-0.##;+0} for a head at {r.Head:0.##} m)") : "");
        int holdIdx = Math.Clamp(r.Hold, 0, HoldNames.Length - 1);
        string recenter = m == null ? "" : !m.Recenter.V ? "; recenter off" :
            Inv($"; recenter {HoldNames[holdIdx]}{(r.Hold == 0 ? Inv($" {r.RecenterVel:+0;-0} deg/s") : "")} (rate {m.Rate.V:0} deadzone {m.DeadZone.V:0} grace {m.Grace.V:0.#} idle {m.Idle.V:0.#}@{m.IdleRate.V:0})");
        string curve = r.Gate == 0 && r.OutPitch != r.Pitch ? Inv($"->{r.OutPitch:0.#}") : "";
        string zoom = r.Gate == 0 && MathF.Abs(r.SDist - r.Dist) > 0.05f ? Inv($"->{r.SDist:0.#}") : "";
        string gateText = r.Gate == 0 ? "active" : "held down: " + GateNames[Math.Clamp(r.Gate, 0, GateNames.Length - 1)];
        return Inv($"camera: pos ({r.PosX:0.0}, {r.PosY:0.0}, {r.PosZ:0.0}) yaw {r.Yaw:0.#} pitch {r.Pitch:0.#}{curve} dist {r.Dist:0.#}{zoom} fov {r.FovRead:0.#}")
             + $" | {gateText}{knobs}{recenter}";
    }

    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        static bool Near(Vector3 a, Vector3 b) => (a - b).Length() < 1e-4f;
        Vector3 f0 = Forward(Pose(0, 0));
        check.Expect(Near(f0, new Vector3(0, 0, 1)), "pitch 0 is straight above the focus (top-down)");
        Vector3 f90 = Forward(Pose(0, 90));
        check.Expect(Near(f90, new Vector3(0, -1, 0)), "yaw 0 pitch 90 sits due south, looking north (+Y)");
        Vector3 fy = Forward(Pose(90, 90));
        check.Expect(Near(fy, new Vector3(1, 0, 0)) || Near(fy, new Vector3(-1, 0, 0)), "yaw turns about Z");
        check.Expect(MathF.Abs(Pose(30, 45).Length() - 1f) < 1e-5f, "the pose is a unit quaternion");
        check.Expect(Near(Right(Pose(0, 90)), new Vector3(1, 0, 0)) && Near(Right(Pose(0, 30)), new Vector3(1, 0, 0)), "right is +X looking north at any pitch");
        check.Expect(Near(Right(Pose(90, 60)), new Vector3(0, 1, 0)) || Near(Right(Pose(90, 60)), new Vector3(0, -1, 0)), "right turns with yaw");
        check.Expect(MathF.Abs(Wrap(350f - 10f) + 20f) < 1e-5f, "yaw lag takes the short way round");
        check.Expect(FacingYaw(0, 1) == 0f && MathF.Abs(FacingYaw(1, 0) + 90f) < 1e-4f && MathF.Abs(FacingYaw(-1, 0) - 90f) < 1e-4f,
          "facing north is yaw 0, east -90, west +90 (the engine's Yaw(Vector))");
        check.Expect(Locomotion(2) && Locomotion(0x57) && !Locomotion(0) && !Locomotion(0x58), "the locomotion set");
        check.Expect((int)Gate.Off == 9 && GateNames.Length == 10 && GateNames[(int)Gate.Off].Contains("off"), "the mode master is the last gate and has its name");
        check.Expect(Math.Clamp(120f * EaseGain, -60f, 60f) == 60f && MathF.Abs(Math.Clamp(5f * EaseGain, -60f, 60f) - 15f) < 1e-5f, "the ease caps at the rate and slows near the target");
        float prev = float.NaN, max = 0f;
        int jumps = 0;
        void Watch(float yaw, bool cut)
        {
            float step = cut || float.IsNaN(prev) ? 0f : MathF.Abs(Wrap(yaw - prev));
            prev = yaw;
            if (step > JumpDeg) jumps++;
            if (step > max) max = step;
        }
        Watch(350f, false); Watch(5f, false); Watch(-20f, false);
        check.Expect(jumps == 0 && MathF.Abs(max - 25f) < 1e-3f, "a 15 deg step across 0 and a 25 deg step are no jumps");
        Watch(70f, false); Watch(250f, true);
        check.Expect(jumps == 1 && MathF.Abs(max - 90f) < 1e-3f, "a 90 deg step is one jump; a cut frame is no step at all");
        float v = 0, x = 0;
        for (int i = 0; i < 240; i++) x = SmoothDamp(x, 1f, ref v, 0.2f, 1f / 60f);
        check.Expect(MathF.Abs(x - 1f) < 1e-3f, "the spring settles on its target");
        log.Info(check.Ok ? "CameraService.SelfCheck: passed" : "CameraService.SelfCheck: FAILED");
    }
}
