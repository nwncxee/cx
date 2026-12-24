using System;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Rhi;

namespace CX.Framework;

/// <summary>The frame's uniform arena as Rust lends it, matching <c>cx_alloy::frame::arena::ArenaHead</c> (56 bytes; checked
/// by <c>SkyStage.SelfCheck</c>). Rust owns the bytes, the buffer and the rules; the shim reads the memos here and bumps
/// <see cref="Used"/> past a block it appends. The address stays good past the device: a closed arena has no room.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyArenaHead
{
    private byte* _bytes;
    public int Cap, Used, Align, Generation, PassAt, EngineAt;
    public long PassStamp;
    public float PassMips;
    public BufferId Buffer;
    /// <summary>What was refused and said of it: Rust's own.</summary>
    private ulong _refusals;

    /// <summary>The arena's bytes, <see cref="Cap"/> of them.</summary>
    public readonly Span<byte> Bytes => new(_bytes, Cap);
}

/// <summary>A pass that sits a frame out when a block of its own was refused, numbered as <c>cx_alloy::frame::arena::SITTERS</c>
/// names them.</summary>
internal enum VkSit : byte { Grass, Beams, Halos, Particles, StormClouds, Storm, Weather, Splash, WeatherLate, Glow, HighlightMask, AirDust, Air }

/// <summary>The arena's exports (<c>rust/cx_ffi/src/alloy/frame_arena.rs</c>). Game thread only; <c>key</c> is the device's
/// handle, 0 for a check's.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern RustAlloyArenaHead* cxrs_alloy_arena_open(nint dev, uint buffer, int align);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_arena_rewind(nint key);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_arena_stage(nint key, byte* block, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_arena_pass(nint key, byte* block, nuint len, long stamp, float mips, int since);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_engine_terms(nint dev, EngineBlockPacked* terms, uint nullIndex, byte scalar);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_alloy_engine_block(EngineBlockPacked* terms, byte scalar, byte* output, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_arena_abandon(nint key, int from);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_arena_sits(nint key, VkSit pass);

    /// <summary>Engine block <paramref name="b"/> as the bytes a stage reads it from, for a self-check's own buffer: Rust
    /// stages the frame's itself.</summary>
    internal static byte[] EngineBlockBytes(in EngineBlockPacked b, bool scalar)
    {
        var o = new byte[EngineBlockPacked.Std140Bytes];
        nuint n;
        fixed (EngineBlockPacked* p = &b)
        fixed (byte* po = o) n = cxrs_alloy_engine_block(p, scalar ? (byte)1 : (byte)0, po, (nuint)o.Length);
        return o[..(int)n];
    }
}
