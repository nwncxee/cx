using System;
using System.Buffers;
using System.Collections.Generic;
using System.Numerics;
using System.Threading;
using CX.Framework;
using CX.Graphics.Rhi;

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
        /// <summary>The pool cannot hold the detail where the player stands (<see cref="PoolFull"/>, <see cref="ShortForLong"/>), or
        /// as they walk (<see cref="RoomToWalk"/>).</summary>
        public bool NoRoom;
        /// <summary>The frames in which the pool was full and more than a few surfaces close to the player lacked their detail,
        /// since that was last not so.</summary>
        public int Short;
        /// <summary>The surfaces that had baked light when the pool was last asked for that.</summary>
        public int Asked;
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
        if (Shown && ShortForLong()) _show.NoRoom = true;
        if (!Hold && !LoadProgress.WaitOwed && LampsToGo) LampsOut();
    }

    /// <summary>One frame of the change, after the bake's own work. Under a loading picture too: when it goes, the area is in
    /// its baked light if that is in by then.</summary>
    private static void ShowStep()
    {
        if (Shown) return;
        if (PoolFull) _show.NoRoom = true;   // found by this frame's packing: the light that goes for it is not shown first
        if (Hold) _show.Swept = BakeIn;
        QueueView q = Queued();
        // the rects of a set that is not closed yet, of the one before it, or of one that is to lose its lamps, are not the area's
        int coming = !_closed || _edgePending || _rekeyPending || LampsToGo ? int.MaxValue : MeshChart.InFlight + q.Coming;
        bool few = Few(coming, q.In);
        RustLmShow step = RustHost.P18PassLightLmShowStep(_show.Step, q.In, coming, few && DetailIn, _frame, Environment.TickCount64, _show.Swept ? 0 : SweepRoundFrames);
        // the light of a set that the pool cannot hold as the player walks is not shown. More surfaces never ask for less, so
        // that can be known long before the change: asked each time half as many more have theirs, no detail is baked for nothing
        if (step.Open != 0 || few && q.In > _show.Asked + _show.Asked / 2)
        {
            _show.Asked = q.In;
            if (LampsIn && !RoomToWalk()) { _show.NoRoom = true; return; }
        }
        _show.Step = step;
        if (!Shown) return;
        _log?.Info($"LightmapBake: the area changes to its baked light{(Hold ? " under the loading hold" : "")} -- {q.In} surfaces have theirs, {coming} on their way, {_landed} rects landed in all");
    }

    /// <summary>The detailed light round the player is in, but for a few surfaces, or as far as the pool takes it. Not before
    /// the player is in the area.</summary>
    private static bool DetailIn
    {
        get
        {
            if (Baseline == 0) return true;
            if (Hold && !_hold.Placed) return false;
            QueueView q = Queued();
            return Few(q.NearLack, q.Near) || AllBaked && (PoolFull || _turn.FarFull == _turn.N && Few(q.CloseLack, q.Close));
        }
    }

    /// <summary>Few enough of the surfaces to change on their own without a patchwork (<c>cx_core</c>'s <c>lm_few</c>).</summary>
    private static bool Few(int some, int all) => RustHost.P18PassLightLmFew(some, all);

    /// <summary>The frames of a full pool in which what the player stands close to is asked for three times in vain.</summary>
    private const int ShortFrames = 3 * TurnFrames;

    /// <summary>The pool has long had no room for the detail of what the player stands close to, at half its density either. The light
    /// of an area that is shown is not taken back for what a few steps mend, when what they leave behind makes room: more than a
    /// few surfaces must have lacked their detail for <see cref="ShortFrames"/>.</summary>
    private static bool ShortForLong()
    {
        if (!PoolFull && _show.Short == 0) return false;
        if (Few(Queued().CloseLack, Queued().Close)) _show.Short = 0; else if (PoolFull) _show.Short++;
        return _show.Short >= ShortFrames;
    }

    /// <summary>The pool has no room for the light the area's lamps are to be seen in, and the set has lamps to give up for it.</summary>
    private static bool LampsToGo => _show.NoRoom && LampsIn;

    /// <summary>The set has lamps of the area's own (<see cref="Db.DbInputs.StandingLamp"/>).</summary>
    private static bool LampsIn
    {
        get
        {
            for (int i = 0; i < _stN; i++) if (Db.DbInputs.StandingLamp(Row(_drift.Whose[i]))) return true;
            return false;
        }
    }

    /// <summary>Has the pool room for the detail wherever in the area the player walks (<c>cx_core</c>'s <c>walk_texels</c>)? One
    /// that has it for this place alone runs out of it a few streets on, so every surface there is counts, outside the window
    /// too. An area baked at less than the knob's density (<see cref="_areaHalve"/>) asks for the whole of it, and has no room.</summary>
    private static bool RoomToWalk()
    {
        _lampless.Asks = 0;
        if (Baseline == 0) return true;
        LitSurface[] all = ArrayPool<LitSurface>.Shared.Rent(_slotRect.Length);
        int n = 0;
        for (int i = 0; i < _slotRect.Length; i++)
        {
            if (!AlloyRenderer.SlotPlacement(i, out int vao, out int item, out Matrix4x4 m) || m.M44 == 0f || !Surface.Of(i, vao, item, out Surface at)) continue;
            (int w, int h, _) = at.Size(Baseline);
            if (w > 0 && h > 0) all[n++] = new LitSurface { X = at.C.X, Y = at.C.Y, W = w, H = h, Tier = Baseline };
        }
        fixed (LitSurface* s = all) _lampless.Asks = cxrs_lm_walk_texels(s, (nuint)n, Lightmap.Near.V, Baseline);
        ArrayPool<LitSurface>.Shared.Return(all);
        return _lampless.Asks <= PoolTexels;
    }

    /// <summary>The areas whose lamps the pool had no room for, and the texels it lacked room for: this session's, and those whose
    /// plan says so (<see cref="LightmapAreaPlan.Asks"/>). It spares the next
    /// visit to one the light that would not be shown, and a pool that has grown since takes them again.</summary>
    private sealed class LamplessState
    {
        public readonly Dictionary<ulong, long> Areas = new();
        /// <summary>What the area asked for when its light was to be shown.</summary>
        public long Asks;
    }
    private static readonly LamplessState _lampless = new();

    /// <summary>The area that begins had no room for its lamps when the player was last in it, nor has it now.</summary>
    private static bool Lampless
    {
        get
        {
            TakeAnswers();
            return _lampless.Areas.TryGetValue((ulong)Interlocked.Read(ref _areaKeyPending), out long asks) && PoolTexels < asks;
        }
    }

    /// <summary>The pool is too small for the detail round the player, and on the baseline a lamp's light is a blur a metre
    /// wide. The area's lamps (<see cref="Db.DbInputs.StandingLamp"/>) are lit in real time from here on, until the area
    /// is left, and what is left of the set is baked as far as it fits.</summary>
    private static void LampsOut()
    {
        RoomToWalk();   // what this area asks for, for the next visit to it
        _log?.Info($"LightmapBake: a pool of {Layers} pages (at most {PoolLimit}) has no room for the detailed light of the area's lamps ({_lampless.Asks / 1e6:F0} Mtexels asked of {PoolTexels / 1e6:F0}) -- they are lit in real time from here on");
        ulong area = _areaKey;
        if (area != 0) _lampless.Areas[area] = Math.Max(_lampless.Asks, PoolTexels + 1);
        _drift.LampsOut = true;
        (_areaKey, _areaPlanOut) = (0, null);   // no plan of a light that is not to be seen again
        Revoke(keepPages: true);
        _areaKey = area;   // and no world edge: it is the same area, and the same load of it
    }
}
