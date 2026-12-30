using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>An area's change between real-time and baked light. The two do not look alike and an area's rects land over
/// seconds, so rects shown as they land are bright and dark squares. The change is therefore made by the whole area at
/// once: until it is in, <see cref="VkLivePages"/> is 0 and every surface is lit in real time. The rule is
/// <c>cx_core</c>'s <c>lm_show_step</c>.</summary>
internal static unsafe partial class LightmapBake
{
    private sealed class ShowState
    {
        public RustLmShow Step;
        /// <summary>The loading hold has offered the bake every surface there is, and seen the baseline in: there is no sweep to
        /// wait for.</summary>
        public bool Swept;
        /// <summary>The pool turned away light the player stands close to (<see cref="LampsOut"/>).</summary>
        public bool Tight;
    }
    private static ShowState _show = new();

    /// <summary>The area draws with its baked light.</summary>
    internal static bool Shown => _show.Step.Open != 0;

    /// <summary>The baked light goes: what replaces it is shown once it is in as a whole.</summary>
    private static void ShowOver() => _show = new ShowState { Step = { BusyMs = Environment.TickCount64, BusyFrame = _frame } };

    /// <summary>The frames in which <see cref="Sweep"/> has offered the bake every slot once.</summary>
    private const int SweepRoundFrames = AlloyRenderer.MaxOwned / SweepPerFrame + 1;

    /// <summary>Ahead of the frame's bake work, which a set without its lamps starts over (<see cref="LampsToGo"/>). The loading
    /// hold bakes on with what it has: starting over ends it.</summary>
    private static void LampStep()
    {
        if (!Hold && LampsToGo) LampsOut();
    }

    /// <summary>One frame of the change, after the bake's own work. Under a loading picture too: when it goes, the area is in
    /// its baked light if that is in by then.</summary>
    private static void ShowStep()
    {
        if (Shown) return;
        if (Hold) _show.Swept = BakeIn;
        QueueView q = Queued();
        // the rects of a set that is not closed yet, of the one before it, or of one that is to lose its lamps, are not the area's
        int coming = !_closed || _edgePending || _rekeyPending || LampsToGo ? int.MaxValue : MeshChart.InFlight + q.BaseComing;
        _show.Step = RustHost.P18PassLightLmShowStep(_show.Step, q.BaseIn, coming, Few(coming, q.BaseIn) && DetailIn, _frame, Environment.TickCount64, _show.Swept ? 0 : SweepRoundFrames);
        if (Shown) _log?.Info($"LightmapBake: the area changes to its baked light{(Hold ? " under the loading hold" : "")} -- {q.BaseIn} baseline rects in, {coming} on their way, {_landed} landed in all");
    }

    /// <summary>The detailed light round the player is in, but for a few surfaces, or as far as the pool takes it. Not before
    /// the player is in the area.</summary>
    private static bool DetailIn
    {
        get
        {
            if (Baseline == 0) return true;
            if (Hold && !_hold.Placed) return false;
            if (_frame < _refineAt) return true;
            Vector3 p = AlloyRenderer.PlayerPos;
            int near = 0, lack = 0;
            for (int ri = 0; ri < _rectN; ri++)
            {
                if (_owners[ri] is not { Count: > 0 }) continue;
                ref Rect r = ref _rects[ri];
                int want = DesiredTier((r.C - p).Length());
                if (want >= Baseline) continue;
                near++;
                if (r.Tier > want || r.State != RState.Landed) lack++;
            }
            return Few(lack, near);
        }
    }

    /// <summary>Few enough of the surfaces to change on their own without a patchwork (<c>cx_core</c>'s <c>lm_few</c>).</summary>
    private static bool Few(int some, int all) => RustHost.P18PassLightLmFew(some, all);

    /// <summary>Stands <paramref name="r"/> where the player gets the full density?</summary>
    private static bool Close(in Rect r) => DesiredTier((r.C - AlloyRenderer.PlayerPos).Length()) == 0;

    /// <summary>The device has no memory for a page that holds the light of something close, or a part of the baseline.</summary>
    private static bool WaitsClose
    {
        get
        {
            if (!_vkb.PoolWaits || WaitingRects == 0) return false;
            for (int ri = 0; ri < _rectN; ri++)
            {
                ref Rect r = ref _rects[ri];
                if (r.State == RState.Queued && r.Page >= Layers && (r.Tier >= Baseline || Close(r))) return true;
            }
            return false;
        }
    }

    /// <summary>The pool has turned away light the player stands close to, and the set has lamps to give up for it.</summary>
    private static bool LampsToGo
    {
        get
        {
            if (!_show.Tight && !WaitsClose) return false;
            for (int i = 0; i < _stN; i++) if (Db.DbInputs.StandingLamp(Row(_drift.Whose[i]))) return true;
            return false;
        }
    }

    /// <summary>The pool is too small for the detail round the player, and on the baseline a lamp's light is a blur a metre
    /// wide. The area's lamps (<see cref="Db.DbInputs.StandingLamp"/>) are lit in real time from here on, until the area
    /// is entered again, and what is left of the set is baked as far as it fits.</summary>
    private static void LampsOut()
    {
        HashSet<ulong> lamps = _drift.LampsOut;
        int had = lamps.Count;
        for (int i = 0; i < _stN; i++)
            if (Db.DbInputs.StandingLamp(Row(_drift.Whose[i]))) lamps.Add(Place(new Vector3(_stPosR[i].X, _stPosR[i].Y, _stPosR[i].Z)));
        if (lamps.Count == had) return;
        _log?.Info($"LightmapBake: a pool of {Layers} pages (at most {PoolLimit}) has no room for the detailed light round the player -- the area's {lamps.Count} lamps are lit in real time from here on");
        Revoke();
    }
}
