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

/// <summary>BATCH BUILDING. Revalidating every Alloy part against the live scene and staging its record; who is drawn, in
/// which order and in which batches is Rust's (<see cref="RouteTable"/>, <see cref="BatchTable"/>). Hot: nothing on this path allocates.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>What a pass has for the route.</summary>
    private static RouteTable.Pass RoutePass()
    {
        FluidWaterState water = FluidWater.State;
        Unseen.Look dress = Unseen.Dress;
        RouteTable.Ask ask = 0;
        void Is(bool so, RouteTable.Ask what) { if (so) ask |= what; }
        Is(_passFrustumOk, RouteTable.Ask.Perspective);
        Is(_fullPoll, RouteTable.Ask.Poll);
        Is(_visList, RouteTable.Ask.Listed);
        Is(OitPass.OrderFree, RouteTable.Ask.Free);
        Is(OitPass.Dedupes, RouteTable.Ask.Dedupes);
        Is(UnlitSamplesByHandle, RouteTable.Ask.ByHandle);
        Is(CullPass.Mode != CullPass.ModeOff && !_capturing, RouteTable.Ask.GpuCull);
        Is(FluidWater.HasAnyWet, RouteTable.Ask.AnyWet);
        Is(FluidWater.HasAnyBob, RouteTable.Ask.AnyBobs);
        Is(dress.Glow, RouteTable.Ask.UnseenGlows);
        var pass = new RouteTable.Pass
        {
            Slot = StageTable.Place(_pass), Cls = StageTable.Place(_passCls), Alpha = StageTable.Place(_passAlpha), Dissolves = StageTable.Place(_passDis),
            Columns = PlacedColumns(), Held = StageTable.Place(_oTri), Lit = StageTable.Place(_oLit), Bone = StageTable.Place(_oBone),
            Coverage = StageTable.Place(_oA2c), Sphere = StageTable.Place(_dSph), Record = StageTable.Place(_dData),
            Wet = StageTable.Place(water.WetUpperByObj), Bobs = StageTable.Place(water.BuoyKindByObj),
            Traits = ContentPrograms.PairTraits(out int features), Features = features, Flags = ask, Scene = _dbPassScene.Value,
            Frame = _frameSeq, Epoch = _recEpoch, Enroll = _enrollGen, DanglyFrame = _dpSeq, UnseenOpacity = dress.Opacity, Eye = _eyePos,
        };
        _passPlanes.CopyTo(pass.Planes);
        return pass;
    }

    /// <summary>What the route of a pass said, in the counters and at the seats.</summary>
    private static void Routed(in RouteTable.Routed did)
    {
        _routeIn += did.InView; _routeOut += did.Out; _routeStale += did.Stale;
        Counters._skipForeignScene += did.Foreign; Counters._skipLod += did.Level; Counters._skipFogTile += did.Unexplored; Counters._ownFade += did.Fading;
        ref StageCounters c = ref _stageCounters[0];
        c.DisAsked += did.Keyhole; c.DisNoFeat += did.Whole; c.DisNoLit += did.Unlit;
        for (int k = 0; k < did.UncastCount; k++) SetCastOk(did.Uncast[k], false);
        for (int k = 0; k < did.AskedCount; k++) ContentPrograms.AskReady(did.Asked[k]);
        if (did.Built) FrameZones.Count(FrameZones.Ev.VisRebuild);
        if (did.Audit.Missed > 0 && _visLogged < VisLogCap) LogVisMiss(in did.Audit);
    }

    /// <summary>The passes of a frame are told apart by their number in it, and what C# counts over what they keep.</summary>
    private sealed class PassState
    {
        public int Frame = -1, InFrame;
        /// <summary>A check has every pass looked through (<see cref="BatchTable.Audit"/>).</summary>
        public bool AuditAll;
        public readonly BakeCensus[] Bakes = new BakeCensus[BatchTable.Passes * BatchTable.Buckets];
    }

    /// <summary>What the bake said of the charted draws of a bucket, good for as long as nothing of it changes
    /// (<see cref="LightmapBake.CanSkipEnrolBatch"/>); <see cref="Gen"/> is 0 when it was not counted.</summary>
    private struct BakeCensus
    {
        /// <summary>The build of the kept pass it is of (<see cref="BatchTable.Built.Kept"/>).</summary>
        public int Build;
        public int Gen, WinGen;
        public bool CanEnrol, AnyUnenrolled;
        public int Baked, NoRect, Refused, Pending, LandedUnbaked;
    }

    private static readonly PassState _passState = new();

    /// <summary>What a pass is and is made of. It is said again behind the stage, for that may have changed some of it.</summary>
    private static void Describe(ref BatchTable.Pass pass, bool lightingOn, bool bare, bool stale)
    {
        static uint Bit(bool so, int at) => so ? 1u << at : 0u;
        var f = (BatchTable.Is)0;
        void Is(bool so, BatchTable.Is what) { if (so) f |= what; }
        bool charts = MeshChart.Armed, levels = MeshLod.On;
        Is(bare, BatchTable.Is.Bare);
        Is(CullPass.Mode > CullPass.ModeOff && !_capturing && !_planar && _ownCount > 0, BatchTable.Is.Area);
        Is(StagePool.IsOut, BatchTable.Is.Hung);
        Is(_recDirtyAll || _ownCount > _recOwnCap, BatchTable.Is.Unsettled);
        Is(MeshChart.InFlight != 0, BatchTable.Is.Charting);
        Is(stale, BatchTable.Is.Stale);
        Is(Unseen.HasAny, BatchTable.Is.Unseen);
        Is(charts, BatchTable.Is.Charts);
        Is(_dbOfferBudget > 0 && MeshChart.HasRoom(), BatchTable.Is.Offers);
        Is(levels, BatchTable.Is.Levels);
        pass.Flags = f;
        pass.Clocks = new() { Dissolve = DbKeyhole.DissolveClock, Shown = DbAnim.LodGen, Wet = FluidWater.WetClock, Bobs = FluidWater.BuoyancyClock };
        pass.Keys = new()
        {
            Handles = HandlesZeroed, WorldTextures = VkTextures.WorldMutateGen, Scene = _dbPassScene.Value,
            Switches = Bit(lightingOn, 0) | Bit(UnlitSamplesByHandle, 1) | Bit(_capturing, 2) | Bit(_planar, 3) | Bit(_sceneEnv, 4)
                     | Bit(OitPass.OrderFree, 5) | Bit(OitPass.Dedupes, 6) | Bit(_prepassFeat, 7) | Bit(_blendDepth, 8) | Bit(_depthPrepass, 9) | Bit(_depthEqual, 10)
                     | Bit(LightmapBake.Enabled, 11) | Bit(LightmapBake.NoStaticLights, 12) | Bit(charts, 13) | Bit(levels, 14) | Bit(Lod.Leaves.V, 15),
            Epoch = _recEpoch, Still = StaticBatchGen, Falls = FluidWater.WaterfallClock, Fluid = FluidWater.WaterOwnClock, Order = OrderTable.Now.Whole,
            Textures = TexRegistry.InvalidateSerial, Charts = MeshChart.Done, Levels = MeshArena.StaticLodEpoch, Ghost = Renderer.Ghost.V, Mirror = _planar ? _mirrorZ : 0f,
            Area = new() { Seats = StaticDbSetGen, Order = OrderTable.StillKeys },
            View = new()
            {
                Seats = DbSetGen, Tenancy = _enrollGen, Player = _playerLod.PlayerRoot, Scale = _lodScale, Px1 = Lod.Px1.V, Px2 = Lod.Px2.V, Bias = Lod.Bias.V,
                CharPx1 = Lod.CharPx1.V, CharPx2 = Lod.CharPx2.V, Switches = Bit(Lod.Chars.V, 0) | Bit(Lod.PlayerFull.V, 1),
            },
        };
    }

    /// <summary>Phase A of the Alloy block: route this pass, revalidate and stage every part of it that is not kept from the last pass of
    /// its kind, and have the batches made of both. Returns their number.</summary>
    private static int BuildBatches(bool lightingOn)
    {
        PassState state = _passState;
        if (state.Frame != _frameSeq) (state.Frame, state.InFrame) = (_frameSeq, 0);
        else state.InFrame++;
        bool dumping = FrameDump.Begin(), bare = _fullPoll || dumping;
        ulong[] falls = !_capturing && FluidWater.Active && FluidWater.HasCapturedWaterfalls ? FluidWater.State.CapturedWaterfallMask : [];
        ulong[] fluid = FluidWater.FluidOwnedCount == 0 ? [] : FluidWater.State.FluidOwnedMask;
        fixed (ulong* captured = falls, owned = fluid)
        {
            long tScan = FrameZones.Now;
            RouteTable.Pass route = RoutePass();
            route.Falls = captured; route.FallWords = falls.Length;
            var pass = new BatchTable.Pass
            {
                Route = &route, Stage = StageTable.Place(_stageDispatch.Pass), Maps = StageTable.Place(_recTidS), Fluid = owned, FluidWords = fluid.Length,
                Dissolved = DbKeyhole.DissolveRing, Area = AreaClock.Epoch, Kept = state.InFrame < BatchTable.Passes ? state.InFrame : -1,
            };
            Describe(ref pass, lightingOn, bare, TakeTexStale());
            int routed = RouteBatches(&pass);
            FrameZones.Add(FrameZones.Zone.Scan, tScan);

            long tRestage = FrameZones.Now;
            // #242: the persistent buffer grows in chunks to the high-water ownership count and never shrinks.
            // Chunked growth avoids reallocating and re-uploading the whole SSBO on every single streaming arrival.
            if (_ownCount > _recOwnCap) { _recOwnCap = NextRecordOwnCap(_ownCount, _recOwnCap); _recDirtyAll = true; RecordUploads.Claim(RecordWhole.Owners); }
            BeginCasterTouched();
            StageSelectedRange(routed, lightingOn);
            Describe(ref pass, lightingOn, bare, _texStalePending);
            pass.Keys.Textures = _stageTexSerial;
            int offered = MeshChart.Offered;
            BatchTable.Build(&pass, _stageDispatch.Woken, out BatchTable.Built did);
            TakeBatches(in did);
            if (pass.Kept >= 0 || state.AuditAll) BatchTable.Audit(&pass, state.AuditAll);
            AfterBatches(in did, pass.Kept);
            // charts that were asked for just now land without a word, and the pass would be drawn without them for as long as it stands
            if (did.Taken && (MeshChart.Offered != offered || MeshChart.InFlight != 0)) BatchTable.LetGo();
            if (dumping) DumpBatches(routed, did.Batches);
            FrameZones.Add(FrameZones.Zone.Restage, tRestage);
            return did.Batches;
        }
    }

    /// <summary>Routes what is not kept of the pass, or all of it. How many parts there are to stage.</summary>
    private static int RouteBatches(BatchTable.Pass* pass)
    {
        long t0 = FrameZones.Now;
        BatchTable.Answer said = BatchTable.Again(AreaGrid.Grid, pass, out RouteTable.Routed did);
        if (said == BatchTable.Answer.Kept)
        {
            if (did.Count >= MinStageParallel) WakePool();
        }
        else
        {
            if (_stageDispatch.LastRouted >= MinStageParallel) WakePool();
            bool built = did.Built;
            BatchTable.Whole(AreaGrid.Grid, said, pass, out did);
            did.Built |= built;
        }
        FrameZones.Add(FrameZones.Zone.Route, t0);
        Routed(in did);
        return _stageDispatch.LastRouted = did.Count;

        static void WakePool() { if (_stageThreads > 0) StagePool.Prewake(Math.Min(_stageThreads, StagePool.MaxChunks - 1) + 1); }
    }

    /// <summary>The batches as the passes that draw them read them, and what they count.</summary>
    private static void TakeBatches(in BatchTable.Built did)
    {
        (_gCutoutStart, _gOpaqueEnd, _gBlendEnd, _gWaterEnd, _gAddEnd, _gA2cStart) = (did.Cutouts, did.Blended, did.Water, did.Glows, did.Glass, did.Coverage);
        (_oitRange.From, _oitRange.To) = (did.FreeFrom, did.FreeTo);
        _drawN = did.Draws;
        (_mvN, _mvSkinned, _mvDangly) = (did.Movers, did.Posed, did.Dangly);   // #392: this pass's movers, whether or not a velocity pass consumes them
        if (did.Spreads) CullPass.SetSpread(did.Spread[0], did.Spread[1], did.Spread[2], did.Spread[3]);
        if (did.Moved >= 0) { _dSrcDirtyStart = did.Moved; _dSrcVersion++; }
        Counters._twoSidedDraws += did.TwoSided; Counters._drawsGob += did.Gobs; Counters._cullCuts += did.CullCuts; Counters._ownFade += did.Fading;
        for (int t = 0; t < Counters.CutTermCount; t++) { Counters._cutBy[t] += did.By[t]; Counters._cutByBlend[t] += did.ByBlended[t]; }
        for (int k = 0; k < 3; k++) if (did.Triangles[k] > 0) MeshLod.Drew(k, (int)did.Triangles[k] * 3);
        if (did.Charted > 0) MeshChart.Drew((int)did.Charted * 3);
    }

    /// <summary>What the batches of kept pass <paramref name="kept"/>, or of one that is not kept, leave to C#: the bake is told who drew a charted copy, the charter who could do with one, and
    /// the content stages who asked for them.</summary>
    private static void AfterBatches(in BatchTable.Built did, int kept)
    {
        for (int k = 0; k < did.TaskCount; k++)
        {
            BatchTable.Task t = did.Tasks[k];
            switch (t.What)
            {
                case BatchTable.What.Drew: LightmapBake.Enrol(t.Slot, MeshChart.DbSlot, t.Range); break;
                case BatchTable.What.Again: if (LightmapBake.Enabled) EnrolAgain(kept, t.Slot, did.Kept); break;
                case BatchTable.What.Offer: if (_dbOfferBudget > 0 && MeshChart.HasRoom() && MeshChart.OfferDb(t.Range)) _dbOfferBudget--; break;
                case BatchTable.What.Ask: ContentPrograms.AskReady(t.Range); break;
            }
        }
    }

    /// <summary>The charted draws of a bucket that is kept are enrolled again, unless the bake would say what it did the last time.</summary>
    private static void EnrolAgain(int kept, int bucket, int build)
    {
        ref BakeCensus c = ref _passState.Bakes[kept * BatchTable.Buckets + bucket];
        if (c.Build == build && LightmapBake.CanSkipEnrolBatch(c.Gen, c.WinGen, c.CanEnrol, c.AnyUnenrolled))
        {
            LightmapBake.AddCachedCensus(c.Baked, c.NoRect, c.Refused, c.Pending, c.LandedUnbaked);
            return;
        }
        LightmapBake.CaptureEnrolEpoch(out int before, out _, out _);
        LightmapBake.SnapshotCensus(out long b0, out long nr0, out long rf0, out long p0, out long lu0);
        foreach (ref readonly BatchTable.Charted e in BatchTable.ChartedOf(kept, bucket)) LightmapBake.Enrol(e.Slot, MeshChart.DbSlot, e.Range);
        LightmapBake.SnapshotCensus(out long b1, out long nr1, out long rf1, out long p1, out long lu1);
        LightmapBake.CaptureEnrolEpoch(out int after, out int window, out bool can);
        c = before != after ? default : new()
        {
            Build = build, Gen = after, WinGen = window, CanEnrol = can, AnyUnenrolled = nr1 > nr0,
            Baked = (int)(b1 - b0), NoRect = (int)(nr1 - nr0), Refused = (int)(rf1 - rf0), Pending = (int)(p1 - p0), LandedUnbaked = (int)(lu1 - lu0),
        };
    }

    /// <summary>The draws of the pass for <see cref="FrameDump"/>, which nothing is kept of: they are in the order they were routed in.</summary>
    private static void DumpBatches(int routed, int groups)
    {
        for (int k = 0, n = 0; k < routed && n < _drawN; k++)
        {
            int i = _pass[k];
            if (i != _dSlot[n]) continue;
            ref readonly BatchRow row = ref _bRow[k];
            ref readonly CullSrcRec d = ref _dSrc[n++];
            FrameDump.Row_(row.Cls, row.Lit, row.Vao, _oDbRecipe[i], row.Mode, row.Feat, row.Dis, row.Blend, row.NoCull, row.Slots, MergesTextures(row.Lit, row.Cls, UnlitSamplesByHandle),
                           (int)d.IndexCount, (nint)d.FirstIndex * sizeof(ushort), (int)d.BaseVertex, in _dData[i]);
        }
        FrameDump.Finish(groups, _log);
    }

    /// <summary>A texture retired under a slot and no pass has looked since: said once, to the next set that is brought up to date.</summary>
    private static bool TakeTexStale()
    {
        if (!_texStalePending) return false;
        _texStalePending = false;
        return true;
    }

    /// <summary>The cull's source list, one record per DRAW of this pass: what it draws, whose record it reads, and its batch. A draw that the
    /// CPU issues itself, <c>/alloy cull 0</c>'s, is read out of it too.</summary>
    private static readonly Col<CullSrcRec> _dSrc = BatchTable.Sources;

    /// <summary>Monotonic revision incremented when <see cref="_dSrc"/> contents or draw count change;
    /// <see cref="_dSrcDirtyStart"/> gives the lowest index that may differ from the previous revision.</summary>
    internal static int _dSrcVersion;
    internal static int _dSrcDirtyStart;

    private static bool SameCullSrcRec(in CullSrcRec a, in CullSrcRec b)
        => a.IndexCount == b.IndexCount && a.FirstIndex == b.FirstIndex && a.BaseVertex == b.BaseVertex
        && a.Slot == b.Slot && a.Batch == b.Batch && a.OutBase == b.OutBase
        && a.IndexCount1 == b.IndexCount1 && a.FirstIndex1 == b.FirstIndex1
        && a.IndexCount2 == b.IndexCount2 && a.FirstIndex2 == b.FirstIndex2;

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
        return check.Ok;
    }

    /// <summary><see cref="Issue.SitsOitOut"/> off slot <paramref name="i"/>'s columns.</summary>
    private static bool SlotSitsOitOut(int i)
        => Issue.SitsOitOut(Issue.BlendedAlphaHost(_oLit[i], (int)_oFeat[i * 4]), _oSrc[i], _oDst[i]);

    /// <summary>Does a blended draw carry its run root as its OIT object id? When its object is faded as a whole --
    /// ghosting, the one case where an object must not show its own interior -- and for a ground decal or a split
    /// wash's rest or a graded palette part's, whose stacked sheets composite as one layer per object.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool OitGrouped(float objAlpha, bool decal, byte wash)
        => objAlpha < 1f || decal || WashSplits(wash);

    /// <summary><paramref name="a"/> as <paramref name="layers"/> layers of itself, 1 - (1 - a)^layers. 0 and 1 are
    /// fixed points, so a fade in or out stays continuous and a fully invisible object stays invisible.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static float GhostCurve(float a, float layers)
        => float.IsFinite(a) && float.IsFinite(layers) ? 1f - MathF.Pow(Math.Clamp(1f - a, 0f, 1f), MathF.Max(layers, 0f)) : a;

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

    /// <summary>Stable-record writes by emi.w class since arming (creature / object / tileset), for the weather line. Cumulative, and VFX parts count as creature: not a population.</summary>
    internal static int RecCreature, RecObject, RecTile;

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

    private sealed class OitRangeState { public int From, To; }
    private static readonly OitRangeState _oitRange = new();

    private static int _stageRouted => _stageDispatch.Routed;

    private static void StageSelectedRange(int routed, bool lightingOn)
    {
        int chunks = StagePool.Chunks(_stageThreads, _log);
        _stageDispatch.Routed = routed; _stageDispatch.Lighting = lightingOn;
        _stageDispatch.AnyDeferred = false;
        _stageTexSerial = TexRegistry.InvalidateSerial;
        if (_stageTexSerial != _texSerialWas) { _texSerialMoves++; _texSerialWas = _stageTexSerial; }
        NoteStagePass(routed, lightingOn);
        if (StagePool.LateOut()) StageBroke(routed, lightingOn);
        long tStage = FrameZones.Now;
        bool parallel = chunks > 1 && routed >= _stageDispatch.MinParallel;
        if (routed > 0)
        {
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
                if (parallel) StageBroke(routed, lightingOn);
                StageShare(0, 1, main: true, again: false);
                TakeWritten(1);
            }
            StageTable.Audit(StageTable.Place(_stageDispatch.Pass));
        }
        int countersToFold = parallel ? _stageCounters.Length : 1;
        for (int w = 0; w < countersToFold; w++) FoldCounters(ref _stageCounters[w]);
        if (parallel) FrameZones.Add(FrameZones.Zone.Chase, tStage);
    }

    /// <summary>A share threw, or a worker hangs in one; or that worker is out, and had written until then. What became of its parts nobody
    /// said: some may be resolved and not written, some written and on no list. So the pass is staged again as from nothing, which marks every record, bound and caster it
    /// has, and whoever keeps something made of them is told that it moved.</summary>
    private static void StageBroke(int routed, bool lightingOn)
    {
        InvalidateRecords(RecordWhole.Marks);
        _recDirtyAll = true;       // a part this pass does not draw may have another texture's handle
        Array.Clear(_recTexStamp, 0, _ownCount);   // ...and so may any a worker went on with, stamped as sound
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

    /// <summary>One row per ROUTED rank, so the ownership table's size is the bound (a pass with no visible set
    /// walks the whole order). ~80 bytes x <see cref="MaxOwned"/> = 13 MB, which is a quarter of what the record
    /// block beside it already holds (<c>_dData</c> is 72 floats per slot, 47 MB) and is the same trade every
    /// other per-slot column here makes: the walk must not allocate, so its worst case is resident.</summary>
    private static readonly BatchRow[] _bRow = StageTable.Pinned<BatchRow>(MaxOwned);
    /// <summary>By rank, what the row is cut into batches on.</summary>
    private static readonly ulong[] _bWord = StageTable.Pinned<ulong>(MaxOwned);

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
    /// thread's own share; every chunk runs as a worker (<c>main: false</c>) so the path is one path.</summary>
    internal static void StageRange(int w, int chunks)
    {
        if (StageShare(w, chunks, main: false, again: false)) _stageDispatch.AnyDeferred = true;
    }

    /// <summary>Settles what it can of share <paramref name="w"/> and stages the rest of it in full; <paramref name="again"/>, only
    /// what a worker deferred of a share that was staged. Whether a part was deferred.</summary>
    private static bool StageShare(int w, int chunks, bool main, bool again)
    {
        ref StageCounters c = ref _stageCounters[main ? 0 : w];
        ref StageTable.Shared share = ref _stageDispatch.Shares[w];
        if (!again)
        {
            share = StageTable.Share(StageTable.Place(_stageDispatch.Pass), w, chunks);
            c.RecStable += share.Settled; c.RecSettled += share.Settled;
        }
        bool lightingOn = _stageDispatch.Lighting, deferred = false;
        ReadOnlySpan<int> left = _left.AsSpan(share.From, share.Left);
        Span<StageTable.Todo> todo = _todo.AsSpan(share.From, share.Left);
        LookFacts look = default;
        int n = 0;
        foreach (int one in left)
        {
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
            _stageDispatch.Wrote[w] = StageTable.Write(StageTable.Place(_stageDispatch.Pass), share.From, n);
            _stageDispatch.Written[w] = n;
        }
        return deferred;
    }

    /// <summary>Says what this pass has to the stage. Nothing of it changes before the last worker is done.</summary>
    private static void NoteStagePass(int routed, bool lightingOn)
    {
        Array.Clear(_stageDispatch.Written);   // a run that broke may have left some
        _stageDispatch.Pass[0] = StagePassOf(routed, lightingOn);
        _stageDispatch.SetGen = DbSetGen;
    }

    private static StageTable.Pass StagePassOf(int routed, bool lightingOn)
    {
        FluidWaterState water = FluidWater.State;
        return new()
        {
            Slot = StageTable.Place(_pass), Cls = StageTable.Place(_passCls), Dis = StageTable.Place(_passDis),
            Verdict = StageTable.Place(_pkVerdict), Dissolving = StageTable.Place(_pkDis), Row = StageTable.Place(_bRow), Word = StageTable.Place(_bWord), Left = StageTable.Place(_left),
            Bone = StageTable.Place(_oBone), Lit = StageTable.Place(_oLit), TexStamp = StageTable.Place(_recTexStamp),
            Record = StageTable.Place(_dData), Params = StageTable.Place(_oParam), Sphere = StageTable.Place(_dSph),
            Entered = StaleAuditOn && _saEnter.Length >= MaxOwned ? StageTable.Place(_saEnter) : null,
            Composed = StageTable.Place(DbAnim.ComposeCount), Wet = StageTable.Place(water.WetUpperByObj), Bobs = StageTable.Place(water.BuoyKindByObj),
            BobUp = StageTable.Place(water.BuoyZByObj), BobBy = StageTable.Place(water.BuoyMatByObj),
            Authored = (nint*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(SceneDb.ObjSeamLodModel1)),
            Columns = PlacedColumns(), Todo = StageTable.Place(_todo),
            Dirty = StageTable.Place(_dirtyOf), Touched = StageTable.Place(_touchedOf), Bounds = StageTable.Place(_boundsOf),
            PoseNow = PoseTable.NowAt, PoseBefore = PoseTable.BeforeAt, Poses = Math.Min(_boneSlots, PoseTable.Slots), DanglyFrame = _dpSeq,
            PartClock = SceneDb.Parts.MarkClock, ObjClock = SceneDb.Objects.MarkClock,
            UnseenOpacity = Unseen.Dress.Opacity, UnseenGlow = Unseen.Dress.Glow, OutlineOnly = Renderer.Highlight.V == Renderer.HighlightOutlineOnly,
            Leaves = Lod.Leaves.V, Track = StaleAuditOn,
            Routed = routed, Slots = MaxOwned, Objects = SceneDb.MaxObjects, Epoch = _recEpoch, Frame = _frameSeq,
            TexSerial = _stageTexSerial, LodEpoch = MeshArena.LodEpoch,
            AnyWet = FluidWater.HasAnyWord, AnyBob = FluidWater.HasAnyBob, Lighting = lightingOn,
            Lod = new()
            {
                Eye = _eyePos, Scale = _lodScale, Px1 = Lod.Px1.V, Px2 = Lod.Px2.V, CharPx1 = Lod.CharPx1.V, CharPx2 = Lod.CharPx2.V,
                Bias = Lod.Bias.V, Player = _playerLod.PlayerRoot, On = MeshLod.On, Chars = Lod.Chars.V, PlayerFull = Lod.PlayerFull.V,
            },
        };
    }

    private const int MinStageParallel = 512;
    private sealed class StageDispatchState
    {
        public int LastRouted;
        public int Routed;
        public bool Lighting;
        public bool AnyDeferred;
        /// <summary>The seats as they were when the pass began (<see cref="DbSetGen"/>): what it drew says nothing of later ones.</summary>
        public int SetGen;
        /// <summary>What the pass has, in a row of its own, and what each share of it left.</summary>
        public readonly StageTable.Pass[] Pass = StageTable.Pinned<StageTable.Pass>(1);
        public readonly StageTable.Shared[] Shares = new StageTable.Shared[StagePool.MaxChunks];
        /// <summary>What each share wrote and of how many parts, until the game thread took it (<see cref="TakeWritten(int, ref StageCounters)"/>).</summary>
        public readonly StageTable.Wrote[] Wrote = new StageTable.Wrote[StagePool.MaxChunks];
        public readonly int[] Written = new int[StagePool.MaxChunks];
        /// <summary>Where the slots' columns are, from the first pass on.</summary>
        public readonly StageTable.Columns[] Columns = StageTable.Pinned<StageTable.Columns>(1);
        /// <summary>The routed parts from which the pool takes a share, which a check lowers.</summary>
        public int MinParallel = MinStageParallel;
        /// <summary>A check's stand-in for the pool: runs the chunks in the order it likes.</summary>
        public Func<int, bool>? Turns;
        /// <summary>...and for a worker that hung and goes on when the pass is cut and not drawn yet.</summary>
        public Action? Woken;
    }
    private static readonly StageDispatchState _stageDispatch = new();
    /// <summary><c>/alloy threads N</c>: worker threads beside the main thread for the stage. 0 = serial.</summary>
    private static int _stageThreads => Renderer.Threads.V;
    private static readonly byte[] _pkVerdict = StageTable.Pinned<byte>(MaxOwned), _pkDis = StageTable.Pinned<byte>(MaxOwned);
    /// <summary>Of each share, from its first rank on, what the full stage has to do (<see cref="StageTable.Pass.Left"/>).</summary>
    private static readonly int[] _left = StageTable.Pinned<int>(MaxOwned);
    private static readonly StageTable.Todo[] _todo = StageTable.Pinned<StageTable.Todo>(MaxOwned);
    /// <summary>Of each share, from twice its first rank on, what it leaves for the lists of the whole pass
    /// (<see cref="StageTable.Pass.Dirty"/>).</summary>
    private static readonly int[] _dirtyOf = StageTable.Pinned<int>(2 * MaxOwned), _touchedOf = StageTable.Pinned<int>(2 * MaxOwned),
                                  _boundsOf = StageTable.Pinned<int>(2 * MaxOwned);

    /// <summary>Where the slots' columns are.</summary>
    private static StageTable.Columns* PlacedColumns()
    {
        if (_stageDispatch.Columns[0].Cls == null) _stageDispatch.Columns[0] = StageColumns();
        return StageTable.Place(_stageDispatch.Columns);
    }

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
