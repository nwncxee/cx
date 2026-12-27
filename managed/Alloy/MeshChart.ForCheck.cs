using System;
using CX.Alloy.Db;

namespace CX.Alloy;

internal static partial class MeshChart
{
    /// <summary>So many more were offered and came back with a chart.</summary>
    internal static void LandedForCheck(int by) { _offered += by; _hit += by; }

    /// <summary>What the batches were told of the arena's meshes is what the table has. Oracle: the table, entry by entry. -1, or the first
    /// seat of which they were told something else.</summary>
    internal static int MistoldForCheck()
    {
        int told = 0, known = 0;
        for (int seat = 0; seat < MeshArena.HighForCheck; seat++) if (BatchTable.Charts[seat].Known != 0) known++;
        foreach ((long key, Entry e) in _table)
        {
            if (!IsDb(key, out int seat)) continue;
            told++;
            BatchTable.Chart c = BatchTable.Charts[seat];
            bool drawn = e.Done && e.Refused == Refusal.None && e.Range > 0;
            if (c.Known == 0 || c.Sig != e.Sig || c.Range != (drawn ? e.Range : 0)) return seat;
        }
        return told == known ? -1 : MeshArena.HighForCheck;
    }

    /// <summary>Charts by hand while it is held: what is offered waits for <see cref="Land"/>, no thread takes it and no file is read. Every
    /// chart and offer of before is let go, and again at the end.</summary>
    internal sealed class ByHandForCheck : IDisposable
    {
        private readonly bool _was = _jobs.Running, _on = Lightmap.G.Master!.V;

        internal ByHandForCheck()
        {
            Revoke();
            _jobs.ByHandForCheck(true);
            Lightmap.G.Master!.SetTransient(true);
        }

        public void Dispose()
        {
            Revoke();
            _jobs.ByHandForCheck(_was);
            Lightmap.G.Master!.SetTransient(_on);
        }

        /// <summary>Answers <paramref name="most"/> of what was offered, each mesh its own atlas as it stands, or refused; the next frame's pump files it.</summary>
        internal static void Land(Refusal refused = Refusal.None, int most = int.MaxValue) => _jobs.WorkForCheck(j =>
        {
            j.Content = ContentKey(j);
            if ((j.Refused = refused) != Refusal.None) return;
            Grow(ref j.Xref, j.VertCount); Grow(ref j.ChartUv, j.VertCount * 2); Grow(ref j.Out0, j.IdxCount);
            for (int v = 0; v < j.VertCount; v++) j.Xref[v] = (ushort)v;
            for (int k = 0; k < j.VertCount * 2; k++) j.ChartUv[k] = j.Uv[k] * 0.5f;
            j.Idx.AsSpan(0, j.IdxCount).CopyTo(j.Out0);
            (j.OutVerts, j.Out0N, j.W, j.H, j.Charts) = (j.VertCount, j.IdxCount, 64, 64, 1);
            Expand(j); Simplify(j); LeafGains(j);
        }, most);

        /// <summary>The triangles that charted draws were counted with.</summary>
        internal static long Drawn => _drawn;
    }
}
