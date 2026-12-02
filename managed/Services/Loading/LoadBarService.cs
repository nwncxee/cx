using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Loading;

/// <summary>The engine half of the one loading screen -- the load screen's bar, shared between the engine's load
/// and the lightmap bake hold (<see cref="CX.Ui.LoadScreen"/>). Hooked in <c>LoadBarRustService</c> via <see cref="RustHost"/>.</summary>
public sealed unsafe class LoadBarService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        nint holdCb = (nint)(delegate* unmanaged[Cdecl]<byte>)&HoldHooked;
        RustHost.LoadBarInit(hooks, Renderer.On, holdCb);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte HoldHooked() => LightmapBake.HoldHooked ? (byte)1 : (byte)0;
}
