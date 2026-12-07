using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Camera;

/// <summary>Switching to a camera mode whose mouse-look is off (or whose action gate closed) releases a live action
/// camera and hides the crosshair on both the message hook and the camera tick. Oracle: the action and crosshair flags
/// and forwarded-event count written here.</summary>
public sealed unsafe partial class MouseLookService
{
    private sealed class ReleaseCheckState { public int Forwarded; }
    private static readonly ReleaseCheckState ReleaseCheck = new();

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static int FakeForward(IntPtr ev) { ReleaseCheck.Forwarded++; return 1; }

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool ActionCameraReleaseSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MouseLookService.ActionCameraReleaseSelfCheck");
        RustHost.TestMouseLookGetState(out bool prevAction, out bool prevCrosshair, out byte prevDrag, out int prevWalks);
        bool prevLook = MouseLook.Enabled.V;
        bool prevHideHud = ActionCam.HideHudCursor.V;
        bool prevUiHideHud = UiKnobs.HideHudCursor.V;
        bool prevInGame = GameGate.InGame, prevInWorld = GameGate.InWorld, prevOptions = GameGate.OptionsOpen;
        nint fakeSlot = (nint)(delegate* unmanaged[Cdecl]<IntPtr, int>)&FakeForward;
        nint* prevNext = RustHost.TestMouseLookSwapNextWin(&fakeSlot);
        try
        {
            ReleaseCheck.Forwarded = 0;

            MouseLook.Enabled.Set(false);
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            SdlEvent ev = new() { Type = SdlMouseMotion };
            int r = RustHost.TestMouseLookWinMsg((IntPtr)(&ev));
            check.Expect(r == 1 && ReleaseCheck.Forwarded == 1 && !ActionHeld && !Crosshair.Visible,
                $"OnWinMessage with mouse-look off releases action camera and hides crosshair (ret {r}, fwd {ReleaseCheck.Forwarded}, action {ActionHeld}, crosshair {Crosshair.Visible})");

            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            SyncAction();
            check.Expect(!ActionHeld && !Crosshair.Visible,
                $"SyncAction with mouse-look off releases action camera and hides crosshair (action {ActionHeld}, crosshair {Crosshair.Visible})");

            MouseLook.Enabled.Set(true);
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            SyncAction();
            check.Expect(!ActionHeld && !Crosshair.Visible,
                $"SyncAction with action gate closed releases action camera and hides crosshair (action {ActionHeld}, crosshair {Crosshair.Visible})");

            // actioncam.hidehudcursor (default on): hides crosshair while keeping ActionHeld when HUD is hidden,
            // leaving the OS cursor visible outside Action Camera (off-device mode=-1 => ActionAllowed=false).
            // ui.hidehudcursor (default off): also hides the OS cursor outside Action Camera when enabled.
            GameGate.OptionsOpen = false;
            GameGate.InWorld = true;
            GameGate.InGame = false;
            ActionCam.HideHudCursor.Set(false);
            UiKnobs.HideHudCursor.Set(false);
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            check.Expect(ActionHeld && Crosshair.Visible && RustHost.PointerCaptureStats().Held == 0,
                $"with both hide-cursor toggles off and HUD hidden, crosshair stays visible and cursor is not held (action {ActionHeld}, crosshair {Crosshair.Visible}, held {RustHost.PointerCaptureStats().Held})");

            ActionCam.HideHudCursor.Set(true);
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            check.Expect(ActionHeld && !Crosshair.Visible,
                $"with actioncam.hidehudcursor on and HUD hidden, action camera stays active while crosshair hides (action {ActionHeld}, crosshair {Crosshair.Visible})");

            RustHost.TestMouseLookSetState(false, false, 0, prevWalks);
            SyncAction();
            check.Expect(!ActionHeld && RustHost.PointerCaptureStats().Held == 0,
                $"outside Action Camera with ui.hidehudcursor off, hiding HUD leaves the OS cursor visible (held {RustHost.PointerCaptureStats().Held})");

            UiKnobs.HideHudCursor.Set(true);
            check.Expect(RustHost.PointerCaptureStats().Held != 0,
                $"with ui.hidehudcursor on, hiding HUD hides the OS cursor even outside Action Camera (held {RustHost.PointerCaptureStats().Held})");

            GameGate.OptionsOpen = true;
            GameGate.InWorld = false;
            SyncAction();
            check.Expect(RustHost.PointerCaptureStats().Held == 0,
                $"opening ESC/Options releases ui.hidehudcursor immediately (held {RustHost.PointerCaptureStats().Held})");

            GameGate.OptionsOpen = false;
            GameGate.InWorld = true;
            GameGate.InGame = true;
            SyncAction();
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            check.Expect(Crosshair.Visible && RustHost.PointerCaptureStats().Held == 0,
                $"restoring HUD restores crosshair and releases cursor hold (crosshair {Crosshair.Visible}, held {RustHost.PointerCaptureStats().Held})");
        }
        finally
        {
            RustHost.TestMouseLookSwapNextWin(prevNext);
            ActionCam.HideHudCursor.Set(prevHideHud);
            UiKnobs.HideHudCursor.Set(prevUiHideHud);
            GameGate.InGame = prevInGame;
            GameGate.InWorld = prevInWorld;
            GameGate.OptionsOpen = prevOptions;
            SyncAction();
            RustHost.TestMouseLookSetState(prevAction, prevCrosshair, prevDrag, prevWalks);
            MouseLook.Enabled.Set(prevLook);
            RustHost.MouseLookActionChanged();
        }
        log.Info(check.Ok ? "MouseLookService.ActionCameraReleaseSelfCheck: passed" : "MouseLookService.ActionCameraReleaseSelfCheck: FAILED");
        return check.Ok;
    }
}
