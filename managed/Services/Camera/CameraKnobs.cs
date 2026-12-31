using CX.Framework;
using CX.Services.Setup;

namespace CX.Services.Camera;

/// <summary>The five camera groups, in panel order. <see cref="Declare"/> touches each class so
/// the groups declare on the main thread at Initialize, in this order, whether or not a camera service arms
/// (a group that stands down still declares).</summary>
internal static class CameraKnobs
{
    internal static void Declare()
    {
        _ = CameraModes.ByMode; _ = PhotoMode.G; _ = ActionCam.G; _ = TabTarget.G;
    }

    internal const float FovMin = 10f, FovMax = 120f;

    /// <summary>Off-device, read-only (a set would arm the writer against the user's real file): the five groups
    /// declare in panel order, the per-mode defaults differ where the spec says, the FOV magic zero is gone from
    /// the modes and kept on <c>free.fov</c>, and <c>/chase fov 60</c> parses to the chase row alone.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        Declare();
        string[] order = { "chase", "topdown", "driving", "photo", "actioncam", "tabtarget" };
        int at = -1;
        foreach (string g in order)
        {
            int i = -1;
            var all = KnobGroup.All;
            for (int k = 0; k < all.Count; k++) if (all[k].Name == g) i = k;
            check.Expect(i > at, $"group {g} declares after the one before it");
            at = i;
        }
        check.Expect(CameraModes.ByMode[0] == CameraModes.Chase && CameraModes.ByMode[1] == CameraModes.TopDown && CameraModes.ByMode[2] == CameraModes.Driving,
          "the mode byte indexes chase, top-down, driving");
        var fov = KnobGroup.Find("chase.fov") as Knob<float>;
        check.Expect(fov != null && fov == CameraModes.Chase.Fov && fov.Default == 45f && fov.Min == FovMin && fov.Max == FovMax, "chase.fov is the 10-120 slider defaulting to 45");
        check.Expect(fov!.TryParse("60", out float v) && v == 60f && CameraModes.TopDown.Fov != fov, "/chase fov 60 parses and names the chase row only");
        check.Expect(CameraModes.Chase.Drive.Default && !CameraModes.TopDown.Drive.Default && CameraModes.Driving.Drive.Default
          && CameraModes.Chase.Recenter.Default && !CameraModes.TopDown.Recenter.Default, "drive and recenter default off for top-down only");
        check.Expect(CameraModes.Chase.Face.Default && !CameraModes.TopDown.Face.Default && CameraModes.Driving.Face.Default
          && !CameraModes.Chase.SideRun.Default && !CameraModes.Driving.SideRun.Default
          && CameraModes.Chase.Rate.Default == 360f && CameraModes.Chase.DeadZone.Default == 0f && CameraModes.Chase.Idle.Default == 0f,
          "chase and driving face the camera by default (A/D turn, Q/E strafe), the recenter is rigid and never drifts idle");
        check.Expect(CameraModes.Chase.Enabled.Key == "chase.enabled" && CameraModes.Chase.Look.Key == "chase.mouselook" && KnobGroup.Find("mouselook.enabled") == null,
          "the mode master is declared; mouse-look is a per-mode toggle, not a group");
        check.Expect(CameraModes.Chase.Look.Changed == MouseLookService.MasterChanged && CameraModes.Chase.Enabled.Changed == null, "mouse-look's toggle releases on its edge; a mode's master is read per Control");
        check.Expect(MouseLook.Enabled == CameraModes.Chase.Look && MouseLook.Sens == CameraModes.Chase.Sens, "off-device (no mode) the facade answers the chase rows");
        check.Expect(PhotoMode.Enabled.Key == "photo.enabled" && PhotoMode.Enabled.Default && PhotoMode.G.Master == PhotoMode.Enabled
          && PhotoMode.G.Knobs[0] == PhotoMode.Enabled, "photo.enabled is the default-on master row");
        check.Expect(KnobGroup.Find("photo.enter") is KnobButton && PhotoMode.G.Knobs[1] == PhotoMode.Enter
          && PhotoMode.Enter.Enabled != null && PhotoMode.Enter.PanelOnly, "photo.enter is the second row, a panel-only button gated on photo.enabled");
        check.Expect(KnobGroup.Find("photo.togglekey") == PhotoMode.ToggleKey && PhotoMode.ToggleKey.Kind == KnobKind.Key
          && PhotoMode.ToggleKey.Default == "" && PhotoMode.ToggleKey.KeysOnly, "photo.togglekey is a keys-only bind, unbound by default");
        check.Expect(KnobGroup.Find("photo.upkey") == PhotoMode.UpKey && PhotoMode.UpKey.Kind == KnobKind.Key
          && PhotoMode.UpKey.Default == "Space" && PhotoMode.UpKey.KeysOnly && PhotoMode.UpKey.Tier == Tier.User && PhotoMode.UpKey.KeyScope == "photo",
          "photo.upkey is a modal keys-only bind defaulting to Space");
        check.Expect(KnobGroup.Find("photo.downkey") == PhotoMode.DownKey && PhotoMode.DownKey.Kind == KnobKind.Key
          && PhotoMode.DownKey.Default == "C" && PhotoMode.DownKey.KeysOnly && PhotoMode.DownKey.Tier == Tier.User && PhotoMode.DownKey.KeyScope == "photo",
          "photo.downkey is a modal keys-only bind defaulting to C");
        check.Expect(KnobGroup.Find("photo.rollleftkey") == PhotoMode.RollLeftKey && PhotoMode.RollLeftKey.Kind == KnobKind.Key
          && PhotoMode.RollLeftKey.Default == "Z" && PhotoMode.RollLeftKey.KeysOnly && PhotoMode.RollLeftKey.Tier == Tier.User && PhotoMode.RollLeftKey.KeyScope == "photo",
          "photo.rollleftkey is a modal keys-only bind defaulting to Z");
        check.Expect(KnobGroup.Find("photo.rollrightkey") == PhotoMode.RollRightKey && PhotoMode.RollRightKey.Kind == KnobKind.Key
          && PhotoMode.RollRightKey.Default == "X" && PhotoMode.RollRightKey.KeysOnly && PhotoMode.RollRightKey.Tier == Tier.User && PhotoMode.RollRightKey.KeyScope == "photo",
          "photo.rollrightkey is a modal keys-only bind defaulting to X");
        check.Expect(KnobGroup.KeyHolder(' ', PhotoMode.DownKey, KeyNames.Code) == PhotoMode.UpKey
          && KnobGroup.KeyHolder(' ', PhotoMode.ToggleKey, KeyNames.Code) == PhotoMode.UpKey
          && KnobGroup.KeyHolder(' ', ActionCam.Key, KeyNames.Code) != PhotoMode.UpKey
          && KnobGroup.KeyHolder('c', ActionCam.Key, KeyNames.Code) != PhotoMode.DownKey,
          "photo mode flight keys clash within photo mode only, not with normal-play keys");
        check.Expect(KnobGroup.Find("photo.exitoncombat") == PhotoMode.ExitOnCombat && PhotoMode.ExitOnCombat.Default
          && PhotoMode.ExitOnCombat.Tier == Tier.User, "photo.exitoncombat is a default-on User toggle");
        check.Expect(PhotoMode.Fov.Default == 0f && PhotoMode.Fov.Min == 0f && PhotoMode.Leash.Default == PhotoMode.LeashMax && PhotoMode.Leash.Max == PhotoMode.LeashMax,
          "photo.fov keeps 0 = the mode's; the leash never exceeds the engine's 25");
        check.Expect(KnobGroup.Find("photo.panelkey") == PhotoMode.PanelKey && PhotoMode.PanelKey.Default == "Tab" && PhotoMode.PanelKey.KeysOnly
          && PhotoMode.PanelKey.KeyScope == "photo", "photo.panelkey hides the toolset, Tab by default, a photo-mode-only bind");
        check.Expect(KnobGroup.Find("photo.playkey") == PhotoMode.PlayKey && PhotoMode.PlayKey.Default == "P" && PhotoMode.PlayKey.KeysOnly
          && PhotoMode.PlayKey.KeyScope == "photo" && KnobGroup.KeyHolder('p', PhotoMode.PanelKey, KeyNames.Code) == PhotoMode.PlayKey,
          "photo.playkey plays the timeline, P by default, a photo-mode-only bind no other photo key holds");
        check.Expect(KnobGroup.Find("photo.pointkey") == PhotoMode.PointKey && PhotoMode.PointKey.Default == "K" && PhotoMode.PointKey.KeysOnly
          && PhotoMode.PointKey.KeyScope == "photo" && KnobGroup.KeyHolder('k', PhotoMode.PanelKey, KeyNames.Code) == PhotoMode.PointKey,
          "photo.pointkey adds a camera point, K by default, a photo-mode-only bind no other photo key holds");
        check.Expect(KnobGroup.Find("photo.replacekey") == PhotoMode.ReplaceKey && PhotoMode.ReplaceKey.Default == "R" && PhotoMode.ReplaceKey.KeysOnly
          && PhotoMode.ReplaceKey.KeyScope == "photo" && KnobGroup.KeyHolder('r', PhotoMode.PanelKey, KeyNames.Code) == PhotoMode.ReplaceKey,
          "photo.replacekey replaces the selected key, R by default, a photo-mode-only bind no other photo key holds");
        check.Expect(PhotoMode.HidePointer.Default && PhotoMode.HideHover.Default && PhotoMode.HideMarkers.Default && !PhotoMode.Walk.Default && !PhotoMode.Lines.Default
          && PhotoMode.ShowPath.Default && PhotoMode.Smooth.Default == 0f && PhotoMode.PointGap.Default == 4f,
          "photo mode keeps the pointer, its highlight and the game's markers out of the picture, and flies as it did until smoothing is asked for");
        check.Expect(KnobGroup.Find("free.enabled") == PhotoMode.Enabled && KnobGroup.Find("FREE.Speed") == PhotoMode.Speed
          && KnobGroup.Find("free.panelkey") == PhotoMode.PanelKey && PhotoMode.Enabled.FormerKey == "free.enabled" && PhotoMode.G.Formerly == "free",
          "the old free.* keys still find the photo rows (server policy, scripts)");
        if (Settings.Raw("photo.speed") == null && Settings.Retired("free.speed") == null)
        {
            Settings.Read("free.speed = 12.5\n");
            check.Expect(Settings.Raw("photo.speed") == "12.5" && Settings.Raw("free.speed") == null && Settings.Retired("free.speed") == "12.5",
                "an older cx.cfg's free.speed line carries on as photo.speed and is not written back");
            Settings.Forget("photo.speed"); Settings.Forget("free.speed");
        }
        check.Expect(!MouseLook.Right.Default && MouseLook.Sens.Default == 1f && MouseLook.Threshold.Default == 4 && !MouseLook.Invert.Default, "mouselook defaults are the old boot keys'");
        check.Expect(MouseLook.HeadTrack.Default && MouseLook.HeadYaw.Default == 70f && MouseLook.HeadPitch.Default == 30f
          && MouseLook.HeadYaw.Max == 89f && MouseLook.HeadPitch.Max == 89f,
          "head tracking is on by default and neither arc can ask for more than the engine's 89");
        check.Expect(CameraModes.Driving.Hz.Default == 10f && CameraModes.Driving.Turn.Default == 540f && CameraModes.TopDown.KeyTurn.Default == 180f, "drive defaults are the #540 values, in every mode");
        check.Expect(KnobGroup.Find("topdown.rate") is Knob<float> && KnobGroup.Find("move.rate") == null, "movement tuning is per mode; the move group is gone");
        check.Expect(!TabTarget.Enabled.Default && TabTarget.Cast.Default == (int)TabTargetCore.CastMode.Quick && TabTarget.ClickAttack.Default
          && !TabTarget.ManualArea.Default && TabTarget.AutoTarget.Default && TabTarget.CycleKey.Default == "Tab" && TabTarget.AllyKey.Default == "" && TabTarget.AttackKey.Default == ""
          && TabTarget.Filter.Default == 0 && TabTarget.Filter.Choices.Length == 4 && TabTarget.PartyLock.Default
          && !TabTarget.Objects.Default && TabTarget.Camera.Default == 1 && TabTarget.LockKey.Default == "F" && TabTarget.Tilt.Default == 12f
          && TabTarget.ClearAfter.Default == 5f && TabTarget.Frame.Default,
          "tab-target is off by default, casts Quick, click-attacks hostiles, manual-area off, auto-targets next enemy, cycles on Tab, ally/attack keys unbound, hostiles only (4 filters), party-bar click locks, turns the camera, locks on F, clears out of combat after 5s, and shows its target frame");
        check.Expect(KnobGroup.Find("camera.occlude") == null && KnobGroup.Find("mouselook_sens") == null, "the retired flat keys are not declared");
        check.Expect(CameraModes.Chase.Smooth == CameraModes.Chase.LagPos && CameraModes.Chase.Smooth.Default == 0f && CameraModes.Chase.Smooth.Tier == Tier.User
          && CameraModes.Chase.LagRot.Tier == Tier.ChatOnly
          && CameraModes.Chase.LagZoom.Tier == Tier.ChatOnly && CameraModes.Chase.LagZoom.Default == 0.02f,
          "Smoothing is lagpos, the one row; rotation and zoom lag are cfg-only and the zoom keeps its stock step");
        foreach (CameraModeKnobs m in CameraModes.ByMode)
            check.Expect(KnobGroup.Find(m.G.Name + ".offsetfit") == m.OffsetFit && !m.OffsetFit.Default && m.OffsetFit.Tier == Tier.User,
              m.G.Name + ".offsetfit is a User toggle, off by default");
        check.Expect(CameraModes.Chase.G.PanelStatus != null, "the live-mode line is the panel's");
        check.Expect(KnobGroup.Find("actioncam.hidehudcursor") == ActionCam.HideHudCursor && ActionCam.HideHudCursor.Default
          && ActionCam.HideHudCursor.Tier == Tier.User && ActionCam.HideHudCursor.Changed == MouseLookService.SyncAction,
          "actioncam.hidehudcursor is a User toggle defaulting on that syncs cursor visibility on change");
        check.Expect(ActionCam.Crosshair.Default && ActionCam.FreeOnWindow.Default && ActionCam.FreeOnTarget.Default && ActionCam.FreeOnPause.Default
          && KnobGroup.Find("actioncam.crosshair") == ActionCam.Crosshair && KnobGroup.Find("actioncam.freeonwindow") == ActionCam.FreeOnWindow
          && KnobGroup.Find("actioncam.freeontarget") == ActionCam.FreeOnTarget && KnobGroup.Find("actioncam.freeonpause") == ActionCam.FreeOnPause,
          "the action camera shows its crosshair and frees the cursor for windows, targets and pause unless told not to");
        check.Expect(KnobGroup.Find("actioncam.keepclear") == ActionCam.KeepClear && ActionCam.KeepClear.Default == 0 && ActionCam.KeepClear.Choices.Length == 3,
          "actioncam.keepclear is off until the player turns it on");
        check.Expect(KnobGroup.Find("walk.enabled") == null, "the step guard has no off switch: it is not a preference");
        log.Info(check.Ok ? "CameraKnobs.SelfCheck: passed" : "CameraKnobs.SelfCheck: FAILED");
    }
}

