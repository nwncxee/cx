using System;
using System.Globalization;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Camera;

/// <summary>The free camera: thin wrapper backed by <c>cx_host::services::free_cam</c>.</summary>
public sealed unsafe class FreeCameraService : IExtenderService
{
    private static readonly string[] WhyNames = { "", "", "camera held down", "in combat", "no player creature", "at the leash" };

    public static bool Active => RustHost.FreeCamActive;

    private sealed class NoticeState { public ExtenderLog? Log; }
    private static readonly NoticeState S = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        CameraKnobs.Declare();
        CameraBridge.Configure();
        FreeCam.G.Status = Report;
        SelfCheckGuard.Run("FreeCamera.SelfCheck", log, () => SelfCheck(log));
        if (!EngineLayout.Require(log, "FreeCamera", "CNWCModule", "CNWCCreature", "CNWCObject", "CGuiInGame",
                                  "CClientExoApp", "CClientExoAppInternal")) return;
        if (!SymbolMap.Require(log, "FreeCamera", SymbolMap.WinMessageHandler, SymbolMap.GuiInGameToggleOff, SymbolMap.GuiInGameUnToggleOff)) return;

        if (!RustHost.FreeCamInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte, float, float, byte, void>)&OnNotice)) return;
        KnobSurface.Note(Report);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnNotice(byte w, float leashR, float serverMax, byte gate)
    {
        ExtenderLog? log = S.Log;
        if (log == null) return;
        const byte WhyGate = 2, WhyLeash = 5;
        if (w == WhyLeash)
        {
            Notice.Show(log, FormattableString.Invariant(
                $"[camera] free camera at the leash: {leashR:0.#} m from your character ({(serverMax >= 0f ? "the server's camera limit" : "free.leash")})"));
            return;
        }
        string why = w == WhyGate
            ? CameraService.GateNames[Math.Clamp(gate, 0, CameraService.GateNames.Length - 1)]
            : WhyNames[Math.Clamp(w, 0, WhyNames.Length - 1)];
        Notice.Show(log, $"[camera] free camera off: {why}");
    }

    internal static void FovChanged() => RustHost.FreeCamFovChanged();
    internal static void RollChanged() => RustHost.FreeCamRollChanged();

    internal static void Toggle()
    {
        ExtenderLog? log = S.Log;
        if (log == null) return;
        RustFreeCamToggleResult r = RustHost.FreeCamToggle();
        if (r.Outcome == 0)
        {
            Notice.Show(log, "[camera] free camera off");
            return;
        }
        if (r.Outcome == 2)
        {
            string reason = r.RefusalKind switch
            {
                0 => "not armed on this platform (see the log)",
                1 => "no live camera yet -- log in first",
                2 => CameraService.GateNames[Math.Clamp(r.Gate, 0, CameraService.GateNames.Length - 1)],
                3 => "no player creature",
                4 => "in combat - try again after the fight",
                _ => "no world camera",
            };
            Notice.Show(log, "[camera] free camera refused: " + reason);
            return;
        }
        KnobPanelService.Close();
        Notice.Show(log, FormattableString.Invariant(
            $"[camera] free camera on: move keys fly, Space/C up/down, Z/X roll, Shift fast, wheel = speed, right-drag looks; leash {r.LeashR:0.#} m; Escape or /free enter returns"));
    }

    private static string Report()
    {
        RustFreeCamStats s = RustHost.FreeCamStats();
        return FormattableString.Invariant(
            $"{(s.Active != 0 ? $"ON at ({s.PosX:0.0}, {s.PosY:0.0}, {s.PosZ:0.0}) yaw {s.Yaw:0.#} pitch {s.Pitch:0.#} roll {s.Roll:0.#} fov {s.Fov:0.#}{(s.Leashed != 0 ? " AT THE LEASH" : "")}" : "off")} | speed {FreeCam.Speed.V:0.##} fov {(FreeCam.Fov.V > 0 ? FreeCam.Fov.V.ToString("0.#", CultureInfo.InvariantCulture) : "keep")} roll {FreeCam.Roll.V:0.#} leash {FreeCam.Leash.V:0.#} sens {FreeCam.Sens.V:0.##} turn {FreeCam.Turn.V:0} | {s.Entries} entr{(s.Entries == 1 ? "y" : "ies")}, {s.LeashHits} leash contact(s)");
    }

    private static Quaternion PoseRoll(float yawDeg, float pitchDeg, float rollDeg)
        => RustHost.FreeCamPoseRoll(yawDeg, pitchDeg, rollDeg);

    private static float Wrap(float deg) => RustHost.FreeCamWrap(deg);

    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "FreeCamera.SelfCheck");
        check.Expect(PoseRoll(30f, 60f, 0f) == CameraService.Pose(30f, 60f), "no roll is the engine's pose");
        Vector3 right = CameraService.Right(PoseRoll(0f, 90f, 90f));
        check.Expect(MathF.Abs(MathF.Abs(right.Z) - 1f) < 1e-4f && MathF.Abs(right.X) < 1e-4f, "a 90 roll tips right onto the vertical");
        Vector3 look = -CameraService.Forward(PoseRoll(0f, 90f, 90f));
        check.Expect((look - new Vector3(0f, 1f, 0f)).Length() < 1e-4f, "roll keeps the view direction");
        check.Expect(MathF.Abs(PoseRoll(45f, 70f, 33f).Length() - 1f) < 1e-5f, "the rolled pose is a unit quaternion");
        check.Expect(Wrap(370f) == 10f && Wrap(-190f) == 170f, "yaw wraps");
        log.Info(check.Ok ? "FreeCamera.SelfCheck: passed" : "FreeCamera.SelfCheck: FAILED");
    }
}
