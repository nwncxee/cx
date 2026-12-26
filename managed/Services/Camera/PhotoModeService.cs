using System;
using System.Globalization;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Camera;

/// <summary>Photo mode (it was the free camera): the camera, a thin wrapper backed by <c>cx_host::services::free_cam</c>,
/// and the scene toolset docked bottom-right (<see cref="PhotoPanel"/>).</summary>
public sealed unsafe class PhotoModeService : IExtenderService
{
    private static readonly string[] WhyNames = { "", "", "camera held down", "in combat", "no player creature", "at the leash", "disabled" };

    public static bool Active => RustHost.FreeCamActive;

    private sealed class NoticeState { public ExtenderLog? Log; }
    private static readonly NoticeState S = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        CameraKnobs.Declare();
        CommandRegistry.Global.Register("/photomode", "Enter photo mode, or leave it", ToggleCommand, "/pm");
        CameraBridge.Configure();
        PhotoMode.G.Status = Report;
        SelfCheckGuard.Run("PhotoMode.SelfCheck", log, () => SelfCheck(log));
        SelfCheckGuard.Run("PhotoPanel.SelfCheck", log, () => PhotoPanel.SelfCheck(log));
        if (!EngineLayout.Require(log, "PhotoMode", "CNWCModule", "CNWCCreature", "CNWCObject", "CGuiInGame",
                                  "CClientExoApp", "CClientExoAppInternal")) return;
        if (!SymbolMap.Require(log, "PhotoMode", SymbolMap.WinMessageHandler, SymbolMap.GuiInGameToggleOff, SymbolMap.GuiInGameUnToggleOff)) return;