/// <summary>One engine camera mode's group: <c>chase</c> / <c>topdown</c> / <c>driving</c>, identical rows with
/// per-mode values, each with its own master. Off is the stock camera for that mode -- the ninth
/// <c>CameraService.Gate</c> value, read per Control (feel, recenter and the drive stand aside, the view angle goes
/// back to the first one read), so it needs no <c>changed:</c>. Read hot through <see cref="CameraModes.ByMode"/>.</summary>
public sealed class CameraModeKnobs
{
    public readonly KnobGroup G;
    public readonly Knob<bool> Enabled, OffsetFit, Drive, Face, SideRun, Recenter;
    /// <summary><see cref="Smooth"/> is <see cref="LagPos"/>, the one panel row for the feel; a set carries the rotation
    /// and zoom lag along.</summary>
    public readonly Knob<float> PinYaw, PinPitch, PinDist, Fov, Smooth, LagPos, LagRot, LagZoom, PitchCurve, PitchRef, OffsetX, OffsetY;
    /// <summary>The Movement tuning for the drive and the recenter, per mode: every mode has its own toggles.</summary>
    public readonly Knob<float> Rate, DeadZone, Idle, Grace, IdleRate, Hz, Turn, KeyTurn;
    /// <summary>Mouse-look and the action camera, per mode; read through the <see cref="MouseLook"/> facade.</summary>
    public readonly Knob<bool> Look, Right, Invert, Action, AltToggle, HeadTrack, Assist, AutoTarget, Feedback;
    public readonly Knob<float> Sens, HeadYaw, HeadPitch;
    public readonly Knob<int> Threshold, AssistPx;
    public readonly Knob<string> CursorKey;

