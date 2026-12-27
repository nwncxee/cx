using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><b>The change-driven record build:</b> one fold of the two dirty lists per frame, and the
/// visible-set query per view. Nothing here scans a table (ADR 0028 section 4). The walk is Rust's
/// (<c>cx_core::alloy::db::fold</c>): it moves the seats and the object grid and answers with a list of what is left to do
/// here, in order.</summary>
public static unsafe partial class DbFeed
{
    /// <summary>The ownership slots a view's query yielded, and the objects it yielded them from. Sized for
    /// the tables, allocated once: the per-frame path allocates nothing.</summary>
    private static readonly int[] _visObj = new int[SceneDb.MaxObjects];
    private static readonly int[] _visSlot = new int[SceneDb.MaxParts];
    private static int _visSlotN;

    /// <summary>Slots the last visible-set query yielded.</summary>
    internal static int LastVisible => _visSlotN;

    /// <summary>Where a frame's list stands. A line that throws is not tried again, but those behind it are done with the next
    /// frame: until a slot's line is done, it holds what its last tenant left.</summary>
    private sealed class FoldState
    {
        public SeatTable.Tally Did;
        public SeatTable.Lines Lines;
        public int At;
        /// <summary>Another piece follows this one, or has to because a line of it could not be done yet.</summary>
        public bool More;
    }
    private static readonly FoldState _fold = new();

    /// <summary>Parts seated, released and rewritten by the last fold -- the numbers the self-check asserts
    /// and the period line reports.</summary>
    internal static int LastSeated => _fold.Did.Seated;
    internal static int LastReleased => _fold.Did.Released;
    internal static int LastRewritten => _fold.Did.Rewritten;
    /// <summary>Parts whose model could not be reached, so they have no recipe and draw nothing. Counted, not
    /// swallowed: a part that never gets a recipe is a permanent hole and this is the number that says so.</summary>
    internal static int NoRecipe { get; private set; }

    /// <summary>Fold this frame's dirty lists into the renderer's records. Returns the number of record writes
    /// -- 0 on a frame in which nothing changed, which is the property the whole scheme rests on.</summary>
    internal static int TakeFrame()
    {
        if (_fold.At < _fold.Lines.N || _fold.More)
        {
            // what a frame that threw has left; a pass may have come before it
            AlloyRenderer.DbSeatsWrittenLate();
            FinishFold(-2);
        }
        ref SeatTable.Tally did = ref _fold.Did;
        if (did.Owed == 0 && SceneDb.Objects.DirtyCount == 0 && SceneDb.Parts.DirtyCount == 0)
            did.Seated = did.Released = did.Rewritten = did.StillLast = 0;
        else
        {
            FoldPiece(_inSelfCheck ? 1 : 0);
            FinishFold();
        }
        AlloyRenderer.DbRetrySpilledContent();
        return LastSeated + LastReleased + LastRewritten;
    }

    private static void FoldPiece(int begin)
    {
        FoldState f = _fold;
        f.At = 0;
        f.More = SeatTable.Fold(DbGrid.Index, begin, out f.Lines, out f.Did);
    }

    /// <summary>Does what is left of the list, and what follows it. <paramref name="next"/>: how the first piece after it is asked for
    /// (<see cref="SeatTable.Fold"/>).</summary>
    private static void FinishFold(int next = -1)
    {
        FoldState f = _fold;
        while (true)
        {
            try
            {
                while (f.At < f.Lines.N)
                {
                    ref SeatLine l = ref f.Lines.At[f.At++];
                    if (DoLine(in l)) continue;
                    l.Waits = true;
                    f.More = true;
                }
            }
            finally { AlloyRenderer.DbStageNamed(); }   // whoever was named before a line threw is staged all the same
            if (!f.More) return;
            FoldPiece(next);
            next = -1;
        }
    }

