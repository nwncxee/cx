using System;
using System.Numerics;

namespace CX.Alloy;

/// <summary>The area's rects, counted once per change: which page comes next, which rects sit on a page the pool has no room
/// for yet, and how many of the area's surfaces have their light.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>The last count of the rects, and what it was counted under.</summary>
    private sealed class QueueView
    {
        /// <summary>Moved by a rect that queues or dies; every other change of a rect moves the enrol epoch.</summary>
        public int Gen;
        public int SeenGen = -1, SeenEpoch, SeenLayers, SeenTurn;
        public (int X, int Y) SeenAt;
        /// <summary>The lowest page that holds a queued rect (<see cref="int.MaxValue"/> for none), the queued rects past the
        /// resident pages, and those the cache has not answered for yet.</summary>
        public int Lowest = int.MaxValue, Past, Probing;
        /// <summary>The surfaces that have baked light, of whatever density, those whose first is on its way, and those the pool
        /// has no room for. A rect off the area's plan that no surface has claimed yet is none of them.</summary>
        public int In, Coming, Out;
        /// <summary>The surfaces that stand where there is detail, and those that stand close to the player, where the density is
        /// the full one; and of either those that lack it. One that has a part of it, which is all the pool has room for, does
        /// not.</summary>
        public int Near, NearLack, Close, CloseLack;
        /// <summary>The scans of the whole table so far.</summary>
        public int Scans;
    }

    /// <summary>Metres the player walks before what depends on where they stand is counted again.</summary>
    private const float CountStep = 2f;
    private static readonly QueueView _queue = new();

    /// <summary>Rect <paramref name="ri"/> waits for its page's bake from this frame on.</summary>
    private static void Queue(int ri)
    {
        _rects[ri].State = RState.Queued;
        _queuedAt = _frame;
        _queue.Gen++;
    }

    /// <summary>The rects as they stand. An area has 20-30k of them: they are scanned again only after a change, or a few steps
    /// of the player's.</summary>
    private static QueueView Queued()
    {
        QueueView q = _queue;
        Vector3 p = AlloyRenderer.PlayerPos;
        (int, int) at = ((int)(p.X / CountStep), (int)(p.Y / CountStep));
        if (q.SeenGen == q.Gen && q.SeenEpoch == _enrolEpoch.Gen && q.SeenLayers == Layers && q.SeenTurn == _turn.N && q.SeenAt == at) return q;
        (q.SeenGen, q.SeenEpoch, q.SeenLayers, q.SeenTurn, q.SeenAt) = (q.Gen, _enrolEpoch.Gen, Layers, _turn.N, at);
        (q.Lowest, q.Past, q.Probing) = (int.MaxValue, 0, 0);
        (q.In, q.Coming, q.Out, q.Near, q.NearLack, q.Close, q.CloseLack) = (0, 0, 0, 0, 0, 0, 0);
        q.Scans++;
        float detail = Baseline > 0 ? Radius(Baseline - 1) : -1f, close = Baseline > 0 ? Radius(0) : -1f;
        for (int ri = 0; ri < _rectN; ri++)
        {
            ref Rect r = ref _rects[ri];
            float d2 = (r.C - p).LengthSquared();
            if (r.Slot >= 0)
            {
                // a finer rect on its way leaves the surface the light it has
                bool landed = r.State == RState.Landed, all = landed && r.Turn == _turn.N;
                if (landed || HasRecord(r.Slot)) q.In++; else if (r.State == RState.PastCap) q.Out++; else q.Coming++;
                if (d2 <= detail * detail && detail > 0f)
                {
                    q.Near++;
                    if (!all && (!landed || r.Tier > DesiredTier(MathF.Sqrt(d2)))) q.NearLack++;
                    if (d2 <= close * close)
                    {
                        q.Close++;
                        if (!all && (!landed || r.Tier > 0)) q.CloseLack++;
                    }
                }
            }
            if (r.State == RState.Probing) q.Probing++;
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