    internal CameraModeKnobs(string name, string submenu, int mode, int order, bool moveDefault, bool faceDefault = false)
    {
        G = KnobGroup.Declare(name, "Camera", submenu, master: "Enable CX camera for this mode",
            masterHelp: "Enables CX camera smoothing, FOV, offsets, movement, and mouse-look for this camera mode. Off uses the game's original camera.",
            header: "NWN switches between Chase, Top-down, and Driving in Options » Controls » Camera Mode, and * toggles Driving at any time. Each camera mode keeps its own settings here.",
            order: order);
        G.PanelStatus = () => ModeLine(mode, submenu);
        G.Status = () => CameraService.Mode == mode ? ModeLine(mode, submenu) + "\n" + MouseLookService.Report()
                                                   : ModeLine(mode, submenu);
        Enabled = G.Master!.Ladder(SetupKnobs.Camera, false, true).AllowServer();
        G.Section("View & feel");
        PinYaw = G.Slider("pinyaw", "Pinned heading", -1f, 360f, 1f, -1f, "deg", Tier.ChatOnly,
                          help: "Holds the view for a repeatable measurement. -1 = off.").AllowServer();
        PinPitch = G.Slider("pinpitch", "Pinned tilt", -1f, 180f, 1f, -1f, "deg", Tier.ChatOnly, help: "-1 = off.").AllowServer();
        PinDist = G.Slider("pindist", "Pinned distance", -1f, 100f, 0.5f, -1f, "m", Tier.ChatOnly, help: "-1 = off.").AllowServer();
        Fov = G.Slider("fov", "Field of view", CameraKnobs.FovMin, CameraKnobs.FovMax, 1f, 45f, "deg",
                       help: "Vertical camera angle in degrees. Higher values show more of the world; the game's default is 45.").AllowServer();
        LagPos = Smooth = G.Slider("lagpos", "Camera smoothing", 0f, 2f, 0.05f, 0f, "s", changed: SmoothChanged,
                          help: "Time in seconds for the camera to catch up as you move or turn. 0 locks rigidly to your character; higher values glide smoothly.").AllowServer();
        LagRot = G.Slider("lagrot", "Rotation smoothing", 0f, 2f, 0.05f, 0f, "s", Tier.ChatOnly,
                          help: "How long a turn takes to settle. 0 is welded.").AllowServer();
        LagZoom = G.Slider("lagzoom", "Zoom smoothing", 0f, 2f, 0.01f, ZoomSmooth, "s", Tier.ChatOnly,
                           help: "Smooths the mouse wheel's stepped zoom. 0 is the stock game's steps.").AllowServer();
        OffsetX = G.Slider("offsetx", "Sideways offset", -10f, 10f, 0.25f, 0f, "m",
                           help: "Shifts the camera sideways for an over-the-shoulder view. Positive values place your character on the left; 0 centers them.").AllowServer();
        OffsetY = G.Slider("offsety", "Height offset", -10f, 10f, 0.25f, 0f, "m",
                           help: "Raises or lowers the camera's focus point on your character. Higher values look higher; 0 uses the default height.").AllowServer();
        OffsetFit = G.Toggle("offsetfit", "Fit offset to character height", false,
                             help: "Keeps your camera offset framing every character the same way, so a dwarf and a minotaur need no separate settings. Set the offsets as they should look on a human. Off (the default) adds the same offset for everyone.").AllowServer();
        OffsetFit.Note = () => OffsetX.V == 0f && OffsetY.V == 0f ? "Set an offset above to use this." : null;
        PitchCurve = G.Slider("pitchcurve", "Tilt down when zoomed out", -10f, 10f, 0.5f, 0f, "deg/m", Tier.Advanced,
                              help: "Extra downward tilt per meter as you zoom out. Negative values flatten the angle instead; 0 keeps your manual tilt.").AllowServer();
        PitchRef = G.Slider("pitchref", "Tilt reference distance", 1f, 60f, 1f, 10f, "m", Tier.ChatOnly).AllowServer();
        G.Section("Movement");
        Drive = G.Toggle("drive", "Move relative to camera", moveDefault,
                         help: "Moves your character forward in the direction the camera faces. Off moves relative to your character's facing instead.").AllowServer();
        Face = G.Toggle("face", "Face camera direction", faceDefault,
                        help: "Keeps your character facing where the camera looks, letting you backpedal and strafe. Off turns your character toward whichever way you move.").AllowServer();
        Recenter = G.Toggle("recenter", "Auto-recenter while moving", moveDefault,
                            help: "Gradually swings the camera behind your character while you move. Off leaves the camera facing where you aimed it.").AllowServer();
        SideRun = G.Toggle("siderun", "Turn keys run sideways", false, Tier.Advanced,
                           help: "When Face camera direction is on, turn keys run sideways instead of rotating the camera. Also applies while camera-locked on a target.").AllowServer();
        Rate = G.Slider("rate", "Recenter speed", 1f, 720f, 5f, 360f, "deg/s", Tier.Advanced,
                        help: "Maximum speed in degrees per second that the camera swings behind you while moving. Higher values recenter faster.").AllowServer();
        DeadZone = G.Slider("deadzone", "Recenter dead zone", 0f, 180f, 5f, 0f, "deg", Tier.ChatOnly,
                            help: "How far off your movement direction the camera may sit before it starts to swing.").AllowServer();
        Idle = G.Slider("idle", "Recenter after standing still", 0f, 60f, 0.5f, 0f, "s", Tier.ChatOnly,
                        help: "Seconds of standing still before the camera drifts behind your character's facing. 0 never does.").AllowServer();
        Grace = G.Slider("grace", "Orbit grace", 0f, 30f, 0.1f, 1.5f, "s", Tier.ChatOnly,
                         help: "No recenter this long after you orbit by hand.").AllowServer();
        IdleRate = G.Slider("idlerate", "Idle recenter speed", 1f, 720f, 5f, 30f, "deg/s", Tier.ChatOnly).AllowServer();
        KeyTurn = G.Slider("keyturn", "Turn-key speed", 10f, 720f, 10f, 180f, "deg/s", Tier.ChatOnly,
                           help: "How fast the turn keys swing you and the camera when facing the camera.").AllowServer();
        Hz = G.Slider("hz", "Heading updates per second", 1f, 60f, 1f, 10f, "", Tier.ChatOnly,
                      help: "Most heading packets sent per second; the stock game sends 2.").AllowServer();
        Turn = G.Slider("turn", "Heading turn rate", 0f, 3600f, 30f, 540f, "deg/s", Tier.ChatOnly, help: "0 = snap.").AllowServer();
        G.Section("Mouse-look");
        Look = G.Toggle("mouselook", "Enable CX mouse-look", true, changed: MouseLookService.MasterChanged,
                        help: "Locks the cursor in place while dragging the camera so turning never stops at screen edges. Off uses the game's original middle-drag camera.").AllowServer();
        Right = G.Toggle("right", "Right-drag to look", false,
                         help: "Hold right-click and drag to rotate the camera. A quick right-click without dragging still opens the radial menu.").AllowServer();
        Sens = G.Slider("sens", "Mouse sensitivity", 0.05f, 20f, 0.05f, 1f, "x",
                        help: "Controls how fast dragging the mouse rotates the camera. 1 matches the game's default speed; higher values turn faster.").AllowServer();
        Invert = G.Toggle("invert", "Invert vertical look", false,
                          help: "Reverses up-and-down mouse movement so dragging up tilts the camera down. Off uses standard vertical look.").AllowServer();
        Threshold = G.Slider("threshold", "Click-to-drag threshold", 0, 100, 1, 4, "px", Tier.ChatOnly,
                             help: "Pixels of movement before a right press becomes a look instead of a click.").AllowServer();
        G.Section("Action camera");
        Action = G.Toggle("action", "Action camera", false, changed: MouseLookService.ActionChanged,
                          help: "Hides the cursor behind a center crosshair so mouse movement steers and aims clicks. Hold the cursor key for menus, or bind a toggle in Camera » Photo & Action.").AllowServer();
        CursorKey = G.KeyBind("cursorkey", "Cursor key", changed: MouseLookService.CursorKeysChanged, def: "Alt",
                              help: "Hold this key in action camera mode to temporarily show the cursor for menus and UI. Defaults to Alt; Backspace clears it.").AllowServer();
        CursorKey.ShowIf = () => Action.V;
        CursorKey.KeyPeers = "cursorkey";
        AltToggle = G.Toggle("alttoggle", "Cursor key toggles", false, Tier.ChatOnly,
                             help: "Under the action camera, tapping the cursor key frees the cursor until you tap it again, instead of holding it.").AllowServer();
        Assist = G.Toggle("assist", "Aim assist", true, Tier.Advanced,
                          help: "Snaps the action-camera crosshair to nearby creatures, chests, or doors without moving the camera. Off requires pointing directly at targets.").AllowServer();
        AssistPx = G.Slider("assistpx", "Aim assist radius", 0, 200, 5, 80, "px", Tier.ChatOnly,
                            help: "How far from the centre of the screen aim assist looks for a target. 0 turns it into the plain crosshair.").AllowServer();
        AutoTarget = G.Toggle("autotarget", "Cast at crosshair", true, Tier.Advanced,
                              help: "Immediately casts targeted spells, feats, and items at whatever the crosshair highlights without a second click. Friendly heals and buffs cast on yourself when nothing is targeted; ground-targeted spells still let you aim.").AllowServer();
        Feedback = G.Toggle("feedback", "Action feedback on the crosshair", true, Tier.ChatOnly,
                            help: "Under the action camera, the crosshair answers what you did: a pulse when an order goes out, a red ring while you are attacking, and a dot underneath while an action is still waiting to happen.").AllowServer();
        HeadTrack = G.Toggle("headtrack", "Head follows crosshair", true, Tier.Advanced,
                             help: "Turns your character's head toward what the crosshair aims at while walking. Purely visual on your screen; other players see normal animations.").AllowServer();
        HeadYaw = G.Slider("headyaw", "Head turn limit", 0f, 89f, 1f, 70f, "deg", Tier.ChatOnly,
                           help: "How far the head turns to the side before it stops following the crosshair. 0 stops sideways turning.").AllowServer();
        HeadPitch = G.Slider("headpitch", "Head tilt limit", 0f, 89f, 1f, 30f, "deg", Tier.ChatOnly,
                             help: "How far the head tilts up or down before it stops following the crosshair. 0 keeps it level.").AllowServer();
    }