    /// <summary>False when the part could not be staged yet. Parts that follow each other are only named, and staged with one call
    /// before anything else is done.</summary>
    private static bool DoLine(in SeatLine l)
    {
        if (l.What != SeatDo.Stage) AlloyRenderer.DbStageNamed();
        switch (l.What)
        {
            case SeatDo.Stage: return StagePart(in l);
            case SeatDo.Unmade: return MakeRecipe(l.Row, (Dirty)(uint)l.With);
            // A light, an emitter or any other non-mesh node has no record and no slot; it files itself with its own
            // consumer instead, on the same edge, so the two cannot drift apart.
            case SeatDo.Died: DbInputs.PartDestroyed(l.Row); return true;
            case SeatDo.Born: DbInputs.PartCreated(l.Row); return true;
            case SeatDo.Left: DbGui.Left(l.Row, new DbId((uint)l.With)); return true;
            case SeatDo.Joined: DbGui.Joined(l.Row, new DbId((uint)l.With)); return true;
            case SeatDo.Recast: AlloyRenderer.DbRefreshObjectCast(l.Row, l.With); return true;
            default: AlloyRenderer.DbSeatDo(in l); return true;
        }
    }

    /// <summary>The slot's texture memo is asked again on its own edge: the draw-side resolve is skipped while the registry's
    /// serial holds still, which cannot see this part's override (<see cref="SceneDb.PartTexId"/>), its object's env map
    /// (<see cref="SceneDb.ObjEnvMap"/>) or a recipe that names other textures.</summary>
    private static bool StagePart(in SeatLine l)
    {
        if (SeatTable.Part[l.Slot] != l.Row) return true;   // a line left from a frame that threw, and the part has gone since
        if ((l.How & SeatLine.Textures) != 0) AlloyRenderer.DbTexDirty(l.Slot);
        if ((l.How & SeatLine.Values) != 0) AlloyRenderer.DbObjectValuesChanged(l.Slot);
        return AlloyRenderer.DbNameStage(l.Slot);
    }

    /// <summary>Offers a recipe to a part that has none, and folds the part with it; one that keeps none gives its seat up.</summary>
    private static bool MakeRecipe(int p, Dirty marks)
    {
        if (RecipeOf(p) < 0 && SceneDb.PartSlot[p] < 0) return true;
        bool staged = true;
        SeatTable.Two two = SeatTable.Made(DbGrid.Index, p, (uint)marks, out _fold.Did);
        foreach (ref readonly SeatLine l in (ReadOnlySpan<SeatLine>)two) staged &= DoLine(in l);
        return staged;
    }

    /// <summary>Static objects folded since boot and the bits they carried. A settled area restages no
    /// static record, so the bits name the cause when one is.</summary>
    internal static long StaticFolds => _fold.Did.StillObjects;
    /// <inheritdoc cref="StaticFolds"/>
    internal static Dirty StaticFoldBits => _fold.Did.StillObjectMarks;
    /// <inheritdoc cref="StaticFolds"/>
    internal static long StaticParts => _fold.Did.StillParts;
    /// <inheritdoc cref="StaticFolds"/>
    internal static Dirty StaticPartBits => _fold.Did.StillPartMarks;
    /// <inheritdoc cref="StaticFolds"/>
    internal static int StaticPartsLastFrame => _fold.Did.StillLast;

    /// <summary>Parts waiting for their geometry that one frame stages again. Of more, each frame takes the next so many in turn.</summary>
    internal const int MaxRetry = 1 << 14;
    /// <summary>Parts that came to wait past that number, and records recycled inside one frame.</summary>
    internal static int RetryOverflow => _fold.Did.Overflow;
    internal static int Recycled => _fold.Did.Recycled;
    internal static int Retrying => _fold.Did.Waiting;

    /// <summary>R1-36: an object's part range as far as the part table actually goes. A range that runs past
    /// <see cref="SceneDb.MaxParts"/> is a caller's bug; it is clamped and counted rather than walked.</summary>
    private static int ClampRange(int first, int count)
    {
        RustPartRangeClamped r = RustHost.P18DbSceneClampPartRange(first, count, SceneDb.MaxParts);
        if (r.Bad != 0) _badSeen++;
        return r.Count;
    }

    /// <summary>Part ranges that ran off the table, as the fold met them and as a view did.</summary>
    internal static int BadRange => _fold.Did.BadRanges + _badSeen;
    private static int _badSeen;

    /// <summary>Seated parts whose join was cut by a re-init rather than by a destroy. Not an error -- the
    /// release above makes it correct -- but it is the number that says a tree is being rebuilt under
    /// records, which is worth seeing if it is ever large.</summary>
    internal static int LeakedJoins { get; private set; }

