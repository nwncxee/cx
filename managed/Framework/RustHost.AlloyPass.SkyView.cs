using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Where the sky bake's compiled stage declares what it fills and binds, matching
/// <c>cx_alloy::sky_view::SkyLayout</c> (60 bytes; checked against <c>cxrs_alloy_sky_view_abi_size</c> by
/// <c>SkyView.SelfCheck</c>). Offsets are -1 for a member the stage does not declare; a count past its array makes
/// Rust refuse the stage.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloySkyLayout
{
    public int BlockBytes, AtSize, AtZ, AtFit, LooseSlot;
    public int ZeroN;
    public fixed uint ZeroSlots[4];
    public int SampledN;
    public fixed uint SampledSlots[2];
    public int StorageN;
    public uint StorageSlot;
}

/// <summary>One sky bake's inputs, matching <c>cx_alloy::sky_view::SkyFrame</c> (28 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySkyFrame
{
    public uint Depth, ZeroUbo;
    public float ZAt0, ZPerDepth, UvPerMetre, RangeM;
    public byte LastTry;
    private byte _p0, _p1, _p2;
}

/// <summary>What a sky bake's record answers, matching <c>cx_alloy::sky_view::SkyOut</c> (12 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySkyOut
{
    public byte Status, Need;
    private byte _p0, _p1;
    public int Bytes, Binds;
}

/// <summary>The sky-visibility bake's exports (<c>rust/cx_ffi/src/alloy/pass_sky_view.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_SKY_VIEW</c>: its programs drop through <c>cxrs_alloy_programs_drop</c>.</summary>
    internal const byte PassSkyView = 0x21;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_sky_view_load(nint dev, byte* spirv, nuint len, RustAlloySkyLayout* layout, byte last);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_sky_view_record(nint dev, RustAlloySkyFrame* frame, RustAlloySkyOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern uint cxrs_alloy_sky_view_map();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_sky_view_revoke();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_sky_view_follow(nint dev);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_sky_view_track_follow(nint dev, uint map, int* seen, byte* valid);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_sky_view_abi_size(byte which);
}
