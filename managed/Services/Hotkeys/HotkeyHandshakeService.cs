using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Hotkeys;

/// <summary>
/// Announces the extender to the server on login via <c>SendDeviceAdvertiseProperty</c> and sends the
/// abuse-report contact. Hooked and orchestrated by <c>HotkeyHandshakeRustService</c> via <see cref="RustHost"/>.
/// </summary>
public sealed unsafe class HotkeyHandshakeService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("Capabilities.SelfCheck", log, () => Capabilities.SelfCheck(log));
        ServerPolicy.OnClear(HotkeyConsent.Reset);
        nint cb = (nint)(delegate* unmanaged[Cdecl]<nint, void>)&OnLoginAccepted;
        RustHost.HotkeyHandshakeInit(hooks, cb, HotkeyProtocol.AbuseContact);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnLoginAccepted(nint msg)
    {
        HotkeyStore.SyncSessionFromRust();
        // Unified C# + Rust session policy reset: releases all held knobs, clears handlers (cards, menus, drag, picks),
        // drops Rust properties/refusals, bumps Session once, and triggers HotkeyConsent.Reset via OnClear.
        ServerPolicy.Clear();
        Capabilities.Advertise((n, v) => RustHost.ClientApiAdvertiseProp(ClientApi.LiveMessage, n, v));
    }
}
