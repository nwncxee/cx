using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>The mesh arena formats' vertex layouts, as <c>MeshArena.Formats</c> counts them.</summary>
[InlineArray(4)]
internal struct RustAlloyCasterLayouts { private VertexLayoutId _e; }

/// <summary>The mesh arena formats' vertex buffers.</summary>
[InlineArray(4)]
internal struct RustAlloyCasterVertices { private BufferId _e; }

/// <summary>One chunk of the layered caster bake, matching <c>cx_alloy::caster::CasterFrame</c> (136 bytes; checked
/// against <c>cxrs_alloy_caster_abi_size</c> by <c>SkyStage.SelfCheck</c>): the target's depth array and side, the
/// chunk's view count and caster sets, the arena's index buffer, the gather's layered commands, counts and view table
/// (on its storage slot), the cut blocks, the solid and masked programs (<c>VkCastProg.Rust</c>) and their loose
/// blocks' sizes, the colour arena the twins' blocks sit in, and each arena format's layout and vertices.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCasterFrame
{
    public DepthAttachment Depth;
    public int Size, Views, Sets;
    public BufferId Index, Commands, Counts, ViewTbl;
    public uint ViewSlot;
    public BufferId Cuts;
    public int CutStride, CutPushAt;
    public ulong Plain, Mask;
    public int PlainBytes, MaskBytes;
    public BufferId Arena;
    public int EngineBytes;
    public RustAlloyCasterLayouts Layouts;
    public RustAlloyCasterVertices Vertices;
    public byte Clamp;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>One batch (a group of the gather), matching <c>cx_alloy::caster::CasterBatch</c> (28 bytes): a content
/// twin's pipeline, its run and moving casters, its twin's bind, its cut threshold, its arena format (-1: none), its
/// stage (<c>CasterPass.Stage*</c>), its <c>CasterCut</c>, and whether its twin answered.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCasterBatch
{
    public PipelineId Pipe;
    public int Start, Len, DynN, Bind;
    public float AlphaCut;
    public sbyte Fmt;
    public byte Stage, Cut, Twin;
}

/// <summary>One content twin's bind, matching <c>cx_alloy::caster::CasterBind</c> (40 bytes): its program
/// (<c>VkProg.Rust</c>), its loose and engine blocks in the colour arena (-1: none), and its hosted stage's own images
/// in the call's lists.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCasterBind
{
    public ulong Prog;
    public int LooseAt, LooseLen, EngineAt, OwnAt, OwnN, ImagesAt, ImagesN;
    private int _pad;
}

/// <summary>What a caster record answers, matching <c>cx_alloy::caster::CasterOut</c> (20 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCasterOut
{
    public byte Status;
    /// <summary>A bit per depth pipeline batches sat out for that is to be asked for again: the arena format, the masked
    /// program's <c>MeshArena.Formats</c> up.</summary>
    public byte Waits;
    private byte _p0, _p1;
    public int Drawn, Skipped, Binds, Bytes;
}

/// <summary>The lists one caster record reads, matching <c>cx_ffi::alloy::pass_caster::CasterLists</c> (48 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyCasterLists
{
    public RustAlloyCasterBatch* Batches;
    public RustAlloyCasterBind* Binds;
    public ImageBinding* Sampled, Images;
    public int NBatches, NBinds, NSampled, NImages;
}

/// <summary>The layered caster loop's exports (<c>rust/cx_ffi/src/alloy/pass_caster.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_CASTER</c>: its programs are the shim's, dropped through <c>cxrs_alloy_programs_drop</c>.</summary>
    internal const byte PassCaster = 41;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_caster_record(nint dev, RustAlloyCasterFrame* frame, RustAlloyCasterLists* lists,
                                                         RustAlloyFrameBinds* binds, RustAlloyCasterOut* output);
    /// <summary><see cref="cxrs_alloy_caster_pipeline"/>'s answers for one to be asked for again: a worker builds it, or it was
    /// refused for now and is between two tries.</summary>
    internal const byte PipelineWaits = 2, PipelineLater = 3;
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_caster_pipeline(nint dev, ulong prog, uint layout, int fmt, byte clamp);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_caster_abi_size(byte which);
}
