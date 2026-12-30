namespace CX.Alloy;

/// <summary>The rects queued for their bake, counted once per change: which page comes next, which rects sit on a page
/// the pool has no room for yet, and how much of the area's baseline is in.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>The last count of the queued rects, and what it was counted under.</summary>
    private sealed class QueueView
    {
        /// <summary>Moved by a rect that queues or dies; every other change of a rect moves the enrol epoch.</summary>
        public int Gen;
        public int SeenGen = -1, SeenEpoch, SeenLayers;
        /// <summary>The lowest page that holds a queued rect (<see cref="int.MaxValue"/> for none), and the queued rects
        /// past the resident pages.</summary>
        public int Lowest = int.MaxValue, Past;
        /// <summary>The baseline rects that are in, and those still on their way. One off the area's plan that no surface
        /// has claimed yet is neither.</summary>
        public int BaseIn, BaseComing;
        /// <summary>The scans of the whole table so far.</summary>
        public int Scans;
    }
    private static readonly QueueView _queue = new();

    /// <summary>Rect <paramref name="ri"/> waits for its page's bake from this frame on.</summary>
    private static void Queue(int ri)
    {
        _rects[ri].State = RState.Queued;
        _queuedAt = _frame;
        _queue.Gen++;
    }

    /// <summary>The queued rects as they stand. An area has 20-30k rects: they are scanned again only after a change.</summary>
    private static QueueView Queued()
    {
        QueueView q = _queue;
        if (q.SeenGen == q.Gen && q.SeenEpoch == _enrolEpoch.Gen && q.SeenLayers == Layers) return q;
        (q.SeenGen, q.SeenEpoch, q.SeenLayers) = (q.Gen, _enrolEpoch.Gen, Layers);
        (q.Lowest, q.Past, q.BaseIn, q.BaseComing) = (int.MaxValue, 0, 0, 0);
        q.Scans++;
        for (int ri = 0; ri < _rectN; ri++)
        {
            ref Rect r = ref _rects[ri];
            if (r.Tier >= Baseline && r.State != RState.PastCap && (!r.Adopted || r.Claimed))
            {
                if (r.State == RState.Landed) q.BaseIn++; else q.BaseComing++;
            }
            if (r.State != RState.Queued) continue;
            if (r.Page < q.Lowest) q.Lowest = r.Page;
            if (r.Page >= Layers) q.Past++;
        }
        return q;
    }

    /// <summary>The rects queued on pages a waiting pool has no room for: no work of the bake's own is left on them, and
    /// their surfaces keep the real-time loop until the pool grows.</summary>
    private static int WaitingRects => _vkb.PoolWaits ? Queued().Past : 0;

    /// <summary>Every rect that has room is packed and baked; one that waits for a page (<see cref="WaitingRects"/>) holds
    /// nothing up.</summary>
    private static bool AllBaked => _toPack.Count == 0 && _bakePage < 0 && _pending == WaitingRects;
}
