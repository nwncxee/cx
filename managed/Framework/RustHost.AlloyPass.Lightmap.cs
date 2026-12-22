using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>The bake's device objects, matching <c>cx_alloy::lightmap::LightmapView</c> (64 bytes; checked against
/// <c>cxrs_alloy_lightmap_abi_size</c> by <c>LightmapBake.SelfCheck</c>): every call writes it back, so the shim reads
/// the pages, the scratch, the sampler and the buffers from here and owns none of them.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightmapView
{
    public long ReadBytes;
    public ImageId PageA, PageB, PageC;
    public int Layers;
    public ImageId ScrA, ScrB, ScrC, ScrZ, BlkA, BlkB;
    public int Cols;
    public SamplerId Clamp;
    public BufferId Chart, Read;
}

/// <summary>What a lightmap call answers, matching <c>cx_alloy::lightmap::LightmapOut</c> (16 bytes): the status
/// (<c>RustHost.Pass*</c>), whether a refusal was for room, whether a grow cleared plane C, the recorded bytes, and a
/// call's two counts (a grow's layers kept, a bake's draws; a bake's and a copy's skipped).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightmapOut
{
    public byte Status, Room, Cleared;
    private byte _pad;
    public int Bytes, Kept, Skipped;
}

/// <summary>One chart draw, matching <c>cx_alloy::lightmap::LightmapDraw</c> (48 bytes): its draw slot, its texel
/// rectangle on the page, its alpha cut, its soft world radius, its channel, the mesh format and its index range.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightmapDraw
{
    public int Slot, X, Y, W, H;
    public float S, SoftWorld;
    public int Chan, Fmt, BaseVertex, FirstIndex, Count;
}

/// <summary>A bake step's frame, matching <c>cx_alloy::lightmap::LightmapBakeFrame</c> (56 bytes): the bake program
/// (<c>VkProg.Rust</c>), the mesh arena's four layouts and vertex buffers, its index buffer, the step (0 the
/// coverage) and the band's left column.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightmapBakeFrame
{
    public ulong Prog;
    public VertexLayoutId L0, L1, L2, L3;
    public BufferId V0, V1, V2, V3;
    public BufferId Index;
    public int Step, BandX;
    private int _pad;
}

/// <summary>An encode's frame, matching <c>cx_alloy::lightmap::LightmapEncodeFrame</c> (48 bytes): the page layer,
/// the block region, the band's left column, the encoder's set-0 bindings as masks (uniform, sampled, storage), the
/// loose block's slot and the zero uniform buffer the other uniform slots take.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightmapEncodeFrame
{
    public int Layer, Bx, By, Bw, Bh, BandX;
    public uint UboMask, TexMask, ImgMask, LooseSlot;
    public BufferId ZeroUbo;
    private uint _pad;
}

/// <summary>A page cell, matching <c>cx_alloy::lightmap::LightmapCell</c> (20 bytes): a copy's page and texel
/// rectangle, or a readback's union.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightmapCell
{
    public int Page, X, Y, W, H;
}

/// <summary>The lists a bake step reads, matching <c>cx_ffi::alloy::pass_lightmap::LightmapLists</c> (40 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyLightmapLists
{
    public RustAlloyLightmapDraw* Draws;
    public byte* Block;
    public ImageBinding* Own;
    public int NDraws, NBlock, NOwn;
    private int _pad;
}

/// <summary>The lightmap bake's exports (<c>rust/cx_ffi/src/alloy/pass_lightmap.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_LIGHTMAP</c>: its encoder loads through <c>cxrs_alloy_program_load</c>.</summary>
    internal const byte PassLightmap = 52;
    /// <summary>The slot of <c>cx_alloy::lightmap</c>'s encoder.</summary>
    internal const byte LightmapSlotEncoder = 0;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_frame(nint dev, RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_ensure(nint dev, long chartBytes, byte lastTry, RustAlloyLightmapView* view,
                                                           RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_scratch(nint dev, int cols, byte lastTry, RustAlloyLightmapView* view,
                                                            RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_free_scratch(nint dev, RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_grow(nint dev, int target, byte record, byte clearDue, byte lastTry,
                                                         RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_clear(nint dev, RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_free_pages(nint dev, byte defer, RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_cells(nint dev, RustAlloyLightmapCell* cells, int n, int bandX,
                                                          RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_readback(nint dev, RustAlloyLightmapCell* region, byte lastTry,
                                                             RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_ready(nint dev, ulong prog, uint layout, RustAlloyLightmapView* view,
                                                          RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_bake(nint dev, RustAlloyLightmapBakeFrame* frame, RustAlloyLightmapLists* lists,
                                                         RustAlloyFrameBinds* binds, RustAlloyArena* arena,
                                                         RustAlloyLightmapView* view, RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_lightmap_encode(nint dev, RustAlloyLightmapEncodeFrame* frame, byte* block, int nBlock,
                                                           RustAlloyArena* arena, RustAlloyLightmapView* view,
                                                           RustAlloyLightmapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_lightmap_abi_size(byte which);
    /// <summary><c>cxrs_alloy_colour_prog_add</c> with a geometry stage (the bake's layer router).</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern ulong cxrs_alloy_colour_prog_add_gs(nint dev, uint vs, uint gs, uint fs, RustAlloyPlanEntry* plan, nuint n,
                                                               byte* label, nuint labelLen);
}
