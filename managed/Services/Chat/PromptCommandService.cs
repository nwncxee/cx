using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Chat;

/// <summary>
/// CX commands dispatched from the game's OWN chat prompt, so they come up only while the CX chatbox is off
/// (<see cref="ChatService.Enabled"/>). Hooked and orchestrated in <c>PromptCommandRustService</c> via <see cref="RustHost"/>.
/// </summary>
public sealed unsafe class PromptCommandService : IExtenderService
{
    /// <summary>Below the hotkey observer's layer on the same symbol: the observer sees every Enter first and always
    /// calls through; this layer is the one that decides what the original sees.</summary>
    public const int EnterPriority = 0;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        nint knowsCb = (nint)(delegate* unmanaged[Cdecl]<byte*, nuint, byte>)&OnKnows;
        nint dispatchCb = (nint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnDispatch;
        RustHost.PromptCommandInit(hooks, knowsCb, dispatchCb);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnKnows(byte* ptr, nuint len)
    {
        if (ptr == null || len == 0) return 0;
        string line = Encoding.Latin1.GetString(ptr, (int)len);
        return CommandRegistry.Global.Knows(line) ? (byte)1 : (byte)0;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnDispatch(byte* ptr, nuint len)
    {
        if (ptr == null || len == 0) return;
        string line = Encoding.Latin1.GetString(ptr, (int)len);
        if (CommandRegistry.Global.TryDispatch(line, out string? reply) && reply != null)
            RustHost.PromptEcho(reply);
    }
}
