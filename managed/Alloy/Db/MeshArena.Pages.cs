using System;
using System.Runtime.CompilerServices;

namespace CX.Alloy.Db;

public static unsafe partial class MeshArena
{
    /// <summary>CPU copy of a linear vertex or index buffer. A page boundary always falls between
    /// records. The GPU still sees one buffer, with exactly the original offsets and capacity.</summary>
    internal sealed class MirrorPages<T>(int stride, int shift) where T : unmanaged
    {
        private readonly int _pageSize = 1 << shift;
        private T[][] _pages = [];
        internal int Length { get; private set; }

        /// <summary>Device buffers grow in larger steps to avoid copying live geometry. Only the pages
        /// through the highest placed record need a host copy. Both lengths count elements of <typeparamref name="T"/>.</summary>
        internal int Reserved { get; private set; }

        /// <summary>Grow host backing through <paramref name="needed"/> records while tracking the
        /// <paramref name="reserved"/> device reservation. Only a short last page can need copying.</summary>
        internal void Ensure(int needed, int reserved)
        {
            if (needed > reserved || needed <= 0) throw new ArgumentOutOfRangeException(nameof(needed));
            int records = (int)Math.Min(reserved, ((((long)needed - 1) >> shift) + 1L) << shift);
            int length = checked(records * stride);
            Reserved = checked(reserved * stride);
            if (length <= Length) return;
            int last = (records - 1) >> shift;
            if (last >= _pages.Length) Array.Resize(ref _pages, Math.Max(last + 1, _pages.Length * 2));
            for (int p = (Length / stride) >> shift; p <= last; p++)
            {
                int count = Math.Min(records - (p << shift), _pageSize);
                Array.Resize(ref _pages[p], count * stride);
            }
            Length = length;
        }

        /// <summary>At a drained area edge, return complete unused host pages. Keep one spare page
        /// for the next arrival. Device reservation and all existing record offsets stay unchanged.</summary>
        internal int TrimTail(int records)
        {
            if (records < 0 || records > Length / stride) return 0;
            int first = records == 0 ? 0 : ((records - 1) >> shift) + 1;
            int end = Length == 0 ? 0 : (((Length / stride) - 1) >> shift) + 1;
            if (end - first < 2) return 0;
            if (records != 0) first++;
            int before = Length;
            Array.Clear(_pages, first, end - first);
            Length = checked(first * _pageSize * stride);
            return before - Length;
        }

        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        internal T[] At(int record, out int offset)
        {
            offset = (record & (_pageSize - 1)) * stride;
            return _pages[record >> shift];
        }

        /// <summary>First contiguous part of a range, in elements of <typeparamref name="T"/>.</summary>
        internal Span<T> Segment(int record, int elements)
        {
            T[] page = At(record, out int offset);
            if ((uint)offset >= (uint)page.Length) throw new ArgumentOutOfRangeException(nameof(record));
            return page.AsSpan(offset, Math.Min(page.Length - offset, elements));
        }

        internal void Write(int record, ReadOnlySpan<T> src)
        {
            while (!src.IsEmpty)
            {
                Span<T> dest = Segment(record, src.Length);
                src[..dest.Length].CopyTo(dest);
                record += dest.Length / stride;
                src = src[dest.Length..];
            }
        }

        internal void Read(int record, Span<T> dest)
        {
            while (!dest.IsEmpty)
            {
                ReadOnlySpan<T> src = Segment(record, dest.Length);
                src.CopyTo(dest);
                record += src.Length / stride;
                dest = dest[src.Length..];
            }
        }
    }
}
