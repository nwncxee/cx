using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>
/// Camera-relative WASD: delegates pre-hooking <c>CClientExoAppInternal::UpdateDriveMode</c> and steering math to
/// <c>CameraDriveRustService</c> via <see cref="RustHost"/>, bridging active mode/gate/free-camera knobs back into Rust.
/// </summary>
public sealed unsafe class CameraDriveService : IExtenderService
{
    internal static bool NoForward => RustHost.CameraDriveStats().NoForward != 0;
    internal static bool Held => RustHost.CameraDriveStats().Held != 0;
    internal static bool Live => RustHost.CameraDriveStats().Live != 0;
    internal static int TurnAxis => RustHost.CameraDriveStats().TurnAxis;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        CameraKnobs.Declare();
        SelfCheckGuard.Run("CameraDrive.SelfCheck", log, () => SelfCheck(log));
        nint readCtxCb = (nint)(delegate* unmanaged[Cdecl]<RustCameraDriveCtx*, void>)&ReadCtx;
        if (!RustHost.CameraDriveInit(hooks, readCtxCb)) return;
        KnobSurface.Note(Report);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void ReadCtx(RustCameraDriveCtx* o)
    {
        if (o == null) return;
        int mode = CameraService.Mode;
        o->FreeActive = FreeCameraService.Active ? (byte)1 : (byte)0;
        o->Mode = mode;
        o->LockedOn = TabTargetService.LockedOn ? (byte)1 : (byte)0;
        o->GateUp = CameraService.GateUp ? (byte)1 : (byte)0;
        if ((uint)mode < (uint)CameraModes.ByMode.Length)
        {
            CameraModeKnobs mk = CameraModes.ByMode[mode];
            o->ModeEnabled = mk.Enabled.V ? (byte)1 : (byte)0;
            o->ModeDrive = mk.Drive.V ? (byte)1 : (byte)0;
            o->ModeFace = mk.Face.V ? (byte)1 : (byte)0;
            o->ModeSideRun = mk.SideRun.V ? (byte)1 : (byte)0;
            o->TurnRate = mk.Turn.V;
            o->Hz = mk.Hz.V;
        }
    }

    private static (int run, int walk) ForwardSlots(bool face, float f, int run, int walk)
        => RustHost.CameraDriveForwardSlots(face, f, run, walk);

    private static float Heading(float rx, float ry, float f, float s)
        => RustHost.CameraDriveHeading(rx, ry, f, s);

    private static int Tenths(float deg) => RustHost.CameraDriveTenths(deg);

    private static float Slew(float from, float to, float rate, float dt)
        => RustHost.CameraDriveSlew(from, to, rate, dt);

    private static string WhyName(byte why) => why switch
    {
        0 => "active",
        1 => "no key held",
        2 => "layout probe failed",
        3 => "no live camera mode",
        4 => "off for this mode",
        5 => "camera held down",
        6 => "no world camera",
        7 => "no player creature",
        8 => "creature not drivable",
        9 => "forward and back cancel",
        10 => "free camera",
        11 => "CX camera off for this mode",
        12 => "turning the camera",
        _ => "unknown",
    };

    private static string Report()
    {
        RustCameraDriveStats st = RustHost.CameraDriveStats();
        int mode = CameraService.Mode;
        string on = mode < 0 ? "?" : !CameraModes.ByMode[mode].Enabled.V ? "off (master)" : CameraModes.ByMode[mode].Drive.V ? "on" : "off";
        return FormattableString.Invariant(
            $"camera drive: {on} ({(mode < 0 ? "no mode" : CameraModes.ByMode[mode].G.Name)}) heading {st.Tenths / 10f:0.0} | {(st.Why == 0 ? "active" : "held down: " + WhyName(st.Why))} | {st.Sends} send(s), {st.Latches} latch(es), {st.Aborts} abort(s){(mode < 0 ? "" : $", hz {CameraModes.ByMode[mode].Hz.V:0.#} turn {CameraModes.ByMode[mode].Turn.V:0}")}");
    }

    /// <summary>The heading maths and the forward-slot hand-off off-device: the four cardinal keys against a camera
    /// looking north (right = +X), and which forward key the engine sees for each held pair.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "CameraDrive.SelfCheck");
        static int T(float rx, float ry, float f, float s) => Tenths(Heading(rx, ry, f, s));
        check.Expect(T(1, 0, 1, 0) == 900, "W walks north (90°)");
        check.Expect(T(1, 0, -1, 0) == 2700, "S walks south (270°)");
        check.Expect(T(1, 0, 0, 1) == 0, "D walks east (0°)");
        check.Expect(T(1, 0, 0, -1) == 1800, "A walks west (180°)");
        check.Expect(T(1, 0, 1, 1) == 450, "W+D is the 45° diagonal");
        check.Expect(T(0, 1, 1, 0) == 1800, "camera turned to look west: W walks west");
        check.Expect(Tenths(Slew(350f, 10f, 540f, 0.01f)) == 3554, "the slew takes the short way across 0 and wraps");
        check.Expect(Tenths(Slew(10f, 350f, 540f, 0.01f)) == 46 && Slew(10f, 350f, 0f, 0.01f) == 350f, "and back; rate 0 snaps");
        check.Expect(Slew(90f, 270f, 540f, 1f) == 270f, "a reach within the budget lands exactly");
        check.Expect(ForwardSlots(false, 1f, 0, 1) == (0, 1) && ForwardSlots(true, 1f, 0, 1) == (0, 1), "the walk key alone walks in both modes");
        check.Expect(ForwardSlots(false, 1f, 1, 0) == (1, 0) && ForwardSlots(true, 1f, 1, 0) == (1, 0), "the run key alone runs");
        check.Expect(ForwardSlots(false, 1f, 1, 1) == (1, 1) && ForwardSlots(true, 1f, 1, 1) == (1, 1), "walk + run held: run wins (the engine checks run first)");
        check.Expect(ForwardSlots(false, 0f, 0, 0) == (1, 0), "strafe alone, non-face: forward run carries the heading");
        check.Expect(ForwardSlots(true, 0f, 0, 0) == (0, 0) && ForwardSlots(true, -1f, 0, 0) == (0, 0), "strafe or back alone, face: no forward key");
        check.Expect(ForwardSlots(false, 0f, 1, 1) == (1, 0), "forward + back cancel with a strafe, non-face: run along the strafe");
        log.Info(check.Ok ? "CameraDrive.SelfCheck: passed" : "CameraDrive.SelfCheck: FAILED");
    }
}
