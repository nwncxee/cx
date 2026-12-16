using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>PLT, the engine's palette-composited skins: g_bGeneratePLTOnGPU is held at zero so every character is
/// composited on the CPU and comes down the upload funnel, where Alloy uploads it like any other image.</summary>
internal static unsafe partial class OwnedTextures
{
    /// <summary>The engine's GPU-PLT switch, held at zero so PLT textures come through the upload funnel as
    /// decoded pixels. Null when the symbol did not resolve, which leaves PLT content borrowed.</summary>
    private static int* _pltOnGpu;

    private static long _pltForced
    {
        get { RustHost.P19TexPltGet(out long f, out _); return f; }
        set { RustHost.P19TexPltGet(out _, out int d); RustHost.P19TexPltSet(value, d); }
    }

    private static int _pltDiagLeft
    {
        get { RustHost.P19TexPltGet(out _, out int d); return d; }
        set { RustHost.P19TexPltGet(out long f, out _); RustHost.P19TexPltSet(f, value); }
    }

    /// <summary>Hold <c>g_bGeneratePLTOnGPU</c> at zero. Policy & counters live in Rust.</summary>
    internal static void KeepPltOnCpu()
    {
        if (_pltOnGpu == null || *_pltOnGpu == 0) return;
        *_pltOnGpu = 0;
        if (RustHost.P19TexPltOnReclear(out long forced))
        {
            _log?.Info($"OwnedTextures: g_bGeneratePLTOnGPU was set back to 1 -- re-cleared ({forced}x). "
                     + (_origConstructImage != null && _origGlImageBasic != null
                        ? "Held at the readers, so no PLT texture is rebuilt outside the upload funnel (#358)"
                        : "The readers are NOT hooked, so a rebuild in this same engine step is GPU-composited "
                        + "and its character stays BORROWED until something re-creates it (#358)"));
        }
    }
}
