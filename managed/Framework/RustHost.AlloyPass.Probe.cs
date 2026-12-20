using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>What one environment-probe stage declares in set 0, matching <c>cx_alloy::probe::ProbeLayout</c> (68 bytes;
/// checked against <c>cxrs_alloy_probe_abi_size</c> by <c>VkDeferred.SelfCheck</c>). <c>AtOrigin</c> and <c>LooseSlot</c>
/// are -1 when the stage does not declare them; a count past its array makes Rust refuse the stage.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyProbeLayout
{
    public int BlockBytes, AtOrigin, LooseSlot;
    public int ZeroN;
    public fixed uint ZeroSlots[4];
    public int SampledN;
    public fixed uint SampledSlots[2];
    public int StorageN;
    public fixed uint StorageSlots[2];
    public int BufferN;
    public fixed uint BufferSlots[2];
}

/// <summary>One probe filter's inputs, matching <c>cx_alloy::probe::ProbeFrame</c> (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyProbeFrame
{
    public float OriginX, OriginY, OriginZ;
    public uint ZeroUbo;
}

/// <summary>What a probe ensure or filter answers, matching <c>cx_alloy::probe::ProbeOut</c> (12 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyProbeOut
{
    public byte Status, Need;
    private byte _p0, _p1;
    public int Bytes, Binds;
}

/// <summary>What the capture and the probe's readers bind, matching <c>cx_alloy::probe::ProbeView</c> (32 bytes): null
/// ids until made.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyProbeView
{
    public uint Cap, Tex, Depth, Sh, Smp;
    public int Size, Mips;
    public byte Failed;
    private byte _p0, _p1, _p2;
}

/// <summary>The environment probe's exports (<c>rust/cx_ffi/src/alloy/pass_probe.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_PROBE</c>: its programs drop through <c>cxrs_alloy_programs_drop</c>.</summary>
    internal const byte PassProbe = 64;
    /// <summary><c>cx_alloy::probe::FOLLOW_REVOKE</c> and <c>FOLLOW_CANCEL</c>.</summary>
    internal const byte ProbeFollowRevoke = 1, ProbeFollowCancel = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_probe_load(nint dev, byte slot, byte* spirv, nuint len, RustAlloyProbeLayout* layout, byte last);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_probe_ensure(nint dev, int size, byte lastTry, RustAlloyProbeOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_probe_filter(nint dev, RustAlloyProbeFrame* frame, RustAlloyProbeOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_probe_view(nint dev, RustAlloyProbeView* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_probe_follow(nint dev);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_probe_track_follow(nint dev, uint tex, uint cap, int* texSeen, int* capSeen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern int cxrs_alloy_probe_mips_of(int size);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_probe_abi_size(byte which);
}
