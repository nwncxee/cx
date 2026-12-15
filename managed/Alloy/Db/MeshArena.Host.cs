using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Alloy.Db;

/// <summary>The arena read back on the HOST, for consumers that want triangles rather than a draw -- today the
/// acoustic scene and the lightmap charter. It reads the arena's own mirrors, so it costs no GL call and no
/// readback, which the driver would answer by waiting out the whole queued frame.</summary>
public static unsafe partial class MeshArena
{
    /// <summary>Snapshot one fine mesh into reusable local-space buffers. The caller validates
    /// individual triangle indices, transforms the vertices and filters outside the arena lock.</summary>
    internal static bool HostTriangles(int range, List<Vector3> positions, List<ushort> indices)
    {
        lock (_gate)
        {
            if (!Alive(range)) return false;
            ref Range r = ref _ranges[range];
            if (r.Cnt0 < 3 || r.NV <= 0) return false;
            Section s = _sect[(int)r.Format];
            int stride = StrideOf[(int)r.Format];
            long at = (long)r.Off0 / 2;
            if ((long)(r.Base + r.NV) * stride > s.Mirror.Length || at + r.Cnt0 > _idx.High) return false;

            CollectionsMarshal.SetCount(positions, r.NV);
            Span<Vector3> xyz = CollectionsMarshal.AsSpan(positions);
            for (int v = 0; v < xyz.Length; v++)
            {
                int o = (r.Base + v) * stride;
                xyz[v] = new Vector3(s.Mirror[o], s.Mirror[o + 1], s.Mirror[o + 2]);
            }
            CollectionsMarshal.SetCount(indices, r.Cnt0);
            _idx.Mirror.AsSpan((int)at, r.Cnt0).CopyTo(CollectionsMarshal.AsSpan(indices));
            return true;
        }
    }

    /// <summary>The shape of <paramref name="range"/>'s finest run, for a consumer that must size its
    /// own buffers before it copies -- <see cref="CX.Alloy.MeshChart"/>'s DB offer. False = nothing to chart
    /// (gone, charted already, skinned, or under a triangle).</summary>
    internal static bool HostMeshSize(int range, out int nv, out int ni, out ulong content, out uint gen, out Fmt fmt)
    {
        nv = ni = 0; content = 0; gen = 0; fmt = Fmt.Static;
        lock (_gate)
        {
            if (!Alive(range)) return false;
            ref Range r = ref _ranges[range];
            // A charted range is the chart's OWN output: charting it again would key a chart on a chart.
            if (r.Charted || r.Offered || IsSkinned(r.Format) || r.Cnt0 < 3 || r.NV <= 0) return false;
            nv = r.NV; ni = (int)r.Cnt0; content = cxrs_arena_book_content(_book, range); gen = cxrs_arena_book_gen(_book, range); fmt = r.Format;
            return true;
        }
    }

    /// <summary>Copy that run's attributes out, densely: the arena's vertices are already range-local, so the
    /// indices come back as they are and the caller needs no remap. Spans must be at least the sizes
    /// <see cref="HostMeshSize"/> gave (<paramref name="uvSets"/> six floats a vertex, for a format that carries
    /// UV sets 1..3), nothing freed in between; a range that died between the calls answers false. Cold.</summary>
    internal static bool HostMeshCopy(int range, Span<float> pos, Span<float> nrm, Span<float> uv,
                                      Span<uint> tangent, Span<uint> paint, Span<ushort> idx, Span<float> uvSets)
    {
        lock (_gate)
        {
            if (!Alive(range)) return false;
            ref Range r = ref _ranges[range];
            if (r.Charted || IsSkinned(r.Format) || r.Cnt0 < 3 || r.NV <= 0) return false;
            Section s = _sect[(int)r.Format];
            int stride = StrideOf[(int)r.Format];
            int tanWord = TanWord(r.Format), paintWord = PaintWord(r.Format);
            int setWord = CarriesUvSets(r.Format) ? UvSetWord(r.Format) : -1;
            if (setWord >= 0 && uvSets.Length < r.NV * 6) return false;
            long at = (long)r.Off0 / 2;
            if ((long)(r.Base + r.NV) * stride > s.Mirror.Length || at + r.Cnt0 > _idx.High) return false;
            if (pos.Length < r.NV * 3 || nrm.Length < r.NV * 3 || uv.Length < r.NV * 2 || idx.Length < r.Cnt0) return false;
            if (tangent.Length < r.NV || paint.Length < r.NV) return false;
            for (int v = 0; v < r.NV; v++)
            {
                int o = (r.Base + v) * stride;
                pos[v * 3] = s.Mirror[o]; pos[v * 3 + 1] = s.Mirror[o + 1]; pos[v * 3 + 2] = s.Mirror[o + 2];
                nrm[v * 3] = s.Mirror[o + 3]; nrm[v * 3 + 1] = s.Mirror[o + 4]; nrm[v * 3 + 2] = s.Mirror[o + 5];
                uv[v * 2] = s.Mirror[o + 6]; uv[v * 2 + 1] = s.Mirror[o + 7];
                // The packed words ride through the chart untouched: a chart SPLITS vertices and adds a UV
                // set, so a charted vertex's tangent and paint are its source vertex's.
                tangent[v] = BitConverter.SingleToUInt32Bits(s.Mirror[o + tanWord]);
                paint[v] = BitConverter.SingleToUInt32Bits(s.Mirror[o + paintWord]);
                if (setWord >= 0) s.Mirror.AsSpan(o + setWord, 6).CopyTo(uvSets.Slice(v * 6, 6));
            }
            for (long k = 0; k < r.Cnt0; k++)
            {
                ushort v = _idx.Mirror[at + k];
                if (v >= r.NV) return false;
                idx[(int)k] = v;
            }
            return true;
        }
    }