    /// <summary><see cref="LagZoom"/>'s floor under the merged row, and its declared default: Smoothing at 0 is
    /// "welded", but the wheel's stepped zoom keeps the slight smoothing it ships with.</summary>
    private const float ZoomSmooth = 0.02f;

    /// <summary>The Smoothing row is <c>lagpos</c> itself; a set carries rotation and zoom along (chat and cfg can still
    /// tune those two apart).</summary>
    private void SmoothChanged()
    {
        if (LagPos.Enforced) return;
        float s = LagPos.V;
        LagRot.Set(s); LagZoom.Set(MathF.Max(s, ZoomSmooth));
    }

    /// <summary>Which camera mode the player is in, and whether these rows are the live ones: the panel's status
    /// line, and the first line of the diagnostic one.</summary>
    private static string ModeLine(int mode, string submenu)
        => CameraService.Mode < 0 ? ""
         : CameraService.Mode == mode ? "You are in this camera mode now."
         : $"You are in {CameraModes.ByMode[CameraService.Mode].G.Submenu} mode now; these settings apply when you switch to {submenu}.";
}

/// <summary>The three mode groups, indexed by the engine's camera mode byte (0 chase, 1 top-down, 2 driving; nwscript
/// calls the third STIFF_CHASE_CAMERA, the game's own UI and feedback call it Driving, so the player-facing name wins).</summary>
internal static class CameraModes
{
    internal static readonly CameraModeKnobs Chase, TopDown, Driving;
    internal static readonly CameraModeKnobs[] ByMode;

