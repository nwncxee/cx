using System;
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

    [UnmanagedCallersOnly]
    private static int FakeForward(IntPtr ev) { ReleaseCheck.Forwarded++; return 1; }

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool ActionCameraReleaseSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MouseLookService.ActionCameraReleaseSelfCheck");
        WinMessageHandlerFn* prevNext = _next;
        bool prevAction = _action, prevCrosshair = Crosshair.Visible;
        State prevState = _state;
        bool prevLook = MouseLook.Enabled.V;
        var hook = (delegate* unmanaged<IntPtr, int>)&OnWinMessage;
        WinMessageHandlerFn fakeSlot = &FakeForward;
        try
        {
            _next = &fakeSlot;
            ReleaseCheck.Forwarded = 0;

            MouseLook.Enabled.Set(false);
            _action = true; Crosshair.Visible = true; _state = State.Idle;
            SdlEvent ev = new() { Type = SdlMouseMotion };
            int r = hook((IntPtr)(&ev));
            check.Expect(r == 1 && ReleaseCheck.Forwarded == 1 && !_action && !Crosshair.Visible,
                $"OnWinMessage with mouse-look off releases action camera and hides crosshair (ret {r}, fwd {ReleaseCheck.Forwarded}, action {_action}, crosshair {Crosshair.Visible})");

            _action = true; Crosshair.Visible = true;
            SyncAction();
            check.Expect(!_action && !Crosshair.Visible,
                $"SyncAction with mouse-look off releases action camera and hides crosshair (action {_action}, crosshair {Crosshair.Visible})");

            MouseLook.Enabled.Set(true);
            _action = true; Crosshair.Visible = true;
            SyncAction();
            check.Expect(!_action && !Crosshair.Visible,
                $"SyncAction with action gate closed releases action camera and hides crosshair (action {_action}, crosshair {Crosshair.Visible})");
        }
        finally
        {
            _next = prevNext; _action = prevAction; Crosshair.Visible = prevCrosshair; _state = prevState;
            MouseLook.Enabled.Set(prevLook);
            _cursor.Reset();
        }
        log.Info(check.Ok ? "MouseLookService.ActionCameraReleaseSelfCheck: passed" : "MouseLookService.ActionCameraReleaseSelfCheck: FAILED");
        return check.Ok;
    }
}