    /// <summary>Live unoffered offerable range counter so <see cref="NextOfferable"/> answers -1 in O(1) without locking.</summary>
    private sealed class OfferState { public int UnofferedCount; }
    private static readonly OfferState _offer = new();

    private static bool IsOfferable(in Range r)
        => r.Bake && !r.Charted && !r.Offered && !IsSkinned(r.Format) && r.Cnt0 >= 3 && r.NV > 0;

    /// <summary>A bakeable part was seated on this range; <see cref="NextOfferable"/> hands it to the charter.</summary>
    internal static void WantBake(int range)
    {
        lock (_gate)
        {
            if (!Alive(range)) return;
            ref Range r = ref _ranges[range];
            bool was = IsOfferable(in r);
            r.Bake = true;
            if (!was && IsOfferable(in r))
                System.Threading.Volatile.Write(ref _offer.UnofferedCount, _offer.UnofferedCount + 1);
        }
    }

    /// <summary>The offer was made: this range is the charter's now, and no later frame re-offers it.
    /// <see cref="HostMeshSize"/> refuses a marked range, which is what keeps the DB offer once per mesh.</summary>
    internal static void MarkOffered(int range)
    {
        lock (_gate)
        {
            if (!Alive(range)) return;
            ref Range r = ref _ranges[range];
            bool was = IsOfferable(in r);
            r.Offered = true;
            if (was && !IsOfferable(in r))
                System.Threading.Volatile.Write(ref _offer.UnofferedCount, _offer.UnofferedCount - 1);
        }
    }

    /// <summary>Let a later light census re-offer a mesh whose chart became unnecessary.
    /// A recycled range or a chart's own output must keep its current owner's marks.</summary>
    internal static void ReturnBakeOffer(int range, ulong signature)
    {
        lock (_gate)
        {
            if (!Alive(range)) return;
            ref Range r = ref _ranges[range];
            if (r.Charted || !r.Offered
                || Sig(cxrs_arena_book_content(_book, range), cxrs_arena_book_gen(_book, range)) != signature) return;
            r.Offered = false;
            if (IsOfferable(in r))
                System.Threading.Volatile.Write(ref _offer.UnofferedCount, _offer.UnofferedCount + 1);
        }
    }

    /// <summary>Every offer mark goes back. The mark means "this range is the charter's already", which a world
    /// edge undoes: <see cref="CX.Alloy.MeshChart.Revoke"/> drops every chart entry, so a range that kept its mark
    /// would never be offered again and the next area would never chart. A CHARTED range keeps its mark -- it is
    /// the charter's own output, not an input to anything.</summary>
    internal static void ClearOfferMarks()
    {
        lock (_gate)
        {
            int high = cxrs_arena_book_high(_book);
            int count = 0;
            for (int i = 1; i < high; i++)
            {
                if (!Alive(i)) continue;
                ref Range r = ref _ranges[i];
                if (!r.Charted) r.Offered = false;
                if (IsOfferable(in r)) count++;
            }
            System.Threading.Volatile.Write(ref _offer.UnofferedCount, count);
        }
    }

    /// <summary>The next range the charter has not been offered, from <paramref name="cursor"/> onwards (the
    /// cursor advances past it and wraps to 0 when it runs out). -1 = none left this sweep. Offers run on the
    /// arena's creation edge, not the first draw: an area's geometry is in the arena while the loading screen is
    /// up, and the bake's hold is waiting for exactly those charts.</summary>
    internal static int NextOfferable(ref int cursor)
    {
        if (System.Threading.Volatile.Read(ref _offer.UnofferedCount) <= 0)
        {
            cursor = 0;
            return -1;
        }
        lock (_gate)
        {
            int n = cxrs_arena_book_high(_book);
            if (cursor >= n) cursor = 0;
            for (int k = 0; k < n; k++)
            {
                int i = cursor + k;
                if (i >= n) i -= n;
                if (!Alive(i)) continue;
                ref Range r = ref _ranges[i];
                if (IsOfferable(in r))
                { cursor = i + 1; return i; }
            }
            System.Threading.Volatile.Write(ref _offer.UnofferedCount, 0);
            cursor = 0;
            return -1;
        }
    }
}
