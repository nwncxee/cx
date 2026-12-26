using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Db;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The standing caster list: one collect per frame selects out of Alloy's ownership table, a refresh
/// revalidates it while its generation holds, and the per-slot records say what each entry owns.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary><c>/shadow flipcollect 1</c>: the A/B -- every stage cast-admission flip re-collects the caster
    /// list, as before the membership-neutral entries.</summary>
    internal static bool FlipCollect => Shadows.FlipCollect.V;

    /// <summary>Set by anything that makes every recorded face meaningless at once -- a tuning change, a
    /// release, a frame whose scan never reached every slot. Consumed only by a COMPLETE scan, so the
    /// evidence outlives any frame that could not carry it.</summary>
    private static bool _invalidate = true;
    /// <summary>Live indices of this frame's movers -- what every slot's staleness scan runs over. Small by
    /// construction in a still area, which is the whole point.</summary>
    private static readonly int[] _moverIdx = new int[MaxCasters];
    private static int _moverCount;
    /// <summary>The frame's DYNAMIC casters (live indices) -- skinned, matrix-moved or dangly.
    /// What the dynamic pool bakes, and what marks a light mover-bearing. A subset of
    /// <see cref="_moverIdx"/>, which adds appearances for the sun's unsplit predicate.</summary>
    private static readonly int[] _dMoverIdx = new int[MaxCasters];
    private static int _dMoverCount;
    /// <summary>The frame's STATIC-SET EVENTS (live indices) -- a caster that appeared, or whose dynamic
    /// membership flipped. The only live movers that may invalidate a static page; vanishes ride the ghost
    /// list.</summary>
    private static readonly int[] _sMoverIdx = new int[MaxCasters];
    private static int _sMoverCount;
    /// <summary>Casters standing still but still in the dynamic set, waiting out <c>shadow.dynhold</c>: the static set
    /// has not taken them yet. <see cref="MoveHits"/> detects continuously animated props (e.g. under <c>DbAnim.Rate</c>)
    /// so they do not hold <see cref="LightmapBake"/> forever.</summary>
    private sealed class HeldState
    {
        public int N;
        public readonly byte[] MoveHits = new byte[MaxCasters];
    }
    private static readonly HeldState _held = new();
    /// <summary>This frame's casters the static set has not taken yet; 0 = the static set is complete.</summary>
    internal static int HeldStill => _held.N;
    /// <summary>Frames a moved caster stays held before joining the static set (<c>shadow.dynhold</c>).</summary>
    internal static int DynHoldFrames => _dynHold;
    /// <summary>True when Alloy's caster generation moved since the standing list was collected, so the next
    /// shadow bracket will re-collect before baking.</summary>
    internal static bool CollectDue => _liveGen != AlloyRenderer.CasterGen;
    /// <summary>Is this live caster dynamic this frame? Staged into the gather source as the set flag its
    /// dispatch filter reads.</summary>
    private static readonly bool[] _liveDyn = new bool[MaxCasters];
    /// <summary>Per live caster: posed by bones (<c>_oBone >= 0</c>), stored per entry so incremental
    /// admission never depends on a contiguous creature prefix.</summary>
    private static readonly bool[] _liveSkinned = new bool[MaxCasters];
    /// <summary>Per live caster: a skinmesh, or any part rooted on a creature gob. Always a mover and never
    /// under the <c>dynmin</c> floor: a still character is rigid parts a few decimetres across whose matrices
    /// stop, and run 17 lost its shadow to both rules (dyn pool 0/32, 0 posed casters, 4 dangly movers).</summary>
    private static readonly bool[] _liveCreature = new bool[MaxCasters];
    /// <summary>Per live caster: the owning <see cref="SceneDb"/> object index (creature root when part of a
    /// creature, else attachment run root / part object), -1 for none.</summary>
    private static readonly int[] _liveObj = new int[MaxCasters];
    /// <summary>The entry's slot stopped casting since the collect (a tile fade, a skip): it stays in the list
    /// with a zero-count draw until it turns back on or the next collect drops it.</summary>
    private static readonly bool[] _liveOff = new bool[MaxCasters];
    /// <summary>The tenant the entry was collected under; a slot re-seated since is not "in the list".</summary>
    private static readonly int[] _liveGenOf = new int[MaxCasters];
    /// <summary>Does the standing list hold this slot under its current tenant? Read by the stage (workers);
    /// every field is written only by the caster pass, which never overlaps the stage.</summary>
    internal static bool InList(int slot)
        => _collectSeq > 0 && _liveIdxSeq[slot] == _collectSeq
           && (uint)_liveIdx[slot] < (uint)_liveCount
           && _liveGenOf[_liveIdx[slot]] == AlloyRenderer.SlotEnrollGen(slot);

    /// <summary>The content feature <paramref name="slot"/> was last collected under, or 0 if not in the standing list.</summary>
    internal static int SlotContent(int slot) => InList(slot) ? _liveContent[_liveIdx[slot]] : 0;

    /// <summary>Slots whose admission went off outside the stage (a freed slot, an inactive LOD): the refresh
    /// visits them so their entries turn off. Main thread only. Past the cap the next refresh re-collects.</summary>
    private static readonly int[] _offQ = new int[4096];
    private static int _offN;
    private static bool _offOverflow;
    internal static void NoteSlotOff(int slot)
    {
        // The LIVE INDEX, resolved now: a freed slot is commonly re-seated in the same pass, and by the time
        // the refresh reads the queue _liveIdx[slot] names the new tenant's entry, not the one going off.
        if (_collectSeq <= 0 || _liveIdxSeq[slot] != _collectSeq) return;
        int idx = _liveIdx[slot];
        if ((uint)idx >= (uint)_liveCount) return;
        if (_offN < _offQ.Length) _offQ[_offN++] = idx; else _offOverflow = true;
    }

    /// <summary>Newly cast-admitted ownership slots queued by <see cref="AlloyRenderer.SetCastOk"/> outside the
    /// shadow bracket (may run on worker threads), plus the live count last staged by <see cref="GatherStage"/>.</summary>
    private sealed class AdmitQueueState
    {
        public readonly int[] Slots = new int[4096];
        public int N;
        public bool Overflow;
        public int StagedLiveCount = -1;
    }
    private static readonly AdmitQueueState _admit = new();

    /// <summary>Record a newly cast-admitted ownership slot so <see cref="TryIncrementalAdmit"/> can append
    /// it onto the standing list instead of running a full <see cref="Collect"/> world walk.</summary>
    internal static void NoteSlotAdmit(int slot)
    {
        int idx = System.Threading.Interlocked.Increment(ref _admit.N) - 1;
        if ((uint)idx < (uint)_admit.Slots.Length) _admit.Slots[idx] = slot;
        else _admit.Overflow = true;
    }

    /// <summary>Off-device only: the slots admitted since the last call, which then wait for nobody.</summary>
    internal static int[] TakeAdmittedForCheck()
    {
        int[] was = _admit.Slots[..Math.Min(_admit.N, _admit.Slots.Length)];
        (_admit.N, _admit.Overflow) = (0, false);
        return was;
    }

    /// <summary>Bumped by a collect and by a mask dial (<see cref="ListChanged"/>): the gather's staging
    /// must be rebuilt even where the collect itself stood.</summary>
    private static int _listVer, _gListVer;
    internal static int ListVerForCheck => _listVer;

    /// <summary>Whether something asked for every shadow to be baked again since the last call.</summary>
    internal static bool TakeInvalidateForCheck() { bool was = _invalidate; _invalidate = false; return was; }

    /// <summary>Spheres of the casters that were live last frame and are not live now -- a part that died, a
    /// creature that walked out of the capture, a VDO item range that stopped resolving. A vanished caster
    /// leaves no live mover to name the slot it was standing in, so its LAST KNOWN sphere is the mover.
    /// Bounded; an overflow falls back to the blanket invalidate rather than silently dropping one.</summary>
    private const int MaxGhosts = 1024;
    private static readonly float[] _ghostCx = new float[MaxGhosts], _ghostCy = new float[MaxGhosts],
                                    _ghostCz = new float[MaxGhosts], _ghostR = new float[MaxGhosts];
    private static int _ghostCount;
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

    private static long _cubeBakedSlots, _cubeSkippedSlots, _cubeOffSlots, _moverSum, _ghostSum;
    /// <summary>Movers BY REASON. A skip count that stays at zero says the predicate is not paying; only this
    /// says why -- a world whose matrices all jitter, a shared vertex pool marked dirty by one dangly mesh,
    /// or simply a scene full of creatures. Each is a different fix.</summary>
    private static long _mvMatrix, _mvDangly, _mvBone, _mvAppear;
    /// <summary>Matrix movers' sphere radii this period (sum, largest): what the still scene's movers ARE.</summary>
    private static float _mvMatrixR, _mvMatrixRMax;
    private static int _mvMatrixRMaxSlot = -1;
    private static long _degenSum;
    /// <summary>Mover samples this period with a non-finite sphere, refused before the fold (one would poison the box
    /// it joined and drop that light's hot answer with it).</summary>
    private static long _nanMovers;
    /// <summary>Casters REFUSED this frame because no record has been built for the current tenant of their
    /// slot. They cast nothing this frame and re-appear the next; the vanish sweep covers the views they were
    /// standing in. High and steady after an area settles means the colour build is skipping slots the bake
    /// wants -- which is a missing shadow, so it is on the period line rather than inferred.</summary>
    private static long _noRecordSum;

    private static readonly float[] _liveCx = new float[MaxCasters], _liveCy = new float[MaxCasters],
                                    _liveCz = new float[MaxCasters], _liveR = new float[MaxCasters];
    private static readonly int[] _liveIdxCount = new int[MaxCasters];
    private static readonly uint[] _liveFirst = new uint[MaxCasters], _liveBaseVert = new uint[MaxCasters];
    private static readonly int[] _liveVao = new int[MaxCasters], _livePrim = new int[MaxCasters], _liveItem = new int[MaxCasters];
    /// <summary>The ALLOY OWNERSHIP SLOT this caster draws from. The one field the bake stages per draw that
    /// is not geometry -- the model matrix, the bone base and the material live in <c>uDraw[slot]</c>, which
    /// the depth stage reads through exactly the indirection the colour path uses.</summary>
    private static readonly int[] _liveSlot = new int[MaxCasters];
    /// <summary>The frame each ownership slot was last collected on, and last frame's list. Together they are
    /// the vanish detector: a slot in the previous list whose stamp is not this frame's stopped casting, and
    /// its last known sphere is the mover that invalidates the views it stood in. A stamp rather than a
    /// bitmap so nothing has to be cleared.</summary>
    private static readonly int[] _liveStamp = new int[MaxCasters];
    private static readonly int[] _prevSlots = new int[MaxCasters];
    private static int _prevCount;
    /// <summary>The frame the standing list was COLLECTED on (<c>_collectedAt</c> is the frame it was last
    /// collected OR refreshed). With the refresh no longer stamping every caster per frame, "present last
    /// frame" is membership of a list that stood through last frame: a stamp at or after this collect.</summary>
    private static int _lastCollectFrame = -1;
    /// <summary>Ownership slot -&gt; live index, valid while its seq is the current collect's. The refresh
    /// resolves the colour build's touched slots through it without a walk.</summary>
    private static readonly int[] _liveIdx = new int[MaxCasters], _liveIdxSeq = new int[MaxCasters];
    /// <summary>The frame each live index was visited by the refresh, so the two visit sources
    /// (touched record, dynamic last frame) admit a caster once.</summary>
    private static readonly int[] _liveVisit = new int[MaxCasters];
    /// <summary>The frame's visit list, gathered (and bone-checked) BEFORE any admission so a refresh
    /// that has to bail leaves no half-written stamps for the same-frame collect to misread.</summary>
    private static readonly int[] _visitIdx = new int[MaxCasters];
    private static int _visitN;
    /// <summary>Last frame's dynamic set, copied at <see cref="Account"/> -- the refresh revisits it
    /// to see a caster STOP moving, which no colour-side edge reports.</summary>
    private static readonly int[] _dPrevIdx = new int[MaxCasters];
    private static int _dPrevCount;
    /// <summary>The A/B: 1 = the refresh walks every caster.</summary>
    private static bool _refreshAll => Shadows.RefreshAll.V;
    /// <summary>Casters the refresh visited, and records the colour build changed, summed over the period.</summary>
    private static long _visitSum, _touchedSum;
    /// <summary>Frames a caster stays in the DYNAMIC set after it last moved. A caster that flips between the
    /// two sets costs a static-set event, and so a re-bake of every cube it stood in; holding it costs nothing
    /// extra, because the dynamic layer re-bakes every frame anyway.</summary>
    private static int _dynHold => Shadows.DynHold.V;
    /// <summary>This frame's diffuse texture id for a MASKED caster (0 = not masked, or the texture did not
    /// resolve). Re-fetched every collect: a <c>CAurTexture*</c> is borrowed and freed on area transitions,
    /// so it is never cached -- and the per-frame fetch is what keeps an animated diffuse cutting the right
    /// silhouette.</summary>
    private static readonly int[] _liveTex = new int[MaxCasters];
    /// <summary>...and which threshold goes with it, as the KIND the staging key groups on rather than the
    /// number the stage tests at (<see cref="Threshold"/>).</summary>
    private static readonly CasterCut[] _liveCut = new CasterCut[MaxCasters];
    /// <summary>The content pair each caster casts through (<see cref="AlloyRenderer.CasterFacts.Content"/>), or 0.</summary>
    private static readonly int[] _liveContent = new int[MaxCasters];
    /// <summary>An opaque-class caster; content twins skip cutout and dither unless faded.</summary>
    private static readonly bool[] _liveOpaque = new bool[MaxCasters];
    /// <summary>A blended-class caster; routed to the masked stage so its record alpha dithers.</summary>
    private static readonly bool[] _liveBlend = new bool[MaxCasters];
    /// <summary>A depth-writing caster its object's fade has taken under 1 (<see cref="AlloyRenderer.CasterFacts.Faded"/>);
    /// masked like a blended one, but it casts solid rather than nothing when the masked stage cannot take it.</summary>
    private static readonly bool[] _liveFade = new bool[MaxCasters];
    /// <summary>Coverage casters in the standing list, counted on the period line rather than tallied per
    /// frame: the kind the collect staged is already the flag, so no second column exists to go stale.</summary>
    private static int CoverCasters()
    {
        int n = 0;
        for (int i = 0; i < _liveCount; i++) if (_liveCut[i] == CasterCut.Coverage) n++;
        return n;
    }
    private static int _liveCount;
    /// <summary>Live skinned casters currently in the standing list, for the period log.</summary>
    private static int CountSkinned()
    {
        int c = 0;
        for (int i = 0; i < _liveCount; i++) if (_liveSkinned[i]) c++;
        return c;
    }
    /// <summary>What the standing list was collected under -- Alloy's caster generation and record epoch, and
    /// the frame. While all three hold, a frame walks the list (<see cref="Refresh"/>) instead of the world;
    /// <c>_collectSeq</c> counts collects so the gather's staging knows when its copy went stale. -1 = no
    /// list (a repack or release dropped it).</summary>
    private static int _liveGen = -1, _liveEpoch = -1, _collectedAt = -1, _collectSeq;
    /// <summary>The collect the gather staging was built from, its staged count, and its masked count (a
    /// period counter the standing staging re-adds per frame).</summary>
    private static int _gCollectSeq = -1, _gN, _gMasked;
    /// <summary>Collects this period, for the [casters] line.</summary>
    private static int _collects;

    /// <summary>Live casters summed over the period. Reported ALONGSIDE the mover count, because the two
    /// being equal is a bug with no other symptom: it means the still world is not in the list the bake
    /// reads, and every shadow of it vanishes the moment nothing moves.</summary>
    private static long _liveSum;
    /// <summary>Creature casters in the frame's staging (pre-cull; the survivors are the GPU's) -- the number
    /// that answers "why did the shadow vanish": a frame that stages zero creature casters cannot show one.</summary>
    private static int _submitCreatures;
    /// <summary>Cutout-caster forensics: draws that ran the 0.2 discard this period, and the three ways a
    /// masked caster can fail to reach the bake -- no UV stream to sample with, no diffuse this frame, or no
    /// cutout program at all. Each of them is a MISSING leaf shadow; none of them is the solid quad.</summary>
    private static long _submitMasked;

    /// <summary>The <c>shadow.movers</c> button: dump one frame's movers on the next bake.</summary>
    internal static void DumpMoversNext() => _dumpMovers = true;

    /// <summary>A mask dial moved: the caster list's per-record mask routing is stale.</summary>
    internal static void ListChanged() => _listVer++;

    /// <summary>Normal streaming textures whose arrival changed a caster's shadow mask routing, processed
    /// incrementally on the next collect/refresh to re-bake only views overlapping the affected casters.</summary>
    private sealed class StreamMaskState
    {
        public readonly System.Collections.Generic.HashSet<uint> Pending = new();
        public int SplitCount;
        public readonly SunMotion[] Sun = new SunMotion[MaxCascades];
        public readonly bool[] DynamicGhost = new bool[MaxGhosts];
        public long DynamicOnly, SunHits, SunReuse, CubeReuse;
    }
    private static readonly StreamMaskState _streamMask = new();

    /// <summary>Partition fresh dynamic-only arrivals out of the split static event prefix while keeping
    /// all earlier events and all combined/dynamic consumers intact (Verus-verified in Rust).</summary>
    private static int StaticEventPrefix(int[] events, int count, int firstFresh, bool[] dynamicSet)
        => RustHost.P18PassLightCasterStaticEventPrefix(events, count, firstFresh, dynamicSet);

    private static bool FinishIncrementalEvents(int firstFresh)
    {
        bool restage = ApplyStreamMaskChanges(checkRestage: true);
        _streamMask.SplitCount = StaticEventPrefix(_sMoverIdx, _sMoverCount, firstFresh, _liveDyn);
        _streamMask.DynamicOnly += _sMoverCount - _streamMask.SplitCount;
        return restage;
    }

    // A full collection, including recovery after a failed incremental update, stays conservative.
    private static int SplitEventCount => _gStaged ? _streamMask.SplitCount : _sMoverCount;

    /// <summary>Queue streaming texture arrivals whose shadow mask routing changed for localized caster refresh
    /// without triggering a blanket <see cref="ShadowInvalidate"/> across unrelated views.</summary>
    internal static void NotifyStreamMasks(System.Collections.Generic.List<TexId> ids)
    {
        for (int k = 0; k < ids.Count; k++)
            if (ids[k].Value != 0) _streamMask.Pending.Add(ids[k].Value);
    }

    /// <summary>As above, for one texture.</summary>
    internal static void NotifyStreamMask(TexId id) => _streamMask.Pending.Add(id.Value);

    /// <summary>Apply pending streaming mask arrivals to the standing live list: updates only live casters using
    /// those textures, emitting localized static-set events instead of blanket shadow invalidation.</summary>
    private static bool ApplyStreamMaskChanges(bool checkRestage)
    {
        if (_streamMask.Pending.Count == 0) return false;
        bool restage = false;
        for (int i = 0; i < _liveCount; i++)
        {
            if (_liveOff[i]) continue;
            int slot = _liveSlot[i];
            if (!AlloyRenderer.DbSlot(slot)) continue;
            uint tv = AlloyRenderer.DbCasterTexId(slot).Value;
            if (tv == 0 || !_streamMask.Pending.Contains(tv)) continue;
            if (checkRestage)
            {
                StageEntryKey(i, tally: false, out long newKey, out _, out bool newSkip);
                int d = _gAt[i];
                bool oldSkip = d < 0;
                long oldKey = d >= 0 ? _gKey[d] : 0;
                if (newSkip == oldSkip && (newSkip || newKey == oldKey))
                {
                    // Bindless masked casters keep one batch key across texture upgrades, so a preview->full-res
                    // alpha-hole refinement still needs a localized static-set rebake without moving batches.
                    if (!newSkip && ((int)(newKey >> KeyStage) & 3) != StageSolid)
                    {
                        if (_sMoverCount < _sMoverIdx.Length) _sMoverIdx[_sMoverCount++] = i;
                        if (_moverCount < _moverIdx.Length) _moverIdx[_moverCount++] = i;
                    }
                    continue;
                }
                bool alreadyStaged = _admit.StagedLiveCount < 0 || i < _admit.StagedLiveCount;
                if (alreadyStaged)
                {
                    if (_gCollectSeq == _collectSeq && _gListVer == _listVer)
                    {
                        _gInc.NoteMaskMove(i);
                        if (_gInc.MaskMoveOverflow) restage = true;
                    }
                    else restage = true;
                }
            }
            if (_sMoverCount < _sMoverIdx.Length) _sMoverIdx[_sMoverCount++] = i;
            if (_moverCount < _moverIdx.Length) _moverIdx[_moverCount++] = i;
        }
        _streamMask.Pending.Clear();
        return restage;
    }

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
        _liveCount = 0; _liveGen = -1;
        _admit.N = 0; _admit.Overflow = false; _admit.StagedLiveCount = -1;
        _gInc.ResetFull();
    }

    /// <summary>Once per frame, before any view submits: revalidate every caster and resolve its live world
    /// sphere and index range into the per-frame live list. Everything here is view-independent by
    /// construction, so every view of the frame stages from the one answer. Hot and alloc-free.</summary>

    /// <summary>Populate one live-caster entry at <paramref name="live"/> from <paramref name="f"/>.</summary>
    private static void PopulateLive(int live, int slot, in AlloyRenderer.CasterFacts f,
                                     int idxCount, uint first, uint baseVert, int seq)
    {
        _liveSlot[live] = slot;
        _liveCx[live] = f.Cx; _liveCy[live] = f.Cy; _liveCz[live] = f.Cz;
        _liveR[live] = f.R;
        int creatureObj = AlloyRenderer.SlotCreatureObj(slot);
        _liveObj[live] = creatureObj >= 0 ? creatureObj : AlloyRenderer.SlotOwnerObj(slot);
        _liveSkinned[live] = f.Skinned;
        _liveCreature[live] = f.Skinned || creatureObj >= 0;
        _liveIdxCount[live] = idxCount;
        _liveFirst[live] = first;
        _liveBaseVert[live] = baseVert;
        _liveVao[live] = f.Vao; _livePrim[live] = f.Prim; _liveItem[live] = f.Item;
        // A skinned caster is alpha-tested only where the stage can POSE it: the masked stages carry
        // the solid one's skinning branch for coverage parts (CX-227, the hair case -- without it a
        // card's shadow is its solid silhouette), and nothing else, so a masked skinmesh never
        // punches holes out of a BIND pose. Same set the capture cast solid.
        // CX-303: ...and a content pair's caster twin poses its parts itself, the colour program's own way.
        // ...and a rigged dangly, whose palette the mask stages pose with the same arm.
        bool maskable = !f.Skinned || f.Coverage || f.Faded || f.Content != 0 || AlloyRenderer.SlotIsDangly(slot);
        _liveTex[live] = maskable && AlloyRenderer.VdoHasUv(f.Vao) ? MaskTid(in f) : 0;
        // Review: only a blended caster lacking diffuse casts nothing when masked fails; solid non-blended meshes cast solid.
        if (_liveTex[live] == 0 && f.Blended && maskable && AlloyRenderer.VdoHasUv(f.Vao)) _maskNoTex++;
        _liveCut[live] = CutFor(f.Coverage, f.EnvAlpha); _liveOpaque[live] = f.Opaque; _liveBlend[live] = f.Blended; _liveFade[live] = f.Faded; _liveContent[live] = f.Content;
        _liveIdx[slot] = live; _liveIdxSeq[slot] = seq;
        _liveOff[live] = false; _liveGenOf[live] = AlloyRenderer.SlotEnrollGen(slot);
    }

    /// <summary>This frame's caster list, selected out of ALLOY's ownership table in a single pass rather than a
    /// two-pass split: <see cref="_liveSkinned"/> now tracks per-caster pose exemption without forcing skinned
    /// casters into a contiguous prefix.</summary>
    private static void Collect()
    {
        int live = 0;
        _moverCount = 0; _ghostCount = 0; _dMoverCount = 0; _sMoverCount = 0; _held.N = 0; _maskNoTex = 0;
        int n = AlloyRenderer.OrderCount;
        int seq = _collectSeq + 1;
        for (int k = 0; k < n; k++)
        {
            int slot = AlloyRenderer.OrderSlot(k);
            if (!AlloyRenderer.TryCaster(slot, out var f)) continue;
            // Re-read live: Repack moves the item tables under everyone.
            if (!CasterRange(in f, out int idxCount, out uint first, out uint baseVert)) continue;
            PopulateLive(live, slot, in f, idxCount, first, baseVert, seq);
            // Review: a caster ABSENT last frame is a mover on return, whatever its record says -- a
            // transient range or VAO failure longer than the one-frame ghost+hadMover cover would
            // otherwise re-appear into views that never re-bake its shadow back.
            // #336: present last frame = in a list that stood through last frame (see _listFrame).
            bool appeared = _collectedAt != _frameSeq - 1 || _liveStamp[slot] < _lastCollectFrame;
            Admit(live, slot, f.Skinned, appeared, f.RecMoved, f.Dangly, _liveCreature[live]);
            live++;
        }
        _liveCount = live;
        _visitSum += live;
        _offN = 0; _offOverflow = false;
        _admit.N = 0; _admit.Overflow = false; _admit.StagedLiveCount = -1;
        _gInc.ResetFull();
        _listVer++;
        VanishSweep();
        ApplyStreamMaskChanges(checkRestage: false);
        _streamMask.SplitCount = _sMoverCount;
        _noRecordSum += AlloyRenderer.CasterNoRecord;
        AlloyRenderer.CasterNoRecord = 0;
        RecordProbe();
        _ghostSum += _ghostCount;
        Account();
        Array.Copy(_liveSlot, _prevSlots, live);
        _prevCount = live;
        _liveGen = AlloyRenderer.CasterGen; _liveEpoch = AlloyRenderer.RecordEpoch;
        _lastCollectFrame = _frameSeq; FrameZones.Count(FrameZones.Ev.Collect);
        _collectSeq = seq; _collects++;
    }

    /// <summary>Incremental admission on a <see cref="AlloyRenderer.CasterGen"/> edge when only newly admitted slots
    /// or fade/env flips occurred: refreshes touched/dynamic entries in place, updates mask/fade routing without
    /// rebuilding unchanged batches, and appends new slots to <c>_live*</c>. False falls back to <see cref="Collect"/>.</summary>
    private static bool TryIncrementalAdmit()
    {
        if (FlipCollect || _refreshAll || _liveCount <= 0 || _collectSeq <= 0
            || _offOverflow || _admit.Overflow || AlloyRenderer.CasterTouchedOverflow
            || AlloyRenderer.OrderCount == 0)
            return false;
        int rawAdmit = Math.Min(_admit.N, _admit.Slots.Length);
        if (_liveCount + rawAdmit > MaxCasters) return false;

        _visitN = 0;
        int touchedN = AlloyRenderer.CasterTouchedCount;
        for (int k = 0; k < touchedN; k++)
        {
            int slot = AlloyRenderer.CasterTouchedSlot(k);
            if (_liveIdxSeq[slot] == _collectSeq && !Mark(_liveIdx[slot])) return false;
        }
        for (int q = 0; q < _dPrevCount; q++) if (!Mark(_dPrevIdx[q])) return false;
        for (int q = 0; q < _offN; q++) if (!Mark(_offQ[q])) return false;
        if (rawAdmit == 0 && _visitN == 0 && _streamMask.Pending.Count == 0) return false;

        _offN = 0;
        _moverCount = 0; _ghostCount = 0; _dMoverCount = 0; _sMoverCount = 0; _held.N = 0;
        int oldLive = _liveCount;
        _visitSum += _visitN; _touchedSum += touchedN;
        bool restage = false;

        for (int k = 0; k < _visitN; k++)
        {
            int i = _visitIdx[k], slot = _liveSlot[i];
            NoteStagedWord(i);
            if (!AlloyRenderer.CastOk(slot) || _liveGenOf[i] != AlloyRenderer.SlotEnrollGen(slot)
                || !AlloyRenderer.TryCasterGeom(slot, out var f)
                || !CasterRange(in f, out int idxCount, out uint first, out uint baseVert))
            {
                if (!_liveOff[i]) { _liveOff[i] = true; GhostStanding(i); }
                continue;
            }
            bool back = _liveOff[i];
            _liveOff[i] = false;
            _liveCx[i] = f.Cx; _liveCy[i] = f.Cy; _liveCz[i] = f.Cz; _liveR[i] = f.R;
            bool maskable = !f.Skinned || f.Coverage || f.Faded || f.Content != 0 || AlloyRenderer.SlotIsDangly(slot);
            int newTex = maskable && AlloyRenderer.VdoHasUv(f.Vao) ? MaskTid(in f) : 0;
            CasterCut newCut = CutFor(f.Coverage, f.EnvAlpha);
            bool geomMoved = first != _liveFirst[i] || baseVert != _liveBaseVert[i]
                             || f.Vao != _liveVao[i] || f.Prim != _livePrim[i] || f.Item != _liveItem[i];
            bool attrMoved = newTex != _liveTex[i] || newCut != _liveCut[i] || f.Opaque != _liveOpaque[i]
                             || f.Blended != _liveBlend[i] || f.Faded != _liveFade[i] || f.Content != _liveContent[i];
            if (geomMoved || attrMoved || idxCount != _liveIdxCount[i])
            {
                long oldKey = 0;
                bool oldSkip = true;
                if (!geomMoved && attrMoved) StageEntryKey(i, tally: false, out oldKey, out _, out oldSkip);
                _liveIdxCount[i] = idxCount; _liveFirst[i] = first; _liveBaseVert[i] = baseVert;
                _liveVao[i] = f.Vao; _livePrim[i] = f.Prim; _liveItem[i] = f.Item;
                _liveTex[i] = newTex; _liveCut[i] = newCut; _liveOpaque[i] = f.Opaque; _liveBlend[i] = f.Blended;
                _liveFade[i] = f.Faded; _liveContent[i] = f.Content;
                int creatureObj = AlloyRenderer.SlotCreatureObj(slot);
                _liveObj[i] = creatureObj >= 0 ? creatureObj : AlloyRenderer.SlotOwnerObj(slot);
                _liveSkinned[i] = f.Skinned;
                _liveCreature[i] = f.Skinned || creatureObj >= 0;
                if (geomMoved) restage = true;
                else if (attrMoved)
                {
                    StageEntryKey(i, tally: false, out long newKey, out _, out bool newSkip);
                    if (newKey != oldKey || newSkip != oldSkip) restage = true;
                }
            }
            Admit(i, slot, _liveSkinned[i], appeared: back, f.RecMoved, f.Dangly, _liveCreature[i]);
        }

        int firstFresh = _sMoverCount;
        int live = oldLive;
        for (int q = 0; q < rawAdmit; q++)
        {
            int slot = _admit.Slots[q];
            if ((uint)slot >= (uint)MaxCasters || InList(slot)) continue;
            if (!AlloyRenderer.TryCaster(slot, out var f)) continue;
            if (!CasterRange(in f, out int idxCount, out uint first, out uint baseVert)) continue;
            PopulateLive(live, slot, in f, idxCount, first, baseVert, _collectSeq);
            _gAt[live] = -1;
            _gDirtyMark[live] = false;
            _liveVisit[live] = _frameSeq;
            _prevSlots[live] = slot;
            Admit(live, slot, f.Skinned, appeared: true, f.RecMoved, f.Dangly, _liveCreature[live]);
            live++;
        }
        _liveCount = live;
        _prevCount = live;
        _visitSum += live - oldLive;
        _admit.N = 0; _admit.Overflow = false;
        if (FinishIncrementalEvents(firstFresh)) restage = true;
        if (restage) { _listVer++; _admit.StagedLiveCount = -1; }
        else if (_admit.StagedLiveCount < 0) _admit.StagedLiveCount = oldLive;
        _noRecordSum += AlloyRenderer.CasterNoRecord;
        AlloyRenderer.CasterNoRecord = 0;
        Account();
        _liveGen = AlloyRenderer.CasterGen;
        return true;
    }

    /// <summary>Whatever stopped casting this frame -- revoked, re-enrolled away, its index range stopped
    /// resolving -- is a mover at its LAST KNOWN sphere, ghosted so it invalidates the views it was standing
    /// in and only those. A slot carried over from last frame and not stamped by this collect is the whole
    /// test: no hash, no bucket, no eviction.</summary>
    private static void VanishSweep()
    {
        for (int q = 0; q < _prevCount; q++)
        {
            int slot = _prevSlots[q];
            if (_liveStamp[slot] == _frameSeq) continue;
            if (_ghostCount >= MaxGhosts) { _invalidate = true; break; }
            AlloyRenderer.CasterSphere(slot, out float gx, out float gy, out float gz, out float gr);
            // A departing caster with a degenerate stored sphere cannot name the views it shadowed, so the
            // admission's direction is mirrored: unknown means the blanket, which for one frame cannot lie.
            Ghost(gx, gy, gz, gr);
        }
    }

    // Only the standing-list path has both last frame's set flag and its live index.
    // The full sweep and stale or missing records remain conservative.
    private static void GhostStanding(int i)
    {
        int d = _gAt[i];
        bool dynamicOnly = _liveDyn[i] && (uint)d < (uint)_gN && _gLive[d] == i
                           && _gSrc[d].SetFlag != 0 && _gSrc[d].IndexCount != 0;
        Ghost(_liveCx[i], _liveCy[i], _liveCz[i], _liveR[i], dynamicOnly);
    }

    /// <summary>A mover at a last-known sphere: invalidates the views it stood in. Past the cap, or with a
    /// degenerate sphere, the blanket takes over for the frame.</summary>
    private static void Ghost(float gx, float gy, float gz, float gr, bool wasDynamic = false)
    {
        if (_ghostCount >= MaxGhosts || !(gr > 0f)) { _invalidate = true; return; }
        _ghostCx[_ghostCount] = gx; _ghostCy[_ghostCount] = gy; _ghostCz[_ghostCount] = gz;
        _ghostR[_ghostCount] = gr;
        _streamMask.DynamicGhost[_ghostCount] = wasDynamic;
        _ghostCount++;
    }

    /// <summary>The per-caster predicate, ONE function for the full collect and the standing-list refresh so
    /// the two cannot classify a caster differently, counted by REASON. A still caster is STILL A CASTER: it
    /// bakes and stays listed, it merely does not invalidate the views it stands in. <paramref name="appeared"/>
    /// errs toward stale; <paramref name="creature"/> claims a dynamic page without making the caster a mover.</summary>
    private static void Admit(int live, int slot, bool skinned, bool appeared, bool recMoved, bool dangly,
                              bool creature)
    {
        RustCasterAdmitOut res = RustHost.P18PassLightCasterAdmitClassify(
            AlloyRenderer.SlotIsDangly(slot), skinned, appeared, recMoved, dangly, creature,
            _frameSeq, _dynHold, _dynStamp[slot], _held.MoveHits[slot]);
        switch (res.MoverReason)
        {
            case 1: _mvBone++; break;
            case 2: _mvAppear++; FrameZones.Count(FrameZones.Ev.Appeared); break;
            case 3:
                _mvMatrix++; _mvMatrixR += _liveR[live];
                if (_liveR[live] > _mvMatrixRMax) { _mvMatrixRMax = _liveR[live]; _mvMatrixRMaxSlot = slot; }
                break;
            case 4: _mvDangly++; break;
        }
        if (res.Mover != 0) { _moverIdx[_moverCount++] = live; MoverFrames++; }
        _dynStamp[slot] = res.NewDynStamp;
        _held.MoveHits[slot] = res.NewMoveHits;
        bool dyn = res.DynNow != 0;
        _liveDyn[live] = dyn;
        if (dyn) _dMoverIdx[_dMoverCount++] = live;
        if (res.HeldStill != 0) _held.N++;
        if (res.StaticEvent != 0) { _sMoverIdx[_sMoverCount++] = live; if (!appeared) FrameZones.Count(FrameZones.Ev.DynFlip); }
        _liveStamp[slot] = _frameSeq;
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
            int m = _moverIdx[q], slot = _liveSlot[m];
            string why = _liveSkinned[m] ? "bones" : AlloyRenderer.SlotRecMoved(slot) ? "matrix"
                         : AlloyRenderer.SlotDangly(slot) ? "dangly" : "appeared";
            Count($"{why} {AlloyRenderer.SlotTexNameDb(slot)}");
        }
        for (int q = 0; q < _sMoverCount; q++) Count($"STATIC-EVENT {AlloyRenderer.SlotTexNameDb(_liveSlot[_sMoverIdx[q]])}");
        var top = new List<KeyValuePair<string, int>>(groups);
        top.Sort((a, b) => b.Value.CompareTo(a.Value));
        var sb = new System.Text.StringBuilder();
        sb.Append($"CasterPass: [movers] frame {_frameSeq} ({(refreshed ? "refresh" : "collect")}): {_moverCount} movers, " +
                  $"{_sMoverCount} static-set events, {_dMoverCount} dynamic, {_ghostCount} ghosts; by texture:");
        for (int i = 0; i < top.Count && i < 24; i++) sb.Append($"\n    {top[i].Value,5}  {top[i].Key}");
        _log?.Info(sb.ToString());
    }

    /// <summary>The frame's collect when the world did not change -- the list stands, and only what can move
    /// WITHOUT a <see cref="AlloyRenderer.CasterGen"/> edge is re-read: the mover levels and the spheres, over
    /// the casters whose answer CAN differ. False = a bone slot was assigned or reclaimed, which moves a
    /// caster between the halves of the list, so the caller re-collects.</summary>
    private static bool Refresh()
    {
        _visitN = 0;
        if (_refreshAll || AlloyRenderer.CasterTouchedOverflow)
        {
            for (int i = 0; i < _liveCount; i++) if (!Mark(i)) return false;
        }
        else
        {
            for (int k = 0, n = AlloyRenderer.CasterTouchedCount; k < n; k++)
            {
                int slot = AlloyRenderer.CasterTouchedSlot(k);
                if (_liveIdxSeq[slot] == _collectSeq && !Mark(_liveIdx[slot])) return false;
            }
            for (int q = 0; q < _dPrevCount; q++) if (!Mark(_dPrevIdx[q])) return false;
        }
        if (_offOverflow) return false;
        for (int q = 0; q < _offN; q++) if (!Mark(_offQ[q])) return false;
        _offN = 0;
        _moverCount = 0; _ghostCount = 0; _dMoverCount = 0; _sMoverCount = 0; _held.N = 0;
        _visitSum += _visitN; _touchedSum += AlloyRenderer.CasterTouchedCount;
        for (int k = 0; k < _visitN; k++)
        {
            int i = _visitIdx[k], slot = _liveSlot[i];
            // SL1: the visited set IS the set whose staged words can move -- both of them are written below
            // and nowhere else on a standing list.
            NoteStagedWord(i);
            if (!AlloyRenderer.CastOk(slot) || _liveGenOf[i] != AlloyRenderer.SlotEnrollGen(slot))
            {   // turned off since the collect: a ghost at its last sphere, and the entry stays, drawing nothing
                if (!_liveOff[i]) { _liveOff[i] = true; GhostStanding(i); }
                continue;
            }
            bool back = _liveOff[i];
            _liveOff[i] = false;
            // The sphere is written on any record change -- and, for a matrix-less part, from bbox terms a
            // kept enrollment may rewrite without a generation bump.
            AlloyRenderer.MoverSphere(slot, out _liveCx[i], out _liveCy[i], out _liveCz[i], out _liveR[i]);
            Admit(i, slot, _liveSkinned[i], appeared: back, AlloyRenderer.SlotRecMoved(slot),
                  AlloyRenderer.SlotDangly(slot), _liveCreature[i]);
        }
        if (FinishIncrementalEvents(_sMoverCount))
        {
            _listVer++;
            _admit.StagedLiveCount = -1;
        }
        Account();
        return true;
    }

    /// <summary>Put one caster on the frame's visit list, once, whichever source named it. False = a still-live
    /// caster's bone slot was assigned or reclaimed since the collect.</summary>
    private static bool Mark(int i)
    {
        if (_liveVisit[i] == _frameSeq) return true;
        _liveVisit[i] = _frameSeq;
        int slot = _liveSlot[i];
        if (AlloyRenderer.CastOk(slot) && _liveGenOf[i] == AlloyRenderer.SlotEnrollGen(slot)
            && AlloyRenderer.SlotSkinned(slot) != _liveSkinned[i])
            return false;
        _visitIdx[_visitN++] = i;
        return true;
    }

    /// <summary>One coarse world bounding sphere covering one or more moving casters of the same owner object.</summary>
    internal struct MoverSphere
    {
        public Vector3 Center;
        public float Radius;
    }

    /// <summary>Preallocated per-frame per-object mover aggregation state, collapsing multi-part moving objects
    /// (such as ~20-part creatures) into one conservative sphere per owner before per-light cube/event scans.</summary>
    private sealed class MoverClusterState
    {
        /// <summary>Maximum union sphere radius when merging sibling parts of one owner object. A part whose
        /// merge would grow past this emits as its own sphere so disconnected parts do not inflate cones.</summary>
        public const float MaxClusterRadius = 5f;

        public readonly int[] ObjStamp = new int[SceneDb.MaxObjects];
        public readonly int[] ObjCluster = new int[SceneDb.MaxObjects];
        public int Stamp;

        /// <summary>Coarse dynamic-mover spheres for <see cref="CubePass"/> (filtered by <c>shadow.dynmin</c>).</summary>
        public readonly MoverSphere[] Dyn = new MoverSphere[MaxCasters];
        public int DynCount;

        /// <summary>Coarse event-mover spheres for <see cref="EventFaceMask"/> and <see cref="MovingEventInFit"/>.</summary>
        public readonly MoverSphere[] Ev = new MoverSphere[MaxCasters];
        public int EvCount;

        public int NextStamp()
        {
            int s = ++Stamp;
            if (s == 0)
            {
                Array.Clear(ObjStamp);
                Stamp = s = 1;
            }
            return s;
        }
    }
    private static readonly MoverClusterState _moverClusters = new();

    /// <summary>Collapse this frame's dynamic movers (<see cref="_dMoverIdx"/>) and event movers
    /// (<see cref="_moverIdx"/>) into coarse per-owner bounding spheres once per frame before shadow views run.</summary>
    private static void BuildMoverClusters()
    {
        float dynMin = Shadows.DynMin.V;
        _moverClusters.DynCount = AggregateMovers(_dMoverIdx, _dMoverCount, dynMin, allowSkinned: false, countNan: true, _moverClusters.Dyn);
        _moverClusters.EvCount = AggregateMovers(_moverIdx, _moverCount, dynMin, allowSkinned: true, countNan: false, _moverClusters.Ev);
    }

    /// <summary>Group qualifying live movers in <paramref name="srcIdx"/> by <see cref="_liveObj"/> into
    /// conservative enclosing spheres in <paramref name="dst"/>. Parts without a valid owner or whose merge
    /// would exceed <see cref="MoverClusterState.MaxClusterRadius"/> emit as standalone spheres.</summary>
    private static int AggregateMovers(int[] srcIdx, int srcCount, float dynMin, bool allowSkinned, bool countNan,
                                       MoverSphere[] dst)
    {
        if (srcCount <= 0) return 0;
        MoverClusterState st = _moverClusters;
        int stamp = st.NextStamp();
        int[] objStamp = st.ObjStamp;
        int[] objCluster = st.ObjCluster;
        int outN = 0;
        for (int q = 0; q < srcCount; q++)
        {
            int m = srcIdx[q];
            float x = _liveCx[m], y = _liveCy[m], z = _liveCz[m], r = _liveR[m];
            if (!float.IsFinite(x + y + z + r))
            {
                if (countNan) _nanMovers++;
                continue;
            }
            // A still scene's tiny matrix movers (flames, swaying lanterns) stay out of dynamic pages and never
            // merge into an owner's sphere; creatures always qualify.
            if (!_liveCreature[m] && (!allowSkinned || !_liveSkinned[m]) && r < dynMin) continue;
            int owner = _liveObj[m];
            if ((uint)(owner - 1) >= (uint)(SceneDb.MaxObjects - 1))
            {
                if (outN < dst.Length) dst[outN++] = new MoverSphere { Center = new Vector3(x, y, z), Radius = r };
                continue;
            }
            if (objStamp[owner] != stamp)
            {
                if (outN < dst.Length)
                {
                    objStamp[owner] = stamp;
                    objCluster[owner] = outN;
                    dst[outN++] = new MoverSphere { Center = new Vector3(x, y, z), Radius = r };
                }
                continue;
            }
            int ci = objCluster[owner];
            ref MoverSphere cur = ref dst[ci];
            float dx = x - cur.Center.X, dy = y - cur.Center.Y, dz = z - cur.Center.Z;
            float d2 = dx * dx + dy * dy + dz * dz;
            float r1 = cur.Radius;
            if (r1 >= r)
            {
                float diff = r1 - r;
                if (d2 <= diff * diff) continue;
            }
            else
            {
                float diff = r - r1;
                if (d2 <= diff * diff)
                {
                    cur.Center = new Vector3(x, y, z);
                    cur.Radius = r;
                    continue;
                }
            }
            float d = MathF.Sqrt(d2);
            float rNew = 0.5f * (d + r1 + r);
            float rPadded = rNew * 1.0001f + 1e-5f;
            if (rPadded <= MoverClusterState.MaxClusterRadius)
            {
                float t = d > 1e-6f ? (rNew - r1) / d : 0f;
                cur.Center = new Vector3(cur.Center.X + dx * t, cur.Center.Y + dy * t, cur.Center.Z + dz * t);
                cur.Radius = rPadded;
            }
            else if (outN < dst.Length)
            {
                dst[outN++] = new MoverSphere { Center = new Vector3(x, y, z), Radius = r };
            }
        }
        return outN;
    }

    /// <summary>The period sums a collect or a refresh leaves behind, and the frame stamp that says the
    /// list is current.</summary>
    private static void Account()
    {
        _liveSum += _liveCount;
        _moverSum += _moverCount;
        _degenSum += AlloyRenderer.CasterDegenerate;
        AlloyRenderer.CasterDegenerate = 0;
        _collectedAt = _frameSeq;
        Array.Copy(_dMoverIdx, _dPrevIdx, _dMoverCount);
        _dPrevCount = _dMoverCount;
        BuildMoverClusters();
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
            AlloyRenderer.CasterProbe(_liveSlot[i], out var lag, out var live,
                                      out bool mx, out bool known, out int feat);
            if (!known) none++;
            if (!mx) continue;
            mxSeen++;
            float dx = lag.X - live.X, dy = lag.Y - live.Y, dz = lag.Z - live.Z;
            bool off = dx * dx + dy * dy + dz * dz > 1f;
            if (off) apart++;
            if (shown >= 4 || (!off && shown >= 2)) continue;
            shown++;
            _log?.Info($"CasterPass: [probe] slot {_liveSlot[i]} record=({lag.X:F2},{lag.Y:F2},{lag.Z:F2}) " +
                       $"node=({live.X:F2},{live.Y:F2},{live.Z:F2}) sphere=({_liveCx[i]:F2},{_liveCy[i]:F2}," +
                       $"{_liveCz[i]:F2}) r={_liveR[i]:F2} feat={feat} known={known}{(off ? "  <-- APART" : "")}");
        }
        _log?.Info($"CasterPass: [probe] {_liveCount} casters, {mxSeen} matrix-class, {apart} placed APART " +
                   $"from their node, {none} with NO RECORD at all");
    }
}
