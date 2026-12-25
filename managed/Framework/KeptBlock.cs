using System;
using System.Collections.Concurrent;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Memory of Rust's that <see cref="Kept{T}"/>s read. When nobody holds one of them any more it waits for the game
/// thread, which frees it between two frames.</summary>
public sealed unsafe class KeptBlock
{
    private readonly record struct Dead(nint At, nuint Bytes, nint Free);

    /// <summary>What nobody holds any more, for <see cref="FreeDead"/>.</summary>
    private sealed class DeadState { public readonly ConcurrentQueue<Dead> Queue = new(); }
    private static readonly DeadState _dead = new();

    private readonly byte* _at;
    private readonly nuint _bytes;
    private readonly delegate*<byte*, nuint, void> _free;

    internal KeptBlock(byte* at, nuint bytes, delegate*<byte*, nuint, void> free)
    {
        _at = at;
        _bytes = bytes;
        _free = free;
        if (bytes > 0) GC.AddMemoryPressure((long)bytes);
    }

    /// <summary>Somebody was given a part of it.</summary>
    internal bool Lent { get; private set; }

    ~KeptBlock() => _dead.Queue.Enqueue(new Dead((nint)_at, _bytes, (nint)_free));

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
        Free(new Dead((nint)_at, _bytes, (nint)_free));
    }

    private static void Free(Dead b)
    {
        ((delegate*<byte*, nuint, void>)b.Free)((byte*)b.At, b.Bytes);
        if (b.Bytes > 0) GC.RemoveMemoryPressure((long)b.Bytes);
    }

    /// <summary>GAME THREAD, between two frames and with no thread it waits for at work: frees what nobody holds any more. How
    /// many blocks that were.</summary>
    internal static int FreeDead()
    {
        int n = 0;
        for (; _dead.Queue.TryDequeue(out Dead b); n++) Free(b);
        return n;
    }
}
