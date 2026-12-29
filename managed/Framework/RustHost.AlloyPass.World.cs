using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>The opaque world pass's colour attachments, as many as a render pass takes.</summary>
[InlineArray(8)]
internal struct RustAlloyWorldColors { private ColorAttachment _e; }

/// <summary>A world pass's frame, matching <c>cx_alloy::world::WorldFrame</c> (368 bytes; checked against
/// <c>cxrs_alloy_world_abi_size</c> by <c>SkyStage.SelfCheck</c>): the render pass's attachments and viewport, the mesh
/// arena's index buffer, the cull's command and count buffers for an indirect pass, the staged pass and engine
/// blocks' sizes, the deferred walk's surface record, and what the pipelines are made with (the coverage samples, the
/// reflection record's second lane as a <c>Format</c>, depth clamp, the <c>CompareOp</c>), whether it is the depth
/// prepass, which pass it is (<c>cx_alloy::world::kind</c>), whether the shim opens the render pass around it, the
/// viewport's origin, the screen's <c>Format</c> (for a pass over the screen), and the frame's jitter in NDC for a
/// viewport that carries it.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWorldFrame
{
    public RustAlloyWorldColors Colors;
    public DepthAttachment Depth;
    public int NColors, ViewportW, ViewportH;
    public BufferId Index, Commands, Counts;
    public int CmdStride, PassBytes, EngineBytes;
    public ImageBinding LightRec;
    public byte Samples, SsrRecW, DepthClamp, Indirect, Compare, Prepass, Kind, Inside;
    public int ViewportX, ViewportY;
    public byte Screen;
    private byte _p0, _p1, _p2;
    public float BiasFactor, BiasUnits;
    public System.Numerics.Vector2 Jitter;
    private int _p3;
}

/// <summary>One program bind of the world pass, matching <c>cx_alloy::world::WorldBind</c> (56 bytes): the program
/// (<c>VkProg.Rust</c>), its loose, pass and engine blocks staged in the arena (-1: none), its own images and storage
/// buffers in the call's lists, whether it reads the deferred walk's record, what its program writes
/// (<c>cx_alloy::world::flags</c>), and the engine's name of its draws' diffuse.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWorldBind
{
    public ulong Prog;
    public int LooseAt, LooseLen, PassAt, EngineAt, OwnAt, OwnN, ImagesAt, ImagesN, StorageAt, StorageN;
    public byte LightRec, Flags;
    private byte _p0, _p1;
    public int Tex;
}

/// <summary>The per-batch push the colour programs read, matching <c>cx_alloy::world::WorldPush</c> (32 bytes) and the
/// shim's <c>VkBatchPush</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWorldPush
{
    public int DrawBase;
    public float AlphaCut;
    public int SsaoOn;
    public float AoDirect;
    public int Decal, Solid, OitGob;
    public float Pull;
}

/// <summary>One batch of the world pass, matching <c>cx_alloy::world::WorldBatch</c> (72 bytes): its push, its bind,
/// its format's layout and vertices, its run of the draw table and its group, its depth and raster state, its target
/// set (<c>VkTargets</c>) and blend key, whether the cull sorted it, whether it drew (written by Rust), the shim's
/// own tag, and whether it is plain (no vertices, index or push: its non-indexed commands at its start) and a strip.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWorldBatch
{
    public RustAlloyWorldPush Push;
    public int Bind;
    public VertexLayoutId Layout;
    public BufferId Vertices;
    public int Start, Len, Group;
    public DepthState Depth;
    public RasterState Raster;
    public byte Targets, Blend, Sorted, Drawn, Tag, Plain, Strip;
    private byte _p0, _p1;
}

/// <summary>What a world record answers, matching <c>cx_alloy::world::WorldOut</c> (20 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWorldOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Drawn, Draws, SatOut, Bytes;
}

/// <summary>The lists one world record reads, matching <c>cx_ffi::alloy::pass_world::WorldLists</c> (104 bytes): the
/// batches (each one's <c>Drawn</c> written back), the binds, the binds' own images and storage buffers, and the draw
/// table's index counts, index byte offsets and base vertices, <c>NDraws</c> long, or in their place the frame's own draws.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyWorldLists
{
    public RustAlloyWorldBatch* Batches;
    public RustAlloyWorldBind* Binds;
    public ImageBinding* Sampled, Images;
    public BufferBinding* Storage;
    public int* Counts;
    public nint* Offsets;
    public int* Bases;
    public CX.Engine.CullSrcRec* Sources;
    public int NBatches, NBinds, NSampled, NImages, NDraws, NStorage, NSources;
}

/// <summary>The opaque world pass's exports (<c>rust/cx_ffi/src/alloy/pass_world.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_WORLD</c>: its programs are the shim's, dropped through <c>cxrs_alloy_programs_drop</c>.</summary>
    internal const byte PassWorld = 40;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_world_record(nint dev, RustAlloyWorldFrame* frame, RustAlloyWorldLists* lists,
                                                        RustAlloyFrameBinds* binds, int arenaFrom, RustAlloyWorldOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_world_abi_size(byte which);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_world_pipeline(nint dev, ulong prog, RustAlloyWorldFrame* frame, RustAlloyWorldBatch* batch,
                                                          byte flags, byte wait);
    /// <summary>Is a pipeline made that a kept picture of pass <paramref name="kind"/> was drawn without, the device having refused it
    /// for now? 1: that picture is to be drawn anew. Once a frame, since the device tries it again only where one asks.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_world_made_since(nint dev, byte kind);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_world_set(RustAlloyPlanEntry* plan, nuint nPlan, RustAlloyWorldFrame* frame, RustAlloyWorldLists* lists,
                                                     RustAlloyFrameBinds* binds, uint arena, nuint at, RustAlloyFogBindSet* set);
}
