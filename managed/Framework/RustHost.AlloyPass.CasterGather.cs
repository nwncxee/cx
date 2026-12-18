using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The receiver frustum's six planes, each (normal.xyz, offset) as the block's vec4.</summary>
[InlineArray(6)]
internal struct RustAlloyGatherPlanes { private Vector4 _e; }

/// <summary>One caster-cull operation's inputs, matching <c>cx_alloy::caster_gather::GatherArgs</c> (172 bytes;
/// checked against <c>cxrs_alloy_caster_gather_abi</c> by <c>GatherBlock.Pin</c>). <c>Planes</c> is the receiver
/// frustum's six (normal, offset) planes.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGatherArgs
{
    public RustAlloyGatherPlanes Planes;
    public Vector3 Focus;
    public float Reach;
    public Vector3 Dir;
    public float Along;
    public float LodR1, LodR2;
    public int N, Groups, AppendFrom, MaxViews, Cull, Set, SphN;
    public uint Sph;
    public byte Op, LastTry, Flags;
    private byte _pad;
}

/// <summary>What the caster cull publishes, matching <c>cx_alloy::caster_gather::GatherView</c> (24 bytes): the
/// buffers the caster draws read and the flags their callers branch on.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGatherView
{
    public uint Commands, Counts, LayerCommands, LayerCounts, Views;
    public byte Active, DynamicReady, Failed;
    private byte _pad;
}

/// <summary>What a caster-cull operation answers, matching <c>cx_alloy::caster_gather::GatherOut</c> (48 bytes),
/// the published state after it included.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGatherOut
{
    public byte Status, Need, Ok, Upload, DynUsed;
    private byte _p0, _p1, _p2;
    public int Bytes, Binds;
    public long Room;
    public RustAlloyGatherView View;
}

/// <summary>The caster cull's exports (<c>rust/cx_ffi/src/alloy/pass_caster_gather.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_CASTER_GATHER</c>: its two stages load through <c>cxrs_alloy_program_load</c>.</summary>
    internal const byte PassCasterGather = 0x22;
    /// <summary><c>cx_alloy::caster_gather</c>'s operations, stage slots, flags and upload answers.</summary>
    internal const byte GatherOpSpheres = 0, GatherOpBegin = 1, GatherOpDynamic = 2, GatherOpView = 3, GatherOpLayer = 4;
    internal const byte GatherSlotView = 0, GatherSlotLayer = 1;
    internal const byte GatherFull = 1, GatherPoint = 2, GatherRx = 4, GatherDyn = 8;
    internal const byte GatherUploadSent = 1, GatherUploadSkipped = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_caster_gather_record(nint dev, RustAlloyGatherArgs* args, byte* data, nuint dataLen,
                                                                int* dirty, nuint dirtyN, RustAlloyGatherOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_caster_gather_stand(byte dynamicOnly, RustAlloyGatherView* view);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_caster_gather_fail(nint dev, RustAlloyGatherView* view);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern long cxrs_alloy_caster_gather_note_no_bounds();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_caster_gather_abi(byte which);
}
