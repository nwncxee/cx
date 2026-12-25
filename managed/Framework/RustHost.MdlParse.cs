using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>The model parser of <c>cx_core::formats::mdl</c>: one call, one block back, read and freed here. Any thread; the
/// questions are asked on the caller's.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_mdl_parse(byte* data, nuint len, delegate* unmanaged[Cdecl]<nint, byte*, nuint, int> named,
                                               delegate* unmanaged[Cdecl]<nint, byte*, nuint, int*, int> hint, nint ctx, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_mdl_tangents(Vector3* positions, nuint positionCount, Vector3* normals, nuint normalCount, Vector2* uv, nuint uvCount,
                                                  uint* indices, nuint indexCount, byte oneSide, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdl_block_free(byte* block, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdl_block_dead(byte* block, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_mdl_blocks_edge(byte quiet);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_mdl_blocks_settle();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_mdl_blocks_end();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_mdl_blocks_live_bytes();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_mdl_blocks_live();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_mdl_engine_controller_id(int file, byte kindClass);

    /// <summary>The engine's number for a controller id of the file, by the class of its node: 1 light, 2 mesh, 3 emitter, 0 other.</summary>
    internal static int MdlEngineControllerId(int file, byte kindClass) => cxrs_mdl_engine_controller_id(file, kindClass);

    /// <summary>Blocks the parser handed out that nobody gave back yet, by every thread.</summary>
    internal static long MdlBlocksLive => cxrs_mdl_blocks_live();
    /// <summary>Their bytes.</summary>
    internal static long MdlBlocksLiveBytes => cxrs_mdl_blocks_live_bytes();

    /// <summary>Gives a block back at once: nobody else has a part of it.</summary>
    internal static void MdlBlockFree(byte* block, nuint len) => cxrs_mdl_block_free(block, len);
    /// <summary>Nobody holds the block any more. Any thread.</summary>
    internal static void MdlBlockDead(byte* block, nuint len) => cxrs_mdl_block_dead(block, len);
    /// <summary>The start of a frame: lets go of the dead blocks when it is quiet. The bytes given back since the last call.</summary>
    internal static long MdlBlocksEdge(bool quiet) => cxrs_mdl_blocks_edge(quiet ? (byte)1 : (byte)0);
    /// <summary>Gives back what was let go of; false when a worker has a block in hand still.</summary>
    internal static bool MdlBlocksSettle() => cxrs_mdl_blocks_settle() != 0;
    /// <summary>The process ends: nothing is given back from here on.</summary>
    internal static void MdlBlocksEnd() => cxrs_mdl_blocks_end();

    /// <summary>Reads a block. What it returns may keep parts of it (<see cref="KeptBlock.Part"/>), and then they hold the block; one that
    /// throws keeps nothing.</summary>
    internal delegate T MdlReader<T>(KeptBlock block);

    /// <summary>What a running parse asks, and what an answer threw: the parse ends there and the caller gets it.</summary>
    private sealed class MdlAsk(Action<List<string>>? named, Func<string, int>? hint)
    {
        internal readonly Action<List<string>>? Named = named;
        internal readonly Func<string, int>? Hint = hint;
        internal ExceptionDispatchInfo? Thrown;
    }

    /// <summary>Parses <paramref name="data"/> and hands the block to <paramref name="read"/>. <paramref name="named"/> takes the
    /// materials the nodes name before any is asked for, <paramref name="hint"/> gives a material's render hint; what either
    /// throws is thrown on, after the block is read.</summary>
    internal static T MdlParse<T>(ReadOnlySpan<byte> data, Action<List<string>>? named, Func<string, int>? hint, MdlReader<T> read)
    {
        var ask = new MdlAsk(named, hint);
        GCHandle h = GCHandle.Alloc(ask);
        T got;
        try
        {
            nuint len = 0;
            byte* block;
            fixed (byte* p = data)
                block = cxrs_mdl_parse(p, (nuint)data.Length, named == null ? null : &MdlNamedThunk, hint == null ? null : &MdlHintThunk, GCHandle.ToIntPtr(h), &len);
            got = MdlTake(block, len, read);
        }
        finally { h.Free(); }
        ask.Thrown?.Throw();
        return got;
    }

    /// <summary>The tangents of a mesh whose material came after its parse.</summary>
    internal static T MdlTangents<T>(ReadOnlySpan<Vector3> positions, ReadOnlySpan<Vector3> normals, ReadOnlySpan<Vector2> uv, ReadOnlySpan<uint> indices,
                                     bool oneSide, MdlReader<T> read)
    {
        nuint len = 0;
        byte* block;
        fixed (Vector3* p = positions) fixed (Vector3* n = normals) fixed (Vector2* t = uv) fixed (uint* i = indices)
            block = cxrs_mdl_tangents(p, (nuint)positions.Length, n, (nuint)normals.Length, t, (nuint)uv.Length, i, (nuint)indices.Length, oneSide ? (byte)1 : (byte)0, &len);
        return MdlTake(block, len, read);
    }

    private static T MdlTake<T>(byte* block, nuint len, MdlReader<T> read)
    {
        var kept = new KeptBlock(block, len);
        bool done = false;
        try
        {
            // nothing at all: there was no memory even to say so
            if (len == 0) throw new OutOfMemoryException();
            T got = read(kept);
            done = true;
            return got;
        }
        finally { if (!done || !kept.Lent) kept.FreeNow(); }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int MdlNamedThunk(nint ctx, byte* names, nuint len)
    {
        var ask = (MdlAsk)GCHandle.FromIntPtr(ctx).Target!;
        try
        {
            var left = new ReadOnlySpan<byte>(names, checked((int)len));
            List<string> all = [];
            while (!left.IsEmpty)
            {
                int n = BinaryPrimitives.ReadInt32LittleEndian(left);
                all.Add(Encoding.Latin1.GetString(left.Slice(sizeof(int), n)));
                left = left[(sizeof(int) + n)..];
            }
            ask.Named!(all);
            return 0;
        }
        catch (Exception e)
        {
            ask.Thrown = ExceptionDispatchInfo.Capture(e);
            return 1;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int MdlHintThunk(nint ctx, byte* name, nuint len, int* hint)
    {
        var ask = (MdlAsk)GCHandle.FromIntPtr(ctx).Target!;
        try
        {
            *hint = ask.Hint!(Encoding.Latin1.GetString(new ReadOnlySpan<byte>(name, checked((int)len))));
            return 0;
        }
        catch (Exception e)
        {
            ask.Thrown = ExceptionDispatchInfo.Capture(e);
            return 1;
        }
    }
}
