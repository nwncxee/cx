using System;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Thin facade for <c>cx_host::services::nui_cx_windows</c> refusal NUI event push.
/// </summary>
internal static class CxEvent
{
    internal const string Element = "cx";
    internal const string Refused = "refused";

    internal static bool PushRefusal(IntPtr window, PolicyRefusal r)
        => RustHost.NuiCxEventPushRefusal(window, (byte)r.Kind, r.Key, r.Value, r.Reason);
}
