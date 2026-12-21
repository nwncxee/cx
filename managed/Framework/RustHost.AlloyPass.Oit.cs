using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One OIT composite, matching <c>cx_alloy::oit::OitFrame</c> (60 bytes; checked against
/// <c>cxrs_alloy_oit_abi_size</c> by <c>AlloyRenderer.VkDeferredSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyOitFrame
{
    /// <summary>The weighted pair, the scene colour the composite lands in and the reactive mask.</summary>
    public uint Accum, Reveal, Hdr, React;
    /// <summary>The nearest clamped sampler both stages fetch through.</summary>
    public uint Raw;
    /// <summary>What a declaration with nothing to read binds: 2D, then 3D.</summary>
    public uint StandIn2D, StandIn3D;
    public int W, H;
    /// <summary>The frame the pass's uniform arena starts over by (<c>PostChainVk.Gen</c>).</summary>
    public uint Seq;
    /// <summary>The fused stage's group side, as its text was built.</summary>
    public int Group;
    /// <summary><c>OitPass.Viz</c>, and the blended batches that sat the pair out.</summary>
    public int Viz, OitOut;
    public byte Drew, BlendDepth, OitDisp, ReactWanted, LastTry;
    private byte _pad0, _pad1, _pad2;
}

/// <summary>The blended foliage's light walk, matching <c>cx_alloy::oit::FoliageFrame</c> (248 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyOitFoliageFrame
{
    public RustAlloyDeferredView View;
    public uint Albedo, Normal;
    public int W, H;
    /// <summary>The lights the walk lists.</summary>
    public int Lights;
    /// <summary><c>light.deferredtiles</c>, a froxel table this frame, and the wave-lockstep stage's bindings.</summary>
    public byte TilesKnob, Table, Wave;
    private byte _pad;
}

/// <summary>What an OIT call answers, matching <c>cx_alloy::oit::OitOut</c> (12 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyOitOut
{
    public byte Status, Need;
    /// <summary>A <c>RustHost.OitPath*</c>, and a set of <c>RustHost.OitDisplay*</c> bits.</summary>
    public byte Path, Display;
    public int Bytes, Binds;
}

/// <summary>Order-independent transparency's exports (<c>rust/cx_ffi/src/alloy/pass_oit.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_OIT</c>: two reflected slots, three compute ones.</summary>
    internal const byte PassOit = 60;
    /// <summary><c>cx_core::alloy::pass::oit::SLOT_*</c>.</summary>
    internal const byte OitSlotResolve = 0, OitSlotReact = 1, OitSlotComposite = 2, OitSlotFoliage = 3, OitSlotFoliageWave = 4;
    /// <summary><c>cx_core::alloy::pass::oit::PATH_*</c>.</summary>
    internal const byte OitPathNone = 0, OitPathFused = 1, OitPathGraphics = 2;
    /// <summary>The <c>DISPLAY_*</c> bits: the scene colour goes to display space ahead of the graphics composite,
    /// and the hosted batches blend there after it.</summary>
    internal const byte OitDisplayFirst = 1, OitDisplayHosted = 2;

    // these make pipelines and say lines through the log callback, so they keep the GC transition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_oit_arm(nint dev, RustAlloyOitOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_oit_resolve(nint dev, RustAlloyOitFrame* frame, RustAlloyOitOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_oit_foliage(nint dev, RustAlloyOitFoliageFrame* frame, RustAlloyFogBindSet* set,
                                                       RustAlloyOitOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_oit_abi_size(byte which);
}