    static CameraModes()
    {
        Chase = new CameraModeKnobs("chase", "Chase", 0, 300, moveDefault: true, faceDefault: true);
        TopDown = new CameraModeKnobs("topdown", "Top-down", 1, 301, moveDefault: false);
        Driving = new CameraModeKnobs("driving", "Driving", 2, 302, moveDefault: true, faceDefault: true);
        ByMode = new[] { Chase, TopDown, Driving };
    }
}

/// <summary>The <c>actioncam</c> group, beside the free camera: the one key that switches the action camera of the camera
/// mode the player is in, so a key set here works in Top Down, the game's default, as well as in Chase Cam.</summary>
internal static class ActionCam
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<string> Key;
    internal static readonly Knob<bool> HideHudCursor, Crosshair, FreeOnWindow, FreeOnTarget, FreeOnPause;
    /// <summary>0 off, 1 the floor, 2 the floor and what stands between the camera and the character; only tiles and
    /// static placeables count (<see cref="SceneRay.CameraQuery"/>).</summary>
    internal static readonly Knob<int> KeepClear;
    /// <summary>Hidden: set once <see cref="Migrate"/> has run, so a key the player clears stays cleared.</summary>
    internal static readonly Knob<bool> Migrated;

    /// <summary>The per-mode toggle keys this group replaced, in the order an upgrade takes them: Top Down is the game's default mode.</summary>
    internal static readonly string[] OldToggleKeys = ["topdown.actionkey", "chase.actionkey", "driving.actionkey"];

    /// <summary>What the old CX bound when its cx.cfg named no toggle key.</summary>
    private const string OldDefault = "]";

    static ActionCam()
    {
        G = KnobGroup.Declare("actioncam", "Camera", "Photo & Action", order: 310, title: "Action camera");
        Key = G.KeyBind("key", "Action camera toggle key", changed: MouseLookService.ActionKeyChanged,
                        help: "Toggles action camera on or off for your current camera mode (requires CX camera enabled in that mode). Unbound by default; press Backspace to clear.").AllowServer();
        HideHudCursor = G.Toggle("hidehudcursor", "Hide cursor when HUD is hidden", true, changed: MouseLookService.SyncAction,
                                 help: "Hides the crosshair and mouse cursor in action camera when the HUD is toggled off with H. For normal camera modes too, see Interface » Windows & HUD » Hide cursor when HUD is hidden.").AllowServer();
        Crosshair = G.Toggle("crosshair", "Show crosshair", true,
                             help: "Shows the crosshair in the middle of the screen, with its target brackets and action marks. Aiming works the same without it.").AllowServer();
        G.Section("Free the cursor");
        FreeOnWindow = G.Toggle("freeonwindow", "While a window is open", true,
                                help: "Gives the mouse cursor back while the inventory, a conversation, a shop, the character sheet, the journal, the spellbook, the map, an examine window or a Quickcast you opened is up. The camera takes it again when the last one closes.").AllowServer();
        FreeOnTarget = G.Toggle("freeontarget", "While choosing a target", true,
                                help: "Gives the mouse cursor back when a spell, feat or item waits for you to click a target. It starts at the crosshair, so clicking at once still hits what you were aiming at.").AllowServer();
        FreeOnPause = G.Toggle("freeonpause", "While the game is paused", true,
                               help: "Gives the mouse cursor back while the game is paused.").AllowServer();
        G.Section("Walls and floors");
        KeepClear = G.Dropdown("keepclear", "Keep the camera out of", new[] { 0, 1, 2 }, 0, new[] { "Nothing (off)", "The floor", "The floor and walls" },
                               help: "The floor: looking up no longer sinks the camera under the ground. The floor and walls: the camera also moves closer to your character when a wall is in the way. Only the area's tiles and static placeables count, never creatures, weapons or doors.").AllowServer();
        Migrated = G.Toggle("migrated", "migrated", false, Tier.Hidden);
        Migrate(Settings.Existed);
    }

    /// <summary>Once per cx.cfg: an upgrade keeps the toggle it had (an old per-mode key, else <see cref="OldDefault"/>),
    /// a new install keeps it unbound. A key already set here wins.</summary>
    internal static void Migrate(bool existed)
    {
        if (Migrated.V) return;
        Migrated.Set(true);
        if (!existed || Settings.Raw(Key.Key) != null) return;
        string? old = null;
        foreach (string k in OldToggleKeys) old ??= Settings.Retired(k);
        Key.Set(old ?? OldDefault);
    }
}

