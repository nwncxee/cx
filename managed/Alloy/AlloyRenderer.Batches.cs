using CX.Alloy.Db;
using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Services.Camera;

namespace CX.Alloy;

/// <summary>BATCH BUILDING. Revalidating every Alloy part against the live scene, routing it to this pass's
/// class, sorting the blended remainder back-to-front, and staging the per-draw records and multidraw
/// commands the issue phase submits. Hot: nothing on this path allocates.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>This pass's draw ORDER, ahead of the staging walk: a tile that started fading leaves the
    /// opaque set for the blended one, the blended run is sorted back-to-front from THIS pass's eye, each
    /// entry carries its alpha, and each opaque class is PARTITIONED on the keyhole dissolve bit -- camera
    /// state the enrollment radix cannot sort. ponytail: insertion sort, O(n^2) in the small blended count.</summary>
    private static int RouteParts(bool prepare = true)
    {
        int n = 0, nb = 0, na = 0;
        bool free = OitPass.OrderFree;
        if (prepare) PrepareVisible();
        bool skipCapturedFall = !_capturing && FluidWater.Active && FluidWater.HasCapturedWaterfalls;
        for (int c = (int)AlloyClass.Opaque; c <= (int)AlloyClass.Cutout; c++)
        {
            int nd = 0;   // _orderTmp is the enrollment radix's scratch, idle during a pass
            int[] list = RouteRange(c, out int from, out int to);
            for (int k = from; k < to; k++)
            {
                if (!RouteLive(list[k], k, out int i, out IntPtr _, out int part, out int objIdx)) continue;
                if (skipCapturedFall && FluidWater.IsCapturedWaterfallSlot(i)) continue;
                bool samp = (k & (ChaseEvery - 1)) == 0;
                long tFade = samp ? FrameZones.Now : 0;
                if (!EvalSolidRoute(i, part, objIdx, free, ref nb, out bool dis, out float _, out float _))
                {
                    if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                    continue;
                }
                if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                if (_oA2c[i] && c == (int)AlloyClass.Cutout) { _a2cTmp[na] = i; _a2cDis[na] = dis; na++; continue; }
                if (dis) { _orderTmp[nd++] = i; continue; }
                _pass[n] = i; _passCls[n] = _oCls[i]; _passAlpha[n] = 1f; _passDis[n] = false; n++;
            }
            for (int d = 0; d < nd; d++)
            { int i = _orderTmp[d]; _pass[n] = i; _passCls[n] = _oCls[i]; _passAlpha[n] = 1f; _passDis[n] = true; n++; }
        }
        // CX-189: the alpha-to-coverage cutouts close the cutout run, after its keyhole tail
        for (int a = 0; a < na; a++)
        { int i = _a2cTmp[a]; _pass[n] = i; _passCls[n] = (byte)AlloyClass.Cutout; _passAlpha[n] = 1f; _passDis[n] = _a2cDis[a]; n++; }
        AuditVisible(n);
        return RouteBlendedAndTail(n, nb, free);
    }

    /// <summary>Evaluates fade, unseen alpha, part alpha, and dissolve state for an opaque/cutout slot,
    /// routing partial-alpha parts into the blended queue. Returns false if culled or moved to blended.</summary>
    private static bool EvalSolidRoute(int i, int part, int objIdx, bool free, ref int nb,
                                       out bool dis, out float fade, out float objAlpha)
    {
        // The fade overlay, and the part's own animated alpha with it: while its tile fades, an opaque
        // or cutout part IS a bucket-8 part -- the engine folds the tile's factor into the part's own
        // alpha for the length of the draw (RenderDrawBucket @0x46d060, bucket 8 only) and draws it
        // blended. So does this pass. Reading the part alpha live here (rather than trusting the class
        // from the last enrollment) is also what keeps a part whose alpha animated below 1 from standing
        // solid for up to an EnrollEvery cadence.
        // #328: the tile term is kept apart -- it is the one alpha term the shadow side refuses on (a
        // part fading by its OWN alpha still casts), and this is the frame's one chase of it.
        fade = SceneDb.PartFade[part];
        // #546: an unexplored tile (fog-of-war ramp at 0) is not drawn at all, as vanilla skips a
        // tile whose fade reached 0 (ProcessTriMeshParts @0x480d40 draws only a positive fade).
        if (fade <= 0f)
        {
            Counters._skipFogTile++;
            _oFading[i] = true;
            objAlpha = 0f; dis = false;
            return false;
        }
        _oFading[i] = fade < 1f;
        // The object's own fade (CNWCObject::FadeObject through SetColorShifting): a creature or
        // placeable the server adds or drops in perception range fades over 2 s, as vanilla's does
        objAlpha = Unseen.Alpha(objIdx, SceneDb.ObjTint[objIdx].W, _oLit[i]);
        if (objAlpha <= 0f) { dis = false; return false; }
        float alpha = SceneDb.PartAlpha[part] * fade * objAlpha;
        dis = alpha >= 1f && DissolvesPart(i, part, ref _stageCounters[0]);
        if (alpha < 1f)
        {
            Counters._ownFade++;
            _blend[nb] = i; _blendAlpha[nb] = alpha;
            _blendKey[nb] = (!free || _oDecal[i] != 0 || SlotSitsOitOut(i)) ? BlendKeyFor(i, part, objIdx) : -1f;
            _blendTie[nb] = BlendTieFor(part);
            nb++;
            return false;
        }
        return true;
    }

    private static int[] OrderRange(int c, out int from, out int to)
    {
        from = _clsStart[c]; to = _clsEnd[c]; return _order;
    }

    /// <summary>Routes Blended (sorted back-to-front / state-ranked under OIT), Water, and Additive classes
    /// starting at <paramref name="n"/> in <c>_pass</c>.</summary>
    private static int RouteBlendedAndTail(int n, int nb, bool free, bool useOrderTail = false)
        => RouteBlendedAndTail(n, nb, free, out _, useOrderTail);

    private static int RouteBlendedAndTail(int n, int nb, bool free, out int dynDecalEnd,
                                           bool useOrderTail = false, bool skipBlendedScan = false,
                                           ulong[]? skipBlendMask = null)
    {
        if (!skipBlendedScan)
        {
            bool skipCapturedFall = !_capturing && FluidWater.Active && FluidWater.HasCapturedWaterfalls;
            int from, to;
            int[] list = useOrderTail ? OrderRange((int)AlloyClass.Blended, out from, out to)
                                      : RouteRange((int)AlloyClass.Blended, out from, out to);
            for (int k = from; k < to; k++)
            {
                int slot = list[k];
                if (skipBlendMask != null && (skipBlendMask[slot >> 6] & (1UL << (slot & 63))) != 0) continue;
                if (skipCapturedFall && FluidWater.IsCapturedWaterfallSlot(slot)) continue;
                if (!RouteLive(slot, k, out int i, out IntPtr _, out int part, out int objIdx)) continue;
                float alpha = LiveAlphaFor(i, part, objIdx);
                if (alpha <= 0f && _oTile[i] != IntPtr.Zero) continue;   // #546
                _blend[nb] = i;
                _blendAlpha[nb] = alpha;
                _blendKey[nb] = (!free || _oDecal[i] != 0 || SlotSitsOitOut(i)) ? BlendKeyFor(i, part, objIdx) : -1f;
                _blendTie[nb] = BlendTieFor(part);
                nb++;
            }
        }
        dynDecalEnd = n;
        if (nb == 1)
        {
            int i = _blend[0];
            _pass[n] = i; _passCls[n] = (byte)AlloyClass.Blended; _passAlpha[n] = _blendAlpha[0];
            _passDis[n] = Dissolves(i, _oTri[i], ref _stageCounters[0]); n++;
            if (_oDecal[i] != 0) dynDecalEnd = n;
        }
        else if (nb > 1)
        {
            if (!free)
            {
                SortBlended(_blend, _blendKey, _blendAlpha, nb, _blendTie);
            }
            else
            {
                // Under order-free OIT, only ground decals and OIT sit-outs need back-to-front sorting;
                // OIT-eligible entries skip BlendKey/SortBlended and order by state rank below.
                int ns = 0, no = 0;
                for (int a = 0; a < nb; a++)
                {
                    if (!float.IsNegative(_blendKey[a]))
                    {
                        _blend[ns] = _blend[a]; _blendKey[ns] = _blendKey[a]; _blendAlpha[ns] = _blendAlpha[a]; _blendTie[ns] = _blendTie[a];
                        ns++;
                    }
                    else
                    {
                        _orderTmp[no] = _blend[a]; _passAlpha[n + no] = _blendAlpha[a];
                        no++;
                    }
                }
                if (ns > 1) SortBlended(_blend, _blendKey, _blendAlpha, ns, _blendTie);
                for (int a = 0; a < no; a++)
                {
                    _blend[ns + a] = _orderTmp[a];
                    _blendAlpha[ns + a] = _passAlpha[n + a];
                }
            }
            // CX-273: the ground decals open the run, back to front among themselves, so the layer's writer draws one
            // contiguous range. CX-190: under OIT the rest is ordered by state, so it batches like the opaque range.
            for (int a = 0; a < nb; a++)
            {
                int i = _blend[a];
                bool dis = Dissolves(i, _oTri[i], ref _stageCounters[0]);
                _sortComp[a] = BlendComp(BlendRank(i, dis, free), a, dis);
            }
            RustHost.P19BatchesSortU64Keys(_sortComp.AsSpan(0, nb), _sortCompWork);
            for (int a = 0; a < nb; a++)
            {
                int from = CompPos(_sortComp[a]);
                int slot = _blend[from];
                _pass[n] = slot; _passCls[n] = (byte)AlloyClass.Blended; _passAlpha[n] = _blendAlpha[from];
                _passDis[n] = CompDis(_sortComp[a]); n++;
                if (_oDecal[slot] != 0) dynDecalEnd = n;
            }
        }
        // #129: water, unsorted. ponytail: a per-part back-to-front sort is skipped because water planes are
        // per-tile, coplanar and depth-writing -- they cannot overlap each other in a way a sort would fix.
        // Add one if a map ever stacks a waterfall sheet in front of a pool.
        {
        int from, to;
        int[] list = useOrderTail ? OrderRange((int)AlloyClass.Water, out from, out to)
                                  : RouteRange((int)AlloyClass.Water, out from, out to);
        for (int k = from; k < to; k++)
        {
            if (!RouteLive(list[k], k, out int i, out IntPtr _, out int part, out int objIdx)) continue;
            float alpha = LiveAlphaFor(i, part, objIdx);
            if (alpha <= 0f && _oTile[i] != IntPtr.Zero) continue;   // #546
            _pass[n] = i; _passCls[n] = (byte)AlloyClass.Water;
            _passAlpha[n] = alpha;
            n++;
        }
        }
        {
        int from, to;
        int[] list = useOrderTail ? OrderRange((int)AlloyClass.Additive, out from, out to)
                                  : RouteRange((int)AlloyClass.Additive, out from, out to);
        for (int k = from; k < to; k++)
        {
            if (!RouteLive(list[k], k, out int i, out IntPtr _, out int part, out int objIdx)) continue;
            // Additive fades too: the engine routes an additive part on a fading tile into bucket 8 like any
            // other, and IterSight suppresses it there, so a glow left at full brightness through a fade
            // would be ours to explain.
            float alpha = LiveAlphaFor(i, part, objIdx);
            if (alpha <= 0f && _oTile[i] != IntPtr.Zero) continue;   // #546
            _pass[n] = i; _passCls[n] = (byte)AlloyClass.Additive;
            _passAlpha[n] = alpha;
            n++;
        }
        }
        return n;
    }

    private const int StaticOcBuckets = 5;
    private const int StaticBlendBucket = 5;
    private const int StaticCacheBuckets = 6;
    private const int MaxFastUncachedStatic = 2048;
    private const int MaxKeyholePermanentDemotes = 1024;
    private const int MaxGpuCullDynCount = 2048;
    private const int StaticDenyCooldown1 = 120;
    private const int StaticDenyPermanent = int.MaxValue;

    private static bool IsStaticCacheCandidate(int i, int objIdx, float fade, float objAlpha)
        => _oDbPart[i] >= 0
        && (SceneDb.ObjFlags[objIdx] & ObjFlag.Static) != 0
        && (SceneDb.ObjFlags[objIdx] & (ObjFlag.Sky | ObjFlag.Creature)) == 0
        && _oBone[i] < 0
        && fade == 1f
        && objAlpha >= 1f
        && !DanglyPrevNow(i)
        && !SlotMoverNow(i, false, false)
        && !CoolingStatic(i, objIdx)
        && (!FluidWater.HasAnyWet || !FluidWater.IsObjectWet(WetRootObj(objIdx)))
        && (!FluidWater.HasAnyBob || !FluidWater.IsObjectBobbing(WetRootObj(objIdx)))
        && ((int)_dData[i].Ext.Ext2.Y >> 4) == 0;

    /// <summary>Escalate a volatile static slot's cache-exclusion backoff (<c>120 -> area-permanent</c>)
    /// so chronically dirty static parts stay on the dynamic route instead of repeatedly nuking the static cache.</summary>
    private static void DemoteStaticSlot(int slot)
    {
        RustDemoteOut d = RustHost.P19BatchesDemoteStaticStep(
            _batchCache.SkipStaticEnroll[slot], _batchCache.SkipStaticStrikes[slot],
            _gate[slot].EnrollGen, _frameSeq);
        _batchCache.SkipStaticEnroll[slot] = d.Enroll;
        _batchCache.SkipStaticStrikes[slot] = d.Strikes;
        _batchCache.SkipStaticUntil[slot] = d.Until;
    }

    /// <summary>Stickily demote a keyhole-touched static slot for the rest of the area so walking under roofs
    /// does not ping-pong the same tiles back into <see cref="BatchCacheSlot.StaticMask"/> after cooldown.</summary>
    private static void DemoteStaticSlotPermanent(int slot)
    {
        _batchCache.SkipStaticEnroll[slot] = _gate[slot].EnrollGen;
        _batchCache.SkipStaticStrikes[slot] = 2;
        _batchCache.SkipStaticUntil[slot] = StaticDenyPermanent;
    }

    // When the deny period expires during a recapture, don't admit a still
    // changing part only to invalidate the whole area on its next edit.
    private static bool CoolingStatic(int slot, int owner)
    {
        int eg = _gate[slot].EnrollGen;
        int curEnroll = _batchCache.SkipStaticEnroll[slot];
        int curUntil = _batchCache.SkipStaticUntil[slot];
        if (curEnroll == eg)
        {
            if (curUntil == 0) return false;
            if (curUntil == StaticDenyPermanent || curUntil > _frameSeq) return true;
        }
        bool needsExpiryCheck = curEnroll == eg && curUntil != 0 && curUntil != StaticDenyPermanent && curUntil <= _frameSeq;
        bool changed = needsExpiryCheck && _batchCache.TrackMain
            && (SceneDb.Parts.MarkAt(_oDbPart[slot]) > _batchCache.LastPart
                || SceneDb.Objects.MarkAt(owner) > _batchCache.LastOwner);
        RustCoolingOut r = RustHost.P19BatchesCoolingStaticStep(
            curEnroll, curUntil, _batchCache.SkipStaticStrikes[slot], eg, _frameSeq, changed);
        _batchCache.SkipStaticEnroll[slot] = r.Enroll;
        _batchCache.SkipStaticUntil[slot] = r.Until;
        _batchCache.SkipStaticStrikes[slot] = r.Strikes;
        return r.Cooling != 0;
    }

    private static void NoteUncachedStatic(int slot, ref int count)
    {
        if (count <= MaxFastUncachedStatic)
        {
            if (count < MaxFastUncachedStatic)
            {
                if (count >= _batchCache.UncachedStaticScratch.Length)
                    Array.Resize(ref _batchCache.UncachedStaticScratch,
                                 Math.Min(MaxFastUncachedStatic, Math.Max(256, _batchCache.UncachedStaticScratch.Length * 2)));
                _batchCache.UncachedStaticScratch[count] = slot;
            }
            count++;
        }
    }

    private static void NoteUncachedStaticBlend(int slot, ref int count)
    {
        if (count <= MaxFastUncachedStatic)
        {
            if (count < MaxFastUncachedStatic)
            {
                if (count >= _batchCache.UncachedStaticBlendScratch.Length)
                    Array.Resize(ref _batchCache.UncachedStaticBlendScratch,
                                 Math.Min(MaxFastUncachedStatic, Math.Max(256, _batchCache.UncachedStaticBlendScratch.Length * 2)));
                _batchCache.UncachedStaticBlendScratch[count] = slot;
            }
            count++;
        }
    }

    /// <summary>Routes Opaque..Cutout slots into 5 sub-buckets (0: Opaque !dis, 1: Opaque dis,
    /// 2: Cutout !dis !a2c, 3: Cutout dis !a2c, 4: Cutout a2c) and, under <see cref="OitPass.OrderFree"/>,
    /// static OIT-eligible Blended slots (including permanent <c>PartAlpha &lt; 1f</c> static parts) into bucket 5,
    /// separating static-settled candidates from dynamic/unstable slots so static buckets can be snapshotted and reused.
    /// When <paramref name="fullAreaStatic"/> is true (GPU culling active), static candidates are walked across the
    /// entire area order rather than the CPU frustum so the cached static buckets stay camera-decoupled while panning.</summary>
    private static int RoutePartsForStaticCache(Span<int> staticFrom, Span<int> staticTo,
                                                Span<int> dynFrom, Span<int> dynTo,
                                                out int uncachedStaticCount,
                                                out int uncachedStaticBlendCount,
                                                out int dynDecalEnd,
                                                out long staticBlendOwnFade,
                                                bool fullAreaStatic = false,
                                                bool gpuCull = false)
    {
        int nb = 0;
        uncachedStaticCount = 0;
        uncachedStaticBlendCount = 0;
        staticBlendOwnFade = 0;
        bool free = OitPass.OrderFree;
        bool skipDynFrustum = gpuCull && fullAreaStatic && _dynN <= MaxGpuCullDynCount;
        bool skipCapturedFall = !_capturing && FluidWater.Active && FluidWater.HasCapturedWaterfalls;
        Span<int> sc = stackalloc int[StaticCacheBuckets];
        Span<int> dc = stackalloc int[StaticOcBuckets];
        for (int c = (int)AlloyClass.Opaque; c <= (int)AlloyClass.Cutout; c++)
        {
            if (fullAreaStatic)
            {
                int from = _clsStart[c], to = _clsEnd[c];
                for (int k = from; k < to; k++)
                {
                    int i = _order[k];
                    if (_oTri[i] == IntPtr.Zero) continue;
                    if (skipCapturedFall && FluidWater.IsCapturedWaterfallSlot(i)) continue;
                    int part = _oDbPart[i];
                    if (part < 0) continue;
                    DbId obj = SceneDb.PartObj[part];
                    int objIdx = obj.Index;
                    bool validObj = SceneDb.Objects.Valid(obj);
                    bool nonMover = validObj && (SceneDb.ObjFlags[objIdx] & ObjFlag.Static) != 0;
                    if (!validObj || SceneDb.ObjScene[objIdx].Value != _dbPassScene.Value)
                    {
                        if (nonMover) NoteUncachedStatic(i, ref uncachedStaticCount);
                        Counters._skipForeignScene++; SetCastOk(i, false); continue;
                    }
                    if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[objIdx]))
                    {
                        if (nonMover) NoteUncachedStatic(i, ref uncachedStaticCount);
                        Counters._skipLod++; SetCastOk(i, false); continue;
                    }
                    bool isStaticObj = nonMover && (SceneDb.ObjFlags[objIdx] & ObjFlag.Sky) == 0;
                    if (!isStaticObj)
                    {
                        if (nonMover) NoteUncachedStatic(i, ref uncachedStaticCount);
                        if (!skipDynFrustum && !RouteWanted(i)) continue;
                        if (!EvalSolidRoute(i, part, objIdx, free, ref nb, out bool dynDis, out _, out _)) continue;
                        bool dynA2c = c == (int)AlloyClass.Cutout && _oA2c[i];
                        int db = c == (int)AlloyClass.Opaque ? (dynDis ? 1 : 0) : dynA2c ? 4 : (dynDis ? 3 : 2);
                        int didx = dc[db]++;
                        _batchCache.DynRanks[db][didx] = i;
                        if (dynA2c) _batchCache.DynA2cDis[didx] = dynDis;
                        continue;
                    }
                    float fade = SceneDb.PartFade[part];
                    if (fade <= 0f) { NoteUncachedStatic(i, ref uncachedStaticCount); Counters._skipFogTile++; _oFading[i] = true; continue; }
                    _oFading[i] = fade < 1f;
                    float objAlpha = Unseen.Alpha(objIdx, SceneDb.ObjTint[objIdx].W, _oLit[i]);
                    if (objAlpha <= 0f) { NoteUncachedStatic(i, ref uncachedStaticCount); continue; }
                    float partAlpha = SceneDb.PartAlpha[part];
                    float alpha = partAlpha * fade * objAlpha;
                    if (alpha < 1f)
                    {
                        if (free && _oDecal[i] == 0 && !SlotSitsOitOut(i) && partAlpha > 0f
                            && IsStaticCacheCandidate(i, objIdx, fade, objAlpha))
                        {
                            bool bDis = DissolvesPart(i, part, ref _stageCounters[0]);
                            if (!bDis || uncachedStaticCount >= MaxKeyholePermanentDemotes)
                            {
                                Counters._ownFade++;
                                staticBlendOwnFade++;
                                int bIdx = sc[StaticBlendBucket]++;
                                _batchCache.StaticRanks[StaticBlendBucket][bIdx] = i;
                                _batchCache.StaticBlendAlpha[bIdx] = alpha;
                                _batchCache.StaticBlendDis[bIdx] = bDis;
                                continue;
                            }
                        }
                        NoteUncachedStatic(i, ref uncachedStaticCount);
                        if (!RouteWanted(i)) continue;
                        Counters._ownFade++;
                        _blend[nb] = i; _blendAlpha[nb] = alpha;
                        _blendKey[nb] = (!free || _oDecal[i] != 0 || SlotSitsOitOut(i)) ? BlendKeyFor(i, part, objIdx) : -1f;
                        _blendTie[nb] = BlendTieFor(part);
                        nb++;
                        continue;
                    }
                    bool dis = DissolvesPart(i, part, ref _stageCounters[0]);
                    bool a2c = c == (int)AlloyClass.Cutout && _oA2c[i];
                    int b = c == (int)AlloyClass.Opaque ? (dis ? 1 : 0) : a2c ? 4 : (dis ? 3 : 2);
                    if (IsStaticCacheCandidate(i, objIdx, fade, objAlpha)
                        && (!dis || uncachedStaticCount >= MaxKeyholePermanentDemotes))
                    {
                        int idx = sc[b]++;
                        _batchCache.StaticRanks[b][idx] = i;
                        if (a2c) _batchCache.StaticA2cDis[idx] = dis;
                    }
                    else
                    {
                        NoteUncachedStatic(i, ref uncachedStaticCount);
                        if ((skipDynFrustum && (_dynN + uncachedStaticCount) <= MaxGpuCullDynCount) || RouteWanted(i))
                        {
                            int idx = dc[b]++;
                            _batchCache.DynRanks[b][idx] = i;
                            if (a2c) _batchCache.DynA2cDis[idx] = dis;
                        }
                    }
                }
                continue;
            }
            int[] list = RouteRange(c, out int rfrom, out int rto);
            for (int k = rfrom; k < rto; k++)
            {
                if (!RouteLive(list[k], k, out int i, out IntPtr _, out int part, out int objIdx)) continue;
                if (skipCapturedFall && FluidWater.IsCapturedWaterfallSlot(i)) continue;
                bool samp = (k & (ChaseEvery - 1)) == 0;
                long tFade = samp ? FrameZones.Now : 0;
                if (!EvalSolidRoute(i, part, objIdx, free, ref nb, out bool dis, out float fade, out float objAlpha))
                {
                    if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                    continue;
                }
                if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                bool a2c = c == (int)AlloyClass.Cutout && _oA2c[i];
                int b = c == (int)AlloyClass.Opaque ? (dis ? 1 : 0) : a2c ? 4 : (dis ? 3 : 2);
                if (IsStaticCacheCandidate(i, objIdx, fade, objAlpha))
                {
                    int idx = sc[b]++;
                    _batchCache.StaticRanks[b][idx] = i;
                    if (a2c) _batchCache.StaticA2cDis[idx] = dis;
                }
                else
                {
                    int idx = dc[b]++;
                    _batchCache.DynRanks[b][idx] = i;
                    if (a2c) _batchCache.DynA2cDis[idx] = dis;
                }
            }
        }
        if (free)
        {
            if (fullAreaStatic)
            {
                int from = _clsStart[(int)AlloyClass.Blended], to = _clsEnd[(int)AlloyClass.Blended];
                for (int k = from; k < to; k++)
                {
                    int i = _order[k];
                    if (_oTri[i] == IntPtr.Zero) continue;
                    if (skipCapturedFall && FluidWater.IsCapturedWaterfallSlot(i)) continue;
                    int part = _oDbPart[i];
                    if (part < 0) continue;
                    DbId obj = SceneDb.PartObj[part];
                    int objIdx = obj.Index;
                    bool validObj = SceneDb.Objects.Valid(obj);
                    bool nonMover = validObj && (SceneDb.ObjFlags[objIdx] & ObjFlag.Static) != 0;
                    if (!validObj || SceneDb.ObjScene[objIdx].Value != _dbPassScene.Value)
                    {
                        if (nonMover) NoteUncachedStaticBlend(i, ref uncachedStaticBlendCount);
                        Counters._skipForeignScene++; SetCastOk(i, false); continue;
                    }
                    if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[objIdx]))
                    {
                        if (nonMover) NoteUncachedStaticBlend(i, ref uncachedStaticBlendCount);
                        Counters._skipLod++; SetCastOk(i, false); continue;
                    }
                    bool isStaticObj = nonMover && (SceneDb.ObjFlags[objIdx] & ObjFlag.Sky) == 0;
                    if (!isStaticObj)
                    {
                        if (nonMover) NoteUncachedStaticBlend(i, ref uncachedStaticBlendCount);
                        if (!RouteWanted(i)) continue;
                        float alpha = LiveAlphaFor(i, part, objIdx);
                        if (alpha <= 0f && _oTile[i] != IntPtr.Zero) continue;
                        _blend[nb] = i; _blendAlpha[nb] = alpha;
                        _blendKey[nb] = (_oDecal[i] != 0 || SlotSitsOitOut(i)) ? BlendKeyFor(i, part, objIdx) : -1f;
                        _blendTie[nb] = BlendTieFor(part);
                        nb++;
                        continue;
                    }
                    float fade = SceneDb.PartFade[part];
                    float objAlpha = Unseen.Alpha(objIdx, SceneDb.ObjTint[objIdx].W, _oLit[i]);
                    float partAlpha = SceneDb.PartAlpha[part];
                    float bAlpha = partAlpha * fade * objAlpha;
                    if (bAlpha <= 0f && _oTile[i] != IntPtr.Zero)
                    {
                        NoteUncachedStaticBlend(i, ref uncachedStaticBlendCount);
                        continue;
                    }
                    if (_oDecal[i] == 0 && !SlotSitsOitOut(i) && partAlpha > 0f
                        && IsStaticCacheCandidate(i, objIdx, fade, objAlpha))
                    {
                        bool bDis = DissolvesPart(i, part, ref _stageCounters[0]);
                        if (!bDis || uncachedStaticBlendCount >= MaxKeyholePermanentDemotes)
                        {
                            int bIdx = sc[StaticBlendBucket]++;
                            _batchCache.StaticRanks[StaticBlendBucket][bIdx] = i;
                            _batchCache.StaticBlendAlpha[bIdx] = bAlpha;
                            _batchCache.StaticBlendDis[bIdx] = bDis;
                            continue;
                        }
                    }
                    NoteUncachedStaticBlend(i, ref uncachedStaticBlendCount);
                    if (!RouteWanted(i)) continue;
                    _blend[nb] = i; _blendAlpha[nb] = bAlpha;
                    _blendKey[nb] = (_oDecal[i] != 0 || SlotSitsOitOut(i)) ? BlendKeyFor(i, part, objIdx) : -1f;
                    _blendTie[nb] = BlendTieFor(part);
                    nb++;
                }
            }
            else
            {
                int[] list = RouteRange((int)AlloyClass.Blended, out int bfrom, out int bto);
                for (int k = bfrom; k < bto; k++)
                {
                    if (!RouteLive(list[k], k, out int i, out IntPtr _, out int part, out int objIdx)) continue;
                    if (skipCapturedFall && FluidWater.IsCapturedWaterfallSlot(i)) continue;
                    float fade = SceneDb.PartFade[part];
                    float objAlpha = Unseen.Alpha(objIdx, SceneDb.ObjTint[objIdx].W, _oLit[i]);
                    float partAlpha = SceneDb.PartAlpha[part];
                    float bAlpha = partAlpha * fade * objAlpha;
                    if (bAlpha <= 0f && _oTile[i] != IntPtr.Zero) continue;
                    if (_oDecal[i] == 0 && !SlotSitsOitOut(i) && partAlpha > 0f
                        && IsStaticCacheCandidate(i, objIdx, fade, objAlpha))
                    {
                        bool bDis = DissolvesPart(i, part, ref _stageCounters[0]);
                        int bIdx = sc[StaticBlendBucket]++;
                        _batchCache.StaticRanks[StaticBlendBucket][bIdx] = i;
                        _batchCache.StaticBlendAlpha[bIdx] = bAlpha;
                        _batchCache.StaticBlendDis[bIdx] = bDis;
                        continue;
                    }
                    _blend[nb] = i; _blendAlpha[nb] = bAlpha;
                    _blendKey[nb] = (_oDecal[i] != 0 || SlotSitsOitOut(i)) ? BlendKeyFor(i, part, objIdx) : -1f;
                    _blendTie[nb] = BlendTieFor(part);
                    nb++;
                }
            }
        }
        int p = 0;
        for (int b = 0; b < StaticOcBuckets; b++)
        {
            byte cls = b < 2 ? (byte)AlloyClass.Opaque : (byte)AlloyClass.Cutout;
            bool fixedDis = (b & 1) != 0;
            staticFrom[b] = p;
            int sn = sc[b];
            if (sn > 0)
            {
                Array.Copy(_batchCache.StaticRanks[b], 0, _pass, p, sn);
                for (int j = 0; j < sn; j++)
                {
                    _passCls[p + j] = cls;
                    _passAlpha[p + j] = 1f;
                    _passDis[p + j] = b == 4 ? _batchCache.StaticA2cDis[j] : fixedDis;
                }
                p += sn;
            }
            staticTo[b] = p;
            dynFrom[b] = p;
            int dn = dc[b];
            if (dn > 0)
            {
                Array.Copy(_batchCache.DynRanks[b], 0, _pass, p, dn);
                for (int j = 0; j < dn; j++)
                {
                    _passCls[p + j] = cls;
                    _passAlpha[p + j] = 1f;
                    _passDis[p + j] = b == 4 ? _batchCache.DynA2cDis[j] : fixedDis;
                }
                p += dn;
            }
            dynTo[b] = p;
        }
        if (!fullAreaStatic) AuditVisible(p);
        staticFrom[StaticBlendBucket] = p;
        int sbn = sc[StaticBlendBucket];
        if (sbn == 1)
        {
            _pass[p] = _batchCache.StaticRanks[StaticBlendBucket][0];
            _passCls[p] = (byte)AlloyClass.Blended;
            _passAlpha[p] = _batchCache.StaticBlendAlpha[0];
            _passDis[p] = _batchCache.StaticBlendDis[0];
            p++;
        }
        else if (sbn > 1)
        {
            int[] sbr = _batchCache.StaticRanks[StaticBlendBucket];
            float[] sba = _batchCache.StaticBlendAlpha;
            bool[] sbd = _batchCache.StaticBlendDis;
            for (int j = 0; j < sbn; j++)
                _sortComp[j] = BlendComp(BlendRank(sbr[j], sbd[j], free: true), j, sbd[j]);
            RustHost.P19BatchesSortU64Keys(_sortComp.AsSpan(0, sbn), _sortCompWork);
            for (int j = 0; j < sbn; j++)
            {
                int src = CompPos(_sortComp[j]);
                _pass[p] = sbr[src];
                _passCls[p] = (byte)AlloyClass.Blended;
                _passAlpha[p] = sba[src];
                _passDis[p] = CompDis(_sortComp[j]);
                p++;
            }
        }
        staticTo[StaticBlendBucket] = p;
        return RouteBlendedAndTail(p, nb, free, out dynDecalEnd, useOrderTail: false, skipBlendedScan: free);
    }

    /// <summary>Still-camera / GPU-cull fast route: skips slots present in <paramref name="c"/>'s verified static
    /// buckets, walking only movers and the tiny set of uncached static slots when <see cref="BatchCacheSlot.UseDynFastRoute"/>
    /// holds, and routing dynamic/unstable slots into <c>_pass[0..dynRouted)</c>.</summary>
    private static int RoutePartsFromCache(BatchCacheSlot c, Span<int> dynFrom, Span<int> dynTo,
                                           out int dynOcCount, bool skipVis = false, bool gpuCull = false)
        => RoutePartsFromCache(c, dynFrom, dynTo, out dynOcCount, out _, skipVis, gpuCull);

    private static int RoutePartsFromCache(BatchCacheSlot c, Span<int> dynFrom, Span<int> dynTo,
                                           out int dynOcCount, out int dynDecalEnd,
                                           bool skipVis = false, bool gpuCull = false)
    {
        int nb = 0;
        bool free = OitPass.OrderFree;
        bool skipBlendedScan = false;
        Span<int> dc = stackalloc int[StaticOcBuckets];
        if (c.FullAreaStatic && c.UseDynFastRoute)
        {
            int[] dyn = _dynList;
            int dynN = _dynN;
            int[] uc = c.UncachedStaticOc;
            int ucN = c.UncachedStaticOcCount;
            // When GPU culling is active and Dyn[0..4] is bounded, skip CPU frustum-culling of Dyn[0..4]
            // so camera pans never shift Static[1..4] offsets or trigger 150-265 KB cull-source re-uploads.
            bool skipDynFrustum = gpuCull && (dynN + ucN) <= MaxGpuCullDynCount;
            int di = 0, ui = 0, seq = 0;
            for (int cl = (int)AlloyClass.Opaque; cl <= (int)AlloyClass.Cutout; cl++)
            {
                int clsEnd = _clsEnd[cl];
                if (ucN == 0)
                {
                    for (; di < dynN; di++)
                    {
                        int slot = dyn[di];
                        if (_orderRank[slot] >= clsEnd) break;
                        int k = seq++;
                        if (!RouteLive(slot, k, out int i, out IntPtr _, out int part, out int objIdx, skipFrustum: skipDynFrustum)) continue;
                        bool samp = (k & (ChaseEvery - 1)) == 0;
                        long tFade = samp ? FrameZones.Now : 0;
                        if (!EvalSolidRoute(i, part, objIdx, free, ref nb, out bool dis, out float _, out float _))
                        {
                            if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                            continue;
                        }
                        if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                        bool a2c = cl == (int)AlloyClass.Cutout && _oA2c[i];
                        int b = cl == (int)AlloyClass.Opaque ? (dis ? 1 : 0) : a2c ? 4 : (dis ? 3 : 2);
                        int idx = dc[b]++;
                        _batchCache.DynRanks[b][idx] = i;
                        if (a2c) _batchCache.DynA2cDis[idx] = dis;
                    }
                }
                else
                {
                    while (true)
                    {
                        int dRank = di < dynN ? _orderRank[dyn[di]] : int.MaxValue;
                        int uRank = ui < ucN ? _orderRank[uc[ui]] : int.MaxValue;
                        int slot;
                        if (dRank < clsEnd && dRank <= uRank) slot = dyn[di++];
                        else if (uRank < clsEnd) slot = uc[ui++];
                        else break;
                        int k = seq++;
                        if (!RouteLive(slot, k, out int i, out IntPtr _, out int part, out int objIdx, skipFrustum: skipDynFrustum)) continue;
                        bool samp = (k & (ChaseEvery - 1)) == 0;
                        long tFade = samp ? FrameZones.Now : 0;
                        if (!EvalSolidRoute(i, part, objIdx, free, ref nb, out bool dis, out float _, out float _))
                        {
                            if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                            continue;
                        }
                        if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                        bool a2c = cl == (int)AlloyClass.Cutout && _oA2c[i];
                        int b = cl == (int)AlloyClass.Opaque ? (dis ? 1 : 0) : a2c ? 4 : (dis ? 3 : 2);
                        int idx = dc[b]++;
                        _batchCache.DynRanks[b][idx] = i;
                        if (a2c) _batchCache.DynA2cDis[idx] = dis;
                    }
                }
            }
            if (c.HasStaticBlend && c.UseBlendFastRoute)
            {
                skipBlendedScan = true;
                int blendEnd = _clsEnd[(int)AlloyClass.Blended];
                int[] ucb = c.UncachedStaticBlend;
                int ucbN = c.UncachedStaticBlendCount;
                int ubi = 0;
                while (true)
                {
                    int dRank = di < dynN ? _orderRank[dyn[di]] : int.MaxValue;
                    int uRank = ubi < ucbN ? _orderRank[ucb[ubi]] : int.MaxValue;
                    int slot;
                    if (dRank < blendEnd && dRank <= uRank) slot = dyn[di++];
                    else if (uRank < blendEnd) slot = ucb[ubi++];
                    else break;
                    if (!RouteLive(slot, seq++, out int i, out IntPtr _, out int part, out int objIdx)) continue;
                    float alpha = LiveAlphaFor(i, part, objIdx);
                    if (alpha <= 0f && _oTile[i] != IntPtr.Zero) continue;
                    _blend[nb] = i; _blendAlpha[nb] = alpha;
                    _blendKey[nb] = (!free || _oDecal[i] != 0 || SlotSitsOitOut(i)) ? BlendKeyFor(i, part, objIdx) : -1f;
                    _blendTie[nb] = BlendTieFor(part);
                    nb++;
                }
            }
        }
        else
        {
            ulong[] mask = c.StaticMask;
            for (int cl = (int)AlloyClass.Opaque; cl <= (int)AlloyClass.Cutout; cl++)
            {
                int[] list = RouteRange(cl, out int from, out int to);
                for (int k = from; k < to; k++)
                {
                    int slot = list[k];
                    if ((mask[slot >> 6] & (1UL << (slot & 63))) != 0) continue;
                    if (!RouteLive(slot, k, out int i, out IntPtr _, out int part, out int objIdx)) continue;
                    bool samp = (k & (ChaseEvery - 1)) == 0;
                    long tFade = samp ? FrameZones.Now : 0;
                    if (!EvalSolidRoute(i, part, objIdx, free, ref nb, out bool dis, out float _, out float _))
                    {
                        if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                        continue;
                    }
                    if (samp) FrameZones.AddSampled(FrameZones.Zone.Fade, tFade, ChaseEvery);
                    bool a2c = cl == (int)AlloyClass.Cutout && _oA2c[i];
                    int b = cl == (int)AlloyClass.Opaque ? (dis ? 1 : 0) : a2c ? 4 : (dis ? 3 : 2);
                    int idx = dc[b]++;
                    _batchCache.DynRanks[b][idx] = i;
                    if (a2c) _batchCache.DynA2cDis[idx] = dis;
                }
            }
        }
        int p = 0;
        for (int b = 0; b < StaticOcBuckets; b++)
        {
            byte cls = b < 2 ? (byte)AlloyClass.Opaque : (byte)AlloyClass.Cutout;
            bool fixedDis = (b & 1) != 0;
            dynFrom[b] = p;
            int dn = dc[b];
            if (dn > 0)
            {
                Array.Copy(_batchCache.DynRanks[b], 0, _pass, p, dn);
                for (int j = 0; j < dn; j++)
                {
                    _passCls[p + j] = cls;
                    _passAlpha[p + j] = 1f;
                    _passDis[p + j] = b == 4 ? _batchCache.DynA2cDis[j] : fixedDis;
                }
                p += dn;
            }
            dynTo[b] = p;
        }
        dynOcCount = p;
        if (!c.FullAreaStatic)
        {
            if (c.StaticOcCount > 0)
                Array.Copy(c.StaticOcSlots, 0, _pass, p, c.StaticOcCount);
            AuditVisible(p + c.StaticOcCount);
        }
        return RouteBlendedAndTail(p, nb, free, out dynDecalEnd, useOrderTail: skipVis,
                                   skipBlendedScan: skipBlendedScan,
                                   skipBlendMask: c.HasStaticBlend && !skipBlendedScan ? c.StaticMask : null);
    }

    /// <summary>The route-time validation contract, shared by all four class runs -- resolve the ordered slot,
    /// skip a vacated one, and REVOKE a failed identity, so every dereference the frame makes from here on
    /// sits behind one verdict and the staging walk does not re-check. Behind the FRUSTUM GATE too: a slot
    /// this pass cannot see keeps last frame's record untouched (see <see cref="RouteWanted"/>).</summary>
    private static bool RouteLive(int slot, int k, out int i, out IntPtr tri, out int part, out int objIdx,
                                  bool skipFrustum = false)
    {
        // The Route sample -- taken on the slots the gate rejects, which is the walk's O(world) half
        bool samp = (k & (ChaseEvery - 1)) == 0;
        long t0 = samp ? FrameZones.Now : 0;
        i = slot;
        tri = _oTri[i];
        if (tri == IntPtr.Zero || (!skipFrustum && !RouteWanted(i)))
        {
            if (samp) FrameZones.AddSampled(FrameZones.Zone.Route, t0, ChaseEvery);
            part = -1; objIdx = -1;
            return false;
        }
        // The draw order is one table over every slot, so a world pass would otherwise walk every GUI panel's
        // controls too (measured: 405 of 1830). They all fail the frustum, so this costs work rather than
        // correctness -- but it is work every frame, and the scene is the cheapest possible test. Read live
        // rather than cached at seat time: an object can be re-parented between scenes.
        // CX-188: both verdicts off ONE object chase. They were a function each, and each re-read
        // _oDbPart[i], re-loaded SceneDb.PartObj[part] and re-asked DbTable.Valid for the same object: six
        // dependent loads at a scattered index per routed candidate where four answer the pair.
        part = _oDbPart[i];
        DbId obj = SceneDb.PartObj[part];
        objIdx = obj.Index;
        if (!SceneDb.Objects.Valid(obj) || SceneDb.ObjScene[objIdx].Value != _dbPassScene.Value)
        { Counters._skipForeignScene++; SetCastOk(i, false); return false; }
        // CX-120: ...and the part's LOD ALTERNATE, 0 meaning "in every alternate".
        byte tree = SceneDb.PartLodTree[part];
        if (SceneDb.LodHidden(tree, SceneDb.ObjLodShown[objIdx]))
        { Counters._skipLod++; SetCastOk(i, false); return false; }
        if (samp) FrameZones.AddSampled(FrameZones.Zone.Ident, t0, ChaseEvery);
        return true;
    }

    /// <summary>The cull's source list, one <see cref="CullPass.SrcUints"/>-uint record per DRAW of this pass,
    /// staged beside <c>_dCount/_dOff/_dBase/_dSlot</c> by the walk that already writes them: the draw's batch
    /// and that batch's output base are both known at this store, because the cut has just placed the draw.
    /// The four draw-args columns stay on the CPU -- <c>/alloy cull 0</c> falls back to CPU pointers.</summary>
    private static readonly CullSrcRec[] _dSrc = new CullSrcRec[MaxOwned];

    /// <summary>Monotonic revision incremented when <see cref="_dSrc"/> contents or draw count change;
    /// <see cref="_dSrcDirtyStart"/> gives the lowest index that may differ from the previous revision.</summary>
    internal static int _dSrcVersion;
    internal static int _dSrcDirtyStart;

    private static bool SameCullSrcRec(in CullSrcRec a, in CullSrcRec b)
        => a.IndexCount == b.IndexCount && a.FirstIndex == b.FirstIndex && a.BaseVertex == b.BaseVertex
        && a.Slot == b.Slot && a.Batch == b.Batch && a.OutBase == b.OutBase
        && a.IndexCount1 == b.IndexCount1 && a.FirstIndex1 == b.FirstIndex1
        && a.IndexCount2 == b.IndexCount2 && a.FirstIndex2 == b.FirstIndex2;

    /// <summary>Off-device: the sort really is back-to-front, really is stable, and really carries each
    /// entry's alpha with its index -- a permutation that lost the alpha pairing would draw every blended
    /// part at its neighbour's transparency, which reads as "the sort is wrong" and is not.</summary>
    private static bool SortSelfCheck(ExtenderLog log)
    {
        int[] idx = { 10, 11, 12, 13 };
        float[] key = { 1f, 9f, 5f, 9f }, alpha = { 0.1f, 0.2f, 0.3f, 0.4f };
        SortBlended(idx, key, alpha, 4);
        bool ok = idx[0] == 11 && idx[1] == 13 && idx[2] == 12 && idx[3] == 10   // stable within the 9f tie
                  && key[0] == 9f && key[1] == 9f && key[2] == 5f && key[3] == 1f
                  && alpha[0] == 0.2f && alpha[1] == 0.4f && alpha[2] == 0.3f && alpha[3] == 0.1f;
        // ...and past InsertionMax, the keyed path: 40 entries keyed a % 5, so the expected order is key 4's
        // entries 4, 9, .. 39, then key 3's 3, 8, .. 38, and so on -- each tie in its original order.
        const int N = 40;
        int[] bi = new int[N]; float[] bk = new float[N], ba = new float[N];
        for (int a = 0; a < N; a++) { bi[a] = 100 + a; bk[a] = a % 5; ba[a] = a * 0.01f; }
        SortBlended(bi, bk, ba, N);
        for (int r = 0; r < N; r++)
        {
            int want = (4 - r / 8) + 5 * (r % 8);
            ok &= bi[r] == 100 + want && bk[r] == want % 5 && ba[r] == want * 0.01f;
        }
        // Equal-distance sibling parts (e.g. face th=0 + hair layers th=1..9 on one head) order by ascending
        // (TransparencyHint, part) even when free-list slot recycling hands them to the sort scrambled.
        int[] ti = { 42, 103, 512, 200 };
        float[] tk = { 9f, 9f, 9f, 9f }, ta = { 0.9f, 0.2f, 1.0f, 0.5f };
        uint[] tt = { BlendTieOf(9, 19), BlendTieOf(1, 11), BlendTieOf(0, 10), BlendTieOf(1, 12) };
        SortBlended(ti, tk, ta, 4, tt);
        ok &= ti[0] == 512 && ti[1] == 103 && ti[2] == 200 && ti[3] == 42
              && ta[0] == 1.0f && ta[1] == 0.2f && ta[2] == 0.5f && ta[3] == 0.9f;
        uint[] bt = new uint[N];
        for (int a = 0; a < N; a++)
        {
            bi[a] = 200 + a; bk[a] = a % 4; ba[a] = a * 0.01f;
            bt[a] = BlendTieOf(9 - (a / 4), 100 - a);
        }
        SortBlended(bi, bk, ba, N, bt);
        for (int r = 1; r < N; r++)
            ok &= bk[r - 1] > bk[r] || (bk[r - 1] == bk[r] && bt[r - 1] <= bt[r]);
        if (!ok) log.Info("AlloyRenderer.SortSelfCheck: FAILED -- the blended order is not back-to-front");
        return ok;
    }

    /// <summary>Off-device: which blended draws carry an OIT object id, the run's order above distance in both modes,
    /// and the ghost curve. Oracle: hand-written rows, and the expected permutation of a run spelled out by hand.</summary>
    private static bool OitOrderSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.OitOrderSelfCheck");
        check.Expect(OitGrouped(objAlpha: 0.5f, decal: false, wash: 0), "a ghosted creature's part carries its object");
        check.Expect(OitGrouped(objAlpha: 0.999f, decal: false, wash: 0), "...however slightly it is faded");
        check.Expect(!OitGrouped(objAlpha: 1f, decal: false, wash: 0),
                     "a blended material on an unfaded object, creature or static, composites every layer");
        check.Expect(OitGrouped(objAlpha: 1f, decal: true, wash: WashWhole), "a ground decal keeps its object");
        check.Expect(OitGrouped(objAlpha: 1f, decal: false, wash: WashSplit), "a split wash's rest keeps its object");
        check.Expect(OitGrouped(objAlpha: 1f, decal: false, wash: WashBody), "a blended body's rest keeps its object");
        check.Expect(OitGrouped(objAlpha: 1f, decal: false, wash: WashFoliage), "a foliage body's rest keeps its object");
        check.Expect(!OitGrouped(objAlpha: 1f, decal: false, wash: WashWhole), "a whole wash on a fading tile does not");
        check.Expect(GhostCurve(0.5f, 2f) == 0.75f && GhostCurve(0.25f, 1f) == 0.25f,
                     "a ghost draws as n layers of itself: half at two layers is three quarters, one layer is unchanged");
        check.Expect(GhostCurve(0f, 1.5f) == 0f && GhostCurve(1f, 1.5f) == 1f,
                     "fully invisible stays invisible and opaque stays opaque, so a fade has no step");

        // Positions are the back-to-front order; gob is an object index + 1. Entry 9 holds the widest terms.
        (bool decal, bool oitOut, int gob, bool dis, int rank)[] run =
        {
            (false, false, 0, false, 50), (true, false, 0, false, 900), (false, true, 0, false, 10),
            (false, false, 0, false, 20), (false, false, 7, false, 5), (true, false, 0, false, 3),
            (false, false, 0, true, 1), (false, true, 0, false, 400), (false, false, 7, false, 2),
            (false, false, SceneDb.MaxObjects, true, MaxOwned - 1),
        };
        string Order(bool free)
        {
            var comp = new ulong[run.Length];
            for (int a = 0; a < run.Length; a++)
                comp[a] = BlendComp(BlendRankOf(run[a].decal, free, run[a].oitOut, run[a].gob, run[a].dis, run[a].rank),
                                    a, run[a].dis);
            Array.Sort(comp);
            var s = new System.Text.StringBuilder();
            foreach (ulong c in comp) s.Append(CompPos(c)).Append(CompDis(c) ? "d " : " ");
            return s.ToString().TrimEnd();
        }
        string oit = Order(free: true), sorted = Order(free: false);
        check.Expect(oit == "1 5 3 0 6d 8 4 9d 2 7",
                     $"order-free: decals back to front, then object, keyhole bit and rank, then OIT's sit-outs back to front (got {oit})");
        check.Expect(sorted == "1 5 0 2 3 4 6d 7 8 9d", $"sorted: decals back to front, then the rest back to front (got {sorted})");
        ulong last = BlendComp(BlendRankOf(false, true, false, 0, false, 5), MaxOwned - 1, true);
        check.Expect(CompPos(last) == MaxOwned - 1 && CompDis(last)
                     && last < BlendComp(BlendRankOf(false, true, false, 0, false, 6), 0, false),
                     "the last run position and its keyhole bit fit under the rank");
        int maxState = OitStateRankOf(7, lit: true, noCull: true, vao: 3, feat: 2047);
        check.Expect(maxState == (1 << SlotBits) - 1
                     && OitStateRankOf(0, lit: false, noCull: false, vao: 0, feat: 0) == 0
                     && OitStateRankOf(0, lit: true, noCull: false, vao: 3, feat: 100)
                        < OitStateRankOf(0, lit: true, noCull: true, vao: 0, feat: 0)
                     && OitStateRankOf(4, lit: true, noCull: false, vao: 3, feat: 10)
                        < OitStateRankOf(0, lit: true, noCull: false, vao: 0, feat: 11)
                     && OitStateRankOf(WashBody, lit: true, noCull: false, vao: 0, feat: 0)
                        < OitStateRankOf(WashFoliage, lit: true, noCull: false, vao: 0, feat: 0),
                     "OIT state rank fits in SlotBits and orders lit > noCull > feat > vao > wash");
        return check.Ok;
    }

    /// <summary>Off-device: the middle radix digit's buckets and the rank of its two bits. A key wider than
    /// <see cref="_sortCount"/> throws out of the enrollment sweep; a wrong RANK costs nothing visible, only
    /// one more lighting-rig re-send per class forever. The width is asserted against the array itself rather
    /// than against the constant it was sized from.</summary>
    private static bool CullSortSelfCheck(ExtenderLog log)
    {
        int unlitCulled = SortKeyOf(false, false, 0), unlitFree = SortKeyOf(true, false, MaxVdos - 1);
        int litCulled = SortKeyOf(false, true, 0), litMax = SortKeyOf(true, true, MaxVdos - 1);
        bool ok = litMax == _sortCount.Length - 1 && unlitCulled == 0 && unlitFree < litCulled;
        int initCeil = InitialFeatCount - 1;
        // #327: the (feature, primitive) digit fills its buckets exactly, and an out-of-table prim clamps.
        ok &= FeatPrimKeyOf(initCeil, PrimTypes - 1, initCeil) == _featSort.Count.Length - 1
              && FeatPrimKeyOf(initCeil, PrimTypes + 5, initCeil) == _featSort.Count.Length - 1
              && FeatPrimKeyOf(initCeil + 3, 0, initCeil) == _featSort.Count.Length - PrimTypes
              && FeatPrimKeyOf(500, PrimTypes - 1, 500) == 501 * PrimTypes - 1
              && FeatPrimKeyOf(505, 0, 500) == 500 * PrimTypes
              && FeatPrimKeyOf(0, -1, initCeil) == 0 && FeatPrimKeyOf(0, 0, initCeil) == 0
              // Packed 64-bit order-key bit widths cover every valid digit without overlap.
              && MaxOwned <= (1 << OrderSlotBits) && AlloyClasses.Count <= 8
              && MaxVdos <= (1 << 12) && MaxMats <= (1 << 14);
        if (ok)
        {
            ulong[] a =
            [
                PackOrderKey(12, 2, 3, SortKeyOf(true, true, 4095), 3500, 16383),
                PackOrderKey(5, 0, 0, SortKeyOf(false, false, 0), 0, 0),
                PackOrderKey(99, 0, 0, SortKeyOf(false, false, 0), 0, 0),
                PackOrderKey(7, 1, 2, SortKeyOf(false, true, 2), 14, 900),
                PackOrderKey(3, 1, 2, SortKeyOf(true, false, 1), 14, 900),
                PackOrderKey(163839, 4, 1, SortKeyOf(true, true, 2048), 8191, 512),
                PackOrderKey(42, 0, 1, SortKeyOf(false, true, 0), 7, 12345),
            ];
            ulong[] expected = (ulong[])a.Clone();
            Array.Sort(expected);
            ulong first = a[0], diff = 0;
            for (int i = 1; i < a.Length; i++) diff |= a[i] ^ first;
            ulong[] sorted = RadixSortOrderKeys(a, new ulong[a.Length], a.Length, diff);
            for (int i = 0; i < expected.Length; i++) ok &= sorted[i] == expected[i];
        }
        if (!ok) log.Info("AlloyRenderer.CullSortSelfCheck: FAILED -- a radix digit does not fit its " +
                          "buckets, or the cull bit outranks the lit one");
        return ok;
    }

    /// <summary>The packing <see cref="SortKey"/> applies, spelled without the tables so the check above can
    /// exercise it. LIT is the senior bit -- a program switch re-sends the whole lighting rig where face
    /// culling is one <c>glEnable</c> -- so a class orders (unlit culled, unlit two-sided, lit culled, lit
    /// two-sided): one program bind per class, at most two cull toggles.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int SortKeyOf(bool noCull, bool lit, int vao)
        => ((lit ? 2 : 0) + (noCull ? 1 : 0)) * MaxVdos + vao;

    /// <summary>Entries in the engine's <c>primTypeTranslationTable</c> -- 0x1c bytes of uint per
    /// <c>nm -S</c>, indexed by the mdl node's prim type. The key clamps rather than trusts the index: the
    /// draw path reads the table unguarded, but a sort bucket must not.</summary>
    private const int PrimTypes = 7;
    /// <summary>Initial (feature, primitive) bucket sizing; grows dynamically with <see cref="Db.ContentPrograms.FeatureCount"/>.</summary>
    private const int InitialFeatCount = 130, InitialFeatPrimKeys = InitialFeatCount * PrimTypes;
    /// <summary>Both indices are CLAMPED, not trusted: this is a sort digit, so a feature past the ceiling
    /// merely shares a bucket (one extra batch cut, never a wrong draw) where an unclamped one takes the
    /// frame down. The self-check is what makes the drift loud; the clamp is what makes it survivable.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int FeatPrimKeyOf(int feat, int prim, int featCeiling)
        => Math.Clamp(feat, 0, featCeiling) * PrimTypes + Math.Clamp(prim, 0, PrimTypes - 1);

    /// <summary>Order the blended run back to front -- the farthest key first, so nearer surfaces composite
    /// over what is already behind them. When <paramref name="tie"/> is supplied, equal-distance entries (such
    /// as sibling meshes of one head sharing a run root) order by ascending <c>(TransparencyHint, part)</c> to
    /// match <c>MdlNode::ReorderChildren</c> regardless of owned-slot free-list order; ties stay stable.</summary>
    private static void SortBlended(int[] idx, float[] key, float[] alpha, int n, uint[]? tie = null)
    {
        if (n <= 1) return;
        RustHost.P19BatchesSortBlendedBulk(
            idx.AsSpan(0, n), key.AsSpan(0, n), alpha.AsSpan(0, n),
            tie != null ? tie.AsSpan(0, n) : Span<uint>.Empty, tie != null,
            _sortComp.AsSpan(0, n), _sortIdx.AsSpan(0, n), _sortKey.AsSpan(0, n), _sortAlpha.AsSpan(0, n),
            tie != null ? _sortTie.AsSpan(0, n) : Span<uint>.Empty);
    }

    /// <summary>Equal-distance blended tie-breaker: <c>TransparencyHint</c> ascending in the top 10 bits,
    /// <c>PartTree</c> slot index ascending in the low 22 bits (<see cref="SceneDb.MaxParts"/> is <c>2^19</c>).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static uint BlendTieOf(int transparencyHint, int part)
        => ((uint)Math.Clamp(transparencyHint, 0, 1023) << 22) | ((uint)part & 0x3FFFFFu);

    private static uint BlendTieFor(int part)
        => (uint)part < (uint)SceneDb.MaxParts ? BlendTieOf(SceneDb.PartMtl[part].TransparencyHint, part) : 0u;

    /// <summary>Bits of an enrollment rank or a run position, both below <see cref="MaxOwned"/>; an object id
    /// (index + 1) takes 17 more, for <see cref="SceneDb.MaxObjects"/>.</summary>
    private const int SlotBits = 18, GobBits = 17;
    private const int GroupShift = SlotBits + 1 + GobBits;
    private const ulong SlotMask = (1ul << SlotBits) - 1;

    /// <summary>The blended run's order above its back-to-front one. The ground decals open it. While OIT is
    /// order-free (<paramref name="free"/>) the rest goes by state -- object, keyhole bit, enrollment rank, the
    /// terms the batch cut keys on -- and what sits OIT out closes it, back to front for the sweep after the resolve.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static ulong BlendRankOf(bool decal, bool free, bool oitOut, int gob, bool dis, int rank)
        => decal ? 0ul
         : !free ? 1ul << GroupShift
         : oitOut ? 2ul << GroupShift
         : 1ul << GroupShift | ((ulong)(uint)gob << (SlotBits + 1)) | (dis ? 1ul << SlotBits : 0ul) | ((ulong)(uint)rank & SlotMask);

    /// <summary>18-bit OIT state key ordering <c>lit &gt; noCull &gt; feat &gt; vao &gt; wash</c> so order-free
    /// blended draws coalesce across enrolled classes (<c>Opaque</c>-faded, <c>Cutout</c>-faded, <c>Blended</c>)
    /// and texture noise instead of fragmenting on cull mode and feature switches.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int OitStateRankOf(int wash, bool lit, bool noCull, int vao, int feat)
        => ((lit ? 1 : 0) << 17) | ((noCull ? 1 : 0) << 16)
         | (Math.Clamp(feat, 0, 2047) << 5) | ((vao & 3) << 3) | Math.Clamp(wash, 0, 7);

    private static int OitStateRank(int i)
        => _oDbPart[i] >= 0 && (_oLit[i] || UnlitSamplesByHandle)
         ? OitStateRankOf(_oWash[i], _oLit[i], _oNoCull[i], DbVaoKey(i), (int)_oFeat[i * 4])
         : _orderRank[i];

    /// <summary><see cref="BlendRankOf"/> off slot <paramref name="i"/>'s columns.</summary>
    private static ulong BlendRank(int i, bool dis, bool free)
    {
        bool decal = _oDecal[i] != 0;
        bool oitOut = free && !decal && SlotSitsOitOut(i);
        int gob = 0;
        if (free && !decal && !oitOut && OitPass.Dedupes)
        {
            DbId root = RunRoot(i);
            if (SceneDb.Objects.Valid(root) && OitGrouped(DbObjAlpha(i), false, _oWash[i]))
                gob = root.Index + 1;
        }
        int rank = free && !decal && !oitOut ? OitStateRank(i) : _orderRank[i];
        return BlendRankOf(decal, free, oitOut, gob, dis, rank);
    }

    /// <summary><see cref="Issue.SitsOitOut"/> off slot <paramref name="i"/>'s columns.</summary>
    private static bool SlotSitsOitOut(int i)
        => Issue.SitsOitOut(Issue.BlendedAlphaHost(_oLit[i], (int)_oFeat[i * 4]), _oSrc[i], _oDst[i]);

    /// <summary>One sort word: the rank, then the back-to-front position (unique, so the sort is stable), then the
    /// keyhole bit, which rides below the position and so never orders anything.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static ulong BlendComp(ulong rank, int pos, bool dis) => (rank << (SlotBits + 1)) | ((ulong)(uint)pos << 1) | (dis ? 1ul : 0ul);
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int CompPos(ulong comp) => (int)((comp >> 1) & SlotMask);
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool CompDis(ulong comp) => (comp & 1) != 0;

    /// <summary>Does a blended draw carry its run root as its OIT object id? When its object is faded as a whole --
    /// ghosting, the one case where an object must not show its own interior -- and for a ground decal or a split
    /// wash's rest or a graded palette part's, whose stacked sheets composite as one layer per object.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool OitGrouped(float objAlpha, bool decal, byte wash)
        => objAlpha < 1f || decal || WashSplits(wash);

    /// <summary>The object alpha slot <paramref name="i"/> draws with. Where the list resolve composites a faded object
    /// once, its overlapping parts no longer thicken it, so it draws as <c>alloy.ghost</c> layers of itself.</summary>
    private static float GhostAlpha(int i, int cls, float objAlpha)
        => objAlpha < 1f && cls == (int)AlloyClass.Blended && OitPass.Dedupes && !SlotSitsOitOut(i)
           ? GhostCurve(objAlpha, Renderer.Ghost.V) : objAlpha;

    /// <summary><paramref name="a"/> as <paramref name="layers"/> layers of itself, 1 - (1 - a)^layers. 0 and 1 are
    /// fixed points, so a fade in or out stays continuous and a fully invisible object stays invisible.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static float GhostCurve(float a, float layers)
        => float.IsFinite(a) && float.IsFinite(layers) ? 1f - MathF.Pow(Math.Clamp(1f - a, 0f, 1f), MathF.Max(layers, 0f)) : a;

    /// <summary>Up to this many blended entries the insertion sort is cheaper than the keyed one; past it the
    /// insertion sort's quadratic walk over an unsorted route order cost milliseconds a frame.</summary>
    private const int InsertionMax = 32;
    private static readonly ulong[] _sortComp = new ulong[MaxOwned];
    private static readonly ulong[] _sortCompWork = new ulong[4096];
    private static readonly int[] _sortIdx = new int[MaxOwned];
    private static readonly float[] _sortKey = new float[MaxOwned], _sortAlpha = new float[MaxOwned];
    private static readonly uint[] _sortTie = new uint[MaxOwned];
    private static readonly byte[] _gSitsOitScratch = new byte[MaxOwned];

    /// <summary>The scene this pass is drawing. Set by the world pass before the route walk; a slot of any
    /// other scene is skipped, which is what keeps one view from drawing another's objects.</summary>
    internal static DbId _dbPassScene;

    /// <summary>The object-wide alpha multiplier slot <paramref name="i"/> draws with: the gob's own, which the engine
    /// reaches by chasing its fade owner, as a silhouette takes it.</summary>
    private static float DbObjAlpha(int i)
    {
        int o = SceneDb.PartObj[_oDbPart[i]].Index;
        return Unseen.Alpha(o, SceneDb.ObjTint[o].W, _oLit[i]);
    }

    private static float LiveAlphaFor(int i, int part, int objIdx)
        => SceneDb.PartAlpha[part] * SceneDb.PartFade[part] * Unseen.Alpha(objIdx, SceneDb.ObjTint[objIdx].W, _oLit[i]);

    private static float BlendKeyFor(int i, int part, int objIdx)
    {
        // CX-120: a part sorts by its RUN ROOT's world position -- the object a fade and a blended run apply to,
        // resolved when attachment changed rather than climbed per part per pass.
        DbId root = SceneDb.ObjRunRoot[objIdx];
        if (!SceneDb.Objects.Valid(root)) return EyeDist2For(i, part);
        Matrix4x4 w = SceneDb.ObjWorld[root.Index];
        float dx = w.M41 - _eyePos.X, dy = w.M42 - _eyePos.Y, dz = w.M43 - _eyePos.Z;
        return dx * dx + dy * dy + dz * dz;
    }

    /// <summary>The blended batch key's run identity -- the run root as an opaque value, compared and never
    /// dereferenced by every reader. A creature's body parts and held items share one root, so one ghosted
    /// creature is one layer rather than one per part.</summary>
    private static IntPtr RunKey(int i) => (IntPtr)(long)RunRoot(i).Value;

    /// <summary>Slot <paramref name="i"/>'s object's run root (<see cref="SceneDb.ObjRunRoot"/>); stale once a
    /// rider outlives its creature, so a reader that dereferences it checks it first.</summary>
    private static DbId RunRoot(int i) => SceneDb.ObjRunRoot[SceneDb.PartObj[_oDbPart[i]].Index];

    private static bool CreaturePart(int i) => CreatureObj(i) >= 0;
    /// <summary>The creature object slot <paramref name="i"/> is a part of (its <see cref="SceneDb"/> index), or
    /// -1 when it is no creature's: what lets every part of one body be treated as one caster.</summary>
    internal static int SlotCreatureObj(int i) => (uint)i < (uint)_oGob.Length ? CreatureObj(i) : -1;
    private static int CreatureObj(int i)
    {
        // Up the ATTACHMENT chain: a creature's body parts, its hat and its held weapon are each their own object
        // and only the one the game called SetExternalDataType on carries the kind. Eight hops.
        DbId o = SceneDb.PartObj[_oDbPart[i]];
        for (int hop = 0; hop < 8 && SceneDb.Objects.Valid(o); hop++)
        {
            if ((SceneDb.ObjFlags[o.Index] & ObjFlag.Creature) != 0) return o.Index;
            o = SceneDb.ObjAttachTo[o.Index];
        }
        return -1;
    }

    private static float EyeDist2For(int i, int part)
    {
        // The recipe's centre is MODEL space (it comes off the mesh's own bounds), so it goes through the part's
        // world matrix -- the composed column, never a node read.
        Vector3 wc = Vector3.Transform(new Vector3(_oCx[i], _oCy[i], _oCz[i]), SceneDb.PartWorld[part]);
        float dx = wc.X - _eyePos.X, dy = wc.Y - _eyePos.Y, dz = wc.Z - _eyePos.Z;
        return dx * dx + dy * dy + dz * dz;
    }

    /// <summary>Store <paramref name="v"/> and say whether that changed anything. The whole persistent-record
    /// scheme is this compare: a field written every frame with the value it already held is not a mover, and
    /// the record it sits in does not need re-sending.</summary>
    private static bool St(ref float p, float v)
    {
        if (p == v) return false;
        p = v;
        return true;
    }

    /// <summary>The cached slot tids of a record that did not move. Still needed every frame -- a bind-path
    /// batch cuts on its textures, so the batch key reads them even when the record does not.</summary>
    private static void LoadSlotTids(int i, int* slotTid)
    {
        for (int s = 0; s < MapSlots; s++) slotTid[s] = _recTidS[i * MapSlots + s];
    }

    /// <summary>The record fields ADR 0017's split table calls PER-FRAME, gathered off the live scene by the
    /// staging walk and handed to <see cref="WritePerFrame"/>. A plain value struct, so no engine pointer
    /// reaches this far and the split is checkable off-device. Move a field into the stable half
    /// (<c>DbWriteStable</c>) and it reads as a frozen texture; <see cref="SplitSelfCheck"/> goes red.</summary>
    internal struct RecordFrameState
    {
        /// <summary>Matrix-class parts only -- creatures, doors, dangly, anything on a node. A part whose
        /// class stages identity has no live matrix to re-read, so it is stable by construction.</summary>
        internal bool HasModel;
        internal Matrix4x4 Model;
        internal float Dissolve, Alpha;
        internal bool Lit;
        internal float AmbR, AmbG, AmbB, DifR, DifG, DifB, EmiR, EmiG, EmiB, Slots;
        internal float FeatX, FeatY;
    }

    /// <summary>Stand-in radius for a caster whose engine bbox is degenerate: one NWN tile's horizontal
    /// diagonal (tiles are 10u square; WaterBodies.TileHalf is the same convention's other half).</summary>
    private const float DegenerateCasterRadius = 7.1f;

    /// <summary>Did a model matrix move, to a tenth of a millimetre? The engine rebuilds a placed gob's matrix
    /// from its quaternion, so bit-exact inequality reports a static area's parts as movers every frame --
    /// each a record re-send, a moving-caster page under its light, a hot light on every baked fragment in
    /// reach. ponytail: a slower drift accumulates and is written once it crosses the step, never lost.</summary>
    private const float MoveStep = 1e-4f;
    /// <summary>The caster's step: 1 cm of translation, or 0.01 of a rotation element (0.6 degrees). Measured
    /// against the last stamped model (<see cref="StampCasterMove"/>), not last frame's record, so a creep
    /// under the step each frame re-bakes its shadow once it adds up to one.</summary>
    private const float CasterStep = 1e-2f;
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool Moved(in Matrix4x4 a, in Matrix4x4 b, float step)
    {
        fixed (Matrix4x4* pa = &a, pb = &b)
        {
            float* x = (float*)pa, y = (float*)pb;
            for (int k = 0; k < 16; k++)
            {
                float d = MathF.Abs(x[k] - y[k]);
                if (!(d <= step)) return true;
            }
        }
        return false;
    }

    /// <summary>The per-frame half of the record, compared into place; returns whether anything actually
    /// moved, which is the whole scheme. <c>prev</c> (floats 44..59) is LAST FRAME's model:
    /// <paramref name="roll"/> says this is the record's first build this frame, and <paramref name="fresh"/>
    /// seeds prev = model so a new tenant never carries the last tenant's matrix as its history.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool WritePerFrame(ref DrawRecordBlock rec, in RecordFrameState f, bool roll = true, bool fresh = false)
        => WritePerFrameCore(ref rec, in f, roll, fresh, f.HasModel && Moved(in rec.Model, in f.Model, MoveStep));

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool WritePerFrameCore(ref DrawRecordBlock rec, in RecordFrameState f, bool roll, bool fresh, bool modelMoved)
    {
        bool m = false;
        if (f.HasModel)
        {
            ref Matrix4x4 model = ref rec.Model;
            ref Matrix4x4 prev = ref rec.Prev;
            if (modelMoved)
            {
                if (roll) prev = model;
                model = f.Model; m = true;
            }
            else if (roll && prev != model) { prev = model; m = true; }
            if (fresh) prev = f.Model;
        }
        m |= St(ref rec.Dissolve, f.Dissolve) | St(ref rec.Alpha, f.Alpha);
        if (f.Lit)
        {
            m |= St(ref rec.AmbR, f.AmbR) | St(ref rec.AmbG, f.AmbG) | St(ref rec.AmbB, f.AmbB)
                 | St(ref rec.EmiR, f.EmiR) | St(ref rec.EmiG, f.EmiG) | St(ref rec.EmiB, f.EmiB)
                 | St(ref rec.Slots, f.Slots);
            m |= St(ref rec.DifR, f.DifR) | St(ref rec.DifG, f.DifG) | St(ref rec.DifB, f.DifB);
        }
        m |= St(ref rec.FeatX, f.FeatX) | St(ref rec.FeatY, f.FeatY);
        return m;
    }

    /// <summary>Stable-record writes by emi.w class since arming (creature / object / tileset), for the weather line. Cumulative, and VFX parts count as creature: not a population.</summary>
    internal static int RecCreature, RecObject, RecTile;

    /// <summary>Off-device, the split itself: every field of <see cref="RecordFrameState"/> is perturbed on
    /// its own and must make the record a mover, and a record re-written with the values it already holds must
    /// not. Move one out of <see cref="WritePerFrame"/> into <c>DbWriteStable</c> and its perturbation
    /// stops being seen -- a fading tile stuck at full opacity, with nothing else to say so.</summary>
    private static bool SplitSelfCheck(ExtenderLog log)
    {
        var rec = new DrawRecordBlock();
        var f = default(RecordFrameState);
        f.HasModel = true; f.Model = Matrix4x4.CreateTranslation(1f, 2f, 3f);
        f.Dissolve = 1f; f.Alpha = 0.5f; f.Lit = true;
        f.AmbR = 0.1f; f.AmbG = 0.2f; f.AmbB = 0.3f;
        f.DifR = 0.4f; f.DifG = 0.5f; f.DifB = 0.6f;
        f.EmiR = 0.7f; f.EmiG = 0.8f; f.EmiB = 0.9f;
        f.Slots = 3f; f.FeatX = 5f; f.FeatY = 6f;
        bool ok;
        {
            ok = WritePerFrame(ref rec, in f, fresh: true) && !WritePerFrame(ref rec, in f);
            if (!ok) log.Info("AlloyRenderer.SplitSelfCheck: FAILED -- a record is a mover every frame, or "
                              + "never one; either way the persistent-record scheme is not running");
            // one field at a time, restored after each, so a miss names itself rather than being masked by
            // the next perturbation
            ok &= Perturb(ref rec, ref f, ref f.Dissolve, log, "rot.z dissolve")
                  & Perturb(ref rec, ref f, ref f.Alpha, log, "rot.w alpha")
                  & Perturb(ref rec, ref f, ref f.AmbR, log, "amb.r")
                  & Perturb(ref rec, ref f, ref f.AmbG, log, "amb.g")
                  & Perturb(ref rec, ref f, ref f.AmbB, log, "amb.b")
                  & Perturb(ref rec, ref f, ref f.DifR, log, "dif.r")
                  & Perturb(ref rec, ref f, ref f.DifG, log, "dif.g")
                  & Perturb(ref rec, ref f, ref f.DifB, log, "dif.b")
                  & Perturb(ref rec, ref f, ref f.EmiR, log, "emi.r")
                  & Perturb(ref rec, ref f, ref f.EmiG, log, "emi.g")
                  & Perturb(ref rec, ref f, ref f.EmiB, log, "emi.b")
                  & Perturb(ref rec, ref f, ref f.Slots, log, "pbr.w live slot mask")
                  & Perturb(ref rec, ref f, ref f.FeatX, log, "feat.x")
                  & Perturb(ref rec, ref f, ref f.FeatY, log, "feat.y bone base");
            // ...and the matrix, which is the one the ticket names first: a mover the split does not know
            // about is a frozen record, and it reads as correct until the thing moves.
            Matrix4x4 was = f.Model;
            f.Model = Matrix4x4.CreateTranslation(9f, 9f, 9f);
            bool mm = WritePerFrame(ref rec, in f);
            // #392: the frame the matrix moved, prev holds where it WAS; the next build (nothing moved) rolls
            // prev up to the model and re-sends once; the one after that is quiet.
            bool prevLag = rec.Prev == was && rec.Model == f.Model;
            bool catchUp = WritePerFrame(ref rec, in f) && rec.Prev == f.Model && !WritePerFrame(ref rec, in f);
            // ...and a second build in the SAME frame (roll: false) leaves prev where the first put it.
            f.Model = Matrix4x4.CreateTranslation(3f, 3f, 3f);
            WritePerFrame(ref rec, in f);
            Matrix4x4 held = rec.Prev;
            bool sameFrame = !WritePerFrame(ref rec, in f, roll: false) && rec.Prev == held;
            f.Model = was;
            WritePerFrame(ref rec, in f, fresh: true);
            if (!mm) log.Info("AlloyRenderer.SplitSelfCheck: FAILED -- a moved model matrix does not "
                              + "re-send its record; every creature and door would freeze where it stood");
            if (!prevLag || !catchUp || !sameFrame)
                log.Info("AlloyRenderer.SplitSelfCheck: FAILED -- prev is not last frame's model (#392): a stopped "
                         + "door would report motion forever, or a mover would lose its vectors");
            ok &= mm && prevLag && catchUp && sameFrame;
        }
        return ok;
    }

    private static bool Perturb(ref DrawRecordBlock rec, ref RecordFrameState f, ref float field, ExtenderLog log, string name)
    {
        float was = field;
        field = was + 1f;
        bool seen = WritePerFrame(ref rec, in f);
        field = was;
        WritePerFrame(ref rec, in f);
        if (!seen)
            log.Info($"AlloyRenderer.SplitSelfCheck: FAILED -- {name} is not a per-frame field any more; "
                     + "a record that stops carrying it renders stale state and says nothing");
        return seen;
    }

    /// <summary>This slot's texture caches advanced but its record never did -- the walk skipped out between
    /// the two. Un-stamp it, so the part rebuilds from scratch when it comes back: otherwise the diffuse
    /// pointer compares EQUAL to the cache on its return and the record keeps the previous texture's handles
    /// for as long as the part is owned, with nothing in the log.</summary>
    private static void UnstampRecord(int i)
    {
        _gate[i].RecGen = 0;   // 0 = never built; the epoch starts at 1
        // CX-188: and the texture memo with it -- a re-tenanted slot's handles and tids describe its
        // predecessor, and this is the one signal that _oDbRecipe may have been re-pointed under them.
        _recTexStamp[i] = 0;
        ClearStageDepMask(i);
    }

    /// <summary>This record moved and has to reach the GPU again. Overflow is not a silent drop -- it promotes
    /// the frame to a wholesale upload, which is correct and merely more expensive.</summary>
    private static void MarkRecordDirty(int slot) => MarkRecordDirty(slot, ref _stageCounters[0]);

    private static void MarkRecordDirty(int slot, ref StageCounters c)
    {
        c.RecWritten++;
        // reserve-then-write: workers append concurrently
        int n = System.Threading.Interlocked.Increment(ref _recDirtyN) - 1;
        if (n < _recDirty.Length) _recDirty[n] = slot;
        else { _recDirtyAll = true; RecordUploads.Claim(RecordWhole.Marks); }
    }

    /// <summary>Every persistent record is suspect -- rebuild them all on the next frame that draws. The edges
    /// that need it are the ones no per-part compare can see: a bindless handle wipe or context loss (a record
    /// holding a dead handle samples whatever took its name), and the debug toggles that change what a record
    /// means. Enrolment is NOT one of them: <see cref="UnstampRecord"/> invalidates a re-tenanted slot.</summary>
    internal static void InvalidateRecords() => InvalidateRecords(RecordWhole.Knob);

    /// <summary>The same, for an edge that can say which one it is; the reason reaches the period line.</summary>
    internal static void InvalidateRecords(RecordWhole why)
    {
        System.Threading.Interlocked.Increment(ref _recEpoch);   // Interlocked: /alloy runs on the input thread
        RecordUploads.Claim(why);
    }

    /// <summary>One routed part in this many carries the <c>Zone.Chase</c> timestamps. Power of two.</summary>
    internal const int ChaseEvery = 16;

    /// <summary>Does a batch of class <paramref name="cls"/> leave the diffuse tid out of its key, so one multidraw
    /// spans every texture in the class? A lit batch always does: its handles ride the record. An unlit one does
    /// once its own program samples by handle too. Water keeps the bind path and the full key either way.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool MergesTextures(bool lit, int cls, bool unlitByHandle)
        => cls != (int)AlloyClass.Water && (lit || unlitByHandle);

    /// <summary>Does the unlit colour program read its diffuse out of the record's handle row? False before it is
    /// built and in a session Vulkan refused, where the bound unit is still what an unlit batch draws with.</summary>
    private static bool UnlitSamplesByHandle => _vkc.Progs[(int)ProgId.Fullbright] is { TexBound: false };

    /// <summary>Off-device: which classes drop the diffuse tid from the batch key, and opening batch 0 on an
    /// unmerged row (<c>cur.Groups == 0</c>). Oracle: the four merge answers written out by hand plus exact batch
    /// counts and <see cref="_gTexN"/> slot tids across first-row, matching-row, differing-map-row and water-first
    /// emissions (scratch slots 0..1, restored).</summary>
    private static bool BatchMergeSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.BatchMergeSelfCheck");
        check.Expect(MergesTextures(true, (int)AlloyClass.Opaque, false),
                     "a lit batch merges across textures whatever the unlit program does");
        check.Expect(!MergesTextures(true, (int)AlloyClass.Water, true),
                     "water never does: its pass binds the diffuse");
        check.Expect(!MergesTextures(false, (int)AlloyClass.Additive, false),
                     "an unlit batch cuts on the tid while its program samples a bound unit");
        check.Expect(MergesTextures(false, (int)AlloyClass.Additive, true),
                     "...and merges once that program reads the handle row instead");

        // Regression: opening batch 0 on an unmerged row (cold frame-0 unlit before Fullbright builds,
        // or a water-first frame) must not slice _gTexN at (cur.Groups - 1) * MapSlots (-7).
        int* slotTid = stackalloc int[MapSlots];
        int[] wasRecTid = new int[2 * MapSlots];
        int[] wasGTexN = new int[2 * MapSlots];
        Array.Copy(_recTidS, 0, wasRecTid, 0, wasRecTid.Length);
        Array.Copy(_gTexN, 0, wasGTexN, 0, wasGTexN.Length);
        int wasPart0 = _oDbPart[0], wasPart1 = _oDbPart[1];
        int wasRec0 = _oDbRecipe[0], wasRec1 = _oDbRecipe[1];
        int wasLod0 = _oLodBit[0], wasLod1 = _oLodBit[1];
        long wasCutTex = Counters._cutBy[7];
        try
        {
            SeatTable.NameForCheck(0, -1, -1); SeatTable.NameForCheck(1, -1, -1);
            for (int s = 0; s < MapSlots; s++)
            {
                _recTidS[s] = 10 + s;
                _recTidS[MapSlots + s] = 10 + s;
            }
            _recTidS[MapSlots + 1] = 99;

            var cur = CutCursor.Start();
            var row = new BatchRow { Slot = 0, Cls = (byte)AlloyClass.Opaque, Lit = false, Tid = 10, Vao = 1, Mode = 4, IdxCount = 3 };
            EmitBatchRow(ref row, slotTid, unlitByHandle: false, chartArmed: false, ref cur, out _, out _, out _, out _);
            check.Expect(cur.Groups == 1 && _gLen[0] == 1 && _gTexN[0] == 10 && _gTexN[1] == 11,
                         "first unlit draw with unlitByHandle=false opens batch 0 and records its slot tids");

            EmitBatchRow(ref row, slotTid, unlitByHandle: false, chartArmed: false, ref cur, out _, out _, out _, out _);
            check.Expect(cur.Groups == 1 && _gLen[0] == 2,
                         "second unmerged draw with matching slot tids merges into batch 0");

            row.Slot = 1;
            EmitBatchRow(ref row, slotTid, unlitByHandle: false, chartArmed: false, ref cur, out _, out _, out _, out _);
            check.Expect(cur.Groups == 2 && _gLen[1] == 1 && _gTexN[MapSlots + 1] == 99,
                         "unmerged draw with differing map slot tid cuts batch 1 and records its slot tids");

            var waterCur = CutCursor.Start();
            var waterRow = new BatchRow { Slot = 0, Cls = (byte)AlloyClass.Water, Lit = true, Tid = 10, Vao = 1, Mode = 4, IdxCount = 3 };
            EmitBatchRow(ref waterRow, slotTid, unlitByHandle: true, chartArmed: false, ref waterCur, out _, out _, out _, out _);
            check.Expect(waterCur.Groups == 1 && _gLen[0] == 1 && _gTexN[0] == 10 && _gTexN[1] == 11,
                         "first draw being water opens batch 0 and records its slot tids");
        }
        finally
        {
            _stageDispatch.LastSrcSlot = null;
            Array.Copy(wasRecTid, 0, _recTidS, 0, wasRecTid.Length);
            Array.Copy(wasGTexN, 0, _gTexN, 0, wasGTexN.Length);
            SeatTable.NameForCheck(0, wasPart0, wasRec0); SeatTable.NameForCheck(1, wasPart1, wasRec1);
            _oLodBit[0] = wasLod0; _oLodBit[1] = wasLod1;
            Counters._cutBy[7] = wasCutTex;
        }
        return check.Ok;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StaticWatch
    {
        public int Slot, Part;
        public byte DissolveLt1;
        private byte _canCut, _p0, _p1;
        public bool CanCut
        {
            readonly get => _canCut != 0;
            set => _canCut = value ? (byte)1 : (byte)0;
        }
    }

    // The part id occupies 19 bits. Two stable counting passes in Rust preserve the original
    // slot order on ties and clamp out-of-range part ids safely.
    private static void OrderWatch(StaticWatch[] src, StaticWatch[] dst, int n, ulong[] work)
    {
        if (n <= 0) return;
        fixed (StaticWatch* pSrc = src, pDst = dst)
            RustHost.P19BatchesOrderWatchRadix(pSrc, pDst, work.AsSpan(0, n), n);
    }

    private struct ObjWatch
    {
        public int Obj, WetRoot;
        public DbId ObjId;
        public byte LodShown;
    }

    private struct CachedEnrol
    {
        public int Slot, Range, IdxCount;
    }

    private sealed class StaticBucketCache
    {
        public int BatchCount, DrawCount, EnrolCount;
        public int EnrolGen, EnrolWinGen;
        public bool EnrolCanEnrol, EnrolAnyUnenrolled;
        public int CensusBaked, CensusNoRect, CensusRefused, CensusPending, CensusLandedUnbaked;
        public int ChartTris, LodTris0, LodTris1, LodTris2;
        public bool HasBounds;
        public float Lox, Hix, Loy, Hiy, Loz, Hiz, MaxR;
        public long CullCuts, TwoSidedDraws, DrawsGob, OwnFade;
        public readonly long[] CutBy = new long[Counters.CutTermCount];
        public int[] GStart = Array.Empty<int>(), GLen = Array.Empty<int>(),
                     GVao = Array.Empty<int>(), GTex = Array.Empty<int>(), GFeat = Array.Empty<int>(),
                     GTexN = Array.Empty<int>();
        public bool[] GLit = Array.Empty<bool>(), GDis = Array.Empty<bool>(),
                      GNoCull = Array.Empty<bool>(), GA2c = Array.Empty<bool>(), GDecal = Array.Empty<bool>();
        public uint[] GMode = Array.Empty<uint>();
        public byte[] GCls = Array.Empty<byte>(), GSrc = Array.Empty<byte>(),
                      GDst = Array.Empty<byte>(), GWash = Array.Empty<byte>();
        public IntPtr[] GGob = Array.Empty<IntPtr>();
        public int[] DCount = Array.Empty<int>(), DBase = Array.Empty<int>(), DSlot = Array.Empty<int>();
        public nint[] DOff = Array.Empty<nint>();
        public CullSrcRec[] DSrc = Array.Empty<CullSrcRec>();
        public byte[] DLvl = Array.Empty<byte>();
        public CachedEnrol[] Enrols = Array.Empty<CachedEnrol>();

        public void EnsureBatchCap(int bc)
        {
            if (bc <= GStart.Length) return;
            int cap = Math.Max(64, Math.Max(bc, GStart.Length * 2));
            GStart = new int[cap]; GLen = new int[cap]; GVao = new int[cap];
            GTex = new int[cap]; GFeat = new int[cap]; GTexN = new int[cap * MapSlots];
            GLit = new bool[cap]; GDis = new bool[cap]; GNoCull = new bool[cap];
            GA2c = new bool[cap]; GDecal = new bool[cap];
            GMode = new uint[cap];
            GCls = new byte[cap]; GSrc = new byte[cap]; GDst = new byte[cap]; GWash = new byte[cap];
            GGob = new IntPtr[cap];
        }

        public void EnsureDrawCap(int sd)
        {
            if (sd <= DCount.Length) return;
            int cap = Math.Max(256, Math.Max(sd, DCount.Length * 2));
            DCount = new int[cap]; DOff = new nint[cap]; DBase = new int[cap];
            DSlot = new int[cap]; DSrc = new CullSrcRec[cap]; DLvl = new byte[cap];
        }

        public void EnsureEnrolCap(int ec)
        {
            if (ec <= Enrols.Length) return;
            Enrols = new CachedEnrol[Math.Max(128, Math.Max(ec, Enrols.Length * 2))];
        }
    }

    private sealed class BatchCacheSlot
    {
        public bool Valid, FullAreaStatic, UseDynFastRoute, HasStaticBlend, UseBlendFastRoute;
        public bool NoStaticLights;
        public uint SceneVal;
        public bool Lighting, UnlitByHandle, Capturing, Planar, SceneEnv;
        public bool OitOrderFree, OitDedupes, PrepassFeat, BlendDepth, BakeEnabled, ChartArmed, LodOn;
        public bool Prepass, DepthEqual;
        public int RecEpoch, DbSetGen, StaticDbSetGen, StaticKeyGen, StaticBatchGen, VisBuiltAt, VisIndexGen, EnrollGen, TexSerial, ChartDone, LodEpoch;
        public int DissolveClock, WetClock, BuoyancyClock, WaterfallClock, WaterOwnClock, AnimLodGen;
        public long HandlesZeroed, VkTexGen;
        public float Ghost, MirrorZ, LodScale, LodPx1, LodPx2, LodBias, CharLodPx1, CharLodPx2;
        public bool LeafOn, CharLodOn, PlayerFull;
        public int PlayerRoot;
        public long BuildPartClock, BuildObjClock, BuildPartRawClock, BuildObjRawClock;
        public Vector3 EyePos, FocusPos, LastEye;
        public readonly CullPlane[] Planes = new CullPlane[6];
        public readonly CullPlane[] LastPlanes = new CullPlane[6];
        public bool HasLastCamera;
        public int LastDynRouted;
        public int SrcBuildId;
        public readonly int[] BucketD0 = new int[StaticCacheBuckets];
        public readonly int[] BucketG0 = new int[StaticCacheBuckets];
        public int WatchCount, ObjWatchCount, StaticOcCount, UncachedStaticOcCount, UncachedStaticBlendCount;
        public StaticWatch[] Watch = Array.Empty<StaticWatch>();
        public ObjWatch[] ObjWatch = Array.Empty<ObjWatch>();
        public int[] StaticOcSlots = Array.Empty<int>();
        public int[] UncachedStaticOc = new int[256];
        public int[] UncachedStaticBlend = new int[256];
        public readonly ulong[] StaticMask = new ulong[(MaxOwned + 63) >> 6];
        public readonly ulong[] StaticDisMask = new ulong[(MaxOwned + 63) >> 6];
        public readonly ulong[] StaticObjMask = new ulong[(SceneDb.MaxObjects + 63) >> 6];
        public readonly StaticBucketCache[] Buckets =
        {
            new(), new(), new(), new(), new(), new()
        };
    }

    private sealed class BatchCacheState
    {
        public int PassFrameSeq = -1, PassInFrame, CacheTick, ObjBuildTick;
        public uint MainScene;
        public ulong MainAreaEpoch;
        public long LastPart, LastOwner;
        public bool TrackMain;
        public int[] Retrying = new int[256];
        public readonly BatchCacheSlot[] Slots = { new(), new() };
        public readonly int[][] StaticRanks =
        {
            new int[MaxOwned], new int[MaxOwned], new int[MaxOwned], new int[MaxOwned], new int[MaxOwned], new int[MaxOwned]
        };
        public readonly int[][] DynRanks =
        {
            new int[MaxOwned], new int[MaxOwned], new int[MaxOwned], new int[MaxOwned], new int[MaxOwned]
        };
        public readonly bool[] StaticA2cDis = new bool[MaxOwned], DynA2cDis = new bool[MaxOwned];
        public readonly float[] StaticBlendAlpha = new float[MaxOwned];
        public readonly bool[] StaticBlendDis = new bool[MaxOwned];
        public readonly int[] SkipStaticUntil = new int[MaxOwned];
        public readonly byte[] SkipStaticStrikes = new byte[MaxOwned];
        public readonly int[] SkipStaticEnroll = new int[MaxOwned];
        public readonly StaticWatch[] WatchScratch = new StaticWatch[MaxOwned];
        public ObjWatch[] ObjWatchScratch = new ObjWatch[512];
        public readonly int[] ObjSeenTick = new int[SceneDb.MaxObjects];

        // Validation and capture run serially on the draw thread. Each scan owns a distinct stamp.
        public int NextObjectTick()
        {
            if (unchecked(++ObjBuildTick) == 0)
            {
                Array.Clear(ObjSeenTick);
                ObjBuildTick = 1;
            }
            return ObjBuildTick;
        }
        public int[] UncachedStaticScratch = new int[256];
        public int[] UncachedStaticBlendScratch = new int[256];
        public readonly int[] OcSlotScratch = new int[MaxOwned];
        public readonly byte[] DLvlScratch = new byte[MaxOwned];
        public readonly CachedEnrol[] EnrolScratch = new CachedEnrol[MaxOwned];
    }

    private static readonly BatchCacheState _batchCache = new();

    /// <summary>Whether a pass's cached static buckets draw slot <paramref name="i"/>.</summary>
    private static bool InStaticBatch(int i)
    {
        foreach (BatchCacheSlot c in _batchCache.Slots)
            if ((c.StaticMask[i >> 6] & (1UL << (i & 63))) != 0) return true;
        return false;
    }

    private sealed class OitRangeState { public int From, To; }
    private static readonly OitRangeState _oitRange = new();

    private struct CutCursor
    {
        public int Groups, N;
        public int KeyVao, KeyTex, KeyFeat, KeyCls, KeyBlend;
        public uint KeyMode;
        public bool KeyLit, KeyDis, KeyNoCull, KeyA2c, KeyDecal, KeyFluid;
        public IntPtr KeyGob;
        public float Lox, Loy, Loz, Hix, Hiy, Hiz, MaxR;

        public static CutCursor Start() => new()
        {
            KeyVao = -1, KeyTex = -1, KeyFeat = -1, KeyCls = -1, KeyBlend = -1,
            Lox = float.MaxValue, Loy = float.MaxValue, Loz = float.MaxValue,
            Hix = float.MinValue, Hiy = float.MinValue, Hiz = float.MinValue,
        };

        public void ResetKey()
        {
            KeyVao = -1; KeyTex = -1; KeyFeat = -1; KeyCls = -1; KeyBlend = -1;
            KeyMode = 0; KeyLit = false; KeyDis = false; KeyNoCull = false;
            KeyA2c = false; KeyDecal = false; KeyFluid = false; KeyGob = IntPtr.Zero;
        }
    }

    private static bool SamePassPlanes(CullPlane[] cached, Vector3 eye)
    {
        Vector3 ex = eye + Vector3.UnitX, ey = eye + Vector3.UnitY, ez = eye + Vector3.UnitZ;
        for (int p = 0; p < 6; p++)
        {
            float sdNew = _passPlanes[p].SignedDistance(eye), sdOld = cached[p].SignedDistance(eye);
            if (MathF.Abs(sdNew - sdOld) > 0.05f) return false;
            float nx = (_passPlanes[p].SignedDistance(ex) - sdNew) - (cached[p].SignedDistance(ex) - sdOld);
            float ny = (_passPlanes[p].SignedDistance(ey) - sdNew) - (cached[p].SignedDistance(ey) - sdOld);
            float nz = (_passPlanes[p].SignedDistance(ez) - sdNew) - (cached[p].SignedDistance(ez) - sdOld);
            if (nx * nx + ny * ny + nz * nz > 1e-5f) return false;
        }
        return true;
    }

    // Match DissolvesPart. A corridor crossing cannot change the render
    // bucket when both the captured and current material ignore the cut.
    private static bool CanCutSlot(int slot)
        => _oLit[slot] && !ShaderFeatures.NoKeyholing((int)MemoryMarshal.Cast<float, Vector4>(_oFeat.AsSpan())[slot].X);

    private static bool ChangedCut(in StaticWatch watch)
        => (SceneDb.PartDissolve[watch.Part] < 1f) != (watch.DissolveLt1 != 0)
        && (watch.CanCut || CanCutSlot(watch.Slot));

    private static bool ValidateBatchCache(BatchCacheSlot c, bool lightingOn, bool unlitByHandle, bool wantFullArea)
    {
        if (!c.Valid || c.FullAreaStatic != wantFullArea
            || c.Lighting != lightingOn || c.UnlitByHandle != unlitByHandle
            || c.SceneVal != _dbPassScene.Value
            || c.Capturing != _capturing || c.Planar != _planar
            || (_planar && c.MirrorZ != _mirrorZ)
            || c.SceneEnv != _sceneEnv
            || _recDirtyAll || _ownCount > _recOwnCap
            || c.RecEpoch != _recEpoch || c.StaticBatchGen != StaticBatchGen
            || c.WaterfallClock != FluidWater.WaterfallClock || c.WaterOwnClock != FluidWater.WaterOwnClock
            || c.VisIndexGen != _visIndexGen
            || (c.FullAreaStatic
                ? (c.StaticDbSetGen != StaticDbSetGen || c.StaticKeyGen != _orderSort.StaticKeyGen)
                : (c.DbSetGen != DbSetGen || c.EnrollGen != _enrollGen || c.VisBuiltAt != _visBuiltAt))
            || c.TexSerial != TexRegistry.InvalidateSerial
            || _texStalePending
            || c.HandlesZeroed != HandlesZeroed || c.VkTexGen != VkTextures.WorldMutateGen
            || c.OitOrderFree != OitPass.OrderFree || c.OitDedupes != OitPass.Dedupes
            || c.PrepassFeat != _prepassFeat || c.BlendDepth != _blendDepth || c.Ghost != Renderer.Ghost.V
            || c.Prepass != _depthPrepass || c.DepthEqual != _depthEqual
            || c.BakeEnabled != LightmapBake.Enabled
            || c.NoStaticLights != LightmapBake.NoStaticLights
            || c.ChartArmed != MeshChart.Armed || c.ChartDone != MeshChart.Done || MeshChart.InFlight != 0
            || c.LodOn != MeshLod.On || c.LodEpoch != MeshArena.StaticLodEpoch || c.LeafOn != Lod.Leaves.V
            || (!c.FullAreaStatic && (c.LodScale != _lodScale
                                      || c.LodPx1 != Lod.Px1.V || c.LodPx2 != Lod.Px2.V || c.LodBias != Lod.Bias.V
                                      || c.CharLodOn != Lod.Chars.V || c.PlayerFull != Lod.PlayerFull.V
                                      || c.CharLodPx1 != Lod.CharPx1.V || c.CharLodPx2 != Lod.CharPx2.V
                                      || c.PlayerRoot != _playerLod.PlayerRoot
                                      || Vector3.DistanceSquared(_eyePos, c.EyePos) > 1e-8f
                                      || !SamePassPlanes(c.Planes, _eyePos))))
            return false;

        long curStaticPart = SceneDb.Parts.StaticMarkClock;
        long curStaticObj = SceneDb.Objects.StaticMarkClock;
        long curRawPart = SceneDb.Parts.MarkClock;
        long curRawObj = SceneDb.Objects.MarkClock;
        int curDissolve = DbKeyhole.DissolveClock;

        long partDelta = unchecked(curStaticPart - c.BuildPartClock);
        long objDelta = unchecked(curStaticObj - c.BuildObjClock);
        uint disDelta = unchecked((uint)(curDissolve - c.DissolveClock));

        bool partMoved = partDelta != 0;
        bool partOverflow = (ulong)partDelta > (ulong)DbTable.StaticDirtyRingCap;
        bool objMoved = objDelta != 0;
        bool objOverflow = (ulong)objDelta > (ulong)DbTable.StaticDirtyRingCap;
        bool dissolveChanged = disDelta != 0;
        bool dissolveOverflow = disDelta > (uint)DbKeyhole.DissolveRingCap;
        bool lodChanged = DbAnim.LodGen != c.AnimLodGen;
        bool wetChanged = FluidWater.HasAnyWet && FluidWater.WetClock != c.WetClock;
        bool bobChanged = FluidWater.HasAnyBob && FluidWater.BuoyancyClock != c.BuoyancyClock;
        bool unseenAny = Unseen.HasAny;
        long bPartRaw = c.BuildPartRawClock, bObjRaw = c.BuildObjRawClock;
        StaticWatch[] ws = c.Watch;
        int wc = c.WatchCount;
        bool ok = true;

        int firstDirty = -1, dirtyTick = 0;
        if (lodChanged || wetChanged || bobChanged || unseenAny || objOverflow)
        {
            ObjWatch[] ows = c.ObjWatch;
            int oc = c.ObjWatchCount;
            for (int j = 0; j < oc; j++)
            {
                ref ObjWatch ow = ref ows[j];
                int o = ow.Obj;
                bool dirtyObj = !SceneDb.Objects.Valid(ow.ObjId)
                             || (lodChanged && SceneDb.ObjLodShown[o] != ow.LodShown)
                             || (objMoved && SceneDb.Objects.MarkAt(o) > bObjRaw)
                             || (wetChanged && FluidWater.IsObjectWet(ow.WetRoot))
                             || (bobChanged && FluidWater.IsObjectBobbing(ow.WetRoot))
                             || (unseenAny && (SceneDb.ObjUnseen[ow.WetRoot].Amount != 0f || SceneDb.ObjUnseen[ow.WetRoot].In));
                if (!dirtyObj) continue;
                if (firstDirty < 0) { firstDirty = o; continue; }
                if (dirtyTick == 0)
                {
                    dirtyTick = _batchCache.NextObjectTick();
                    _batchCache.ObjSeenTick[firstDirty] = dirtyTick;
                }
                _batchCache.ObjSeenTick[o] = dirtyTick;
            }
        }
        else if (objMoved)
        {
            ulong[] objMask = c.StaticObjMask;
            for (long seq = unchecked(c.BuildObjClock + 1); seq != unchecked(curStaticObj + 1); seq = unchecked(seq + 1))
            {
                int o = SceneDb.Objects.StaticDirtyAt(seq);
                if ((uint)o >= (uint)SceneDb.MaxObjects || (objMask[o >> 6] & (1UL << (o & 63))) == 0)
                    continue;
                if (firstDirty < 0) { firstDirty = o; continue; }
                if (firstDirty == o && dirtyTick == 0) continue;
                if (dirtyTick == 0)
                {
                    dirtyTick = _batchCache.NextObjectTick();
                    _batchCache.ObjSeenTick[firstDirty] = dirtyTick;
                }
                _batchCache.ObjSeenTick[o] = dirtyTick;
            }
        }

        // A change to many owners (e.g. wetness or LOD) must not rescan all parts per owner.
        // A single changed owner still takes the direct comparison loop.
        if (firstDirty >= 0 && dirtyTick == 0)
        {
            ok = false;
            for (int w = 0; w < wc; w++)
                if (SceneDb.PartObj[ws[w].Part].Index == firstDirty)
                    DemoteStaticSlot(ws[w].Slot);
        }
        else if (dirtyTick != 0)
        {
            ok = false;
            for (int w = 0; w < wc; w++)
            {
                int owner = SceneDb.PartObj[ws[w].Part].Index;
                if ((uint)owner < (uint)_batchCache.ObjSeenTick.Length && _batchCache.ObjSeenTick[owner] == dirtyTick)
                    DemoteStaticSlot(ws[w].Slot);
            }
        }

        // Fast ring-driven part & dissolve checks avoid scanning 13k+ static parts when only volatile uncached
        // parts ticked or a handful of roofs toggled; overflow falls back to the sequential StaticWatch scan.
        int disDemoted = 0;
        if (!partOverflow && !dissolveOverflow)
        {
            ulong[] staticMask = c.StaticMask;
            if (partMoved)
            {
                for (long seq = unchecked(c.BuildPartClock + 1); seq != unchecked(curStaticPart + 1); seq = unchecked(seq + 1))
                {
                    int p = SceneDb.Parts.StaticDirtyAt(seq);
                    if ((uint)p >= (uint)SceneDb.MaxParts) continue;
                    int slot = SceneDb.PartSlot[p];
                    if ((uint)slot < (uint)MaxOwned && (staticMask[slot >> 6] & (1UL << (slot & 63))) != 0)
                    {
                        DemoteStaticSlot(slot);
                        ok = false;
                    }
                }
            }
            if (dissolveChanged)
            {
                ulong[] disMask = c.StaticDisMask;
                int baseSeq = c.DissolveClock;
                for (uint j = 0; j < disDelta; j++)
                {
                    int p = DbKeyhole.DissolveRingAt(unchecked(baseSeq + 1 + (int)j));
                    if ((uint)p >= (uint)SceneDb.MaxParts) continue;
                    int slot = SceneDb.PartSlot[p];
                    if ((uint)slot >= (uint)MaxOwned || (staticMask[slot >> 6] & (1UL << (slot & 63))) == 0)
                        continue;
                    bool nowLt1 = SceneDb.PartDissolve[p] < 1f;
                    bool wasLt1 = (disMask[slot >> 6] & (1UL << (slot & 63))) != 0;
                    if (nowLt1 != wasLt1 && CanCutSlot(slot))
                    {
                        if (c.UncachedStaticOcCount + disDemoted < MaxKeyholePermanentDemotes)
                        {
                            DemoteStaticSlotPermanent(slot);
                            disDemoted++;
                        }
                        else
                        {
                            DemoteStaticSlot(slot);
                        }
                        ok = false;
                    }
                }
            }
        }
        else if (partMoved && dissolveChanged)
        {
            for (int w = 0; w < wc; w++)
            {
                ref StaticWatch s = ref ws[w];
                int p = s.Part;
                bool dDirty = ChangedCut(in s);
                bool pDirty = SceneDb.Parts.MarkAt(p) > bPartRaw;
                if (dDirty)
                {
                    if (c.UncachedStaticOcCount + disDemoted < MaxKeyholePermanentDemotes)
                    {
                        DemoteStaticSlotPermanent(s.Slot);
                        disDemoted++;
                    }
                    else
                    {
                        DemoteStaticSlot(s.Slot);
                    }
                    ok = false;
                }
                else if (pDirty)
                {
                    DemoteStaticSlot(s.Slot);
                    ok = false;
                }
            }
        }
        else if (partMoved)
        {
            for (int w = 0; w < wc; w++)
            {
                ref StaticWatch s = ref ws[w];
                if (SceneDb.Parts.MarkAt(s.Part) > bPartRaw)
                {
                    DemoteStaticSlot(s.Slot);
                    ok = false;
                }
            }
        }
        else if (dissolveChanged)
        {
            for (int w = 0; w < wc; w++)
            {
                ref StaticWatch s = ref ws[w];
                if (ChangedCut(in s))
                {
                    if (c.UncachedStaticOcCount + disDemoted < MaxKeyholePermanentDemotes)
                    {
                        DemoteStaticSlotPermanent(s.Slot);
                        disDemoted++;
                    }
                    else
                    {
                        DemoteStaticSlot(s.Slot);
                    }
                    ok = false;
                }
            }
        }

        if (ok)
        {
            c.BuildPartClock = curStaticPart;
            c.BuildObjClock = curStaticObj;
            c.BuildPartRawClock = curRawPart;
            c.BuildObjRawClock = curRawObj;
            c.DissolveClock = curDissolve;
            if (wetChanged) c.WetClock = FluidWater.WetClock;
            if (bobChanged) c.BuoyancyClock = FluidWater.BuoyancyClock;
            if (lodChanged) c.AnimLodGen = DbAnim.LodGen;
        }
        return ok;
    }

    private static int _stageRouted => _stageDispatch.Routed;

    private static void StageSelectedRange(int routed, bool lightingOn)
    {
        int chunks = Math.Min(_stageThreads, StagePool.MaxChunks - 1) + 1;
        _stageDispatch.Routed = routed; _stageDispatch.Lighting = lightingOn;
        _stageDispatch.AnyDeferred = false;
        _stageTexSerial = TexRegistry.InvalidateSerial;
        if (_stageTexSerial != _texSerialWas) { _texSerialMoves++; _texSerialWas = _stageTexSerial; }
        NoteStagePass(routed, lightingOn);
        long tStage = FrameZones.Now;
        bool parallel = chunks > 1 && routed >= _stageDispatch.MinParallel;
        if (routed > 0)
        {
            if (parallel) _stageDispatch.ForWorkers = _stageDispatch.Lists;
            if (parallel && (_stageDispatch.Turns?.Invoke(chunks) ?? StagePool.Run(chunks, _log)))
            {
                DrainStageDeps();
                TakeWritten(chunks);
                if (_stageDispatch.AnyDeferred)
                {
                    for (int w = 0; w < chunks; w++) StageShare(w, chunks, main: true, again: true);
                    TakeWritten(chunks);
                }
            }
            else
            {
                if (parallel) { StageBroke(routed, lightingOn); Renderer.Threads.SetTransient(0); _log?.Info("AlloyRenderer: /alloy threads stood down by a StagePool fault; the frame re-staged serially (set /alloy threads again to re-arm)"); }
                StageShare(0, 1, main: true, again: false);
                TakeWritten(1);
            }
            StageTable.Audit(StageTable.Place(_stageDispatch.Lists.Pass));
        }
        int countersToFold = parallel ? _stageCounters.Length : 1;
        for (int w = 0; w < countersToFold; w++) FoldCounters(ref _stageCounters[w]);
        if (parallel) FrameZones.Add(FrameZones.Zone.Chase, tStage);
    }

    /// <summary>A worker threw, or has not come back. What became of its parts nobody said: some may be resolved and not written, some
    /// written and on no list. So the pass is staged again as from nothing, which marks every record, bound and caster it has, and
    /// whoever keeps something made of them is told that it moved. A worker still at it keeps the lists it has and stops at its next
    /// part. The one it is at it may yet write, by the old epoch, for which that part is staged anew.</summary>
    private static void StageBroke(int routed, bool lightingOn)
    {
        System.Threading.Volatile.Write(ref _stageDispatch.Lists.Over[0], 1);
        _stageDispatch.Lists = new();
        InvalidateRecords(RecordWhole.Marks);
        _recDirtyAll = true;       // a part this pass does not draw may have another texture's handle
        CasterGen++; BoxGen++;     // with the epoch the casters are collected, not only those who began to cast admitted
        StaticSetChanged();
        // who was to wait for a texture waits again
        _stageDep.Count = 0;
        Array.Clear(_stageDep.RegMask);
        NoteStagePass(routed, lightingOn);
    }

    private static void TakeWritten(int shares)
    {
        for (int w = 0; w < shares; w++) TakeWritten(w, ref _stageCounters[0]);
    }

    private static void EmitBatchRow(ref BatchRow row, int* slotTid, bool unlitByHandle, bool chartArmed,
                                     ref CutCursor cur, out int idxCountOut, out int rangeOut,
                                     out int drawnOut, out bool chartedOut,
                                     bool gpuCull = false, bool lodOn = false, bool hoistedFlags = false)
    {
        int i = row.Slot;
        int cls = row.Cls;
        bool lit = row.Lit;
        bool dis = row.Dis;
        int tid = row.Tid, slots = row.Slots;
        int idxCount = row.IdxCount;
        int v = row.Vao;
        uint mode = row.Mode;
        nint idxOff = row.IdxOff;
        int baseVertex = row.BaseVertex;
        int vKey = v | DbArenaVaoBit;
        int lvl = row.Lvl;
        int drawn = _oDbLevel[i];
        bool pre = row.Precomputed;
        int range = pre ? row.Range : (_oDbRecipe[i] >= 0 ? Db.DrawRecipe.Range(_oDbRecipe[i]) : -1);
        if (!hoistedFlags)
        {
            gpuCull = CullPass.Mode != CullPass.ModeOff && !_capturing;
            lodOn = MeshLod.On;
        }
        bool gpuLod = gpuCull && !(pre ? row.BaseRunOnly : DbBaseRunOnly(i));
        int idxCount1 = 0, idxCount2 = 0;
        nint idxOff1 = 0, idxOff2 = 0;
        byte gain1 = 0, gain2 = 0;
        if (gpuLod)
        {
            bool leafOk = LeafOk(cls, lit, row.Feat);
            if (chartArmed && (pre ? row.Bakeable : DbBakeable(i))
                && DbChart(i, range, 0, ref idxOff, ref baseVertex, ref idxCount, ref drawn))
            {
                chartedOut = true;
                int lodRange = MeshChart.RangeOf(MeshChart.DbSlot, range);
                if (lodRange >= 0)
                    LodRuns(lodRange, leafOk, out idxOff1, out idxCount1, out gain1, out idxOff2, out idxCount2, out gain2);
            }
            else
            {
                chartedOut = false;
                if (pre)
                {
                    idxOff1 = row.IdxOff1; idxCount1 = row.IdxCount1; idxOff2 = row.IdxOff2; idxCount2 = row.IdxCount2;
                    gain1 = row.Gain1; gain2 = row.Gain2;
                }
                else if (range >= 0)
                    LodRuns(range, leafOk, out idxOff1, out idxCount1, out gain1, out idxOff2, out idxCount2, out gain2);
            }
            if (lodOn)
            {
                // a leaf-card level is picked by distance alone (MeshLod.LeafRadius), as the cull's own pick does
                if ((gain1 | gain2) != 0) lvl = LeafRowLevel(i);
                int estLvl = lvl == 2 && idxCount2 > 0 ? 2 : lvl >= 1 && idxCount1 > 0 ? 1 : 0;
                int estCnt = estLvl == 2 ? idxCount2 : estLvl == 1 ? idxCount1 : idxCount;
                MeshLod.Drew(estLvl, estCnt);
                drawn = estLvl;
            }
        }
        else
        {
            DbRunsTracked(i, range, lvl, chartArmed, ref idxOff, ref baseVertex, ref idxCount, ref drawn, out chartedOut);
            // Ground a decal sheet lies on keeps its base run because a simplified one lifts it over the sheet
            // (DbDecalGround), and that rule takes every small part of such a tile with it. A leaf-card level moves
            // no vertex, so a crown standing in the tile still thins; a model with levels of its own does not.
            if (gpuCull && lodOn && range >= 0 && LeafOk(cls, lit, row.Feat) && !DbAuthoredLod(i))
            {
                int lodRange = chartedOut ? MeshChart.RangeOf(MeshChart.DbSlot, range) : range;
                if (lodRange >= 0)
                    LodRuns(lodRange, true, out idxOff1, out idxCount1, out gain1, out idxOff2, out idxCount2, out gain2);
                if (gain1 == 0) { idxOff1 = 0; idxCount1 = 0; }
                if (gain2 == 0) { idxOff2 = 0; idxCount2 = 0; }
                if ((gain1 | gain2) != 0)
                {
                    int leafLvl = LeafRowLevel(i);
                    if (leafLvl == 2 && idxCount2 > 0) { drawn = 2; MeshLod.Drew(2, idxCount2); }
                    else if (leafLvl >= 1 && idxCount1 > 0) { drawn = 1; MeshLod.Drew(1, idxCount1); }
                    else MeshLod.Drew(drawn, idxCount);
                }
                else MeshLod.Drew(drawn, idxCount);
            }
            else if (lodOn) MeshLod.Drew(drawn, idxCount);
        }
        _oLodBit[i] = DbArenaVaoBit;
        int feat = row.Feat;
        int blend = row.Blend;
        bool noCull = row.NoCull;
        IntPtr gobKey = row.GobKey;
        bool a2c = cls == (int)AlloyClass.Cutout && _oA2c[i];
        bool decal = row.Decal;
        // water the fluid path draws batches apart from water stock water still draws (VkWaterIssue)
        bool fluidOwned = cls == (int)AlloyClass.Water && FluidWater.IsFluidOwnedSlot(i);
        bool merge = MergesTextures(lit, cls, unlitByHandle);
        int tidKey = merge ? -2 : tid;
        bool sameSlots = cur.Groups != 0;
        if (!merge)
        {
            // the map tids, only for the batches that can cut on them: a merged lit batch reads its maps per draw
            LoadSlotTids(i, slotTid);
            if (sameSlots)
            {
                Span<int> prevTex = _gTexN.AsSpan((cur.Groups - 1) * MapSlots, MapSlots);
                for (int s = 0; sameSlots && s < MapSlots; s++)
                    sameSlots = prevTex[s] == slotTid[s];
            }
        }
        if (!sameSlots || lit != cur.KeyLit || vKey != cur.KeyVao || tidKey != cur.KeyTex || mode != cur.KeyMode
            || feat != cur.KeyFeat || dis != cur.KeyDis || cls != cur.KeyCls || blend != cur.KeyBlend
            || noCull != cur.KeyNoCull || gobKey != cur.KeyGob || a2c != cur.KeyA2c || decal != cur.KeyDecal
            || fluidOwned != cur.KeyFluid)
        {
            if (cur.Groups != 0 && noCull != cur.KeyNoCull && sameSlots && lit == cur.KeyLit && vKey == cur.KeyVao
                && tidKey == cur.KeyTex && mode == cur.KeyMode && feat == cur.KeyFeat && dis == cur.KeyDis
                && cls == cur.KeyCls && blend == cur.KeyBlend && fluidOwned == cur.KeyFluid) Counters._cullCuts++;
            long[]? by = cur.Groups == 0 || cls != cur.KeyCls ? null
                       : cls <= (int)AlloyClass.Cutout ? Counters._cutBy
                       : cls == (int)AlloyClass.Blended ? Counters._cutByBlend : null;
            if (by != null)
            {
                if (vKey != cur.KeyVao) by[0]++;
                if (feat != cur.KeyFeat) by[1]++;
                if (dis != cur.KeyDis) by[2]++;
                if (blend != cur.KeyBlend) by[3]++;
                if (noCull != cur.KeyNoCull) by[4]++;
                if (mode != cur.KeyMode) by[5]++;
                if (lit != cur.KeyLit) by[6]++;
                if (tidKey != cur.KeyTex || !sameSlots) by[7]++;
                if (gobKey != cur.KeyGob) by[8]++;
                if (a2c != cur.KeyA2c) by[9]++;
                if (decal != cur.KeyDecal) by[10]++;
            }
            int g = cur.Groups;
            _gStart[g] = cur.N; _gLen[g] = 0;
            _gLit[g] = lit; _gVao[g] = vKey; _gTex[g] = tid; _gMode[g] = mode;
            _gFeat[g] = feat; _gDis[g] = dis;
            _gCls[g] = (byte)cls; _gSrc[g] = row.Src; _gDst[g] = row.Dst; _gWash[g] = row.Wash;
            _gNoCull[g] = noCull; _gGob[g] = gobKey; _gA2c[g] = a2c;
            _gDecal[g] = decal;
            if (!merge)
            {
                Span<int> dstTex = _gTexN.AsSpan(g * MapSlots, MapSlots);
                for (int s = 0; s < MapSlots; s++) dstTex[s] = slotTid[s];
            }
            cur.Groups = g + 1;
            cur.KeyLit = lit; cur.KeyVao = vKey; cur.KeyTex = tidKey; cur.KeyMode = mode; cur.KeyFeat = feat;
            cur.KeyDis = dis; cur.KeyCls = cls; cur.KeyBlend = blend; cur.KeyNoCull = noCull;
            cur.KeyGob = gobKey; cur.KeyA2c = a2c; cur.KeyDecal = decal; cur.KeyFluid = fluidOwned;
        }
        int n = cur.N;
        _dCount[n] = idxCount;
        _dOff[n] = idxOff;
        _dBase[n] = baseVertex;
        // #242: the record this draw reads lives at the OWNERSHIP slot and outlives the frame; the draw
        // order does not, so the draw carries the slot rather than the record.
        _dSlot[n] = i;
        if (row.Moved)
        {
            if (pre)
            {
                if (row.MoverJoin)
                    NoteMoverDraw(n, row.Posed, row.Dangly, MoverDepthOf(cls, row.MoverCuts));
            }
            else
            {
                bool forwardHost = Issue.ForwardOnlyHost(lit, feat);
                bool blendedHost = Issue.BlendedAlphaHost(lit, feat);
                if (MoverJoins(cls, ShaderFeatures.OutOfPrepass(feat) || (blendedHost && ContentPrograms.OwnDepth(feat)),
                               ContentPrograms.MayMove(feat),
                               Issue.HostedBody(lit, feat) || forwardHost || blendedHost,
                               _blendDepth && _prepassFeat && !ContentPrograms.OwnDepth(feat)))
                    NoteMoverDraw(n, row.Posed, row.Dangly, MoverDepthOf(cls, ContentPrograms.Cuts(feat)));
            }
        }
        CullPass.Pack(ref _dSrc[n], idxCount, _dOff[n], _dBase[n], i, cur.Groups - 1, _gStart[cur.Groups - 1],
                      idxCount1, idxOff1, idxCount2, idxOff2, gain1, gain2);
        if (cls <= (int)AlloyClass.Cutout)
        {
            ref Sphere sp = ref _dSph[i];
            if (sp.Radius < NeverCull)
            {
                cur.Lox = MathF.Min(cur.Lox, sp.Center.X); cur.Hix = MathF.Max(cur.Hix, sp.Center.X);
                cur.Loy = MathF.Min(cur.Loy, sp.Center.Y); cur.Hiy = MathF.Max(cur.Hiy, sp.Center.Y);
                cur.Loz = MathF.Min(cur.Loz, sp.Center.Z); cur.Hiz = MathF.Max(cur.Hiz, sp.Center.Z);
                cur.MaxR = MathF.Max(cur.MaxR, sp.Radius);
            }
        }
        if (FrameDump.Capturing)
            FrameDump.Row_(cls, lit, v, _oDbRecipe[i], mode, feat, dis, blend, noCull, slots, merge,
                           idxCount, _dOff[n], _dBase[n], in _dData[i]);
        _gLen[cur.Groups - 1]++;
        cur.N = n + 1;
        if (noCull) Counters._twoSidedDraws++;
        if (row.HasGob) Counters._drawsGob++;
        idxCountOut = idxCount;
        rangeOut = range;
        drawnOut = drawn;
    }

    private static void SnapshotStaticBucket(StaticBucketCache sb, int g0, int bc, int d0, int sd,
                                             ReadOnlySpan<long> cutBy0, long cull0, long two0, long gob0,
                                             float bLox, float bHix, float bLoy, float bHiy, float bLoz, float bHiz, float bMaxR,
                                             bool hasBounds, int enrolCount, bool isBlend = false, long ownFade = 0)
    {
        sb.BatchCount = bc;
        sb.DrawCount = sd;
        sb.EnrolCount = enrolCount;
        sb.EnrolGen = 0;
        sb.ChartTris = 0; sb.LodTris0 = 0; sb.LodTris1 = 0; sb.LodTris2 = 0;
        sb.HasBounds = hasBounds;
        sb.Lox = bLox; sb.Hix = bHix; sb.Loy = bLoy; sb.Hiy = bHiy; sb.Loz = bLoz; sb.Hiz = bHiz; sb.MaxR = bMaxR;
        sb.CullCuts = Counters._cullCuts - cull0;
        sb.TwoSidedDraws = Counters._twoSidedDraws - two0;
        sb.DrawsGob = Counters._drawsGob - gob0;
        sb.OwnFade = ownFade;
        long[] cutSrc = isBlend ? Counters._cutByBlend : Counters._cutBy;
        RustHost.P19BatchesDiffCutCensus(sb.CutBy, cutSrc, cutBy0);
        if (bc == 0 || sd == 0) return;

        sb.EnsureBatchCap(bc);
        sb.EnsureDrawCap(sd);
        sb.EnsureEnrolCap(enrolCount);

        if (d0 != 0)
            RustHost.P19BatchesOffsetI32Slice(_gStart.AsSpan(g0, bc), sb.GStart.AsSpan(0, bc), -d0);
        else
            Array.Copy(_gStart, g0, sb.GStart, 0, bc);
        Array.Copy(_gLen, g0, sb.GLen, 0, bc);
        Array.Copy(_gLit, g0, sb.GLit, 0, bc);
        Array.Copy(_gVao, g0, sb.GVao, 0, bc);
        Array.Copy(_gTex, g0, sb.GTex, 0, bc);
        Array.Copy(_gMode, g0, sb.GMode, 0, bc);
        Array.Copy(_gFeat, g0, sb.GFeat, 0, bc);
        Array.Copy(_gDis, g0, sb.GDis, 0, bc);
        Array.Copy(_gCls, g0, sb.GCls, 0, bc);
        Array.Copy(_gSrc, g0, sb.GSrc, 0, bc);
        Array.Copy(_gDst, g0, sb.GDst, 0, bc);
        Array.Copy(_gWash, g0, sb.GWash, 0, bc);
        Array.Copy(_gNoCull, g0, sb.GNoCull, 0, bc);
        Array.Copy(_gGob, g0, sb.GGob, 0, bc);
        Array.Copy(_gA2c, g0, sb.GA2c, 0, bc);
        Array.Copy(_gDecal, g0, sb.GDecal, 0, bc);
        Array.Copy(_gTexN, g0 * MapSlots, sb.GTexN, 0, bc * MapSlots);

        Array.Copy(_dCount, d0, sb.DCount, 0, sd);
        Array.Copy(_dOff, d0, sb.DOff, 0, sd);
        Array.Copy(_dBase, d0, sb.DBase, 0, sd);
        Array.Copy(_dSlot, d0, sb.DSlot, 0, sd);
        Array.Copy(_dSrc, d0, sb.DSrc, 0, sd);
        byte[] dlvl = _batchCache.DLvlScratch;
        fixed (CullSrcRec* pSrc = sb.DSrc)
        {
            RustLodTrisOut lt = RustHost.P19BatchesRebaseCullSrcAndTris(
                pSrc, sb.DCount.AsSpan(0, sd), dlvl.AsSpan(0, sd), sd, g0, d0);
            sb.LodTris0 = lt.Lod0; sb.LodTris1 = lt.Lod1; sb.LodTris2 = lt.Lod2;
        }
        Array.Copy(dlvl, 0, sb.DLvl, 0, sd);
        if (enrolCount > 0)
        {
            Array.Copy(_batchCache.EnrolScratch, 0, sb.Enrols, 0, enrolCount);
            int ctris = 0;
            for (int e = 0; e < enrolCount; e++)
            {
                int ic = sb.Enrols[e].IdxCount;
                if (ic > 0) ctris += ic / 3;
            }
            sb.ChartTris = ctris;
        }
    }

    private static void EmitCachedStaticBucket(StaticBucketCache sb, bool chartArmed, bool bakeOn,
                                               bool lodOn, bool drawsInPlace, bool fullUnchanged,
                                               bool isBlend, ref CutCursor cur)
    {
        int bc = sb.BatchCount, sd = sb.DrawCount;
        if (bc == 0 || sd == 0) return;
        cur.ResetKey();
        int g0 = cur.Groups, d0 = cur.N;
        if (!fullUnchanged)
        {
            if (d0 != 0)
                RustHost.P19BatchesOffsetI32Slice(sb.GStart.AsSpan(0, bc), _gStart.AsSpan(g0, bc), d0);
            else
                Array.Copy(sb.GStart, 0, _gStart, g0, bc);
            Array.Copy(sb.GLen, 0, _gLen, g0, bc);
            Array.Copy(sb.GLit, 0, _gLit, g0, bc);
            Array.Copy(sb.GVao, 0, _gVao, g0, bc);
            Array.Copy(sb.GTex, 0, _gTex, g0, bc);
            Array.Copy(sb.GMode, 0, _gMode, g0, bc);
            Array.Copy(sb.GFeat, 0, _gFeat, g0, bc);
            Array.Copy(sb.GDis, 0, _gDis, g0, bc);
            Array.Copy(sb.GCls, 0, _gCls, g0, bc);
            Array.Copy(sb.GSrc, 0, _gSrc, g0, bc);
            Array.Copy(sb.GDst, 0, _gDst, g0, bc);
            Array.Copy(sb.GWash, 0, _gWash, g0, bc);
            Array.Copy(sb.GNoCull, 0, _gNoCull, g0, bc);
            Array.Copy(sb.GGob, 0, _gGob, g0, bc);
            Array.Copy(sb.GA2c, 0, _gA2c, g0, bc);
            Array.Copy(sb.GDecal, 0, _gDecal, g0, bc);
            Array.Copy(sb.GTexN, 0, _gTexN, g0 * MapSlots, bc * MapSlots);

            if (drawsInPlace)
            {
                // Draw arrays (_dCount/_dOff/_dBase/_dSlot) and OutBase are already in place at d0;
                // only update each CullSrcRec's Batch index when a prior dynamic bucket changed group count.
                fixed (CullSrcRec* pSrc = sb.DSrc, pDst = &_dSrc[d0])
                    RustHost.P19BatchesRelocateCullSrc(pSrc, pDst, sd, g0, d0, batchOnly: true);
            }
            else
            {
                Array.Copy(sb.DCount, 0, _dCount, d0, sd);
                Array.Copy(sb.DOff, 0, _dOff, d0, sd);
                Array.Copy(sb.DBase, 0, _dBase, d0, sd);
                Array.Copy(sb.DSlot, 0, _dSlot, d0, sd);
                if (g0 != 0 || d0 != 0)
                {
                    fixed (CullSrcRec* pSrc = sb.DSrc, pDst = &_dSrc[d0])
                        RustHost.P19BatchesRelocateCullSrc(pSrc, pDst, sd, g0, d0, batchOnly: false);
                }
                else
                {
                    Array.Copy(sb.DSrc, 0, _dSrc, d0, sd);
                }
            }
        }
        if (chartArmed && sb.EnrolCount > 0)
        {
            if (sb.ChartTris > 0) MeshChart.Drew(sb.ChartTris * 3);
            if (bakeOn)
            {
                if (LightmapBake.CanSkipEnrolBatch(sb.EnrolGen, sb.EnrolWinGen, sb.EnrolCanEnrol, sb.EnrolAnyUnenrolled))
                {
                    LightmapBake.AddCachedCensus(sb.CensusBaked, sb.CensusNoRect, sb.CensusRefused, sb.CensusPending, sb.CensusLandedUnbaked);
                }
                else
                {
                    LightmapBake.CaptureEnrolEpoch(out int genBefore, out _, out _);
                    LightmapBake.SnapshotCensus(out long b0, out long nr0, out long rf0, out long p0, out long lu0);
                    CachedEnrol[] enrols = sb.Enrols;
                    int ec = sb.EnrolCount;
                    for (int e = 0; e < ec; e++)
                    {
                        ref CachedEnrol ce = ref enrols[e];
                        LightmapBake.Enrol(ce.Slot, MeshChart.DbSlot, ce.Range);
                    }
                    LightmapBake.SnapshotCensus(out long b1, out long nr1, out long rf1, out long p1, out long lu1);
                    LightmapBake.CaptureEnrolEpoch(out int genAfter, out int winAfter, out bool canAfter);
                    if (genBefore == genAfter)
                    {
                        sb.CensusBaked = (int)(b1 - b0);
                        sb.CensusNoRect = (int)(nr1 - nr0);
                        sb.CensusRefused = (int)(rf1 - rf0);
                        sb.CensusPending = (int)(p1 - p0);
                        sb.CensusLandedUnbaked = (int)(lu1 - lu0);
                        sb.EnrolGen = genAfter;
                        sb.EnrolWinGen = winAfter;
                        sb.EnrolCanEnrol = canAfter;
                        sb.EnrolAnyUnenrolled = (nr1 - nr0) > 0;
                    }
                    else
                    {
                        sb.EnrolGen = 0;
                    }
                }
            }
        }
        if (lodOn)
        {
            if (sb.LodTris0 > 0) MeshLod.Drew(0, sb.LodTris0 * 3);
            if (sb.LodTris1 > 0) MeshLod.Drew(1, sb.LodTris1 * 3);
            if (sb.LodTris2 > 0) MeshLod.Drew(2, sb.LodTris2 * 3);
        }
        if (sb.HasBounds)
        {
            cur.Lox = MathF.Min(cur.Lox, sb.Lox); cur.Hix = MathF.Max(cur.Hix, sb.Hix);
            cur.Loy = MathF.Min(cur.Loy, sb.Loy); cur.Hiy = MathF.Max(cur.Hiy, sb.Hiy);
            cur.Loz = MathF.Min(cur.Loz, sb.Loz); cur.Hiz = MathF.Max(cur.Hiz, sb.Hiz);
            cur.MaxR = MathF.Max(cur.MaxR, sb.MaxR);
        }
        Counters._cullCuts += sb.CullCuts;
        long[] cutDst = isBlend ? Counters._cutByBlend : Counters._cutBy;
        RustHost.P19BatchesAddCutCensus(cutDst, sb.CutBy);
        Counters._twoSidedDraws += sb.TwoSidedDraws;
        Counters._drawsGob += sb.DrawsGob;
        Counters._ownFade += sb.OwnFade;
        cur.Groups = g0 + bc;
        cur.N = d0 + sd;
        cur.ResetKey();
    }

    private static int FinishBatches(ref CutCursor cur, bool dumping, long tRestage)
    {
        if (cur.Hix >= cur.Lox) CullPass.SetSpread(cur.Hix - cur.Lox, cur.Hiy - cur.Loy, cur.Hiz - cur.Loz, cur.MaxR);
        int groups = cur.Groups;
        bool orderFree = OitPass.OrderFree;
        if (orderFree)
        {
            for (int g = 0; g < groups; g++)
            {
                if (_gCls[g] == (byte)AlloyClass.Blended)
                    _gSitsOitScratch[g] = Issue.SitsOitOut(Issue.BlendedAlphaHost(_gLit[g], _gFeat[g]), _gSrc[g], _gDst[g]) ? (byte)1 : (byte)0;
            }
        }
        RustBatchBoundariesOut b = RustHost.P19BatchesComputeBoundaries(
            _gCls.AsSpan(0, groups),
            MemoryMarshal.Cast<bool, byte>(_gA2c.AsSpan(0, groups)),
            MemoryMarshal.Cast<bool, byte>(_gDecal.AsSpan(0, groups)),
            _gSitsOitScratch.AsSpan(0, groups),
            orderFree);
        _gCutoutStart = b.CutoutStart;
        _gOpaqueEnd = b.OpaqueEnd;
        _gBlendEnd = b.BlendEnd;
        _gWaterEnd = b.WaterEnd;
        _gA2cStart = b.A2cStart;
        _oitRange.From = b.OitFrom;
        _oitRange.To = b.OitTo;
        _drawN = cur.N;
        if (dumping) FrameDump.Finish(groups, _log);
        FrameZones.Add(FrameZones.Zone.Restage, tRestage);
        return groups;
    }

    private static bool AnyStagedInRange(int from, int to)
    {
        for (int k = from; k < to; k++)
            if (_pkVerdict[k] == Staged) return true;
        return false;
    }

    private static int CountStagedInRange(int from, int to)
    {
        int n = 0;
        for (int k = from; k < to; k++)
            if (_pkVerdict[k] == Staged) n++;
        return n;
    }

    /// <summary>Phase A of the Alloy block: walk this pass's order (<see cref="RouteParts"/>), revalidate every
    /// part, and stage the survivors into the multidraw argument arrays plus one per-draw SSBO record each,
    /// cutting a batch whenever the (class, program, VDO, texture, primitive, blend) key changes. Primitive
    /// mode is in the key because one multidraw carries a single mode. Returns the batch count.</summary>
    private static int BuildBatches(bool lightingOn)
    {
        if (_batchCache.PassFrameSeq != _frameSeq)
        {
            _batchCache.PassFrameSeq = _frameSeq;
            _batchCache.PassInFrame = 0;
            _batchCache.CacheTick++;
        }
        else
        {
            _batchCache.PassInFrame++;
        }
        int cacheIdx = _batchCache.PassInFrame;
        BatchCacheSlot? cacheSlot = cacheIdx < _batchCache.Slots.Length ? _batchCache.Slots[cacheIdx] : null;
        bool auditTick = (_frameSeq & (BatchAuditEvery - 1)) == 0;
        bool fullAudit = _fullPoll;
        bool dumping = FrameDump.Begin();
        bool unlitByHandle = UnlitSamplesByHandle;
        bool chartArmed = MeshChart.Armed;
        bool gpuCull = CullPass.Mode != CullPass.ModeOff && !_capturing;
        bool lodOn = MeshLod.On;
        int* slotTid = stackalloc int[MapSlots];

        long tScan = FrameZones.Now;
        bool wantFullArea = CullPass.Mode > CullPass.ModeOff && !_capturing && !_planar && _ownCount > 0;
        bool tryFastCache = !fullAudit && !dumping && cacheSlot != null && wantFullArea && cacheSlot.FullAreaStatic && cacheSlot.UseDynFastRoute;
        if (!tryFastCache) PrepareVisible();
        if (!fullAudit && !dumping && cacheSlot != null && ValidateBatchCache(cacheSlot, lightingOn, unlitByHandle, wantFullArea))
        {
            Span<int> dynFrom = stackalloc int[StaticOcBuckets];
            Span<int> dynTo = stackalloc int[StaticOcBuckets];
            int dynRouted = RoutePartsFromCache(cacheSlot, dynFrom, dynTo, out int dynOcCount, out int dynDecalEnd,
                                                skipVis: tryFastCache, gpuCull: gpuCull);
            if (_stageThreads > 0 && dynRouted >= MinStageParallel)
                StagePool.Prewake(Math.Min(_stageThreads, StagePool.MaxChunks - 1) + 1);
            _stageDispatch.LastRouted = dynRouted;
            cacheSlot.LastDynRouted = dynRouted;
            FrameZones.Add(FrameZones.Zone.Scan, tScan);

            long tCachedRestage = FrameZones.Now;
            _gCutoutStart = _gOpaqueEnd = _gBlendEnd = _gWaterEnd = _gA2cStart = 0;
            _mvN = 0; _mvSkinned = false; _mvDangly = false;
            if (_ownCount > _recOwnCap) { _recOwnCap = NextRecordOwnCap(_ownCount, _recOwnCap); _recDirtyAll = true; RecordUploads.Claim(RecordWhole.Owners); }
            BeginCasterTouched();
            StageSelectedRange(dynRouted, lightingOn);

            // Pack all static bucket draw ranges [0..staticDrawTotal) contiguously before dynamic draws
            // [staticDrawTotal..totalDraws) while preserving group order, whenever the last emitted group
            // lands at totalDraws (preserving AlloyRenderer.Frame's `_gStart[groups-1] + _gLen[groups-1]` cullDraws).
            int staticDrawTotal = 0;
            int lastStaticOcBucket = -1;
            for (int b = 0; b < StaticOcBuckets; b++)
            {
                StaticBucketCache sb = cacheSlot.Buckets[b];
                if (sb.BatchCount > 0 && sb.DrawCount > 0)
                {
                    staticDrawTotal += sb.DrawCount;
                    lastStaticOcBucket = b;
                }
            }
            StaticBucketCache sbBlend = cacheSlot.Buckets[StaticBlendBucket];
            bool hasStaticBlend = sbBlend.BatchCount > 0 && sbBlend.DrawCount > 0;
            if (hasStaticBlend) staticDrawTotal += sbBlend.DrawCount;
            int lastDynOcBucket = -1;
            for (int b = StaticOcBuckets - 1; b >= 0; b--)
                if (AnyStagedInRange(dynFrom[b], dynTo[b])) { lastDynOcBucket = b; break; }
            bool hasStagedDecals = AnyStagedInRange(dynOcCount, dynDecalEnd);
            bool hasStagedAfterStaticBlend = AnyStagedInRange(dynDecalEnd, dynRouted);
            bool splitDraws = RustHost.P19BatchesShouldSplitDraws(
                hasStagedAfterStaticBlend, hasStaticBlend, lastDynOcBucket, lastStaticOcBucket, hasStagedDecals);

            var cur = CutCursor.Start();
            bool bakeOn = LightmapBake.Enabled;
            bool sameSrc = _stageDispatch.LastSrcSlot == cacheSlot
                        && _stageDispatch.LastSrcBuildId == cacheSlot.SrcBuildId
                        && _stageDispatch.LastSrcSplitDraws == splitDraws;
            int prevSrcN = _stageDispatch.LastSrcCount;
            int dirtyStart = sameSrc ? int.MaxValue : 0;
            int staticN = 0, dynN = staticDrawTotal;

            for (int b = 0; b < StaticOcBuckets; b++)
            {
                StaticBucketCache sb = cacheSlot.Buckets[b];
                if (sb.BatchCount > 0 && sb.DrawCount > 0)
                {
                    if (splitDraws) cur.N = staticN;
                    int g0 = cur.Groups, d0 = cur.N;
                    bool drawsInPlace = sameSrc && d0 == cacheSlot.BucketD0[b];
                    bool fullUnchanged = drawsInPlace && g0 == cacheSlot.BucketG0[b];
                    if (!fullUnchanged)
                    {
                        if (d0 < dirtyStart) dirtyStart = d0;
                        cacheSlot.BucketD0[b] = d0;
                        cacheSlot.BucketG0[b] = g0;
                    }
                    EmitCachedStaticBucket(sb, chartArmed, bakeOn, lodOn, drawsInPlace, fullUnchanged, isBlend: false, ref cur);
                    if (splitDraws) staticN = cur.N;
                }
                if (splitDraws) cur.N = dynN;
                for (int k = dynFrom[b]; k < dynTo[b]; k++)
                {
                    if (_pkVerdict[k] != Staged) continue;
                    int n0 = cur.N;
                    CullSrcRec prev = dirtyStart > n0 ? _dSrc[n0] : default;
                    EmitBatchRow(ref _bRow[k], slotTid, unlitByHandle, chartArmed, ref cur, out _, out _, out _, out _,
                                 gpuCull, lodOn, hoistedFlags: true);
                    if (dirtyStart > n0 && (n0 >= prevSrcN || !SameCullSrcRec(in prev, in _dSrc[n0])))
                        dirtyStart = n0;
                }
                if (splitDraws) dynN = cur.N;
            }
            if (splitDraws) cur.N = dynN;
            for (int k = dynOcCount; k < dynDecalEnd; k++)
            {
                if (_pkVerdict[k] != Staged) continue;
                int n0 = cur.N;
                CullSrcRec prev = dirtyStart > n0 ? _dSrc[n0] : default;
                EmitBatchRow(ref _bRow[k], slotTid, unlitByHandle, chartArmed, ref cur, out _, out _, out _, out _,
                             gpuCull, lodOn, hoistedFlags: true);
                if (dirtyStart > n0 && (n0 >= prevSrcN || !SameCullSrcRec(in prev, in _dSrc[n0])))
                    dirtyStart = n0;
            }
            if (splitDraws) dynN = cur.N;
            if (hasStaticBlend)
            {
                if (splitDraws) cur.N = staticN;
                int g0 = cur.Groups, d0 = cur.N;
                bool drawsInPlace = sameSrc && d0 == cacheSlot.BucketD0[StaticBlendBucket];
                bool fullUnchanged = drawsInPlace && g0 == cacheSlot.BucketG0[StaticBlendBucket];
                if (!fullUnchanged)
                {
                    if (d0 < dirtyStart) dirtyStart = d0;
                    cacheSlot.BucketD0[StaticBlendBucket] = d0;
                    cacheSlot.BucketG0[StaticBlendBucket] = g0;
                }
                EmitCachedStaticBucket(sbBlend, chartArmed, bakeOn, lodOn, drawsInPlace, fullUnchanged, isBlend: true, ref cur);
                if (splitDraws) staticN = cur.N;
            }
            if (splitDraws) cur.N = dynN;
            for (int k = dynDecalEnd; k < dynRouted; k++)
            {
                if (_pkVerdict[k] != Staged) continue;
                int n0 = cur.N;
                CullSrcRec prev = dirtyStart > n0 ? _dSrc[n0] : default;
                EmitBatchRow(ref _bRow[k], slotTid, unlitByHandle, chartArmed, ref cur, out _, out _, out _, out _,
                             gpuCull, lodOn, hoistedFlags: true);
                if (dirtyStart > n0 && (n0 >= prevSrcN || !SameCullSrcRec(in prev, in _dSrc[n0])))
                    dirtyStart = n0;
            }
            if (splitDraws) cur.N = Math.Max(cur.N, staticN);
            if (dirtyStart < cur.N)
            {
                _dSrcDirtyStart = dirtyStart;
                _dSrcVersion++;
            }
            else if (cur.N != prevSrcN)
            {
                _dSrcDirtyStart = cur.N;
                _dSrcVersion++;
            }
            _stageDispatch.LastSrcSlot = cacheSlot;
            _stageDispatch.LastSrcBuildId = cacheSlot.SrcBuildId;
            _stageDispatch.LastSrcCount = cur.N;
            _stageDispatch.LastSrcSplitDraws = splitDraws;
            return FinishBatches(ref cur, dumping, tCachedRestage);
        }

        if (tryFastCache) PrepareVisible();
        if (_stageThreads > 0 && _stageDispatch.LastRouted >= MinStageParallel)
            StagePool.Prewake(Math.Min(_stageThreads, StagePool.MaxChunks - 1) + 1);

        bool sameCam = cacheSlot != null && cacheSlot.HasLastCamera
                    && Vector3.DistanceSquared(_eyePos, cacheSlot.LastEye) <= 1e-8f
                    && SamePassPlanes(cacheSlot.LastPlanes, _eyePos);
        bool captureFullArea = !fullAudit && !dumping && cacheSlot != null && wantFullArea
                            && !_recDirtyAll && _ownCount <= _recOwnCap && !_texStalePending && MeshChart.InFlight == 0;
        bool capturing = captureFullArea || (!wantFullArea && !fullAudit && !dumping && cacheSlot != null && sameCam);
        if (cacheSlot != null)
        {
            // A preview or reflection must not reset the main scene's deny periods.
            ulong curArea = AreaClock.Epoch;
            _batchCache.TrackMain = captureFullArea && _batchCache.MainScene == _dbPassScene.Value
                                 && _batchCache.MainAreaEpoch == curArea;
            if (captureFullArea && !_batchCache.TrackMain)
            {
                _batchCache.MainScene = _dbPassScene.Value;
                _batchCache.MainAreaEpoch = curArea;
                _batchCache.LastPart = SceneDb.Parts.MarkClock;
                _batchCache.LastOwner = SceneDb.Objects.MarkClock;
                Array.Clear(_batchCache.SkipStaticUntil);
                Array.Clear(_batchCache.SkipStaticStrikes);
                Array.Clear(_batchCache.SkipStaticEnroll);
            }
            cacheSlot.LastEye = _eyePos;
            Array.Copy(_passPlanes, cacheSlot.LastPlanes, 6);
            cacheSlot.HasLastCamera = true;
            if (!capturing && !fullAudit && !dumping) cacheSlot.Valid = false;
        }

        Span<int> stFrom = stackalloc int[StaticCacheBuckets];
        Span<int> stTo = stackalloc int[StaticCacheBuckets];
        Span<int> dyFrom = stackalloc int[StaticOcBuckets];
        Span<int> dyTo = stackalloc int[StaticOcBuckets];
        int uncachedStaticCount = 0;
        int uncachedStaticBlendCount = 0;
        int capDynDecalEnd = 0;
        long staticBlendOwnFade = 0;
        int routed = capturing
            ? RoutePartsForStaticCache(stFrom, stTo, dyFrom, dyTo, out uncachedStaticCount, out uncachedStaticBlendCount,
                                       out capDynDecalEnd, out staticBlendOwnFade, captureFullArea, gpuCull)
            : RouteParts(prepare: false);
        _stageDispatch.LastRouted = routed;
        FrameZones.Add(FrameZones.Zone.Scan, tScan);

        long tRestage = FrameZones.Now;
        _gCutoutStart = _gOpaqueEnd = _gBlendEnd = _gWaterEnd = _gA2cStart = 0;
        _mvN = 0; _mvSkinned = false; _mvDangly = false;   // #392: this pass's mover list, whether or not a velocity pass consumes it
        // #242: the persistent buffer grows in chunks to the high-water ownership count and never shrinks.
        // Chunked growth avoids reallocating and re-uploading the whole SSBO on every single streaming arrival.
        if (_ownCount > _recOwnCap) { _recOwnCap = NextRecordOwnCap(_ownCount, _recOwnCap); _recDirtyAll = true; RecordUploads.Claim(RecordWhole.Owners); }
        BeginCasterTouched();
        StageSelectedRange(routed, lightingOn);
        // BW2: on a cadence (and every frame under /alloy poll 1), rebuild every staged row the way the cut
        // used to gather it and count the disagreements. The rows decide what is drawn, so this is the check
        // that the move was a move.
        if (fullAudit || auditTick) AuditBatchRows(routed);

        var fullCur = CutCursor.Start();
        int prevFullSrcN = _stageDispatch.LastSrcCount;
        if (!capturing)
        {
            for (int k = 0; k < routed; k++)
                if (_pkVerdict[k] == Staged)
                    EmitBatchRow(ref _bRow[k], slotTid, unlitByHandle, chartArmed, ref fullCur, out _, out _, out _, out _,
                                 gpuCull, lodOn, hoistedFlags: true);
            if (fullCur.N > 0 || prevFullSrcN > 0) { _dSrcDirtyStart = 0; _dSrcVersion++; }
            _stageDispatch.LastSrcSlot = null;
            _stageDispatch.LastSrcBuildId = 0;
            _stageDispatch.LastSrcCount = fullCur.N;
            _stageDispatch.LastSrcSplitDraws = false;
            return FinishBatches(ref fullCur, dumping, tRestage);
        }

        int capStaticDrawTotal = 0;
        int capLastStaticOc = -1;
        for (int b = 0; b < StaticOcBuckets; b++)
        {
            int c = CountStagedInRange(stFrom[b], stTo[b]);
            if (c > 0) { capStaticDrawTotal += c; capLastStaticOc = b; }
        }
        int capStaticBlendCount = CountStagedInRange(stFrom[StaticBlendBucket], stTo[StaticBlendBucket]);
        capStaticDrawTotal += capStaticBlendCount;
        int capLastDynOc = -1;
        for (int b = StaticOcBuckets - 1; b >= 0; b--)
            if (AnyStagedInRange(dyFrom[b], dyTo[b])) { capLastDynOc = b; break; }
        int capDynBlendStart = stTo[StaticBlendBucket];
        bool capHasDecals = AnyStagedInRange(capDynBlendStart, capDynDecalEnd);
        bool capHasAfterStaticBlend = AnyStagedInRange(capDynDecalEnd, routed);
        bool capSplitDraws = RustHost.P19BatchesShouldSplitDraws(
            capHasAfterStaticBlend, capStaticBlendCount > 0, capLastDynOc, capLastStaticOc, capHasDecals);

        int pendingRows = 0;
        int offersBefore = MeshChart.Offered;
        bool captureValid = cacheSlot != null && !_recDirtyAll && _ownCount <= _recOwnCap && !_texStalePending;
        int watchN = 0, objWatchN = 0, ocSlotN = 0, blendSlotN = 0;
        int objTick = _batchCache.NextObjectTick();
        Array.Clear(cacheSlot!.StaticMask, 0, cacheSlot.StaticMask.Length);
        Array.Clear(cacheSlot.StaticDisMask, 0, cacheSlot.StaticDisMask.Length);
        Array.Clear(cacheSlot.StaticObjMask, 0, cacheSlot.StaticObjMask.Length);
        Span<long> cutBy0 = stackalloc long[Counters.CutTermCount];
        int capStaticN = 0, capDynN = capStaticDrawTotal;

        for (int b = 0; b < StaticOcBuckets; b++)
        {
            int sf = stFrom[b], st = stTo[b];
            if (st > sf)
            {
                if (capSplitDraws) fullCur.N = capStaticN;
                fullCur.ResetKey();
                int g0 = fullCur.Groups, d0 = fullCur.N;
                long cull0 = Counters._cullCuts, two0 = Counters._twoSidedDraws, gob0 = Counters._drawsGob;
                Counters._cutBy.AsSpan().CopyTo(cutBy0);
                float bLox = float.MaxValue, bLoy = float.MaxValue, bLoz = float.MaxValue;
                float bHix = float.MinValue, bHiy = float.MinValue, bHiz = float.MinValue, bMaxR = 0f;
                bool hasBounds = false;
                int enrolN = 0, dlvlN = 0;
                for (int k = sf; k < st; k++)
                {
                    if (_pkVerdict[k] != Staged)
                    {
                        uncachedStaticCount = MaxFastUncachedStatic + 1;
                        continue;
                    }
                    ref BatchRow row = ref _bRow[k];
                    if (row.Moved || row.Posed || row.Dangly)
                    {
                        DemoteStaticSlot(row.Slot);
                        captureValid = false;
                    }
                    else if (_gate[row.Slot].TexStale || _recTexStamp[row.Slot] != _stageTexSerial || _recTexStamp[row.Slot] == 0)
                    {
                        if (pendingRows < MaxFastUncachedStatic)
                        {
                            if (pendingRows >= _batchCache.Retrying.Length)
                                Array.Resize(ref _batchCache.Retrying,
                                             Math.Min(MaxFastUncachedStatic, Math.Max(256, _batchCache.Retrying.Length * 2)));
                            _batchCache.Retrying[pendingRows] = row.Slot;
                        }
                        pendingRows++;
                        captureValid = false;
                    }
                    EmitBatchRow(ref row, slotTid, unlitByHandle, chartArmed, ref fullCur,
                                 out int idxCountOut, out int rangeOut, out int drawnOut, out bool chartedOut,
                                 gpuCull, lodOn, hoistedFlags: true);
                    if (!captureValid) continue;
                    int slot = row.Slot, part = _oDbPart[slot];
                    DbId obj = SceneDb.PartObj[part];
                    int o = obj.Index;
                    _batchCache.DLvlScratch[dlvlN++] = (byte)Math.Clamp(drawnOut, 0, 255);
                    if (rangeOut > 0) MeshArena.MarkStaticRange(rangeOut);
                    if (chartedOut)
                    {
                        int lodRange = MeshChart.RangeOf(MeshChart.DbSlot, rangeOut);
                        if (lodRange > 0) MeshArena.MarkStaticRange(lodRange);
                        _batchCache.EnrolScratch[enrolN++] = new CachedEnrol { Slot = slot, Range = rangeOut, IdxCount = idxCountOut };
                    }
                    bool disLt1 = SceneDb.PartDissolve[part] < 1f;
                    _batchCache.WatchScratch[watchN++] = new StaticWatch
                    {
                        Slot = slot,
                        Part = part,
                        CanCut = CanCutSlot(slot),
                        DissolveLt1 = disLt1 ? (byte)1 : (byte)0,
                    };
                    if (_batchCache.ObjSeenTick[o] != objTick)
                    {
                        _batchCache.ObjSeenTick[o] = objTick;
                        cacheSlot.StaticObjMask[o >> 6] |= 1UL << (o & 63);
                        if (objWatchN >= _batchCache.ObjWatchScratch.Length)
                            Array.Resize(ref _batchCache.ObjWatchScratch, _batchCache.ObjWatchScratch.Length * 2);
                        _batchCache.ObjWatchScratch[objWatchN++] = new ObjWatch
                        {
                            Obj = o,
                            WetRoot = WetRootObj(o),
                            ObjId = obj,
                            LodShown = SceneDb.ObjLodShown[o],
                        };
                    }
                    _batchCache.OcSlotScratch[ocSlotN++] = slot;
                    cacheSlot.StaticMask[slot >> 6] |= 1UL << (slot & 63);
                    if (disLt1) cacheSlot.StaticDisMask[slot >> 6] |= 1UL << (slot & 63);
                    ref Sphere sp = ref _dSph[slot];
                    if (sp.Radius < NeverCull)
                    {
                        hasBounds = true;
                        bLox = MathF.Min(bLox, sp.Center.X); bHix = MathF.Max(bHix, sp.Center.X);
                        bLoy = MathF.Min(bLoy, sp.Center.Y); bHiy = MathF.Max(bHiy, sp.Center.Y);
                        bLoz = MathF.Min(bLoz, sp.Center.Z); bHiz = MathF.Max(bHiz, sp.Center.Z);
                        bMaxR = MathF.Max(bMaxR, sp.Radius);
                    }
                }
                if (captureValid && fullCur.Groups > g0)
                {
                    cacheSlot.BucketD0[b] = d0;
                    cacheSlot.BucketG0[b] = g0;
                    SnapshotStaticBucket(cacheSlot.Buckets[b], g0, fullCur.Groups - g0, d0, fullCur.N - d0,
                                         cutBy0, cull0, two0, gob0, bLox, bHix, bLoy, bHiy, bLoz, bHiz, bMaxR,
                                         hasBounds, enrolN);
                }
                else
                {
                    cacheSlot.Buckets[b].BatchCount = 0;
                    cacheSlot.Buckets[b].DrawCount = 0;
                }
                fullCur.ResetKey();
                if (capSplitDraws) capStaticN = fullCur.N;
            }
            else
            {
                cacheSlot.Buckets[b].BatchCount = 0;
                cacheSlot.Buckets[b].DrawCount = 0;
            }
            if (capSplitDraws) fullCur.N = capDynN;
            for (int k = dyFrom[b]; k < dyTo[b]; k++)
                if (_pkVerdict[k] == Staged)
                    EmitBatchRow(ref _bRow[k], slotTid, unlitByHandle, chartArmed, ref fullCur, out _, out _, out _, out _,
                                 gpuCull, lodOn, hoistedFlags: true);
            if (capSplitDraws) capDynN = fullCur.N;
        }
        if (capSplitDraws) fullCur.N = capDynN;
        for (int k = capDynBlendStart; k < capDynDecalEnd; k++)
            if (_pkVerdict[k] == Staged)
                EmitBatchRow(ref _bRow[k], slotTid, unlitByHandle, chartArmed, ref fullCur, out _, out _, out _, out _,
                             gpuCull, lodOn, hoistedFlags: true);
        if (capSplitDraws) capDynN = fullCur.N;
        {
            int sf = stFrom[StaticBlendBucket], st = stTo[StaticBlendBucket];
            if (st > sf)
            {
                if (capSplitDraws) fullCur.N = capStaticN;
                fullCur.ResetKey();
                int g0 = fullCur.Groups, d0 = fullCur.N;
                long cull0 = Counters._cullCuts, two0 = Counters._twoSidedDraws, gob0 = Counters._drawsGob;
                Counters._cutByBlend.AsSpan().CopyTo(cutBy0);
                int enrolN = 0, dlvlN = 0;
                for (int k = sf; k < st; k++)
                {
                    if (_pkVerdict[k] != Staged)
                    {
                        uncachedStaticCount = MaxFastUncachedStatic + 1;
                        uncachedStaticBlendCount = MaxFastUncachedStatic + 1;
                        continue;
                    }
                    ref BatchRow row = ref _bRow[k];
                    if (row.Moved || row.Posed || row.Dangly)
                    {
                        DemoteStaticSlot(row.Slot);
                        captureValid = false;
                    }
                    else if (_gate[row.Slot].TexStale || _recTexStamp[row.Slot] != _stageTexSerial || _recTexStamp[row.Slot] == 0)
                    {
                        if (pendingRows < MaxFastUncachedStatic)
                        {
                            if (pendingRows >= _batchCache.Retrying.Length)
                                Array.Resize(ref _batchCache.Retrying,
                                             Math.Min(MaxFastUncachedStatic, Math.Max(256, _batchCache.Retrying.Length * 2)));
                            _batchCache.Retrying[pendingRows] = row.Slot;
                        }
                        pendingRows++;
                        captureValid = false;
                    }
                    EmitBatchRow(ref row, slotTid, unlitByHandle, chartArmed, ref fullCur,
                                 out int idxCountOut, out int rangeOut, out int drawnOut, out bool chartedOut,
                                 gpuCull, lodOn, hoistedFlags: true);
                    if (!captureValid) continue;
                    int slot = row.Slot, part = _oDbPart[slot];
                    DbId obj = SceneDb.PartObj[part];
                    int o = obj.Index;
                    _batchCache.DLvlScratch[dlvlN++] = (byte)Math.Clamp(drawnOut, 0, 255);
                    if (rangeOut > 0) MeshArena.MarkStaticRange(rangeOut);
                    if (chartedOut)
                    {
                        int lodRange = MeshChart.RangeOf(MeshChart.DbSlot, rangeOut);
                        if (lodRange > 0) MeshArena.MarkStaticRange(lodRange);
                        _batchCache.EnrolScratch[enrolN++] = new CachedEnrol { Slot = slot, Range = rangeOut, IdxCount = idxCountOut };
                    }
                    bool disLt1 = SceneDb.PartDissolve[part] < 1f;
                    _batchCache.WatchScratch[watchN++] = new StaticWatch
                    {
                        Slot = slot,
                        Part = part,
                        CanCut = CanCutSlot(slot),
                        DissolveLt1 = disLt1 ? (byte)1 : (byte)0,
                    };
                    if (_batchCache.ObjSeenTick[o] != objTick)
                    {
                        _batchCache.ObjSeenTick[o] = objTick;
                        cacheSlot.StaticObjMask[o >> 6] |= 1UL << (o & 63);
                        if (objWatchN >= _batchCache.ObjWatchScratch.Length)
                            Array.Resize(ref _batchCache.ObjWatchScratch, _batchCache.ObjWatchScratch.Length * 2);
                        _batchCache.ObjWatchScratch[objWatchN++] = new ObjWatch
                        {
                            Obj = o,
                            WetRoot = WetRootObj(o),
                            ObjId = obj,
                            LodShown = SceneDb.ObjLodShown[o],
                        };
                    }
                    blendSlotN++;
                    cacheSlot.StaticMask[slot >> 6] |= 1UL << (slot & 63);
                    if (disLt1) cacheSlot.StaticDisMask[slot >> 6] |= 1UL << (slot & 63);
                }
                if (captureValid && fullCur.Groups > g0)
                {
                    cacheSlot.BucketD0[StaticBlendBucket] = d0;
                    cacheSlot.BucketG0[StaticBlendBucket] = g0;
                    SnapshotStaticBucket(cacheSlot.Buckets[StaticBlendBucket], g0, fullCur.Groups - g0, d0, fullCur.N - d0,
                                         cutBy0, cull0, two0, gob0, 0f, 0f, 0f, 0f, 0f, 0f, 0f,
                                         hasBounds: false, enrolN, isBlend: true, ownFade: staticBlendOwnFade);
                }
                else
                {
                    cacheSlot.Buckets[StaticBlendBucket].BatchCount = 0;
                    cacheSlot.Buckets[StaticBlendBucket].DrawCount = 0;
                }
                fullCur.ResetKey();
                if (capSplitDraws) capStaticN = fullCur.N;
            }
            else
            {
                cacheSlot.Buckets[StaticBlendBucket].BatchCount = 0;
                cacheSlot.Buckets[StaticBlendBucket].DrawCount = 0;
            }
        }
        if (capSplitDraws) fullCur.N = capDynN;
        for (int k = capDynDecalEnd; k < routed; k++)
            if (_pkVerdict[k] == Staged)
                EmitBatchRow(ref _bRow[k], slotTid, unlitByHandle, chartArmed, ref fullCur, out _, out _, out _, out _,
                             gpuCull, lodOn, hoistedFlags: true);
        if (capSplitDraws) fullCur.N = Math.Max(fullCur.N, capStaticN);

        int dynRoutedN = routed - ocSlotN - blendSlotN;
        // A pending material invalidates this capture. On the next pass only the few
        // unsettled slots take the live route, which still resolves their textures.
        // Leave bulk streaming alone so it cannot demote an entire area.
        if (captureFullArea && pendingRows > 0 && pendingRows <= MaxFastUncachedStatic
            && uncachedStaticCount <= MaxFastUncachedStatic - pendingRows)
            for (int j = 0; j < pendingRows; j++)
            {
                int rSlot = _batchCache.Retrying[j];
                _batchCache.SkipStaticEnroll[rSlot] = _gate[rSlot].EnrollGen;
                _batchCache.SkipStaticUntil[rSlot] = _frameSeq + StaticDenyCooldown1;
            }
        if (captureValid && MeshChart.Offered == offersBefore && MeshChart.InFlight == 0)
        {
            if (watchN > cacheSlot.Watch.Length)
                cacheSlot.Watch = new StaticWatch[Math.Max(256, Math.Max(watchN, cacheSlot.Watch.Length * 2))];
            if (objWatchN > cacheSlot.ObjWatch.Length)
                cacheSlot.ObjWatch = new ObjWatch[Math.Max(128, Math.Max(objWatchN, cacheSlot.ObjWatch.Length * 2))];
            if (ocSlotN > cacheSlot.StaticOcSlots.Length)
                cacheSlot.StaticOcSlots = new int[Math.Max(256, Math.Max(ocSlotN, cacheSlot.StaticOcSlots.Length * 2))];
            OrderWatch(_batchCache.WatchScratch, cacheSlot.Watch, watchN, _sortComp);
            Array.Copy(_batchCache.ObjWatchScratch, 0, cacheSlot.ObjWatch, 0, objWatchN);
            Array.Copy(_batchCache.OcSlotScratch, 0, cacheSlot.StaticOcSlots, 0, ocSlotN);
            cacheSlot.WatchCount = watchN;
            cacheSlot.ObjWatchCount = objWatchN;
            cacheSlot.StaticOcCount = ocSlotN;
            if (captureFullArea && uncachedStaticCount <= MaxFastUncachedStatic)
            {
                if (uncachedStaticCount > cacheSlot.UncachedStaticOc.Length)
                    cacheSlot.UncachedStaticOc = new int[Math.Min(MaxFastUncachedStatic, Math.Max(256, Math.Max(uncachedStaticCount, cacheSlot.UncachedStaticOc.Length * 2)))];
                if (uncachedStaticCount > 0)
                    Array.Copy(_batchCache.UncachedStaticScratch, 0, cacheSlot.UncachedStaticOc, 0, uncachedStaticCount);
                cacheSlot.UncachedStaticOcCount = uncachedStaticCount;
                cacheSlot.UseDynFastRoute = true;
            }
            else
            {
                cacheSlot.UncachedStaticOcCount = 0;
                cacheSlot.UseDynFastRoute = false;
            }
            cacheSlot.HasStaticBlend = OitPass.OrderFree;
            if (captureFullArea && OitPass.OrderFree && uncachedStaticBlendCount <= MaxFastUncachedStatic)
            {
                if (uncachedStaticBlendCount > cacheSlot.UncachedStaticBlend.Length)
                    cacheSlot.UncachedStaticBlend = new int[Math.Min(MaxFastUncachedStatic, Math.Max(256, Math.Max(uncachedStaticBlendCount, cacheSlot.UncachedStaticBlend.Length * 2)))];
                if (uncachedStaticBlendCount > 0)
                    Array.Copy(_batchCache.UncachedStaticBlendScratch, 0, cacheSlot.UncachedStaticBlend, 0, uncachedStaticBlendCount);
                cacheSlot.UncachedStaticBlendCount = uncachedStaticBlendCount;
                cacheSlot.UseBlendFastRoute = true;
            }
            else
            {
                cacheSlot.UncachedStaticBlendCount = 0;
                cacheSlot.UseBlendFastRoute = false;
            }
            cacheSlot.BuildPartClock = SceneDb.Parts.StaticMarkClock;
            cacheSlot.BuildObjClock = SceneDb.Objects.StaticMarkClock;
            cacheSlot.BuildPartRawClock = SceneDb.Parts.MarkClock;
            cacheSlot.BuildObjRawClock = SceneDb.Objects.MarkClock;
            cacheSlot.DissolveClock = DbKeyhole.DissolveClock;
            cacheSlot.WetClock = FluidWater.WetClock;
            cacheSlot.BuoyancyClock = FluidWater.BuoyancyClock;
            cacheSlot.WaterfallClock = FluidWater.WaterfallClock;
            cacheSlot.WaterOwnClock = FluidWater.WaterOwnClock;
            cacheSlot.AnimLodGen = DbAnim.LodGen;
            if (captureFullArea)
            {
                _batchCache.LastPart = cacheSlot.BuildPartRawClock;
                _batchCache.LastOwner = cacheSlot.BuildObjRawClock;
            }
            cacheSlot.SceneVal = _dbPassScene.Value;
            cacheSlot.Lighting = lightingOn;
            cacheSlot.UnlitByHandle = unlitByHandle;
            cacheSlot.Capturing = _capturing;
            cacheSlot.Planar = _planar;
            cacheSlot.MirrorZ = _mirrorZ;
            cacheSlot.SceneEnv = _sceneEnv;
            cacheSlot.RecEpoch = _recEpoch;
            cacheSlot.DbSetGen = DbSetGen;
            cacheSlot.StaticDbSetGen = StaticDbSetGen;
            cacheSlot.StaticKeyGen = _orderSort.StaticKeyGen;
            cacheSlot.StaticBatchGen = StaticBatchGen;
            cacheSlot.VisBuiltAt = _visBuiltAt;
            cacheSlot.VisIndexGen = _visIndexGen;
            cacheSlot.EnrollGen = _enrollGen;
            cacheSlot.TexSerial = _stageTexSerial;
            cacheSlot.HandlesZeroed = HandlesZeroed;
            cacheSlot.VkTexGen = VkTextures.WorldMutateGen;
            cacheSlot.OitOrderFree = OitPass.OrderFree;
            cacheSlot.OitDedupes = OitPass.Dedupes;
            cacheSlot.PrepassFeat = _prepassFeat;
            cacheSlot.BlendDepth = _blendDepth;
            cacheSlot.Ghost = Renderer.Ghost.V;
            cacheSlot.Prepass = _depthPrepass;
            cacheSlot.DepthEqual = _depthEqual;
            cacheSlot.BakeEnabled = LightmapBake.Enabled;
            cacheSlot.ChartArmed = chartArmed;
            cacheSlot.NoStaticLights = LightmapBake.NoStaticLights;
            cacheSlot.ChartDone = MeshChart.Done;
            cacheSlot.LodEpoch = MeshArena.StaticLodEpoch;
            cacheSlot.LodOn = lodOn;
            cacheSlot.LeafOn = Lod.Leaves.V;
            cacheSlot.LodScale = _lodScale;
            cacheSlot.LodPx1 = Lod.Px1.V;
            cacheSlot.LodPx2 = Lod.Px2.V;
            cacheSlot.LodBias = Lod.Bias.V;
            cacheSlot.CharLodOn = Lod.Chars.V;
            cacheSlot.PlayerFull = Lod.PlayerFull.V;
            cacheSlot.CharLodPx1 = Lod.CharPx1.V;
            cacheSlot.CharLodPx2 = Lod.CharPx2.V;
            cacheSlot.PlayerRoot = _playerLod.PlayerRoot;
            cacheSlot.EyePos = _eyePos;
            cacheSlot.FocusPos = FrameInputs.Focus;
            Array.Copy(_passPlanes, cacheSlot.Planes, 6);
            cacheSlot.LastDynRouted = dynRoutedN;
            cacheSlot.FullAreaStatic = captureFullArea;
            cacheSlot.Valid = true;
            cacheSlot.SrcBuildId = ++_stageDispatch.NextSrcBuildId;
            if (fullCur.N > 0 || prevFullSrcN > 0) { _dSrcDirtyStart = 0; _dSrcVersion++; }
            _stageDispatch.LastSrcSlot = cacheSlot;
            _stageDispatch.LastSrcBuildId = cacheSlot.SrcBuildId;
            _stageDispatch.LastSrcCount = fullCur.N;
            _stageDispatch.LastSrcSplitDraws = capSplitDraws;
        }
        else
        {
            cacheSlot.Valid = false;
            if (fullCur.N > 0 || prevFullSrcN > 0) { _dSrcDirtyStart = 0; _dSrcVersion++; }
            _stageDispatch.LastSrcSlot = null;
            _stageDispatch.LastSrcBuildId = 0;
            _stageDispatch.LastSrcCount = fullCur.N;
            _stageDispatch.LastSrcSplitDraws = false;
        }
        return FinishBatches(ref fullCur, dumping, tRestage);
    }

    /// <summary>One row per ROUTED rank, so the ownership table's size is the bound (a pass with no visible set
    /// walks the whole order). ~80 bytes x <see cref="MaxOwned"/> = 13 MB, which is a quarter of what the record
    /// block beside it already holds (<c>_dData</c> is 72 floats per slot, 47 MB) and is the same trade every
    /// other per-slot column here makes: the walk must not allocate, so its worst case is resident.</summary>
    private static readonly BatchRow[] _bRow = StageTable.Pinned<BatchRow>(MaxOwned);

    /// <summary>The mesh LOD level a row draws at this frame, off the cull's own sphere and the pass's eye; 0 for a
    /// model that ships its own <c>.lod</c> and for ground a decal sheet lies on (<see cref="DbBaseRunOnly"/>).</summary>
    /// <summary>May this draw take a leaf-card level -- a share of its mesh's cards? Only where the stage pays
    /// the missing cards back in opacity (cx_lodalpha.glsl): the stock lit stages of the blended class. A content
    /// stage computes its own alpha, an unlit one never reads the gain, and an opaque part has no alpha to raise.</summary>
    internal static bool LeafOk(int cls, bool lit, int feat)
        => cls == (int)AlloyClass.Blended && lit && feat < (int)ShaderFeature.Content0 && Lod.Leaves.V;

    /// <summary>An arena range's two coarse runs for the cull's per-view pick, each with its gain (0 = a simplified
    /// run). A leaf-card level is left out for a draw that may not take one.</summary>
    private static void LodRuns(int range, bool leafOk, out nint off1, out int cnt1, out byte gain1,
                                out nint off2, out int cnt2, out byte gain2)
    {
        Db.MeshArena.LeafLevels(range, out off1, out cnt1, out gain1, out off2, out cnt2, out gain2);
        if (leafOk) return;
        if (gain1 != 0) { off1 = 0; cnt1 = 0; gain1 = 0; }
        if (gain2 != 0) { off2 = 0; cnt2 = 0; gain2 = 0; }
    }

    /// <summary><see cref="RowLevel"/> for a draw on leaf-card levels: the same curve over a sphere of
    /// <see cref="MeshLod.LeafRadius"/> at the part's distance, which is what cx_cull_c.glsl compares.</summary>
    internal static int LeafRowLevel(int i)
    {
        if (!MeshLod.On || _lodScale <= 0f) return 0;
        ref Sphere lsp = ref _dSph[i];
        if (lsp.Radius >= NeverCull) return 0;
        float dx = lsp.Center.X - _eyePos.X, dy = lsp.Center.Y - _eyePos.Y, dz = lsp.Center.Z - _eyePos.Z;
        float dist = MathF.Sqrt(dx * dx + dy * dy + dz * dz);
        ClassifySlotCharacter(i, out bool isChar, out bool isPlayer);
        return isChar
            ? MeshLod.CharacterLevel(MeshLod.LeafRadius, dist, _lodScale, isPlayer)
            : MeshLod.Level(MeshLod.LeafRadius, dist, _lodScale);
    }

    internal static int RowLevel(int i)
    {
        if (!MeshLod.On || _lodScale <= 0f || DbBaseRunOnly(i)) return 0;
        ref Sphere lsp = ref _dSph[i];
        if (lsp.Radius >= NeverCull) return 0;
        float dx = lsp.Center.X - _eyePos.X, dy = lsp.Center.Y - _eyePos.Y, dz = lsp.Center.Z - _eyePos.Z;
        float dist = MathF.Sqrt(dx * dx + dy * dy + dz * dz);
        ClassifySlotCharacter(i, out bool isChar, out bool isPlayer);
        return isChar
            ? MeshLod.CharacterLevel(lsp.Radius, dist, _lodScale, isPlayer)
            : MeshLod.Level(lsp.Radius, dist, _lodScale);
    }

    /// <summary>BW2: one frame in this many rebuilds every staged <see cref="BatchRow"/> the old way and counts
    /// the disagreements. Power of two.</summary>
    private const int BatchAuditEvery = 64;
    private static long _bAudited, _bMismatch;
    private static int _bLogged;

    /// <summary>BW2: the row against the columns it was gathered from. A mismatch is a draw the cut would have
    /// issued differently -- a wrong index range, a batch that should have been cut and was not -- so the first
    /// few are named and the rest counted on the period line, which must read 0.</summary>
    private static void AuditBatchRows(int routed)
    {
        for (int k = 0; k < routed; k++)
        {
            if (_pkVerdict[k] != Staged) continue;
            BatchRow was = _bRow[k];
            int i = _pass[k];
            if (was.Slot != i) { BatchMismatch(k, i, "slot"); continue; }
            // CX-120: the audit rebuilds a row the way the ENGINE path builds one -- off _oEntry, the census
            // and the engine prim table, none of which a DB slot has. It reported a mismatch on every DB row
            // and would have gone on doing so for ever, which is worse than no audit: a check that is always
            // red is a check nobody reads. It needs a DB-mode rebuild of its own before it means anything.
            if (_oDbPart[i] >= 0) continue;
            _bAudited++;
            int feat = ShaderFeatures.WithPose((int)_oFeat[i * 4], _oBone[i] >= 0);
            int blend = (_oWash[i] << 16) | (AlloyClasses.Blends(_passCls[k]) ? (_oSrc[i] << 8) | _oDst[i] : 0);
            IntPtr gobKey = OitPass.Dedupes && _passCls[k] == (int)AlloyClass.Blended
                            && OitGrouped(DbObjAlpha(i), _oDecal[i] != 0, _oWash[i]) ? RunKey(i) : IntPtr.Zero;
            bool posed = _oBone[i] >= 0, dangly = !posed && DanglyPrevNow(i);
            bool moved = SlotMoverNow(i, posed, dangly);
            // The LOD level is the one field the row DERIVES rather than copies, and it derives it on a worker
            // from two pass-wide statics -- so it is the field this audit exists for: a wrong level picks the
            // wrong MeshLod.Range, sets the wrong LodVaoBit and cuts the batch in the wrong place.
            int lvl = 0;
            if (MeshLod.On && _lodScale > 0f)
            {
                ref Sphere lsp = ref _dSph[i];
                if (lsp.Radius < NeverCull)
                {
                    float dx = lsp.Center.X - _eyePos.X, dy = lsp.Center.Y - _eyePos.Y, dz = lsp.Center.Z - _eyePos.Z;
                    lvl = MeshLod.Level(lsp.Radius, MathF.Sqrt(dx * dx + dy * dy + dz * dz), _lodScale);
                }
            }
            string bad =
                  was.Cls != _passCls[k] ? "class"
                : was.Lit != _oLit[i] ? "lit"
                : was.Dis != (_pkDis[k] != 0) ? "dissolve"
                : was.Tid != _recTid[i] ? "diffuse tid"
                : was.Slots != _recSlotMask[i] ? "slot mask"
                : was.IdxCount != _cIdx[i] ? "index count"
                : was.IdxOff != _cOff[i] ? "index offset"
                : was.BaseVertex != _cBase[i] ? "base vertex"
                : was.Vao != _oVao[i] ? "vao"
                : was.Item != _oItem[i] ? "vdo item"
                : was.Mode != _primTable[_oPrim[i]] ? "primitive mode"
                : was.Feat != feat ? "feature"
                : was.Blend != blend ? "blend"
                : was.NoCull != _oNoCull[i] ? "two-sided"
                : was.GobKey != gobKey ? "run gob"
                : was.Entry != _oEntry[i] ? "census entry"
                : was.HasGob != (_oGob[i] != IntPtr.Zero) ? "instanced"
                : was.Moved != moved || was.Posed != posed || was.Dangly != dangly ? "mover"
                : was.Lvl != lvl ? "LOD level"
                : was.Src != _oSrc[i] || was.Dst != _oDst[i] || was.Wash != _oWash[i] ? "blend factors"
                : null;
            if (bad != null) BatchMismatch(k, i, bad);
        }
    }

    private static void BatchMismatch(int k, int i, string what)
    {
        _bMismatch++;
        if (_bLogged >= 6) return;
        _bLogged++;
        _log?.Always($"AlloyRenderer: [batchcheck] frame {_frameSeq} rank {k} slot {i}: the staged row's {what} "
                   + "is not what the batch cut would have gathered -- the packed batch key is wrong, so this "
                   + "frame's batches or draw arguments are too");
    }

    /// <summary>The <c>[alloy]</c> clause for the row audit.</summary>
    private static string BatchAuditNote()
        => _bAudited == 0 ? "" : $"; batchcheck {_bMismatch} mismatch(es) over {_bAudited} row(s) (must be 0)";

    private static void ResetBatchAuditPeriod() { _bAudited = 0; _bMismatch = 0; }

    private const byte Skipped = 0, Staged = 1, Deferred = 2;
    /// <summary>Per-stage counters, one set per chunk, folded into the period statics after the join -- the
    /// hot ones every part touches. Rare skip counters go through <see cref="Inc"/> instead.</summary>
    internal struct StageCounters
    {
        public long OwnDissolve, NrmDeclared, NrmBound, RecStable, RecWritten, RecSettled;
        public long DisAsked, DisNoFeat, DisNoLit;
        public bool CastChanged;
    }
    private static readonly StageCounters[] _stageCounters = new StageCounters[StagePool.MaxChunks];
    private static void FoldCounters(ref StageCounters c)
    {
        Counters._ownDissolve += c.OwnDissolve; Counters._nrmDeclared += c.NrmDeclared; Counters._nrmBound += c.NrmBound;
        Counters._recStable += c.RecStable; Counters._recWritten += c.RecWritten; Counters._recSettled += c.RecSettled;
        _disAsked += c.DisAsked;
        _disNoFeat += c.DisNoFeat; _disNoLit += c.DisNoLit;
        if (c.CastChanged) CasterGen++;
        c = default;
    }
    private static void Inc(ref long x) => System.Threading.Interlocked.Increment(ref x);
    private static ulong Handle(int tid, bool main) => main ? HandleFor(tid) : HandleLookup(tid);
    /// <summary>One chunk of the parallel stage: a static partition of the routed range. Chunk 0 is the main
    /// thread's own share; every chunk runs as a worker (<c>main: false</c>) so the path is one path. A worker that comes to it after
    /// its run was given up still finds the lists of that run, for there is no other before it is done.</summary>
    internal static void StageRange(int w, int chunks)
    {
        StageLists lists = System.Threading.Volatile.Read(ref _stageDispatch.ForWorkers);
        if (StageShare(lists, w, chunks, main: false, again: false)) _stageDispatch.AnyDeferred = true;
        GC.KeepAlive(lists);   // Rust has only addresses, and a run that was given up has let go of them
    }

    /// <summary>Settles what it can of share <paramref name="w"/> and stages the rest of it in full; <paramref name="again"/>, only
    /// what a worker deferred of a share that was staged. Whether a part was deferred.</summary>
    private static bool StageShare(int w, int chunks, bool main, bool again) => StageShare(_stageDispatch.Lists, w, chunks, main, again);

    private static bool StageShare(StageLists lists, int w, int chunks, bool main, bool again)
    {
        ref StageCounters c = ref _stageCounters[main ? 0 : w];
        ref StageTable.Shared share = ref lists.Shares[w];
        if (!again)
        {
            share = StageTable.Share(StageTable.Place(lists.Pass), w, chunks);
            c.RecStable += share.Settled; c.RecSettled += share.Settled;
        }
        bool lightingOn = _stageDispatch.Lighting, deferred = false;
        ReadOnlySpan<int> left = lists.Left.AsSpan(share.From, share.Left);
        Span<StageTable.Todo> todo = lists.Todo.AsSpan(share.From, share.Left);
        LookFacts look = default;
        int n = 0;
        foreach (int one in left)
        {
            if (System.Threading.Volatile.Read(ref lists.Over[0]) != 0) return false;
            int k = one >> 1;
            if (again)
            {
                if (_pkVerdict[k] != Deferred) continue;
                FrameZones.Count(FrameZones.Ev.Deferred);
            }
            byte v = StageDbPart(k, _pass[k], lightingOn, wasSettled: (one & 1) != 0, ref c, main, ref look, out StageTable.Todo t);
            // Rust says that it staged a part, where it did
            _pkVerdict[k] = v == Staged ? Skipped : v;
            if (v == Staged || (t.Facts & StageTable.Fact.Renamed) != 0) todo[n++] = t;
            deferred |= v == Deferred;
        }
        if (n > 0)
        {
            lists.Wrote[w] = StageTable.Write(StageTable.Place(lists.Pass), share.From, n);
            lists.Written[w] = n;
        }
        return deferred;
    }

    /// <summary>Says what this pass has to the stage. Nothing of it changes before the last worker is done.</summary>
    private static void NoteStagePass(int routed, bool lightingOn)
    {
        FluidWaterState water = FluidWater.State;
        if (_stageDispatch.Columns[0].Cls == null) _stageDispatch.Columns[0] = StageColumns();
        StageLists lists = _stageDispatch.Lists;
        Array.Clear(lists.Written);
        lists.Pass[0] = new StageTable.Pass
        {
            Slot = StageTable.Place(_pass), Cls = StageTable.Place(_passCls), Dis = StageTable.Place(_passDis),
            Verdict = StageTable.Place(_pkVerdict), Dissolving = StageTable.Place(_pkDis), Row = StageTable.Place(_bRow), Left = StageTable.Place(lists.Left),
            Bone = StageTable.Place(_oBone), Lit = StageTable.Place(_oLit), TexStamp = StageTable.Place(_recTexStamp),
            Record = StageTable.Place(_dData), Params = StageTable.Place(_oParam), Sphere = StageTable.Place(_dSph),
            Entered = StaleAuditOn && _saEnter.Length >= MaxOwned ? StageTable.Place(_saEnter) : null,
            Composed = StageTable.Place(DbAnim.ComposeCount), Wet = StageTable.Place(water.WetUpperByObj), Bobs = StageTable.Place(water.BuoyKindByObj),
            BobUp = StageTable.Place(water.BuoyZByObj), BobBy = StageTable.Place(water.BuoyMatByObj),
            Authored = (nint*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(SceneDb.ObjSeamLodModel1)),
            Columns = StageTable.Place(_stageDispatch.Columns), Todo = StageTable.Place(lists.Todo),
            Dirty = StageTable.Place(lists.Dirty), Touched = StageTable.Place(lists.Touched), Bounds = StageTable.Place(lists.Bounds), Over = StageTable.Place(lists.Over),
            PoseNow = PoseTable.NowAt, PoseBefore = PoseTable.BeforeAt, Poses = Math.Min(_boneSlots, PoseTable.Slots), DanglyFrame = _dpSeq,
            PartClock = SceneDb.Parts.MarkClock, ObjClock = SceneDb.Objects.MarkClock,
            UnseenOpacity = Unseen.Dress.Opacity, UnseenGlow = Unseen.Dress.Glow, OutlineOnly = Renderer.Highlight.V == Renderer.HighlightOutlineOnly,
            Leaves = Lod.Leaves.V, Track = StaleAuditOn,
            Routed = routed, Slots = MaxOwned, Objects = SceneDb.MaxObjects, Epoch = _recEpoch, Frame = _frameSeq,
            TexSerial = _stageTexSerial, LodEpoch = MeshArena.LodEpoch,
            AnyWet = FluidWater.HasAnyWet, AnyBob = FluidWater.HasAnyBob, Lighting = lightingOn,
            Lod = new()
            {
                Eye = _eyePos, Scale = _lodScale, Px1 = Lod.Px1.V, Px2 = Lod.Px2.V, CharPx1 = Lod.CharPx1.V, CharPx2 = Lod.CharPx2.V,
                Bias = Lod.Bias.V, Player = _playerLod.PlayerRoot, On = MeshLod.On, Chars = Lod.Chars.V, PlayerFull = Lod.PlayerFull.V,
            },
        };
    }

    /// <summary>What a pass has and what its shares write that is not a part's own.</summary>
    private sealed class StageLists
    {
        /// <summary>What the pass has, in a row of its own, and what each share of it left.</summary>
        public readonly StageTable.Pass[] Pass = StageTable.Pinned<StageTable.Pass>(1);
        public readonly StageTable.Shared[] Shares = new StageTable.Shared[StagePool.MaxChunks];
        /// <summary>What each share wrote and of how many parts, until the game thread took it (<see cref="TakeWritten(int, ref StageCounters)"/>).</summary>
        public readonly StageTable.Wrote[] Wrote = new StageTable.Wrote[StagePool.MaxChunks];
        public readonly int[] Written = new int[StagePool.MaxChunks];
        /// <summary>Of each share, from its first rank on, what the full stage has to do (<see cref="StageTable.Pass.Left"/>).</summary>
        public readonly int[] Left = StageTable.Pinned<int>(MaxOwned);
        public readonly StageTable.Todo[] Todo = StageTable.Pinned<StageTable.Todo>(MaxOwned);
        /// <summary>Of each share, from twice its first rank on, what it leaves for the lists of the whole pass
        /// (<see cref="StageTable.Pass.Dirty"/>).</summary>
        public readonly int[] Dirty = StageTable.Pinned<int>(2 * MaxOwned), Touched = StageTable.Pinned<int>(2 * MaxOwned), Bounds = StageTable.Pinned<int>(2 * MaxOwned);
        /// <summary>Not 0 once the run was given up: whoever still works at it stops.</summary>
        public readonly int[] Over = StageTable.Pinned<int>(1);
    }

    private const int MinStageParallel = 512;
    private sealed class StageDispatchState
    {
        public int LastRouted;
        public int Routed;
        public bool Lighting;
        public bool AnyDeferred;
        /// <summary>The lists of the pass, others once a run was given up; and those of the last run the pool had.</summary>
        public StageLists Lists, ForWorkers;
        public StageDispatchState() => Lists = ForWorkers = new();
        /// <summary>Where the slots' columns are, from the first pass on.</summary>
        public readonly StageTable.Columns[] Columns = StageTable.Pinned<StageTable.Columns>(1);
        /// <summary>The routed parts from which the pool takes a share, which a check lowers.</summary>
        public int MinParallel = MinStageParallel;
        /// <summary>A check's stand-in for the pool: runs the chunks in the order it likes.</summary>
        public Func<int, bool>? Turns;
        public BatchCacheSlot? LastSrcSlot;
        public int LastSrcBuildId;
        public int LastSrcCount;
        public int NextSrcBuildId;
        public bool LastSrcSplitDraws;
    }
    private static readonly StageDispatchState _stageDispatch = new();
    /// <summary><c>/alloy threads N</c>: worker threads beside the main thread for the stage. 0 = serial.</summary>
    private static int _stageThreads => Renderer.Threads.V;
    private static readonly byte[] _pkVerdict = StageTable.Pinned<byte>(MaxOwned), _pkDis = StageTable.Pinned<byte>(MaxOwned);

    private static StageTable.Columns StageColumns() => new()
    {
        Cls = StageTable.Place(_oCls), Src = StageTable.Place(_oSrc), Dst = StageTable.Place(_oDst), Wash = StageTable.Place(_oWash),
        Decal = StageTable.Place(_oDecal), NoCull = StageTable.Place(_oNoCull), Moves = StageTable.Place(_oMx), Entry = StageTable.Place(_oEntry),
        Feat = (Vector4*)StageTable.Place(_oFeat), Cos = StageTable.Place(_oCos), Sin = StageTable.Place(_oSin),
        Tid = StageTable.Place(_recTid), Slots = StageTable.Place(_recSlotMask),
        IdxOff = StageTable.Place(_cOff), IdxCount = StageTable.Place(_cIdx), BaseVertex = StageTable.Place(_cBase),
        CentreX = StageTable.Place(_oCx), CentreY = StageTable.Place(_oCy), CentreZ = StageTable.Place(_oCz), Radius = StageTable.Place(_oR),
        BoxX = StageTable.Place(_oBx), BoxY = StageTable.Place(_oBy), BoxZ = StageTable.Place(_oBz), BoxRadius = StageTable.Place(_oBr),
        WorldBox = StageTable.Place(_oBox), CullBox = StageTable.Place(_dBox),
        CastSphere = StageTable.Place(_dCastSph), CastSlack = StageTable.Place(_dCastSlack),
        CastModel = StageTable.Place(_recCastModel), CastMovedAt = StageTable.Place(_recMovedAt),
        CastOk = StageTable.Place(_castOk), CastFaded = StageTable.Place(_castFaded), Fading = StageTable.Place(_oFading),
        CastKey = StageTable.Place(_sphDirty.CastKey), MovedAt = StageTable.Place(_mvMovedAt), DanglyAt = StageTable.Place(_oDpAt),
    };

    /// <summary>Stage the sky's draws behind the batch records, in the engine's own order -- current sky, then
    /// the one fading in over it, then the cross-fade gob. One record per part, carrying the model matrix
    /// <see cref="SkyBox"/> composed off the engine's matrix stack and the role's alpha in <c>rot.w</c>. Every
    /// term is re-read live: a part that does not resolve this frame hands the whole sky back.</summary>
    private static void StageSky()
    {
        _skyN = 0; _skyFirst = _drawN;
        StageDbSky(_dbPassScene);
    }

    /// <summary>The main view's inverse view-projection, noted at the sky pass for the resolve's horizon band
    /// (<see cref="PostChain"/>): a far-depth pixel below the band is fog, not sky. Default = no dome drew this
    /// view, so every far-depth pixel is the fog-coloured clear and is graded like the fogged geometry.</summary>
    internal static Matrix4x4 SkyInvVp;

    /// <summary>Pick this slot's charted range, or offer its mesh to the charter if it has none. A chart is the
    /// same arena section with the chart lane filled, so picking it is three integers, and
    /// <see cref="LightmapBake.Enrol"/> on the back of it is the whole of baked lighting -- nothing else mints
    /// a rect. Main thread; offers are budgeted, since each takes the arena lock and allocates the job.</summary>
    private static bool DbChart(int i, int range, int lvl, ref nint idxOff, ref int baseVertex, ref int idxCount, ref int drawn)
    {
        if (range < 0) return false;
        if (MeshChart.Range(ref _oChart[i], MeshChart.DbSlot, range, lvl,
                            out int cb, out nint co, out int cc, out int clvl) && cc > 0)
        {
            idxOff = co; baseVertex = cb; idxCount = cc; drawn = clvl;
            MeshChart.Drew(cc);
            LightmapBake.Enrol(i, MeshChart.DbSlot, range);
            return true;
        }
        if (_dbOfferBudget > 0 && MeshChart.HasRoom() && MeshChart.OfferDb(range)) _dbOfferBudget--;
        return false;
    }

    /// <summary>The run a DB draw takes, in order: the charted copy of this mesh where one has LANDED (the
    /// same lookup that enrols the slot for the lightmap), else the plain range's own run at the level the
    /// batch row earned. A chart that has not landed -- or was refused, which is for the session -- must
    /// fall through: most of a scene is bakeable, so an <c>else</c> here is full detail for every tile.</summary>
    internal static void DbRuns(int i, int range, int lvl, bool chartArmed,
                                ref nint idxOff, ref int baseVertex, ref int idxCount, ref int drawn)
        => DbRunsTracked(i, range, lvl, chartArmed, ref idxOff, ref baseVertex, ref idxCount, ref drawn, out _);

    private static void DbRunsTracked(int i, int range, int lvl, bool chartArmed,
                                      ref nint idxOff, ref int baseVertex, ref int idxCount, ref int drawn, out bool charted)
    {
        if (chartArmed && DbBakeable(i)
            && DbChart(i, range, lvl, ref idxOff, ref baseVertex, ref idxCount, ref drawn))
        { charted = true; return; }
        charted = false;
        if (lvl > 0) ArenaLevelRuns(range, lvl, ref idxOff, ref baseVertex, ref idxCount, ref drawn);
    }

    /// <summary>An arena range's index run at detail level <paramref name="lvl"/>, in place of the base run
    /// the stage resolved. A level the simplifier declined falls back to the finest that exists, so a part
    /// never draws nothing; <paramref name="drawn"/> carries the level actually served, which is what the
    /// per-level tally counts. False = nothing to substitute and the base run stands.</summary>
    internal static bool ArenaLevelRuns(int range, int lvl, ref nint idxOff, ref int baseVertex,
                                        ref int idxCount, ref int drawn)
    {
        if (range < 0 || !Db.MeshArena.Runs(range, lvl, out int bv, out nint off, out int cnt, out int level)
            || cnt <= 0) return false;
        idxOff = off; baseVertex = bv; idxCount = cnt; drawn = level;
        return true;
    }

}
