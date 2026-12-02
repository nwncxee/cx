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
        }
        finally
        {
            RustHost.TestMouseLookSwapNextWin(prevNext);
            RustHost.TestMouseLookSetState(prevAction, prevCrosshair, prevDrag, prevWalks);
            MouseLook.Enabled.Set(prevLook);
            RustHost.MouseLookActionChanged();
        }
        log.Info(check.Ok ? "MouseLookService.ActionCameraReleaseSelfCheck: passed" : "MouseLookService.ActionCameraReleaseSelfCheck: FAILED");
        return check.Ok;
    }
}