/// <summary>The <c>photo</c> group (formerly <c>free</c>, which still answers as an alias): <c>photo.enabled</c> master
/// first, the enter button, then the keys and the feel. <see cref="Fov"/> keeps the spec's one magic zero -- 0 = the
/// field of view of the mode the camera left -- so its floor is 0 and a value under <see cref="CameraKnobs.FovMin"/>
/// snaps up to it.</summary>
internal static class PhotoMode
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, ExitOnCombat, HidePointer, HideHover, HideMarkers, Walk, Lines, ShowPath;
    internal static readonly KnobButton Enter;
    internal static readonly Knob<float> Speed, Leash, Fov, Sens, Turn, Roll, Smooth, PointGap, PanelWidth, PanelHeight;
    internal static readonly Knob<string> ToggleKey, UpKey, DownKey, RollLeftKey, RollRightKey, PanelKey, PlayKey, PointKey, ReplaceKey;

    /// <summary>The engine's own 25 m max-dist default; a server raises it through <c>SetCameraLimits</c>, never the client.</summary>
    internal const float LeashMax = 25f;

    static PhotoMode()
    {
        G = KnobGroup.Declare("photo", "Camera", "Photo & Action",
            master: "Enable photo mode",
            masterHelp: "Allows detaching the camera into photo mode using the button below, /photomode or /pm. Off disables photo mode (servers can also restrict it).",
            masterDefault: true,
            masterChanged: PhotoModeService.MasterChanged,
            order: 312,
            title: "Photo mode",
            header: "Fly the camera freely and set the scene for screenshots and videos. Enter below (or type /photomode, or /pm) and press Escape to return.",
            formerly: "free");
        Enabled = G.Master!.AllowServer();
        Enter = G.Button("enter", "Enter photo mode", PhotoModeService.Toggle,
                         help: "Closes this menu and detaches the camera. Move keys fly, up/down and roll keys (defaults Space/C and Z/X) steer vertically and tilt, Shift speeds up, scroll adjusts speed, right-drag looks, Escape exits.");
        Enter.Enabled = CanEnter;
        Enter.PanelOnly = true;   // chat enters by /photomode and /pm (PhotoModeService)
        ExitOnCombat = G.Toggle("exitoncombat", "Exit on combat", true,
                                help: "Leaves photo mode automatically when entering combat and prevents entering while in combat. Off lets you stay in or enter photo mode during combat.").AllowServer();
        G.Section("Keybinds");
        ToggleKey = G.KeyBind("togglekey", "Toggle photo mode key", changed: PhotoModeService.ToggleKeyChanged, buttons: false,
                              help: "Optional key that enters photo mode, and leaves it when pressed again. Unbound by default.");
        UpKey = G.KeyBind("upkey", "Move up key", changed: PhotoModeService.FlightKeysChanged, def: "Space", buttons: false,
                          help: "Key held in photo mode to fly straight up. Press Backspace to clear.");
        DownKey = G.KeyBind("downkey", "Move down key", changed: PhotoModeService.FlightKeysChanged, def: "C", buttons: false,
                            help: "Key held in photo mode to fly straight down. Press Backspace to clear.");
        RollLeftKey = G.KeyBind("rollleftkey", "Roll left key", changed: PhotoModeService.FlightKeysChanged, def: "Z", buttons: false,
                                help: "Key held in photo mode to roll counter-clockwise. Press Backspace to clear.");
        RollRightKey = G.KeyBind("rollrightkey", "Roll right key", changed: PhotoModeService.FlightKeysChanged, def: "X", buttons: false,
                                 help: "Key held in photo mode to roll clockwise. Press Backspace to clear.");
        PanelKey = G.KeyBind("panelkey", "Hide toolset key", changed: PhotoModeService.PanelKeyChanged, def: "Tab", buttons: false,
                             help: "Key that hides the photo mode toolset in the bottom-right corner, and shows it again. A hidden toolset is not in screenshots. Press Backspace to clear.");
        PlayKey = G.KeyBind("playkey", "Play animation key", changed: PhotoModeService.PlayKeyChanged, def: "P", buttons: false,
                            help: "Key that plays and pauses photo mode's timeline (the sky, the camera's path and the picture) while Animate is on, with the toolset shown or hidden. Press Backspace to clear.");
        PointKey = G.KeyBind("pointkey", "Add camera point key", changed: PhotoModeService.PointKeyChanged, def: "K", buttons: false,
                             help: "Key that adds a point to the camera's path in photo mode where the camera is now, with the toolset shown or hidden. Fly, press it, fly on, press it again, then play. Press Backspace to clear.");
        ReplaceKey = G.KeyBind("replacekey", "Replace key on the timeline key", changed: PhotoModeService.ReplaceKeyChanged, def: "R", buttons: false,
                               help: "Key that puts what you see now into the selected key of photo mode's timeline, or the key at the playhead: the camera, the picture, the color or the sky, by the track you are on. Press Backspace to clear.");
        UpKey.KeyScope = DownKey.KeyScope = RollLeftKey.KeyScope = RollRightKey.KeyScope = PanelKey.KeyScope = PlayKey.KeyScope = PointKey.KeyScope = ReplaceKey.KeyScope = "photo";
        G.Section("Feel");
        Speed = G.Slider("speed", "Fly speed", 0.1f, 200f, 0.5f, 8f, "m/s",
                         help: "Base movement speed in meters per second while flying in photo mode. Hold Shift for 4x speed or scroll the mouse wheel to adjust.").AllowServer();
        Smooth = G.Slider("smooth", "Smooth flying", 0f, 3f, 0.05f, 0f, "s",
                          help: "How long the photo mode camera takes to pick up speed, to come to rest and to follow the mouse, for steady moves in a video. 0 moves at once.").AllowServer();
        PointGap = G.Slider("pointgap", "Time between camera points", 0.5f, 60f, 0.5f, 4f, "s",
                            help: "How long the camera takes from one point of its path to the next when you add them. Drag a key on the timeline to change one afterwards.");
        Leash = G.Slider("leash", "Max distance from character", 1f, LeashMax, 1f, LeashMax, "m",
                         help: "Maximum distance in meters the photo mode camera can fly from your character. Server camera limits still take priority if stricter.").AllowServer();
        Fov = G.Slider("fov", "Field of view", 0f, CameraKnobs.FovMax, 1f, 0f, "deg", Tier.Advanced,
                       help: "Vertical camera angle in degrees while in photo mode. Set to 0 to match your active camera mode's field of view.", changed: FovChanged).AllowServer();
        Sens = G.Slider("sens", "Look sensitivity", 0.05f, 20f, 0.05f, 1f, "x", Tier.Advanced,
                        help: "Mouse look speed multiplier for photo mode, applied on top of your camera mode's mouse sensitivity.").AllowServer();
        Turn = G.Slider("turn", "Keyboard turn speed", 10f, 720f, 10f, 90f, "deg/s", Tier.Advanced,
                        help: "How fast the turn keys rotate the photo mode camera in degrees per second. Higher values spin faster.").AllowServer();
        Roll = G.Slider("roll", "Roll on entry", -180f, 180f, 5f, 0f, "deg", Tier.Advanced,
                        help: "Initial tilt angle in degrees applied when entering photo mode (adjust live with Z and X). 0 starts level.", changed: PhotoModeService.RollChanged).AllowServer();
        G.Section("Toolset");
        PanelWidth = G.Slider("panelwidth", "Toolset width", PhotoPanel.WidthMin, PhotoPanel.WidthMax, 10f, PhotoPanel.WidthDefault, "px", Tier.Advanced,
                              help: "How wide the photo mode toolset is, before the interface scale. You can also drag its left edge.");
        PanelHeight = G.Slider("panelheight", "Toolset height", PhotoPanel.HeightMin, PhotoPanel.HeightMax, 10f, PhotoPanel.HeightDefault, "px", Tier.Advanced,
                               help: "How tall the photo mode toolset is, before the interface scale. You can also drag its top edge.");
        G.Section("Recording");
        HidePointer = G.Toggle("hidepointer", "Hide the pointer with the toolset", true,
                               help: "While the photo mode toolset is hidden, the mouse pointer is hidden too, so it is not in your screenshots and videos.");
        HideHover = G.Toggle("hidehover", "No highlight under the pointer", true,
                             help: "In photo mode nothing in the world lights up or shows its name under the mouse pointer, also when the pointer is outside the window.");
        HideMarkers = G.Toggle("hidemarkers", "No walk and target rings", true,
                               help: "In photo mode the game does not draw the ring where your character walks to, or the rings around the creatures and objects you act on.");
        Walk = G.Toggle("walk", "Walk while the camera's path plays", false,
                        help: "While the timeline plays a camera path, the move keys walk your character instead of doing nothing, so you can act in your own shot.");
        Lines = G.Toggle("lines", "Framing lines", false,
                         help: "Lines over the picture at each third and at its middle, while the photo mode toolset is shown. They are gone when it is hidden.");
        ShowPath = G.Toggle("showpath", "Show the camera's path", true,
                            help: "Draws the camera's path and its points in the world while the photo mode toolset is shown and the timeline is not playing.");
    }

    private static bool CanEnter() => Enabled.V;

    private static void FovChanged()
    {
        if (Fov.V > 0f && Fov.V < CameraKnobs.FovMin) Fov.SetTransient(CameraKnobs.FovMin);
        RustHost.cxrs_free_cam_set_fov_held(Fov.Enforced ? (byte)1 : (byte)0);
        PhotoModeService.FovChanged();
    }
}

