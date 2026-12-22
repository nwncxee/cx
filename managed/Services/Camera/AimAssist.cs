using System;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>Soft aim assist &amp; auto-target thin wrapper backed by <c>cx_host::services::mouse_look</c>.</summary>
internal static class AimAssist
{
    internal static uint AssistTarget => RustHost.AimAssistTarget;
    internal static int CursorId() => RustHost.AimAssistCursorId();
}
