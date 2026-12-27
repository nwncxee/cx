using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Db;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The standing caster list, which is Rust's (<see cref="CasterTable"/>): one call a frame brings it up to date, by a collect out
/// of Alloy's ownership table when the world of casters changed and by a walk of those that may have moved when it did not.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary><c>/shadow flipcollect 1</c>: the A/B -- every stage cast-admission flip re-collects the caster
    /// list, as before the membership-neutral entries.</summary>
    internal static bool FlipCollect => Shadows.FlipCollect.V;

    private static Col<CasterTable.Row> _live => CasterTable.Rows;
    private static Col<CasterTable.Seat> _seat => CasterTable.Seats;
    private static ref int _liveCount => ref CasterTable.Now.Count;
    /// <summary>What the period line says of the list, and starts again.</summary>
    private static ref CasterTable.Counts _count => ref CasterTable.Now.Counts;

    /// <summary>Set by anything that makes every recorded face meaningless at once -- a tuning change, a
    /// release, a frame whose scan never reached every slot. Consumed only by a COMPLETE scan, so the
    /// evidence outlives any frame that could not carry it.</summary>
    private static ref bool _invalidate => ref CasterTable.Now.Invalidate;
    /// <summary>This frame's movers, of them the ones of the DYNAMIC set -- skinned, matrix-moved or dangly, what the dynamic pool bakes --,
    /// and its STATIC-SET EVENTS: a caster that appeared, or whose dynamic membership flipped. Vanishes are the ghosts.</summary>
    private static ref int _moverCount => ref CasterTable.Now.Movers;
    private static ref int _dMoverCount => ref CasterTable.Now.Moving;
    private static ref int _sMoverCount => ref CasterTable.Now.Events;
    private static ref int _ghostCount => ref CasterTable.Now.Ghosts;
    private static Lent<MoverSphere> _ghost => CasterTable.Ghosts;

    /// <summary>This frame's casters the static set has not taken yet; 0 = the static set is complete. Those that move time and again (e.g.
    /// under <c>DbAnim.Rate</c>) are none of them, so they do not hold <see cref="LightmapBake"/> forever.</summary>
    internal static int HeldStill => CasterTable.Now.Held;
    /// <summary>Frames a moved caster stays held before joining the static set (<c>shadow.dynhold</c>). A caster that flips between the
    /// two sets costs a static-set event, and so a re-bake of every cube it stood in; holding it costs nothing
    /// extra, because the dynamic layer re-bakes every frame anyway.</summary>
    internal static int DynHoldFrames => Shadows.DynHold.V;
    /// <summary>True when Alloy's caster generation moved since the standing list was collected, so the next
    /// shadow bracket will re-collect before baking.</summary>
    internal static bool CollectDue => CasterTable.Now.Generation != AlloyRenderer.CasterGen;
    /// <summary>Does the standing list hold this slot under its current tenant? Read by the stage (workers);
    /// every field is written only by the caster pass, which never overlaps the stage.</summary>
    internal static bool InList(int slot) => RowOf(slot) >= 0;

    /// <summary>The row of the list that slot <paramref name="slot"/> casts by under its current tenant, below 0 for none.</summary>
    private static int RowOf(int slot)
    {
        ref CasterTable.Head now = ref CasterTable.Now;
        CasterTable.Seat at = CasterTable.Seats[slot];
        return now.Collect > 0 && at.Of == now.Collect && (uint)at.Row < (uint)now.Count
               && CasterTable.Rows[at.Row].Enroll == AlloyRenderer.SlotEnrollGen(slot) ? at.Row : -1;
    }

    /// <summary>The content feature <paramref name="slot"/> was last collected under, or 0 if not in the standing list.</summary>
    internal static int SlotContent(int slot) => RowOf(slot) is >= 0 and var row ? CasterTable.Rows[row].Content : 0;

    /// <summary>Slots whose admission went off outside the stage (a freed slot, an inactive LOD): the refresh
    /// visits them so their entries turn off. Main thread only. Past the cap the next refresh re-collects.</summary>
    internal static void NoteSlotOff(int slot)
    {
        // The ROW, resolved now: a freed slot is commonly re-seated in the same pass, and by the time
        // the refresh reads the queue the slot names the new tenant's entry, not the one going off.
        ref CasterTable.Head now = ref CasterTable.Now;
        CasterTable.Seat at = CasterTable.Seats[slot];
        if (now.Collect <= 0 || at.Of != now.Collect || (uint)at.Row >= (uint)now.Count) return;
        if (now.Offs < CasterTable.Offs.Length) CasterTable.Offs[now.Offs++] = at.Row; else now.OffsMore = true;
    }

    /// <summary>Record a newly cast-admitted ownership slot (<see cref="AlloyRenderer.SetCastOk"/>, on any thread) so the next refresh can
    /// append it onto the standing list instead of collecting the world again.</summary>
    internal static void NoteSlotAdmit(int slot)
    {
        ref CasterTable.Admitted queue = ref CasterTable.Admits;
        int idx = System.Threading.Interlocked.Increment(ref queue.Count) - 1;
        if ((uint)idx < (uint)CasterTable.AdmittedSlots.Length) CasterTable.AdmittedSlots[idx] = slot;
        else queue.More = true;
    }

    /// <summary>Off-device only: the slots admitted since the last call, which then wait for nobody.</summary>
    internal static int[] TakeAdmittedForCheck()
    {
        ref CasterTable.Admitted queue = ref CasterTable.Admits;
        int[] was = CasterTable.AdmittedSlots.AsSpan(0, Math.Min(queue.Count, CasterTable.AdmittedSlots.Length)).ToArray();
        (queue.Count, queue.More) = (0, false);
        return was;
    }

    internal static int ListVerForCheck => CasterTable.Now.List;

    /// <summary>Whether something asked for every shadow to be baked again since the last call.</summary>
    internal static bool TakeInvalidateForCheck() { bool was = _invalidate; _invalidate = false; return was; }

    /// <summary><c>/shadow rebake 0</c> turns the predicate off and bakes every slot every frame. The live
    /// half of the self-check -- and the escape hatch if a shadow is ever seen to freeze.</summary>
    private static bool _rebake => Shadows.Rebake.V;
    /// <summary>Did the last frame's slot scan reach every slot? Mover evidence lives in
    /// <see cref="_cubeHadMover"/>, which only the scan writes -- so a frame that collected movers and then
    /// did not scan leaves slots holding no record that anything moved near them. Consuming the evidence
    /// anyway is a shadow frozen mid-move on a rare stall frame; a blanket re-bake costs one frame instead.</summary>
    private static bool _cubeScanned;
    /// <summary>The sun's half of the same evidence, and which of the two passes actually ran. The blanket
    /// invalidate is consumed by both and may only be CLEARED once every pass that ran completed its scan --
    /// a pass that did not run cannot veto, and a frame where neither ran clears nothing. Otherwise a sun
    /// stall is swallowed by a complete cube scan, and a torchless exterior never clears it at all.</summary>
    private static bool _sunScanned, _sunRan, _cubeRan;
    /// <summary>This frame's blanket-invalidate verdict, snapshot before either pass runs.</summary>
    private static bool _frameInvalidate;

    private static long _cubeBakedSlots, _cubeSkippedSlots, _cubeOffSlots;
    /// <summary>The A/B: 1 = the refresh walks every caster.</summary>
    private static bool _refreshAll => Shadows.RefreshAll.V;
    /// <summary>Coverage casters in the standing list, counted on the period line rather than tallied per
    /// frame: the kind the collect staged is already the flag, so no second column exists to go stale.</summary>
    private static int CoverCasters()
    {
        int n = 0;
        for (int i = 0; i < _liveCount; i++) if (_live[i].Cut == CasterCut.Coverage) n++;
        return n;
    }
    /// <summary>Live skinned casters currently in the standing list, for the period log.</summary>
    private static int CountSkinned()
    {
        int c = 0;
        for (int i = 0; i < _liveCount; i++) if (_live[i].Skinned) c++;
        return c;
    }
    /// <summary>Creature casters in the frame's staging (pre-cull; the survivors are the GPU's) -- the number
    /// that answers "why did the shadow vanish": a frame that stages zero creature casters cannot show one.</summary>
    private static int _submitCreatures;

    /// <summary>The <c>shadow.movers</c> button: dump one frame's movers on the next bake.</summary>
    internal static void DumpMoversNext() => _dumpMovers = true;

    /// <summary>A mask dial moved: the gather's staging must be rebuilt even where the list stands.</summary>
    internal static void ListChanged() => CasterTable.Now.List++;

    /// <summary>What the frame's staging came to, and where a view's static half could stand though a caster came or went.</summary>
    private sealed class ReuseState
    {
        public CasterTable.Staged Staged;
        public readonly SunMotion[] Sun = new SunMotion[MaxCascades];
        public long SunHits, SunReuse, CubeReuse;
    }
    private static readonly ReuseState _reuse = new();

    // A full collection, including recovery after a failed incremental update, stays conservative.
    private static int SplitEventCount => _gStaged ? CasterTable.Now.StillEvents : _sMoverCount;

    /// <summary>Queue streaming texture arrivals whose shadow mask routing changed for localized caster refresh
    /// without triggering a blanket <see cref="ShadowInvalidate"/> across unrelated views.</summary>
    internal static void NotifyStreamMasks(List<TexId> ids)
    {
        foreach (TexId id in ids) if (!id.IsNull) CasterTable.Arrived(id);
    }

    /// <summary>As above, for one texture.</summary>
    internal static void NotifyStreamMask(TexId id) => CasterTable.Arrived(id);

    /// <summary>Chain priority on Repack: invalidation order among observers doesn't matter.</summary>
    private const int RepackPriority = 20;
    private static VdoRepackFn* _repackSlot;

    /// <summary>Repack observer. The live list and the gather's uploaded staging are both copies of index
    /// ranges that have just moved, so both are dropped rather than submitted from -- and the drop is the
    /// re-collect edge, since the list otherwise stands across frames.</summary>
    [UnmanagedCallersOnly]
    private static void OnVdoRepack(IntPtr vdo)
    {
        VdoRepackFn next = *_repackSlot;
        if (next != null) next(vdo);
        CasterTable.Drop();
    }

    /// <summary>What the list is brought up to date and staged with, as things stand now.</summary>
    private static CasterTable.Pass Asked()
    {
        CasterTable.Pass pass = AlloyRenderer.CasterPassOf();
        (pass.Frame, pass.Hold, pass.Least) = (_frameSeq, Shadows.DynHold.V, Shadows.DynMin.V);
        (pass.Mask, pass.MaskHoles, pass.MaskGraded, pass.MaskDither) = (_maskMode, Shadows.MaskHoles.V, Shadows.MaskGraded.V, _maskDither);
        if (FlipCollect) pass.Flags |= CasterTable.Flag.FlipsCollect;
        if (_refreshAll) pass.Flags |= CasterTable.Flag.RefreshAll;
        if (_vk.Mask != null) pass.Flags |= CasterTable.Flag.Masks;
        if (Shadows.DynSrc.V) pass.Flags |= CasterTable.Flag.MovingSource;
        return pass;
    }

    /// <summary>Brings the list up to date, ahead of every view of the frame: all of it is view-independent. True when it stood, with those who
    /// came put behind the others; false when it was collected.</summary>
    private static bool RefreshList(CasterTable.Pass* pass)
    {
        CasterTable.Did did = CasterTable.Refresh(pass, AlloyRenderer.Order);
        MoverFrames += did.Movers;
        if (did.Came != 0) FrameZones.Count(FrameZones.Ev.Appeared, did.Came);
        if (did.Flips != 0) FrameZones.Count(FrameZones.Ev.DynFlip, did.Flips);
        if (did.How is CasterTable.How.Refreshed or CasterTable.How.Admitted) return true;
        FrameZones.Count(did.How switch
        {
            CasterTable.How.World => FrameZones.Ev.CollectGen,
            CasterTable.How.Epoch => FrameZones.Ev.CollectEpoch,
            CasterTable.How.Late => FrameZones.Ev.CollectSkip,
            _ => FrameZones.Ev.CollectRefresh,
        });
        FrameZones.Count(FrameZones.Ev.Collect);
        RecordProbe();
        return false;
    }

    /// <summary>One coarse world bounding sphere covering one or more moving casters of the same owner object.</summary>
    internal struct MoverSphere
    {
        public Vector3 Center;
        public float Radius;
    }

    /// <summary><c>/shadow movers</c> -- one frame's movers and static-set events grouped by diffuse
    /// texture and reason, so "200 matrix movers a frame" has names. Cold and one-shot; allocates.</summary>
    private static bool _dumpMovers;
    private static void DumpMovers(bool refreshed)
    {
        var groups = new Dictionary<string, int>();
        void Count(string k) { groups[k] = groups.TryGetValue(k, out int c) ? c + 1 : 1; }
        for (int q = 0; q < _moverCount; q++)
        {
            int m = CasterTable.Movers[q], slot = _live[m].Slot;
            string why = _live[m].Skinned ? "bones" : AlloyRenderer.SlotRecMoved(slot) ? "matrix"
                         : AlloyRenderer.SlotDangly(slot) ? "dangly" : "appeared";
            Count($"{why} {AlloyRenderer.SlotTexNameDb(slot)}");
        }
        for (int q = 0; q < _sMoverCount; q++) Count($"STATIC-EVENT {AlloyRenderer.SlotTexNameDb(_live[CasterTable.Events[q]].Slot)}");
        var top = new List<KeyValuePair<string, int>>(groups);
        top.Sort((a, b) => b.Value.CompareTo(a.Value));
        var sb = new System.Text.StringBuilder();
        sb.Append($"CasterPass: [movers] frame {_frameSeq} ({(refreshed ? "refresh" : "collect")}): {_moverCount} movers, " +
                  $"{_sMoverCount} static-set events, {_dMoverCount} dynamic, {_ghostCount} ghosts; by texture:");
        for (int i = 0; i < top.Count && i < 24; i++) sb.Append($"\n    {top[i].Value,5}  {top[i].Key}");
        _log?.Info(sb.ToString());
    }

    /// <summary>Triage, cold and one-shot: the bake's ONE placement input, checked against the engine's own
    /// answer. A shadow that flickers or does not render can only be a view that bakes nothing, a view nobody
    /// samples, or geometry baked in the wrong place. Reports the matrix-class casters at the head of the
    /// list, the record's translation beside the node's, and how many casters have no record at all.</summary>
    private static int _probeLeft = 6;
    private static void RecordProbe()
    {
        if (_probeLeft <= 0 || _liveCount == 0) return;
        _probeLeft--;
        int shown = 0, mxSeen = 0, apart = 0, none = 0;
        for (int i = 0; i < _liveCount; i++)
        {
            AlloyRenderer.CasterProbe(_live[i].Slot, out var lag, out var live,
                                      out bool mx, out bool known, out int feat);
            if (!known) none++;
            if (!mx) continue;
            mxSeen++;
            float dx = lag.X - live.X, dy = lag.Y - live.Y, dz = lag.Z - live.Z;
            bool off = dx * dx + dy * dy + dz * dz > 1f;
            if (off) apart++;
            if (shown >= 4 || (!off && shown >= 2)) continue;
            shown++;
            _log?.Info($"CasterPass: [probe] slot {_live[i].Slot} record=({lag.X:F2},{lag.Y:F2},{lag.Z:F2}) " +
                       $"node=({live.X:F2},{live.Y:F2},{live.Z:F2}) sphere=({_live[i].C.X:F2},{_live[i].C.Y:F2}," +
                       $"{_live[i].C.Z:F2}) r={_live[i].R:F2} feat={feat} known={known}{(off ? "  <-- APART" : "")}");
        }
        _log?.Info($"CasterPass: [probe] {_liveCount} casters, {mxSeen} matrix-class, {apart} placed APART " +
                   $"from their node, {none} with NO RECORD at all");
    }
}
