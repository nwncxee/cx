using System;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Values nobody here may write, in memory that does not move: a part of a <see cref="KeptBlock"/> that Rust made, or
/// a copy of what C# made. Unlike a <see cref="Lent{T}"/>, whoever holds one keeps its memory. It is three words that lie in the
/// object that has them, so a reader is one jump away from the values: for what a frame reads all over the memory.
/// <para><b>Lifetime:</b> a span or a pointer does not keep the memory, the <see cref="KeptIn{T}"/> or <see cref="Kept{T}"/> it came
/// from does. What nobody holds any more goes on the game thread's word alone, between two frames
/// (<see cref="KeptBlock.FrameEdge"/>), so a span is good for as long as the game thread, or a thread it waits for, runs on. A thread
/// that runs beside the game says <see cref="GC.KeepAlive"/> of what it reads, behind its last read.</para>
/// <para><b>Replacing:</b> three words are not written at once, so a field of this type is set as its object is made and never
/// again. What is replaced while somebody may read it is a <see cref="Kept{T}"/>.</para></summary>
[CollectionBuilder(typeof(Kept), nameof(Kept.In))]
public readonly unsafe struct KeptIn<T> where T : unmanaged
{
    private readonly T* _at;
    private readonly int _n;
    /// <summary>What the memory belongs to.</summary>
    private readonly object? _keep;

    internal KeptIn(T* at, int n, object? keep) { _at = at; _n = n; _keep = keep; }

    internal T* At => _at;
    internal object? Holder => _keep;

    public int Length => _n;

    /// <summary>Element <paramref name="i"/>, checked as an array's is.</summary>
    public ref readonly T this[int i]
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get
        {
            if ((uint)i >= (uint)_n) Kept.Outside(i, _n);
            ref readonly T one = ref _at[i];
            GC.KeepAlive(_keep);
            return ref one;
        }
    }

    /// <summary>The values. A span or a reference into an array of C#'s holds the array, as one made from the array would: the
    /// collector knows it by its address, and <see cref="_keep"/> holds it until that is taken.</summary>
    public ReadOnlySpan<T> Span
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get
        {
            var all = new ReadOnlySpan<T>(_at, _n);
            GC.KeepAlive(_keep);
            return all;
        }
    }

    /// <summary>The same values for the code that is still making them.</summary>
    internal Span<T> Own => _n == 0 ? default : _keep is T[] own ? own : throw new InvalidOperationException("these values are Rust's");

    public static implicit operator ReadOnlySpan<T>(KeptIn<T> v) => v.Span;

    /// <summary>A copy of <paramref name="v"/>: what is written to the array after does not show.</summary>
    public static implicit operator KeptIn<T>(T[] v) => Kept.In<T>(v);

    public ReadOnlySpan<T>.Enumerator GetEnumerator() => Span.GetEnumerator();

    public ref readonly T GetPinnableReference() => ref Span.GetPinnableReference();

    public T[] ToArray() => Span.ToArray();
}

/// <summary>Two <see cref="KeptIn{T}"/>s that are read together, with one word for what both belong to: as a rule one block, else
/// a pair of holders. Set once, as they are.</summary>
public readonly unsafe struct KeptTwo<T> where T : unmanaged
{
    private readonly T* _first, _second;
    private readonly int _firstN, _secondN;
    private readonly object? _keep;

    internal KeptTwo(KeptIn<T> first, KeptIn<T> second)
    {
        (_firstN, _secondN) = (first.Length, second.Length);
        _first = first.At;
        _second = second.At;
        (object? a, object? b) = (first.Holder, second.Holder);
        _keep = b == null || ReferenceEquals(a, b) ? a : a == null ? b : new[] { a, b };
    }

    public KeptIn<T> First => new(_first, _firstN, _keep);
    public KeptIn<T> Second => new(_second, _secondN, _keep);
}

/// <summary>A <see cref="KeptIn{T}"/> in an object of its own: one word to hold, which another thread sees whole while it is
/// replaced, and one list where two hold the same.</summary>
[CollectionBuilder(typeof(Kept), nameof(Kept.Of))]
public sealed class Kept<T> where T : unmanaged
{
    public static readonly Kept<T> Empty = new(default);

    private readonly KeptIn<T> _in;

    internal Kept(KeptIn<T> values) => _in = values;

    public int Length => _in.Length;

    /// <inheritdoc cref="KeptIn{T}.this"/>
    public ref readonly T this[int i]
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get => ref _in[i];
    }

    /// <inheritdoc cref="KeptIn{T}.Span"/>
    public ReadOnlySpan<T> Span
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get => _in.Span;
    }

    /// <summary>The same values for the code that is still making them: a mesh put together here is filled before anyone else sees
    /// it. Nobody writes to Rust's memory.</summary>
    internal Span<T> Own => _in.Own;

    public ReadOnlySpan<T> AsSpan(int first, int count) => Span.Slice(first, count);

    public static implicit operator ReadOnlySpan<T>(Kept<T>? v) => v == null ? default : v.Span;

    /// <inheritdoc cref="KeptIn{T}.op_Implicit(T[])"/>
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

    public static KeptIn<T> In<T>(ReadOnlySpan<T> v) where T : unmanaged
    {
        if (v.IsEmpty) return default;
        T[] own = GC.AllocateArray<T>(v.Length, pinned: true);
        v.CopyTo(own);
        return Whole(own);
    }

    public static Kept<T> Of<T>(ReadOnlySpan<T> v) where T : unmanaged => v.IsEmpty ? Kept<T>.Empty : new Kept<T>(In(v));

    /// <summary>Room for <paramref name="n"/> values, zero until the caller fills it, before anyone else sees them.</summary>
    public static Kept<T> New<T>(int n, out Span<T> room) where T : unmanaged
    {
        room = default;
        if (n == 0) return Kept<T>.Empty;
        T[] own = GC.AllocateArray<T>(n, pinned: true);
        room = own;
        return new Kept<T>(Whole(own));
    }

    private static KeptIn<T> Whole<T>(T[] pinned) where T : unmanaged
        => new((T*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(pinned)), pinned.Length, pinned);
}