/// <summary>The mouse-look rows of the LIVE camera mode, so every reader keeps its <c>MouseLook.X.V</c> shape.
/// Off-device -- no module, no mode -- the chase rows answer; every
/// action-camera gate also requires a mode, so that fallback only ever shapes the menu's plain drag capture.</summary>
internal static class MouseLook
{
    private static CameraModeKnobs M => CameraService.Mode is >= 0 and < 3 ? CameraModes.ByMode[CameraService.Mode] : CameraModes.Chase;
    internal static Knob<bool> Enabled => M.Look;
    internal static Knob<bool> Right => M.Right;
    internal static Knob<bool> Invert => M.Invert;
    internal static Knob<bool> Action => M.Action;
    internal static Knob<bool> HeadTrack => M.HeadTrack;
    internal static Knob<float> Sens => M.Sens;
    internal static Knob<float> HeadYaw => M.HeadYaw;
    internal static Knob<float> HeadPitch => M.HeadPitch;
    internal static Knob<int> Threshold => M.Threshold;
}

/// <summary>The <c>tabtarget</c> group: one master, the cast mode, the targeting keys and the candidate
/// filter. Off by default -- installing CX changes nothing until the player opts in. Every knob is read live by
/// <see cref="TabTargetService"/>; the master's off edge drops the lock (<see cref="TabTargetService.MasterChanged"/>).</summary>
internal static class TabTarget
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, ClickAttack, ManualArea, AutoTarget, PartyLock, Objects, Frame, FramePlaced;
    /// <summary><see cref="Cast"/> is the <see cref="TabTargetCore.CastMode"/> ordinal (0 Normal, 1 Quick, 2 Quick
    /// with preview); <see cref="Filter"/> is <see cref="TabTargetCore.TargetFilter"/> (0 Hostile, 1 All, 2 Party,
    /// 3 Friendly &amp; neutral); <see cref="Camera"/> is 0 nothing, 1 turn to the target once, 2 lock on until the lock key.</summary>
    internal static readonly Knob<int> Cast, Filter, Camera;
    internal static readonly Knob<float> Range, Tilt, ClearAfter, FrameX, FrameY;
    internal static readonly Knob<string> CycleKey, AllyKey, AttackKey, ClearKey, LockKey, FrameAnchor;
    internal static readonly CX.Ui.WindowPlacement FramePlacement;

    static TabTarget()
    {
        G = KnobGroup.Declare("tabtarget", "Controls", "Targeting", order: 400, title: "Targeting", master: "Enable tab-targeting",
            masterHelp: "Select a target with Tab, clicks, or party portraits so quickbar spells, feats, items, and attacks fire at it automatically. Off restores normal targeting.",
            masterDefault: false, masterChanged: TabTargetService.MasterChanged,
            header: "Lock onto enemies or allies for MMO-style targeting without losing your action queue. While action camera is active, the crosshair takes priority.");
        Enabled = G.Master!.AllowServer();
        G.Section("Casting & combat");
        Cast = G.Dropdown("cast", "Cast mode", new[] { 0, 1, 2 }, (int)TabTargetCore.CastMode.Quick, new[] { "Normal", "Quick", "Quick with preview" },
                          help: "Normal waits for a click. Quick fires immediately at your locked target. Quick with preview shows the aim reticle while held and casts on release.").AllowServer();
        ClickAttack = G.Toggle("clickattack", "Left-click attacks enemy", true,
                               help: "Left-clicking an enemy locks them and starts attacking, just like the default game. Turn off for casters so single-clicking only locks and double-left-clicking attacks.").AllowServer();
        ManualArea = G.Toggle("manualarea", "Manual aim for area spells", false,
                              help: "Keeps manual ground targeting for area spells like Fireball or Web so you can aim around allies. Single-target abilities still quick-cast at your locked target.").AllowServer();
        AutoTarget = G.Toggle("autotarget", "Auto-target next enemy", true,
                              help: "Automatically locks onto the enemy you are attacking and switches to the next nearby enemy when your target dies. Turn off to keep attacks and target selection independent.").AllowServer();
        G.Section("Keybinds");
        CycleKey = G.KeyBind("cyclekey", "Cycle target key", changed: TabTargetService.KeysChanged, def: "Tab", buttons: false,
                             help: "Tap to lock or cycle matching targets near the screen center (Shift cycles backward). Hold while casting to temporarily flip between automatic and manual targeting without breaking your lock.").AllowServer();
        AllyKey = G.KeyBind("allykey", "Cycle ally key", changed: TabTargetService.KeysChanged, def: "", buttons: false,
                            help: "Tap to cycle party members (or friendly NPCs when solo; Shift cycles backward). Hold while casting to temporarily flip between automatic and manual targeting without breaking your lock.").AllowServer();
        AttackKey = G.KeyBind("attackkey", "Attack target key", changed: TabTargetService.KeysChanged, def: "", buttons: false,
                              help: "Attacks your locked enemy or bashable object without clicking. If nothing is locked, locks and attacks the nearest enemy.").AllowServer();
        LockKey = G.KeyBind("lockkey", "Lock-on key", changed: TabTargetService.KeysChanged, def: "F", buttons: false,
                            help: "Toggles camera lock-on for your current target, or locks the target nearest the screen center if none is selected.").AllowServer();
        ClearKey = G.KeyBind("clearkey", "Clear target key", changed: TabTargetService.KeysChanged, def: "Backspace", buttons: false,
                             help: "Clears your current target lock and releases camera lock-on.").AllowServer();
        G.Section("Target selection");
        Filter = G.Dropdown("filter", "Target filter", new[] { 0, 1, 2, 3 }, 0, new[] { "Hostile creatures", "All creatures", "Party members", "Friendly & neutral" },
                            help: "Controls which creatures Tab and clicks lock onto. Hostile only keeps friendly NPCs opening dialogue normally on a single click.").AllowServer();
        PartyLock = G.Toggle("partylock", "Click party bar to lock", true,
                             help: "Left-clicking a portrait on the party bar locks that ally as your target instead of opening a tell prompt. Ctrl-click and right-click work normally.").AllowServer();
        Objects = G.Toggle("objects", "Include placeables and doors", false,
                           help: "Allows Tab and clicks to lock onto usable objects such as chests, levers, and doors. Off targets creatures only.").AllowServer();
        Range = G.Slider("range", "Maximum range", 5f, 80f, 1f, 30f, "m",
                         help: "Maximum distance in meters for cycling targets with Tab. Higher values detect enemies farther away.").AllowServer();
        ClearAfter = G.Slider("clearafter", "Auto-clear out of combat", 0f, 60f, 1f, 5f, "s",
                              help: "Seconds out of combat without casting before your target lock clears automatically. Set to 0 to keep targets locked until cleared.").AllowServer();
        G.Section("Camera & target frame");
        Camera = G.Dropdown("camera", "Camera on target select", new[] { 0, 1, 2 }, 1, new[] { "Nothing", "Turn the camera to it", "Lock the camera on it" },
                            help: "Nothing leaves the camera still. Turn swings once to face the target. Lock keeps tracking the target as you move until released.").AllowServer();
        Frame = G.Toggle("frame", "Show target frame", true,
                         help: "Displays a draggable frame with your locked target's portrait, name, health status, and any status the server adds to its nameplate, such as Sneaking. Click its close button to clear the lock.").AllowServer();
        Tilt = G.Slider("tilt", "Target within", 0f, 25f, 1f, 12f, "° of the centre", Tier.Advanced,
                        help: "Keeps your vertical camera angle while the target stays within this margin from center, tilting only past it. 0 centers the target vertically.").AllowServer();
        FrameAnchor = G.Dropdown("frameanchor", "Target frame anchor", CX.Ui.UiAnchor.ModeKeys, CX.Ui.UiAnchor.ModeAuto, CX.Ui.UiAnchor.ModeLabels,
                                 tier: Tier.Advanced, help: CX.Ui.UiAnchor.AnchorHelp, changed: TabTargetFrame.Reanchor).AllowServer();
        FramePlacement = new CX.Ui.WindowPlacement(G, prefix: "frame", anchor: FrameAnchor);
        FrameX = FramePlacement.X; FrameY = FramePlacement.Y; FramePlaced = FramePlacement.Placed;
    }
}

