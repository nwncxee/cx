using System;
using System.Runtime.CompilerServices;

namespace CX.Framework;

/// <summary>One plain column of the scene database, held as where Rust keeps it and how many elements it has. The memory
/// is made once at full size and neither moves nor goes away, so a copy of this is as good as the field it came from.
/// <para>The game thread writes; a route or stage worker reads while that thread waits for it, and writes only the rows
/// its walk gave it. Rust touches a column only inside a call, and holds no reference over it between calls.</para>
/// <para>A column that was never bound has no elements, so the first read through it throws.</para></summary>
public readonly unsafe struct Col<T> : ILentColumn where T : unmanaged
{
    private readonly T* _at;
    private readonly int _n;

    internal Col(void* at, int n) { _at = (T*)at; _n = n; }

    /// <summary>Elements the column holds, 0 for one that was never bound.</summary>
    public int Length => _n;

    /// <summary>Element <paramref name="i"/>, checked as an array's is.</summary>
    public ref T this[int i]
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get
        {
            if ((uint)i >= (uint)_n) LentColumn.Outside(i, _n);
            return ref _at[i];
        }
    }

    /// <summary><paramref name="count"/> elements from <paramref name="first"/>, checked as an array's span is.</summary>
    public Span<T> AsSpan(int first, int count) => new Span<T>(_at, _n).Slice(first, count);

    /// <summary>The whole column.</summary>
    public Span<T> AsSpan() => new(_at, _n);

    Type ILentColumn.Element => typeof(T);
    Span<byte> ILentColumn.Bytes => System.Runtime.InteropServices.MemoryMarshal.AsBytes(AsSpan());
}

/// <summary>An array Rust keeps and C# only reads: a <see cref="Col{T}"/> with no way to write through it.</summary>
public readonly unsafe struct Lent<T> where T : unmanaged
{
    private readonly T* _at;
    private readonly int _n;

    internal Lent(T* at, int n) { _at = at; _n = at == null ? 0 : n; }

    public int Length => _n;

    /// <summary>Element <paramref name="i"/>, checked as an array's is.</summary>
    public ref readonly T this[int i]
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get
        {
            if ((uint)i >= (uint)_n) LentColumn.Outside(i, _n);
            return ref _at[i];
        }
    }

    /// <summary>Element <paramref name="i"/>, or a zero one outside.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public T Or0(int i) => (uint)i < (uint)_n ? _at[i] : default;

    /// <summary>All of it.</summary>
    public ReadOnlySpan<T> AsSpan() => new(_at, _n);

    /// <summary>The <paramref name="count"/> elements from <paramref name="first"/> on, checked as a span's are.</summary>
    public ReadOnlySpan<T> Slice(int first, int count) => new ReadOnlySpan<T>(_at, _n).Slice(first, count);
}

/// <summary>A column by what it is made of, for the checks that walk every column there is.</summary>
internal interface ILentColumn
{
    /// <summary>The element type.</summary>
    Type Element { get; }

    /// <summary>Elements the column holds.</summary>
    int Length { get; }

    /// <summary>The column's memory.</summary>
    Span<byte> Bytes { get; }
}

internal static class LentColumn
{
    /// <summary>Not marked NoInlining: the compiler looks into a call it might inline, sees that this one never returns
    /// and moves it out of the loop. Marked, it is a call like any other, and every indexer spills around it.</summary>
    [System.Diagnostics.CodeAnalysis.DoesNotReturn]
    internal static void Outside(int i, int n)
        => throw new IndexOutOfRangeException(n == 0 ? "a scene column was read before it was bound"
                                                     : $"element {i} of a scene column of {n}");
}
