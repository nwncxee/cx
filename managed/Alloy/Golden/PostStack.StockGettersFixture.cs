using System.Runtime.InteropServices;
using CX.Engine;

namespace CX.Alloy;

/// <summary>The self-checks' fixture: the engine's global shader parameter getters, which the self-check host never
/// resolves, answered as a stock client answers them with no framebuffer effect on, so the stack draws its stages.</summary>
internal static unsafe partial class PostStack
{
    /// <summary>Answer the getters as a stock client with no framebuffer effect on (<paramref name="on"/>), or put back what
    /// the host resolved for them, as <see cref="Attach"/> took them.</summary>
    internal static void StockGettersFixture(bool on)
    {
        _gspI = on ? &StockParami : EngineFn.RiGetGlobalShaderParami;
        _gspF = on ? &StockParamf : EngineFn.RiGetGlobalShaderParamf;
    }

    /// <summary>Answer the getters as that client with the Toon option on; <see cref="StockGettersFixture"/> puts them back.</summary>
    internal static void ToonGettersFixture()
    {
        StockGettersFixture(true);
        _gspI = &ToonParami;
    }

    [UnmanagedCallersOnly]
    private static int StockParami(uint param) => 0;

    [UnmanagedCallersOnly]
    private static int ToonParami(uint param) => param == PostMaskParam ? MaskToon : 0;

    [UnmanagedCallersOnly]
    private static float StockParamf(uint param) => param == GammaParam ? EngineGamma : 0f;
}
