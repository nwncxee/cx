using System;
using System.Runtime.InteropServices;
using System.Threading;

namespace CX.Framework;

/// <summary>A block of the model parser's that <see cref="Kept{T}"/>s read. When nobody holds one of them any more it waits for
/// the game thread, which lets go of it between two frames; the model workers then give its memory back.</summary>
public sealed unsafe partial class KeptBlock
{
    /// <summary>The bytes of blocks the collector was told of.</summary>
    private sealed class ToldState { public long Bytes; }
    private static readonly ToldState _told = new();

    private readonly byte* _at;
    private readonly nuint _bytes;

    internal KeptBlock(byte* at, nuint bytes)
    {
        _at = at;
        _bytes = bytes;
        Tell((long)bytes);
    }

    /// <summary>Somebody was given a part of it.</summary>
    internal bool Lent { get; private set; }

    ~KeptBlock() => RustHost.MdlBlockDead(_at, _bytes);

    /// <summary>The block, for as long as somebody holds it.</summary>
    internal ReadOnlySpan<byte> Bytes => new(_at, checked((int)_bytes));

    /// <summary><paramref name="n"/> values from byte <paramref name="at"/> on; a copy of them where they are not aligned.</summary>
    internal Kept<T> Part<T>(int at, int n) where T : unmanaged
    {
        ReadOnlySpan<byte> part = Bytes.Slice(at, checked(n * sizeof(T)));
        if (n == 0) return Kept<T>.Empty;
        if (((nint)(_at + at) & 3) == 0)
        {
            Lent = true;
            return new Kept<T>((T*)(_at + at), n, this);
        }
        Kept<T> copy = Kept.New(n, out Span<T> room);
        part.CopyTo(MemoryMarshal.AsBytes(room));
        return copy;
    }

    /// <summary>Frees it here, for the one that made it and knows that nobody else has a part of it.</summary>
    internal void FreeNow()
    {
        GC.SuppressFinalize(this);
        RustHost.MdlBlockFree(_at, _bytes);
        Tell(-(long)_bytes);
    }

    /// <summary>The collector counts <paramref name="bytes"/> more, or fewer, that a collection may bring back: without it a long
    /// session's blocks pile up behind a heap too small to be collected.</summary>
    private static void Tell(long bytes)
    {
        Interlocked.Add(ref _told.Bytes, bytes);
        if (bytes > 0) GC.AddMemoryPressure(bytes);
        else if (bytes < 0) GC.RemoveMemoryPressure(-bytes);
    }

    /// <summary>GAME THREAD, between two frames: nobody will read what nobody holds by now, where <paramref name="quiet"/> says that
    /// no thread it waits for is at work. The model workers give the memory back; the collector hears of it at the next edge.</summary>
    internal static void FrameEdge(bool quiet) => Tell(-RustHost.MdlBlocksEdge(quiet));

    /// <summary>Gives back here what the game let go of and no worker has in hand. False when one has a block still.</summary>
    internal static bool Settle()
    {
        bool all = RustHost.MdlBlocksSettle();
        FrameEdge(quiet: false);
        return all;
    }
}
