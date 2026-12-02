using System;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>Soft aim assist &amp; auto-target thin wrapper backed by <c>cx_host::services::mouse_look</c>.</summary>
internal static class AimAssist
{
    internal static uint AssistTarget => RustHost.AimAssistTarget;
    internal static bool Ready => RustHost.AimAssistReady;
    internal static bool Point(out int x, out int y) => RustHost.AimAssistPoint(out x, out y);
    internal static int CursorId() => RustHost.AimAssistCursorId();
    internal static void Resolve(IntPtr self) => RustHost.AimAssistResolve(self);
    internal static bool TakesAnObject(IntPtr self) => RustHost.AimAssistTakesObject(self);
}
