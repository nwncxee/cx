using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Hotkeys;

/// <summary>
/// Receives the armed-key set and policy updates from the server. Protocol ingress, framing and ArmSet planning
/// run in <c>HotkeyServerLinkRustService</c> via <see cref="RustHost"/>; this shim bridges UI/consent/policy callbacks.
/// </summary>
public sealed unsafe class HotkeyServerLinkService : IExtenderService
{
    private static ExtenderLog? _log;

    private const int MaxArmed = 256;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        SelfCheckGuard.Run("ServerLink.SelfCheck", log, () => SelfCheck(log));
        if (!SymbolMap.Require(log, "HotkeyServerLinkService", HotkeyProtocol.RequiredSymbols)) return;
        HotkeyConsent.Init(_log!);
        ServerPolicy.Log = log;
        ServerPolicy.Send = (minor, ascii) => ClientApi.SendAscii(ServerPolicy.DeviceMajor, minor, ascii);
        CommandRegistry.Global.Register("/policy", "list what the server's UI policy holds", _ => ServerPolicy.Report());

        nint presentCb = (nint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnPresentToken;
        nint armCb = (nint)(delegate* unmanaged[Cdecl]<int*, nuint, void>)&OnArmSet;
        nint policyCb = (nint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnPolicyApply;
        RustHost.HotkeyServerLinkInit(hooks, presentCb, armCb, policyCb);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnPresentToken(byte* tokPtr, nuint tokLen)
    {
        string tok = tokLen == 0 ? "" : Encoding.ASCII.GetString(tokPtr, (int)tokLen);
        if (tok.Length == 0)
        {
            HotkeyStore.BeginSession();
            return;
        }
        HotkeyStore.Activate(tok, _log!);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnArmSet(int* additionsPtr, nuint additionsLen)
    {
        HotkeyStore.SyncSessionFromRust();
        if (additionsLen == 0 || additionsPtr == null) return;
        var additions = new HashSet<int>((int)additionsLen);
        for (int i = 0; i < (int)additionsLen; i++) additions.Add(additionsPtr[i]);
        HotkeyConsent.Prompt(additions);
    }

    /// <summary>The server's policy message. Nothing a handler throws on what the server sent may leave this
    /// [UnmanagedCallersOnly] frame: that would end the process. What is left of the message is refused.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnPolicyApply(byte* ptr, nuint len)
    {
        try { ServerPolicy.Apply(len == 0 || ptr == null ? "" : Encoding.UTF8.GetString(ptr, (int)len)); }
        catch (Exception e) { ServerPolicy.Contain("ServerLink.OnPolicyApply", e); }
    }

    /// <summary>
    /// Pure consent policy check delegating to <c>cx_core::hotkey_store::plan_arm_set</c>.
    /// </summary>
    private static (bool rejected, HashSet<int> capture, HashSet<int> additions) Plan(
        HashSet<int> consented, HashSet<int> proposed, int cap)
        => RustHost.HotkeyPlanArmSet(consented, proposed, cap);

    /// <summary>
    /// The consent policy's fail-closed bits: additions never sneak through, the cap rejects wholesale,
    /// and a pure add never reports a removal. Oracles: the hand-written sets below.
    /// </summary>
    private static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ServerLink.SelfCheck");
        var consented = new HashSet<int> { 1, 2, 3 };

        var (r1, cap1, add1) = Plan(consented, new HashSet<int> { 1, 2, 3, 4 }, MaxArmed);
        check.Expect(!r1 && cap1.SetEquals(new HashSet<int> { 1, 2, 3 }) && add1.SetEquals(new HashSet<int> { 4 }),
                     "a pure addition captured or asked for the wrong keys");

        var (r2, cap2, add2) = Plan(consented, new HashSet<int> { 1, 2, 9 }, MaxArmed);
        check.Expect(!r2 && cap2.SetEquals(new HashSet<int> { 1, 2 }) && add2.SetEquals(new HashSet<int> { 9 }),
                     "a removal plus addition captured or asked for the wrong keys");

        var (r4, cap4, add4) = Plan(consented, new HashSet<int>(), MaxArmed);
        check.Expect(!r4 && cap4.Count == 0 && add4.Count == 0, "an empty proposal captured or asked for keys");

        var (r3, _, add3) = Plan(consented, new HashSet<int> { 1, 2, 3, 4, 5 }, 4);
        check.Expect(r3 && add3.Count == 0, "an over-cap proposal was not refused wholesale");

        if (check.Ok) log.Info("ServerLink.SelfCheck passed: consent policy fails closed");
    }
}
