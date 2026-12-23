using System;
using System.Runtime.InteropServices;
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
    private ulong _pad;

    /// <summary>The arena's bytes, <see cref="Cap"/> of them.</summary>
    public readonly Span<byte> Bytes => new(_bytes, Cap);
}

/// <summary>The arena's exports (<c>rust/cx_ffi/src/alloy/frame_arena.rs</c>). Game thread only; <c>key</c> is the device's
/// handle, 0 for a check's.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern RustAlloyArenaHead* cxrs_alloy_arena_open(nint dev, uint buffer, int align);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_arena_rewind(nint key);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_arena_pass(nint key, byte* block, nuint len, long stamp, float mips, int since);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_arena_engine(nint key, byte* block, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_arena_abandon(nint key, int from);
}