        if (!RustHost.FreeCamInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte, float, float, byte, void>)&OnNotice,
                                  (nuint)(delegate* unmanaged[Cdecl]<void>)&OnToggleKey)) return;
        ToggleKeyChanged();
        FlightKeysChanged();
        PanelKeyChanged();
        PlayKeyChanged();
        PointKeyChanged();
        ReplaceKeyChanged();
        PhotoPanel.Attach(log);
        KnobSurface.Note(Report);
        Capabilities.Register("photomode", 1, static () => PhotoMode.Enabled.V);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnNotice(byte w, float leashR, float serverMax, byte gate)
    {
        ExtenderLog? log = S.Log;
        if (log == null) return;
        const byte WhyGate = 2, WhyLeash = 5, WhyDisabled = 6;
        if (w == WhyLeash)
        {
            Notice.Show(log, FormattableString.Invariant(
                $"[camera] photo mode at the leash: {leashR:0.#} m from your character ({(serverMax >= 0f ? "the server's camera limit" : "photo.leash")})"));
            return;
        }
        if (w == WhyDisabled)
        {
            Notice.Show(log, $"[camera] photo mode off: {(PhotoMode.Enabled.Enforced ? "disabled by the server" : "disabled")}");
            return;
        }
        string why = w == WhyGate
            ? CameraService.GateNames[Math.Clamp(gate, 0, CameraService.GateNames.Length - 1)]
            : WhyNames[Math.Clamp(w, 0, WhyNames.Length - 1)];
        Notice.Show(log, $"[camera] photo mode off: {why}");
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnToggleKey() => Toggle();

    /// <summary>Hands Rust the SDL code of <c>photo.togglekey</c>; unbound or an unknown name binds nothing.</summary>
    internal static void ToggleKeyChanged()
    {
        string name = PhotoMode.ToggleKey.V;
        int code = Math.Max(KeyNames.Code(name), 0);
        if (code == 0 && !string.IsNullOrWhiteSpace(name))
            S.Log?.Info($"PhotoMode: '{name}' is not an SDL key name; nothing bound");
        RustHost.FreeCamSetToggleKey(code);
    }

    /// <summary>Hands Rust the SDL codes of the photo mode flight keys; unbound or unknown names bind nothing.</summary>
    internal static void FlightKeysChanged()
    {
        static int Code(string name, string key)
        {
            int code = Math.Max(KeyNames.Code(name), 0);
            if (code == 0 && !string.IsNullOrWhiteSpace(name))
                S.Log?.Info($"PhotoMode: '{name}' for {key} is not an SDL key name; nothing bound");
            return code;
        }
        RustHost.FreeCamSetFlightKeys(
            Code(PhotoMode.UpKey.V, "photo.upkey"),
            Code(PhotoMode.DownKey.V, "photo.downkey"),
            Code(PhotoMode.RollLeftKey.V, "photo.rollleftkey"),
            Code(PhotoMode.RollRightKey.V, "photo.rollrightkey"));
    }

    /// <summary>Hands Rust the SDL code of <c>photo.panelkey</c>, which hides and shows the toolset.</summary>
    internal static void PanelKeyChanged()
    {
        string name = PhotoMode.PanelKey.V;
        int code = Math.Max(KeyNames.Code(name), 0);
        if (code == 0 && !string.IsNullOrWhiteSpace(name))
            S.Log?.Info($"PhotoMode: '{name}' for photo.panelkey is not an SDL key name; nothing bound");
        RustHost.PhotoSetPanelKey(code);
    }

    /// <summary>Hands Rust the SDL code of <c>photo.playkey</c>, which plays and pauses the timeline.</summary>
    internal static void PlayKeyChanged()
    {
        string name = PhotoMode.PlayKey.V;
        int code = Math.Max(KeyNames.Code(name), 0);
        if (code == 0 && !string.IsNullOrWhiteSpace(name))
            S.Log?.Info($"PhotoMode: '{name}' for photo.playkey is not an SDL key name; nothing bound");
        RustHost.cxrs_free_cam_set_play_key(code);
    }

    /// <summary>Hands Rust the SDL code of <c>photo.pointkey</c>, which adds a point to the camera's path.</summary>
    internal static void PointKeyChanged()
    {
        string name = PhotoMode.PointKey.V;
        int code = Math.Max(KeyNames.Code(name), 0);
        if (code == 0 && !string.IsNullOrWhiteSpace(name))
            S.Log?.Info($"PhotoMode: '{name}' for photo.pointkey is not an SDL key name; nothing bound");
        RustHost.cxrs_free_cam_set_point_key(code);
    }

    /// <summary>Hands Rust the SDL code of <c>photo.replacekey</c>, which puts the moment into the key the timeline stands on.</summary>
    internal static void ReplaceKeyChanged()
    {
        string name = PhotoMode.ReplaceKey.V;
        int code = Math.Max(KeyNames.Code(name), 0);
        if (code == 0 && !string.IsNullOrWhiteSpace(name))
            S.Log?.Info($"PhotoMode: '{name}' for photo.replacekey is not an SDL key name; nothing bound");
        RustHost.cxrs_free_cam_set_replace_key(code);
    }

    internal static void MasterChanged() => RustHost.FreeCamEnabledChanged();
    internal static void FovChanged() => RustHost.FreeCamFovChanged();
    internal static void RollChanged() => RustHost.FreeCamRollChanged();

    /// <summary><c>/photomode</c> and <c>/pm</c>. Words after it change nothing: <c>/pm</c> is a private message in
    /// other games, and one typed here by habit must not throw the camera out.</summary>
    private static string? ToggleCommand(string args)
    {
        if (args.Length > 0) return "[photo] /photomode and /pm enter or leave photo mode and take no words after them; nothing was sent. A private message is /t.";
        Toggle();
        return null;
    }

    internal static void Toggle()
    {
        ExtenderLog? log = S.Log;
        if (log == null) return;
        RustFreeCamToggleResult r = RustHost.FreeCamToggle();
        if (r.Outcome == 0)
        {
            Notice.Show(log, "[camera] photo mode off");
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
                5 => "no world camera",
                _ => PhotoMode.Enabled.Enforced ? "disabled by the server" : "disabled (enable photo.enabled first)",
            };
            Notice.Show(log, "[camera] photo mode refused: " + reason);
            return;
        }
        KnobPanelService.Close();
        static string Label(string v) => string.IsNullOrWhiteSpace(v) ? "-" : v;
        string up = Label(PhotoMode.UpKey.V);
        string down = Label(PhotoMode.DownKey.V);
        string rollL = Label(PhotoMode.RollLeftKey.V);
        string rollR = Label(PhotoMode.RollRightKey.V);
        string panel = Label(PhotoMode.PanelKey.V);
        Notice.Show(log, FormattableString.Invariant(
            $"[camera] photo mode on: move keys fly, {up}/{down} up/down, {rollL}/{rollR} roll, Shift fast, wheel = speed, right-drag looks; {panel} hides the toolset; leash {r.LeashR:0.#} m; Escape, /photomode or /pm returns"));
    }

    private static string Report()
    {
        RustFreeCamStats s = RustHost.FreeCamStats();
        string state = s.Active != 0
            ? $"ON at ({s.PosX:0.0}, {s.PosY:0.0}, {s.PosZ:0.0}) yaw {s.Yaw:0.#} pitch {s.Pitch:0.#} roll {s.Roll:0.#} fov {s.Fov:0.#}{(s.Leashed != 0 ? " AT THE LEASH" : "")}"
            : PhotoMode.Enabled.V ? "off"
            : PhotoMode.Enabled.Enforced ? "disabled by server"
            : "disabled";
        return FormattableString.Invariant(
            $"{state} | speed {PhotoMode.Speed.V:0.##} fov {(PhotoMode.Fov.V > 0 ? PhotoMode.Fov.V.ToString("0.#", CultureInfo.InvariantCulture) : "keep")} roll {PhotoMode.Roll.V:0.#} leash {PhotoMode.Leash.V:0.#} sens {PhotoMode.Sens.V:0.##} turn {PhotoMode.Turn.V:0} exitoncombat {(PhotoMode.ExitOnCombat.V ? "on" : "off")} | {s.Entries} entr{(s.Entries == 1 ? "y" : "ies")}, {s.LeashHits} leash contact(s)");
    }

    private static Quaternion PoseRoll(float yawDeg, float pitchDeg, float rollDeg)
        => RustHost.FreeCamPoseRoll(yawDeg, pitchDeg, rollDeg);

    private static float Wrap(float deg) => RustHost.FreeCamWrap(deg);

    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "PhotoMode.SelfCheck");
        check.Expect(PoseRoll(30f, 60f, 0f) == CameraService.Pose(30f, 60f), "no roll is the engine's pose");
        Vector3 right = CameraService.Right(PoseRoll(0f, 90f, 90f));
        check.Expect(MathF.Abs(MathF.Abs(right.Z) - 1f) < 1e-4f && MathF.Abs(right.X) < 1e-4f, "a 90 roll tips right onto the vertical");
        Vector3 look = -CameraService.Forward(PoseRoll(0f, 90f, 90f));
        check.Expect((look - new Vector3(0f, 1f, 0f)).Length() < 1e-4f, "roll keeps the view direction");
        check.Expect(MathF.Abs(PoseRoll(45f, 70f, 33f).Length() - 1f) < 1e-5f, "the rolled pose is a unit quaternion");
        check.Expect(Wrap(370f) == 10f && Wrap(-190f) == 170f, "yaw wraps");
        bool named = false;
        foreach (CommandRegistry.Command c in CommandRegistry.Global.Commands)
            named |= c.Name == "/photomode" && Array.IndexOf(c.Aliases, "/pm") >= 0;
        check.Expect(named, "/photomode and /pm are chat commands");
        check.Expect(ToggleCommand("bob hello") is { } said && said.Contains("nothing was sent", StringComparison.Ordinal) && !Active,
            "/pm with words after it says so and does not enter");
        check.Expect(ServerPolicy.Holdable(PhotoMode.Enabled, "0", out _), "photo.enabled is holdable by a server");
        bool held = ServerPolicy.Set("photo.enabled", "0");
        try
        {
            check.Expect(held && PhotoMode.Enabled.Enforced && !PhotoMode.Enabled.V && !PhotoMode.Enter.Enabled!(),
                "holding photo.enabled=0 enforces off and disables the enter button");
            RustFreeCamToggleResult heldToggle = RustHost.FreeCamToggle();
            check.Expect(heldToggle.Outcome == 2 && heldToggle.RefusalKind == 6,
                "photo mode refuses with disabled while photo.enabled=0 is held");
        }
        finally
        {
            ServerPolicy.Set("photo.enabled", "");
        }
        check.Expect(!PhotoMode.Enabled.Enforced && PhotoMode.Enabled.V && PhotoMode.Enter.Enabled!(),
            "releasing photo.enabled restores player value and button enabled state");
        RustFreeCamToggleResult releasedToggle = RustHost.FreeCamToggle();
        check.Expect(releasedToggle.Outcome == 2 && releasedToggle.RefusalKind == 0,
            "releasing photo.enabled falls back to normal armed check off-device");
        check.Expect(ServerPolicy.Holdable(PhotoMode.ExitOnCombat, "0", out _), "photo.exitoncombat is holdable by a server");
        bool heldCombat = ServerPolicy.Set("photo.exitoncombat", "0");
        try
        {
            check.Expect(heldCombat && PhotoMode.ExitOnCombat.Enforced && !PhotoMode.ExitOnCombat.V,
                "holding photo.exitoncombat=0 enforces off");
        }
        finally
        {
            ServerPolicy.Set("photo.exitoncombat", "");
        }
        check.Expect(!PhotoMode.ExitOnCombat.Enforced && PhotoMode.ExitOnCombat.V,
            "releasing photo.exitoncombat restores player value");
        check.Expect(!ServerPolicy.Holdable(PhotoMode.UpKey, "R", out _)
            && !ServerPolicy.Holdable(PhotoMode.DownKey, "R", out _)
            && !ServerPolicy.Holdable(PhotoMode.RollLeftKey, "R", out _)
            && !ServerPolicy.Holdable(PhotoMode.RollRightKey, "R", out _),
            "photo mode flight keybinds are not holdable by a server");
        // The old name is a contract: a server that still sends free.enabled holds photo.enabled, and its release
        // (by key or by the group's prefix) lets go.
        bool heldOld = ServerPolicy.Set("free.enabled", "0");
        try
        {
            check.Expect(heldOld && PhotoMode.Enabled.Enforced && !PhotoMode.Enabled.V, "a server's free.enabled=0 holds photo.enabled off");
        }
        finally
        {
            ServerPolicy.Set("free.enabled", "");
        }
        check.Expect(!PhotoMode.Enabled.Enforced && PhotoMode.Enabled.V, "releasing free.enabled lets photo.enabled go");
        bool heldPrefix = ServerPolicy.Set("free.exitoncombat", "0");
        ServerPolicy.Set("free.*", "");
        check.Expect(heldPrefix && !PhotoMode.ExitOnCombat.Enforced && PhotoMode.ExitOnCombat.V, "releasing the free. prefix lets the photo rows go");
        log.Info(check.Ok ? "PhotoMode.SelfCheck: passed" : "PhotoMode.SelfCheck: FAILED");
    }
}
