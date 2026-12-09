// The smallest C# native plugin: a toggle, a frame hook and a chat command. The template every port starts from.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.PluginSdk;

namespace CX.Plugins.HelloCs;

internal static unsafe class Plugin
{
    private sealed class HelloState
    {
        public int Greet = -1;
        public ulong Frames;
    }

    private static readonly HelloState _s = new();

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        _s.Greet = Cx.Toggle("greet", "Answer /hellocs", true, "Lets /hellocs answer in chat.");
        Cx.On("frame.postpresent", CxAbi.After, &OnFrame);
        Cx.Command("hellocs", "Answers from the C# hello plugin.", &OnHello);
        Cx.Log("loaded");
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnFrame(void* user, void* ctx)
    {
        _s.Frames = ((CxFrameCtx*)ctx)->Frame;
        return CxAbi.Continue;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnHello(void* user, byte* args, byte* reply, int cap)
    {
        if (Cx.GetBool(_s.Greet)) Cx.Reply(reply, cap, $"hello from C# (frame {_s.Frames})");
    }
}
