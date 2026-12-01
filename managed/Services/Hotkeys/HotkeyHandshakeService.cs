using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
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
        nint cb = (nint)(delegate* unmanaged[Cdecl]<nint, void>)&OnLoginAccepted;
        RustHost.HotkeyHandshakeInit(hooks, cb, HotkeyProtocol.AbuseContact);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnLoginAccepted(nint msg)
    {
        HotkeyStore.SyncSessionFromRust();
        HotkeyConsent.Reset();
        AdvertiseProps(msg);
    }

    private static void AdvertiseProps(nint msg)
    {
        if (EngineFn.SendDeviceAdvertiseProperty == null) return;
        Adv(msg, "CX_ENABLED", 1);
        Capabilities.Advertise((n, v) => Adv(ClientApi.LiveMessage, n, v));
    }

    private static void Adv(nint msg, string name, int value)
    {
        if (msg == nint.Zero || EngineFn.SendDeviceAdvertiseProperty == null) return;
        nint s = Native.NewExoString(name);
        EngineFn.SendDeviceAdvertiseProperty(msg, s, value);
        Native.FreeExoString(s);
    }
}
