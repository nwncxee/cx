using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One frame's bloom inputs, matching <c>cx_alloy::bloom::BloomFrame</c> (88 bytes; checked against
/// <c>cxrs_alloy_bloom_abi_size</c> by <c>PostChainVk.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyBloomFrame
{
    public uint Src;
    public int SrcW, SrcH, DstW, DstH;
    public uint MaxInvocations;
    public byte Fmt, Half, Upscaled, Compute, LastTry;
    private byte _p0, _p1, _p2;
    public Vector2 Thresh;
    public float Exposure;
    public uint Seq;
    public uint StandIn2D, StandIn3D;
    /// <summary>The engine block staged this frame, for an override of a fragment stage that reads it; a null buffer for
    /// none.</summary>
    public BufferBinding Engine;
    /// <summary>The frame's <c>CxImpulses</c> block; 0 for none.</summary>
    public uint Impulses;
    private uint _p3;
}

/// <summary>The bloom levels' image ids, one per level.</summary>
[InlineArray(6)]
internal struct RustAlloyBloomLevels
{
    private uint _element0;
}

/// <summary>One bloom level's sides.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyBloomSize
{
    public int W, H;
}

/// <summary>The bloom levels' sizes, one per level.</summary>
[InlineArray(6)]
internal struct RustAlloyBloomSizes
{
    private RustAlloyBloomSize _element0;
}

/// <summary>What a bloom record answers, matching <c>cx_alloy::bloom::BloomOut</c> (96 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyBloomOut
{
    public byte Status, Need, Computed, Levels;
    public int Bytes, Binds, Group;
    public int BaseW, BaseH;
    public RustAlloyBloomLevels Level;
    public RustAlloyBloomSizes Size;
}

/// <summary>The bloom chain's exports (<c>rust/cx_ffi/src/alloy/pass_bloom.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_BLOOM</c>.</summary>
    internal const byte PassBloom = 3;
    /// <summary><c>cx_alloy::bloom::SLOT_*</c>: the compute chain and the fragment chain's two stages.</summary>
    internal const byte BloomSlotChain = 0, BloomSlotDown = 1, BloomSlotUp = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_bloom_record(nint dev, RustAlloyBloomFrame* frame, RustAlloyBloomOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_bloom_abi_size(byte which);
}
