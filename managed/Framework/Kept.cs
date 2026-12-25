using System;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Values nobody here may write, in memory that does not move: a part of a <see cref="KeptBlock"/> that Rust made, or
/// a copy of what C# made. Unlike a <see cref="Lent{T}"/>, whoever holds one keeps its memory.
/// <para><b>Lifetime:</b> a span or a pointer does not keep the memory, the <see cref="Kept{T}"/> it came from does. What nobody
/// holds any more goes on the game thread's word alone, between two frames (<see cref="KeptBlock.FrameEdge"/>), so a span is good for as
/// long as the game thread, or a thread it waits for, runs on. A thread that runs beside the game says
/// <see cref="GC.KeepAlive"/> of what it reads, behind its last read.</para></summary>
[CollectionBuilder(typeof(Kept), nameof(Kept.Of))]
public sealed unsafe class Kept<T> where T : unmanaged
{
    public static readonly Kept<T> Empty = new(null, 0, null);

    private readonly T* _at;
    private readonly int _n;
    /// <summary>What the memory belongs to.</summary>
    private readonly object? _keep;

    internal Kept(T* at, int n, object? keep) { _at = at; _n = n; _keep = keep; }

    public int Length => _n;

    /// <summary>Element <paramref name="i"/>, checked as an array's is.</summary>
    public ref readonly T this[int i]
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get
        {
            if ((uint)i >= (uint)_n) Kept.Outside(i, _n);
            ref readonly T one = ref _at[i];
            GC.KeepAlive(this);
            return ref one;
        }
    }

    /// <summary>The values. A span or a reference into an array of C#'s holds the array, as one made from the array would: the
    /// collector knows it by its address, and this object holds it until that is taken.</summary>
    public ReadOnlySpan<T> Span
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get
        {
            var all = new ReadOnlySpan<T>(_at, _n);
            GC.KeepAlive(this);
            return all;
        }
    }

    /// <summary>The same values for the code that is still making them: a mesh put together here is filled before anyone else sees
    /// it. Nobody writes to Rust's memory.</summary>
    internal Span<T> Own => _n == 0 ? default : _keep is T[] own ? own : throw new InvalidOperationException("these values are Rust's");

    public ReadOnlySpan<T> AsSpan(int first, int count) => Span.Slice(first, count);

    public static implicit operator ReadOnlySpan<T>(Kept<T>? v) => v == null ? default : v.Span;

    /// <summary>A copy of <paramref name="v"/>: what is written to the array after does not show.</summary>
    public static implicit operator Kept<T>(T[] v) => Kept.Of<T>(v);

    public ReadOnlySpan<T>.Enumerator GetEnumerator() => Span.GetEnumerator();

    public ref readonly T GetPinnableReference() => ref Span.GetPinnableReference();

    public T[] ToArray() => Span.ToArray();
}

public static unsafe class Kept
{
    /// <summary>Not marked NoInlining, as <see cref="LentColumn.Outside"/> is not.</summary>
    [DoesNotReturn]
    internal static void Outside(int i, int n) => throw new IndexOutOfRangeException($"element {i} of {n}");

    public static Kept<T> Of<T>(ReadOnlySpan<T> v) where T : unmanaged
    {
        Kept<T> made = New(v.Length, out Span<T> room);
        v.CopyTo(room);
        return made;
    }

    /// <summary>Room for <paramref name="n"/> values, zero until the caller fills it, before anyone else sees them.</summary>
    public static Kept<T> New<T>(int n, out Span<T> room) where T : unmanaged
    {
        room = default;
        if (n == 0) return Kept<T>.Empty;
        T[] own = GC.AllocateArray<T>(n, pinned: true);
        room = own;
        return new Kept<T>((T*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(own)), n, own);
    }
}
