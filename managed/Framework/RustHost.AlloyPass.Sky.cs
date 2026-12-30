using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Rhi;

namespace CX.Framework;

/// <summary>The sky pass's frame, matching <c>cx_alloy::sky::SkyFrame</c> (32 bytes; checked against
/// <c>cxrs_alloy_sky_abi_size</c> by <c>SkyStage.SelfCheck</c>): the colour target and layer, the depth it tests
/// against, the viewport, the mesh arena's index buffer, the window depth the range collapses onto, the test
/// (<c>CompareOp</c>), the depth's store (<c>StoreOp</c>), whether it is a probe face, and whether nobody sees the frame, so
/// that a dome whose pipeline is still being built sits out.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySkyPassFrame
{
    public ImageId Color;
    public int Layer;
    public ImageId Depth;
    public int ViewportW, ViewportH;
    public BufferId Index;
    public float DepthClear;
    public byte Compare, DepthStore, Probe, Ahead;
}

/// <summary>One staged dome, matching <c>cx_alloy::sky::SkyDome</c> (104 bytes): its program (<c>VkProg.Rust</c>, 0 for
/// none), the format's layout and vertices, the engine blend indices, whether it covers the view (the sky engine: one
/// triangle its program makes, no layout, vertices or draw), its draw, and where its loose block and own
/// images sit in the call's lists, and the engine's names of its textures.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySkyDome
{
    public ulong Prog;
    public VertexLayoutId Layout;
    public BufferId Vertices;
    public byte Src, Dst, Cover;
    private byte _p0;
    public int DrawBase, Count, FirstIndex, BaseVertex;
    public int BlockAt, BlockLen, OwnAt, OwnN, ImagesAt, ImagesN;
    public SkyTexUnits Tex;
}

/// <summary>What a sky record answers, matching <c>cx_alloy::sky::SkyOut</c> (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySkyPassOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Drawn, SatOut, Bytes;
}

/// <summary>The lists one sky record reads, matching <c>cx_ffi::alloy::pass_sky::SkyLists</c> (48 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloySkyPassLists
{
    public RustAlloySkyDome* Domes;
    public byte* Blocks;
    public ImageBinding* Sampled, Images;
    public int NDomes, NBlocks, NSampled, NImages;
}

/// <summary>The sky dome's exports (<c>rust/cx_ffi/src/alloy/pass_sky.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_SKY</c>: its programs are the shim's, dropped through <c>cxrs_alloy_programs_drop</c>.</summary>
    internal const byte PassSky = 20;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_sky_record(nint dev, RustAlloySkyPassFrame* frame, RustAlloySkyPassLists* lists,
                                                      RustAlloyFrameBinds* binds, int arenaFrom, RustAlloySkyPassOut* output);
    /// <summary>Has the workers make the pipelines <paramref name="dome"/> is drawn with, the main view's and a probe face's: 1 once
    /// they are there, 2 while they are at one, 3 while one that was refused is to be tried again, 0 when the main view's is
    /// refused for good.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_sky_ahead(nint dev, RustAlloySkyDome* dome, byte compare);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_sky_abi_size(byte which);
}