    /// <summary>The part's interned draw recipe, building it on first ask. -1 for a part with no geometry (a
    /// dummy, a light, an emitter: those have their own consumers) or whose model is gone.</summary>
    private static int RecipeOf(int p)
    {
        int r = SceneDb.PartRecipe[p];
        if (r >= 0) return r;
        ModelDef? m = SceneDb.PartModel[p];
        if (m == null) { NoRecipe++; return -1; }
        int node = SceneDb.PartNode[p];
        // a part draws plan geometry when the merge swallowed it or handed it the merged mesh in place of its own
        bool plan = SceneDb.PartMerged[p] || (SceneDb.PartMeshDef[p] is MeshDef pm && (uint)node < (uint)m.Nodes.Length
                                              && !ReferenceEquals(pm, m.Nodes[node].Mesh));
        r = SceneDb.PartMtrOverride[p]
            ? DrawRecipe.InternOverride(m, node, SceneDb.PartMtr[p], plan)
            : DrawRecipe.Intern(m, node, plan);
        DrawRecipe.Assign(p, r);
        return r;
    }

    /// <summary>The visible set for one view: every ownership slot the index yields for <paramref name="planes"/>
    /// with an enabled part and a visible object in <paramref name="scene"/>. <see cref="VisibleSlot"/>(0..count);
    /// allocation-free, O(visible).</summary><remarks>Workers stage from these columns unlocked, sound only because
    /// the frame boundary freezes them: fold and publish precede the draw, and no seam setter runs inside it.</remarks>
    internal static int Visible(DbId scene, ReadOnlySpan<CullPlane> planes, float slack)
    {
        long t0 = FrameZones.Now;
        _visSlotN = 0;
        int n = DbGrid.Query(planes, slack, _visObj, 0);
        for (int k = 0; k < n; k++)
        {
            int o = _visObj[k];
            if (!SceneDb.Objects.LiveAt(o)) continue;
            if (!SceneDb.ObjVisible[o]) continue;
            if (SceneDb.ObjScene[o].Value != scene.Value) continue;
            byte shown = SceneDb.ObjLodShown[o];
            int first = SceneDb.ObjPartFirst[o], count = ClampRange(first, SceneDb.ObjPartCount[o]);
            for (int p = first; p < first + count && _visSlotN < _visSlot.Length; p++)
            {
                if (!SceneDb.Parts.LiveAt(p)) continue;
                if (!SceneDb.PartEnabled[p] || SceneDb.PartMerged[p]) continue;
                // The LOD question, as a column compare: the part belongs to an alternate the object is not
                // showing. The engine path read Gob+0x90's active tree through a pointer, per part, per pass.
                byte tree = SceneDb.PartLodTree[p];
                if (SceneDb.LodHidden(tree, shown)) continue;
                int slot = SceneDb.PartSlot[p];
                if (slot < 0) continue;
                _visSlot[_visSlotN++] = slot;
            }
        }
        FrameZones.Add(FrameZones.Zone.DbVis, t0);
        return _visSlotN;
    }

    internal static int VisibleSlot(int k) => _visSlot[k];

    /// <summary>Seed the columns a part needs before its first record write. Called by whoever builds a part
    /// range (seam-obj through <c>PartTree.Build</c>); spelled here because the feed is what reads them, and a
    /// zeroed <see cref="SceneDb.PartSlot"/> would otherwise read as "slot 0".</summary>
    public static void InitPart(int p)
    {
        // The join is cut here, so whatever held it has to go FIRST. PartTree.Write/Clear call this on part
        // indices that may still be seated -- a rebuilt tree, a recycled chunk -- and a slot whose part
        // stopped naming it can never be found by DbRelease again: it would hold the dead tenant's record,
        // keep drawing it, and never return to the free list. Releasing here makes the order of these two
        // calls stop mattering, which is the only way a contract between two streams stays true.
        if (SceneDb.PartSlot[p] >= 0) { AlloyRenderer.DbRelease(p); LeakedJoins++; }
        DbInputs.PartDestroyed(p);
        DbAnim.UnskinPart(p);
        DbAnim.StitchDropPart(p);
        DrawRecipe.Assign(p, -1);
        DbAnim.DanglyPartRecycled(p);
        SceneDb.Parts.Seed(p);
    }

    /// <summary>Seed an object's feed columns. Same contract as <see cref="InitPart"/>.</summary>
    public static void InitObject(int o)
    {
        SceneDb.ObjWorldJoinBy[o] = null;
        // the hit box starts degenerate: HitBounds.Refresh derives the real one off the Dirty.Created mark Alloc has just made
        SceneDb.Objects.Seed(o);
    }
}
