using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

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

            // actioncam.hidehudcursor: hides crosshair while keeping ActionHeld, and holds the OS cursor hidden
            // even while action camera is released (e.g. Alt held or AC off), restoring when HUD or ESC returns.
            GameGate.OptionsOpen = false;
            GameGate.InWorld = true;
            GameGate.InGame = false;
            ActionCam.HideHudCursor.Set(false);
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            check.Expect(ActionHeld && Crosshair.Visible && RustHost.PointerCaptureStats().Held == 0,
                $"with hidehudcursor off and HUD hidden, crosshair stays visible and cursor is not held (action {ActionHeld}, crosshair {Crosshair.Visible}, held {RustHost.PointerCaptureStats().Held})");

            ActionCam.HideHudCursor.Set(true);
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            check.Expect(ActionHeld && !Crosshair.Visible && RustHost.PointerCaptureStats().Held != 0,
                $"with hidehudcursor on and HUD hidden, action camera stays active while crosshair and cursor hide (action {ActionHeld}, crosshair {Crosshair.Visible}, held {RustHost.PointerCaptureStats().Held})");

            RustHost.TestMouseLookSetState(false, false, 0, prevWalks);
            SyncAction();
            check.Expect(!ActionHeld && !Crosshair.Visible && RustHost.PointerCaptureStats().Held != 0,
                $"with hidehudcursor on and HUD hidden, freeing cursor (Alt) keeps OS cursor hidden (held {RustHost.PointerCaptureStats().Held})");

            GameGate.InGame = true;
            SyncAction();
            RustHost.TestMouseLookSetState(true, true, 0, prevWalks);
            check.Expect(Crosshair.Visible && RustHost.PointerCaptureStats().Held == 0,
                $"restoring HUD restores crosshair and releases OS cursor hold (crosshair {Crosshair.Visible}, held {RustHost.PointerCaptureStats().Held})");

            GameGate.InGame = false;
            SyncAction();
            check.Expect(RustHost.PointerCaptureStats().Held != 0,
                $"hiding HUD again re-acquires OS cursor hold (held {RustHost.PointerCaptureStats().Held})");

            GameGate.OptionsOpen = true;
            GameGate.InWorld = false;
            SyncAction();
            check.Expect(RustHost.PointerCaptureStats().Held == 0,
                $"opening ESC/Options releases OS cursor hold immediately (held {RustHost.PointerCaptureStats().Held})");
        }
        finally
        {
            RustHost.TestMouseLookSwapNextWin(prevNext);
            ActionCam.HideHudCursor.Set(prevHideHud);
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
