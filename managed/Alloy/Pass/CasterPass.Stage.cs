using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Db;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The gather's staging and submit: the per-view source words the compute shader reads, the dynamic-source
/// copy and its audit, and the indirect draws each batch issues.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>The compute gather's per-frame staging. Parallel to the live list but in BATCH order,
    /// which is what lets one dispatch feed one glMultiDrawElementsIndirectCount per batch.</summary>
    private static readonly CasterSrcRec[] _gSrc = new CasterSrcRec[MaxCasters];
    /// <summary>Batch key per staged draw, and the live index it names. The key orders solid casters first,
    /// then bindless masked casters by <c>(cut, VAO, prim)</c>, then content twins by <c>(cut, VAO, prim, feat)</c>.</summary>
    private static readonly long[] _gKey = new long[MaxCasters];
    private static readonly int[] _gLive = new int[MaxCasters];
    private static readonly int[] _gVao = new int[MaxCasters], _gPrim = new int[MaxCasters],
                                 _gTex = new int[MaxCasters], _gContent = new int[MaxCasters],
                                 _gStart = new int[MaxCasters], _gLen = new int[MaxCasters];
    private static readonly byte[] _gStage = new byte[MaxCasters];
    /// <summary>For a DB masked batch, the registry slot behind <see cref="_gTex"/> so the draw resolves the
    /// live GPU texture rather than binding a stale name if the slot reloads or retires before a re-stage.</summary>
    private static readonly TexId[] _gTexId = new TexId[MaxCasters];
    /// <summary>The batch's cutout threshold KIND, resolved to a number at the upload. Part of the sort key,
    /// so a batch carries one -- the same shape the colour path's <c>uAlphaCut</c> has.</summary>
    private static readonly CasterCut[] _gCut = new CasterCut[MaxCasters];
    private static int _gDrawN, _gGroups, _gCreatures;
    /// <summary>SL1: per LIVE entry, its slot in the standing staging, or -1 when the staging does not hold it
    /// (no VAO, a blended caster the mask stage cannot take, <c>/shadow mask -1</c>). The reverse of
    /// <see cref="_gLive"/>, which is what lets the per-frame word rewrite visit the CHANGED entries instead of
    /// all 37k staged ones.</summary>
    private static readonly int[] _gAt = new int[MaxCasters];
    /// <summary>SL1: live entries whose two per-frame staged words may differ from the staging. Fed by the
    /// refresh's visited set -- the only walk that can move them -- and ACCUMULATED, because a frame with no
    /// light to bake for refreshes without re-staging. Deduped by <see cref="_gDirtyMark"/>, so it cannot
    /// exceed the live count and has no overflow case.</summary>
    private static readonly int[] _gDirty = new int[MaxCasters];
    private static readonly bool[] _gDirtyMark = new bool[MaxCasters];
    private static int _gDirtyN;
    /// <summary>SL1's audit: 1 frame in <see cref="StageAuditEvery"/> re-reads every staged entry and counts
    /// the ones the changed-set walk left out of date (and fixes them). MUST read 0 -- a miss is a caster
    /// baking at another frame's index count, or in the wrong half of the static/dynamic split.
    /// <c>/shadow refreshall 1</c> marks every entry, which is the whole-list A/B over the same machinery.</summary>
    private static long _gStaleWords, _gAudits;
    private const int StageAuditEvery = 64;

    /// <summary>SL1: note that this live entry's staged words may have moved. Hot (per visited caster per
    /// frame), allocates nothing.</summary>
    private static void NoteStagedWord(int i)
    {
        if (_gDirtyMark[i]) return;
        _gDirtyMark[i] = true;
        _gDirty[_gDirtyN++] = i;
    }

    /// <summary>The two staged words that can move without a re-staging -- the index count (an entry turned
    /// off draws nothing) and the set flag. True = they differed, i.e. the source buffer needs re-uploading.
    /// One function so the changed-set walk and its audit cannot diverge.</summary>
    private static bool WriteStagedWords(CasterSrcRec* src, int d, int i)
    {
        ref CasterSrcRec r = ref src[d];
        uint cnt = _liveOff[i] ? 0u : (uint)_liveIdxCount[i], set = _liveDyn[i] ? 1u : 0u;
        if (r.IndexCount == cnt && r.SetFlag == set) return false;
        // The batch's dynamic population follows the set flag, and the batch is the word the staging wrote
        // beside it -- no second lookup.
        if (r.SetFlag != set) _gDynN[(int)r.Batch] += set != 0 ? 1 : -1;
        r.IndexCount = cnt; r.SetFlag = set;
        return true;
    }

    /// <summary>The DYNAMIC source -- a verbatim copy of the staged records whose set flag is 1. Each record
    /// carries its own batch id and output base, so a survivor lands in exactly the region and batch it would
    /// have from the full source, and the command buffer, count buffer, batch table and draw loop are
    /// untouched. What changes is the thread count, and dynamic faces are most of the frame's views.</summary>
    private const int MaxDynSrc = 8192;
    private static readonly CasterSrcRec[] _dSrc = new CasterSrcRec[MaxDynSrc];
    /// <summary>Frames the dynamic source stood, the draws it covered, frames past <see cref="MaxDynSrc"/>
    /// (which fall back to the full source -- the same set by a longer road), and the audit's misses.</summary>
    private static long _dSrcFrames, _dSrcDraws, _dSrcOver, _dSrcAudits, _dSrcMiss;
    /// <summary>Frames the movers were more than half the staging, so the short source would have saved
    /// nothing. Its own number: a steady value here means the split has stopped being worth having.</summary>
    private static long _dSrcHalf;
    /// <summary>Records the copy took that are NOT in the dynamic set -- a still caster in the moving layer.
    /// The half of the audit that <c>want != dyn</c> cannot see, so it carries its own number.</summary>
    private static long _dSrcExtra;

    /// <summary>Build and publish this frame's dynamic source. Inside the bracket, after the staging stands:
    /// the membership is <c>_dMoverIdx</c>, which Collect and Refresh rebuild whole every frame.</summary>
    private static void StageDynamicSource()
    {
        if (!Shadows.DynSrc.V || _gN <= 0 || _dMoverCount <= 0) { StandDynamicSource(); return; }
        fixed (CasterSrcRec* src = _gSrc)
        fixed (CasterSrcRec* dst = _dSrc)
        {
            int m = CopyDynamicSource(src, dst);
            if (m < 0) { _dSrcOver++; StandDynamicSource(); return; }
            // Past half the staging there is nothing left to save, and the upload would cost more than the
            // threads: the full source IS the dynamic source at that point.
            if (m == 0 || m * 2 > _gN) { if (m > 0) _dSrcHalf++; StandDynamicSource(); return; }
            if ((_frameSeq & (StageAuditEvery - 1)) == 0) AuditDynamicSource(src, dst, m);
            if (VkDynamicSource(m, dst)) { _dSrcFrames++; _dSrcDraws += m; }
        }
    }

    /// <summary>The copy itself, apart from the GL upload so the self-check can drive it: every staged mover's
    /// record, verbatim. -1 = more movers than <see cref="MaxDynSrc"/> holds.</summary>
    private static int CopyDynamicSource(CasterSrcRec* src, CasterSrcRec* dst)
    {
        int m = 0;
        for (int q = 0; q < _dMoverCount; q++)
        {
            int d = _gAt[_dMoverIdx[q]];
            if (d < 0) continue;   // this mover is not in the staging at all (no VAO, blended, mask -1)
            if (m >= MaxDynSrc) return -1;
            dst[m] = src[d];
            m++;
        }
        return m;
    }

    /// <summary>1 frame in <see cref="StageAuditEvery"/>: the dynamic source has to be EXACTLY the staged
    /// draws a dynamic view would DRAW -- a missing one is a mover with no shadow in its own page, an extra
    /// one a still caster baked into the moving layer. "Would draw" and not "has the set flag", since an
    /// entry that turns off keeps its flag; both directions are counted, and both must read 0.</summary>
    private static void AuditDynamicSource(CasterSrcRec* src, CasterSrcRec* dst, int m)
    {
        _dSrcAudits++;
        int want = 0;
        for (int d = 0; d < _gN; d++)
        {
            ref CasterSrcRec r = ref src[d];
            if (r.SetFlag != 0u && r.IndexCount != 0u) want++;
        }
        int dyn = 0, extra = 0;
        for (int k = 0; k < m; k++)
        {
            ref CasterSrcRec r = ref dst[k];
            if (r.SetFlag == 0u) { extra++; continue; }
            if (r.IndexCount != 0u) dyn++;
        }
        if (want != dyn) _dSrcMiss++;
        if (extra > 0) { _dSrcExtra += extra; _dSrcMiss++; }
    }

    /// <summary>SL2/SL6: dynamic casters per batch. A view baking the DYNAMIC set can skip a batch holding
    /// none of them, and one baking the STATIC set can skip a batch holding nothing else -- exactly, from the
    /// CPU, with no readback: the set flag is the CPU's own word. At 438 movers over 37k staged draws most
    /// batches hold no mover at all, and the dynamic pool's faces are most of the frame's views.</summary>
    private static readonly int[] _gDynN = new int[MaxCasters];
    /// <summary>Indirect calls the set-occupancy skip did not issue -- the period line's witness for it.</summary>
    private static long _mdiSkipped;
    /// <summary>Per batch: the chunk's view sets, as a bit per <c>CasterGather.Set*</c>. A batch may be
    /// skipped only when NO view in the chunk could admit one of its casters.</summary>
    private static bool BatchIdle(int g, int sets)
        => sets == 1 << CasterGather.SetDynamic ? _gDynN[g] == 0
         : sets == 1 << CasterGather.SetStatic ? _gDynN[g] >= _gLen[g]
         : false;

    /// <summary>The GL primitive one batch draws. An ARENA batch is TRIANGLES by construction -- the mesh
    /// arena holds one topology, and a DB slot carries no engine primitive enum to translate. Putting it
    /// through the engine's <c>PrimTypeTranslationTable</c> anyway read index 0, which that table answers
    /// <c>GL_POINTS</c>: the bake issued its draws and left a map with nothing in it to shadow with.</summary>
    private static uint BatchMode(int g)
        => AlloyRenderer.IsArenaVao(_gVao[g]) ? EngineTokens.TRIANGLES : _primTable[_gPrim[g]];

    /// <summary>Where each field of a batch key sits. Bits 32..33 are UNUSED and must stay zero: the decode reads
    /// only these, so no field may sort batches that the draw loop cannot tell apart.</summary>
    private const int KeyStage = 61, KeyCut = 58, KeyVao = 42, KeyPrim = 34;

    /// <summary>One staged caster's sort key for plain solid/masked batches. Bindless masked casters carry
    /// payload 0 so every masked caster sharing <c>(cut, vao, prim)</c> coalesces into one batch.</summary>
    private static long BatchKey(int masked, int cut, int vao, int prim)
        => BatchKey(masked != 0 ? StageMask : StageSolid, cut, vao, prim, 0);

    /// <summary>One staged caster's sort key across solid, masked, and content twin stages.</summary>
    private static long BatchKey(int stage, int cut, int vao, int prim, int payload)
        => ((long)(stage & 3) << KeyStage) | ((long)(cut & 7) << KeyCut)
           | ((long)(vao & 0xffff) << KeyVao) | ((long)(prim & 0xff) << KeyPrim) | (uint)payload;

    /// <summary>Batches that run the bindless mask stage or a content twin: counted on the period line.</summary>
    private static string MaskedBatches()
    {
        int b = 0, c = 0;
        for (int g = 0; g < _gGroups; g++)
        {
            if (_gStage[g] == StageMask) b++;
            else if (IsContentStage(_gStage[g])) c++;
        }
        return c > 0 ? $"{b} masked bindless, {c} content" : $"{b} masked bindless";
    }

    /// <summary>Scratch buffers, standing group keys, dirty record list and pending streaming mask moves for
    /// incremental <see cref="GatherStage"/> updates without shifting existing records or re-uploading the full buffer.</summary>
    private sealed class StageIncState
    {
        public const int MaxTailGroups = 32;
        public const int MaxTombstones = 512;
        public const int MaxDirtyTrack = 512;
        public const int MaxMaskMoves = 64;

        public readonly long[] GroupKey = new long[MaxCasters];
        public int TailGroups;
        public int Tombstones;
        public readonly int[] DirtyRecs = new int[MaxDirtyTrack];
        public int DirtyRecN;
        public bool DirtyOverflow;
        public readonly int[] MaskMoveLive = new int[MaxMaskMoves];
        public int MaskMoveN;
        public bool MaskMoveOverflow;
        public readonly int[] MoveLive = new int[MaxMaskMoves];
        public readonly int[] MoveOldD = new int[MaxMaskMoves];
        public readonly long[] MoveNewKey = new long[MaxMaskMoves];
        public readonly bool[] MoveNewSkip = new bool[MaxMaskMoves];
        public int[] AddLive = new int[256];
        public long[] AddKey = new long[256];

        public void EnsureAddCap(int need)
        {
            if (need <= AddLive.Length) return;
            int cap = AddLive.Length;
            while (cap < need) cap *= 2;
            AddLive = new int[cap];
            AddKey = new long[cap];
        }

        public void NoteDirtyRec(int d)
        {
            if (DirtyOverflow) return;
            if (DirtyRecN < DirtyRecs.Length) DirtyRecs[DirtyRecN++] = d;
            else DirtyOverflow = true;
        }

        public void NoteMaskMove(int liveIdx)
        {
            if (MaskMoveOverflow) return;
            for (int k = 0; k < MaskMoveN; k++) if (MaskMoveLive[k] == liveIdx) return;
            if (MaskMoveN < MaskMoveLive.Length) MaskMoveLive[MaskMoveN++] = liveIdx;
            else MaskMoveOverflow = true;
        }

        public void ResetFull()
        {
            TailGroups = 0;
            Tombstones = 0;
            DirtyRecN = 0;
            DirtyOverflow = false;
            MaskMoveN = 0;
            MaskMoveOverflow = false;
        }
    }
    private static readonly StageIncState _gInc = new();
    /// <summary>The frame produced a coherent staging -- a non-empty one the gather accepted, or a
    /// genuinely empty world. False = the gather refused a non-empty staging (no program, no sphere buffer
    /// yet), and the views must NOT bake -- baking would clear live shadows out of the maps.</summary>
    private static bool _gStaged;

    /// <summary>One staged draw, written into the source record. Its own function because
    /// <see cref="SelfCheck"/> runs it: a field landing one slot over is a caster baking at its neighbour's
    /// matrix, and none of it needs a GL context to be wrong. Word 3 is the OWNERSHIP SLOT -- the dispatch
    /// culls <c>CxCullSphere[slot]</c> and writes it as <c>baseInstance</c> for the depth stages.</summary>
    private static void StageOne(CasterSrcRec* src, int d, int i, int g, int start)
    {
        ref CasterSrcRec r = ref src[d];
        r.IndexCount = _liveOff[i] ? 0u : (uint)_liveIdxCount[i];   // an entry turned off draws nothing
        // in INDICES already, unlike the colour path's byte offsets -- the indirect command takes elements
        r.FirstIndex = _liveFirst[i];
        r.BaseVertex = _liveBaseVert[i];
        r.Slot = (uint)_liveSlot[i];
        r.Batch = (uint)g;
        r.OutBase = (uint)start;
        // #305: the set flag the dispatch filter reads -- which of the two arrays this caster belongs in.
        r.SetFlag = _liveDyn[i] ? 1u : 0u;
        // CX-50: ...and the same mesh's two coarse runs, out of which each view's dispatch picks one. Read
        // HERE rather than carried in the live list: the staging is rebuilt whenever the list moves, and a
        // level is a property of the range for its whole life (the simplifier runs inside Acquire), so this
        // is no staler than the base run beside it -- which the same walk reads the same way.
        AlloyRenderer.DbCasterLevels(_liveSlot[i], out uint c1, out uint f1, out uint c2, out uint f2);
        r.Count1 = c1; r.First1 = f1;
        r.Count2 = c2; r.First2 = f2;
    }

    /// <summary>Stage the whole frame once, in batch order, and publish it. Everything per-view that is not
    /// the cull itself happens here exactly once -- the VAO lookup, the mask-texture resolve, the record.
    /// Inside the bracket, because the mask resolve issues Alloy's own texture copy. False = a non-empty
    /// staging was REFUSED, so the views must idle; an empty world stages true and its views bake clears.</summary>
    /// <summary>Deduplicates DB-mode mask-texture census counts (<see cref="_texQueried"/> / <see cref="_texWithAlpha"/>).</summary>
    private sealed class DbTexMaskState
    {
        public readonly int[] Keys = new int[TexCacheSize];
    }
    private static readonly DbTexMaskState _dbTexMask = new();

    private static void TallyDbTexMask(int tex, float holes)
    {
        if (tex <= 0) return;
        int[] keys = _dbTexMask.Keys;
        int h = (int)((uint)tex * 2654435761u % TexCacheSize);
        for (int probe = 0; probe < 8; probe++)
        {
            int k = (h + probe) % TexCacheSize;
            if (keys[k] == tex) return;
            if (keys[k] != 0) continue;
            keys[k] = tex;
            _texQueried++;
            if (holes > 0f) _texWithAlpha++;
            return;
        }
    }

    /// <summary>Compute the staging verdict and <see cref="BatchKey"/> for live caster <paramref name="i"/>.</summary>
    private static void StageEntryKey(int i, bool tally, out long key, out bool isMasked, out bool skip)
    {
        key = 0; isMasked = false;
        if (!AlloyRenderer.CasterGeometry(_liveVao[i])) { skip = true; return; }
        int contentFeat = _liveContent[i];
        if (contentFeat != 0)
        {
            bool ownAlpha = ContentPrograms.Cuts(contentFeat) || ContentPrograms.SetsAlpha(contentFeat);
            bool alphaMasked = _liveBlend[i] || _liveFade[i] || !_liveOpaque[i] || ownAlpha;
            if (_maskMode < 0 && alphaMasked) { skip = true; return; }
            if (_maskMode == 0 && _liveBlend[i]) { skip = true; return; }
            if (_maskMode != 0 || !alphaMasked)
            {
                CasterCut ccut = ContentCutFor(_liveOpaque[i], _liveFade[i], _liveCut[i] == CasterCut.Coverage,
                                               _liveCut[i] == CasterCut.EnvAlpha, ownAlpha);
                int stage = _liveBlend[i] ? StageContentBlend : StageContent;
                skip = false;
                isMasked = stage == StageContentBlend || ccut != CasterCut.Opaque;
                key = BatchKey(stage, (int)ccut, _liveVao[i], _livePrim[i], contentFeat);
                return;
            }
        }
        // #265: resolve the OWNED name first and put the coverage question to IT -- the mask and colour
        // passes sample the owned copy, which may be a BCn transcode whose block-quantized alpha sits on
        // the other side of the cutout from the engine's raw original.
        // CX-120: a DB caster's diffuse lives in the scene database's own texture registry -- another id
        // space and another coverage memo -- so BOTH questions go there instead (DbCasterMask).
        bool db = AlloyRenderer.DbSlot(_liveSlot[i]);
        int dbTex = 0; float dbHoles = 0f, dbGraded = 0f;
        bool anyArrival = _liveBlend[i] || _liveFade[i] || _liveCut[i] == CasterCut.Coverage;
        if (db && _liveTex[i] != 0 && AlloyRenderer.DbCasterMask(_liveSlot[i], out dbTex, out dbHoles, out dbGraded, anyArrival) && tally)
            TallyDbTexMask(dbTex, dbHoles);
        int drawTex = _liveTex[i] != 0 ? (db ? dbTex : OwnedTextures.Draw(_liveTex[i])) : 0;
        // #363: a translucent diffuse (glass) has no holes at all; it qualifies on its graded fraction
        // instead and skips the mode-2 hole gate, which would hand it straight back to the solid stage.
        // Env-mapped reflectivity alpha must never qualify as glass unless the draw is explicitly blended/faded.
        bool glass = drawTex != 0 && _maskDither > 0
                     && (_liveBlend[i] || _liveFade[i]
                         || (_liveCut[i] != CasterCut.EnvAlpha && (db ? dbGraded : TexGraded(drawTex)) >= _maskGraded));
        bool cover = drawTex != 0 && _liveCut[i] == CasterCut.Coverage;
        int masked = drawTex != 0 && _vk.Mask != null && _maskMode != 0
                     && (cover || glass || (db ? dbHoles > 0f : TexHasAlpha(drawTex))) ? drawTex : 0;
        if (masked == 0 && _liveTex[i] != 0 && _vk.Mask == null && tally) _maskNoProg++;
        if (masked != 0 && (_maskMode == 0
                            || (_maskMode == 2 && !cover && !glass && (db ? dbHoles : TexHoles(masked)) < _maskHoles))) masked = 0;
        if (masked != 0 && _maskMode < 0) { skip = true; return; }
        // a blended caster the mask stage cannot take (no diffuse, no UVs, mask off) casts nothing, as before #363
        if (_liveBlend[i] && masked == 0) { skip = true; return; }
        skip = false;
        isMasked = masked != 0;
        key = BatchKey(masked, (int)_liveCut[i], _liveVao[i], _livePrim[i]);
    }

    /// <summary>Sort <c>_gInc.AddKey/AddLive[0..addCount)</c> and append them onto the staging tail without shifting
    /// any existing batch, extending the last group when its key matches or opening bounded tail groups. Returns
    /// false when tail-group or capacity limits ask for a compact full rebuild.</summary>
    private static bool AppendSortedTail(CasterSrcRec* src, int addCount, ref int appendFrom)
    {
        if (addCount <= 0) return true;
        if (_gN + addCount > MaxCasters) return false;
        if (addCount > 1) Array.Sort(_gInc.AddKey, _gInc.AddLive, 0, addCount);
        int newGroups = 0;
        long lastKey = _gGroups > 0 ? _gInc.GroupKey[_gGroups - 1] : -1L;
        for (int a = 0; a < addCount; a++)
        {
            long k = _gInc.AddKey[a];
            if (a == 0 ? (_gGroups == 0 || k != lastKey) : k != _gInc.AddKey[a - 1]) newGroups++;
        }
        if (_gGroups + newGroups > MaxCasters || _gInc.TailGroups + newGroups > StageIncState.MaxTailGroups)
            return false;
        int oldGN = _gN;
        if (appendFrom < 0) appendFrom = oldGN;
        int g = _gGroups - 1;
        for (int a = 0; a < addCount; a++)
        {
            int i = _gInc.AddLive[a];
            long k = _gInc.AddKey[a];
            int d = _gN++;
            if (g < 0 || _gInc.GroupKey[g] != k)
            {
                g = _gGroups++;
                _gStart[g] = d;
                _gLen[g] = 0;
                _gVao[g] = _liveVao[i];
                _gPrim[g] = _livePrim[i];
                int stage = StageOfKey(k);
                _gStage[g] = (byte)stage;
                if (IsContentStage(stage))
                {
                    _gContent[g] = (int)(k & 0xffffffffL);
                    _gTex[g] = 0;
                    _gTexId[g] = default;
                    _gCut[g] = (CasterCut)((k >> KeyCut) & 7L);
                }
                else
                {
                    _gContent[g] = 0;
                    _gTex[g] = 0;
                    _gTexId[g] = default;
                    _gCut[g] = stage == StageSolid ? CasterCut.Cutout : (CasterCut)((k >> KeyCut) & 7L);
                }
                _gDynN[g] = 0;
                _gInc.GroupKey[g] = k;
                _gInc.TailGroups++;
            }
            _gLen[g]++;
            _gLive[d] = i;
            _gKey[d] = k;
            _gAt[i] = d;
            _gDirtyMark[i] = false;
            if (_liveDyn[i]) _gDynN[g]++;
            if (_gStage[g] != StageSolid) _gMasked++;
            if (_liveSkinned[i]) _gCreatures++;
            StageOne(src, d, i, g, _gStart[g]);
        }
        return true;
    }

    /// <summary>Append newly admitted live entries <c>[from..to)</c> onto the staging tail without shifting existing
    /// batches or re-uploading unchanged records. False when tail-group or capacity limits ask for a full rebuild.</summary>
    private static bool TryStageTailAppend(CasterSrcRec* src, int from, int to, ref int appendFrom)
    {
        if (_gN <= 0 || _gGroups <= 0 || to > MaxCasters) return false;
        int kCount = to - from;
        if (kCount <= 0) { _admit.StagedLiveCount = to; return true; }
        _gInc.EnsureAddCap(kCount);
        int added = 0;
        for (int idx = 0; idx < kCount; idx++)
        {
            int i = from + idx;
            StageEntryKey(i, tally: true, out long key, out _, out bool skip);
            if (skip)
            {
                _gAt[i] = -1;
                _gDirtyMark[i] = false;
                continue;
            }
            _gInc.AddLive[added] = i;
            _gInc.AddKey[added] = key;
            added++;
        }
        if (added > 0 && !AppendSortedTail(src, added, ref appendFrom)) return false;
        _admit.StagedLiveCount = to;
        return true;
    }

    /// <summary>Apply small streaming mask-routing changes in place by tombstoning each moved caster's old staged
    /// slot and appending its updated record onto the staging tail. Returns false when tombstone or tail-group
    /// budgets ask for a compact full rebuild.</summary>
    private static bool TryStageMaskMoves(CasterSrcRec* src, ref int appendFrom)
    {
        if (_gN <= 0 || _gGroups <= 0) return false;
        int limit = _admit.StagedLiveCount >= 0 ? Math.Min(_admit.StagedLiveCount, _liveCount) : _liveCount;
        int moveN = 0, tombN = 0, addN = 0;
        for (int m = 0; m < _gInc.MaskMoveN; m++)
        {
            int i = _gInc.MaskMoveLive[m];
            if ((uint)i >= (uint)limit) continue;
            StageEntryKey(i, tally: true, out long newKey, out _, out bool newSkip);
            int oldD = _gAt[i];
            bool oldSkip = oldD < 0;
            long oldKey = oldD >= 0 ? _gKey[oldD] : 0;
            if (newSkip == oldSkip && (newSkip || newKey == oldKey)) continue;
            _gInc.MoveLive[moveN] = i;
            _gInc.MoveOldD[moveN] = oldD;
            _gInc.MoveNewKey[moveN] = newKey;
            _gInc.MoveNewSkip[moveN] = newSkip;
            moveN++;
            if (oldD >= 0) tombN++;
            if (!newSkip) addN++;
        }
        if (moveN == 0) { _gInc.MaskMoveN = 0; return true; }
        if (_gInc.Tombstones + tombN > StageIncState.MaxTombstones || _gN + addN > MaxCasters) return false;
        _gInc.EnsureAddCap(addN);
        int ai = 0;
        for (int k = 0; k < moveN; k++)
        {
            if (_gInc.MoveNewSkip[k]) continue;
            _gInc.AddLive[ai] = _gInc.MoveLive[k];
            _gInc.AddKey[ai] = _gInc.MoveNewKey[k];
            ai++;
        }
        if (addN > 1) Array.Sort(_gInc.AddKey, _gInc.AddLive, 0, addN);
        int newGroups = 0;
        long lastKey = _gInc.GroupKey[_gGroups - 1];
        for (int a = 0; a < addN; a++)
        {
            long k = _gInc.AddKey[a];
            if (a == 0 ? k != lastKey : k != _gInc.AddKey[a - 1]) newGroups++;
        }
        if (_gGroups + newGroups > MaxCasters || _gInc.TailGroups + newGroups > StageIncState.MaxTailGroups)
            return false;
        for (int k = 0; k < moveN; k++)
        {
            int oldD = _gInc.MoveOldD[k];
            if (oldD < 0) continue;
            int i = _gInc.MoveLive[k];
            ref CasterSrcRec r = ref src[oldD];
            if (r.SetFlag != 0u) _gDynN[(int)r.Batch]--;
            if (StageOfKey(_gKey[oldD]) != StageSolid) _gMasked--;
            if (_liveSkinned[i]) _gCreatures--;
            r.IndexCount = 0u;
            r.SetFlag = 0u;
            _gLive[oldD] = -1;
            _gAt[i] = -1;
            _gInc.Tombstones++;
            _gInc.NoteDirtyRec(oldD);
        }
        if (addN > 0 && !AppendSortedTail(src, addN, ref appendFrom)) return false;
        _gInc.MaskMoveN = 0;
        return true;
    }

    private static bool GatherStage()
    {
        if (_gCollectSeq == _collectSeq && _gListVer == _listVer)
        {   // #328: the list stood, so the staging stands. The set flag is the one word that moves per frame
            // (a caster starting or stopping); the gather skips the upload when nothing did, and delta-uploads
            // only changed records and appended tail batches when small updates arrive.
            bool rebuilt = false;
            fixed (CasterSrcRec* src = _gSrc)
            {
                _gInc.DirtyRecN = 0;
                _gInc.DirtyOverflow = false;
                int appendFrom = -1;
                // SL1: the CHANGED entries, not all of them. r[0] follows _liveOff and _liveIdxCount and
                // r[SetFlagWord] follows _liveDyn; all three move only for an entry the refresh visited (a
                // collect or an append bumps the list version and re-stages instead), and the visited set is
                // ~1100 of 37k. The pre-SL1 walk read four scattered arrays per staged draw every frame.
                for (int q = 0; q < _gDirtyN; q++)
                {
                    int i = _gDirty[q];
                    _gDirtyMark[i] = false;
                    int d = _gAt[i];
                    if (d < 0) continue;   // this entry is not in the staging at all
                    if (WriteStagedWords(src, d, i)) _gInc.NoteDirtyRec(d);
                }
                _gDirtyN = 0;
                if (_refreshAll || (_frameSeq & (StageAuditEvery - 1)) == 0)
                {   // ...and the audit: a missed word bakes a caster at another frame's index count or in the
                    // wrong half of the split, so the full walk still runs -- one frame in 64.
                    _gAudits++;
                    for (int d = 0; d < _gN; d++)
                    {
                        int liveIdx = _gLive[d];
                        if (liveIdx < 0) continue;   // tombstoned by an incremental mask move
                        if (WriteStagedWords(src, d, liveIdx)) { _gStaleWords++; _gInc.NoteDirtyRec(d); }
                    }
                }
                if (_gInc.MaskMoveOverflow)
                {
                    rebuilt = true;
                }
                else if (_gInc.MaskMoveN > 0 && !TryStageMaskMoves(src, ref appendFrom))
                {
                    rebuilt = true;
                }
                if (!rebuilt && _admit.StagedLiveCount >= 0 && _liveCount > _admit.StagedLiveCount
                    && !TryStageTailAppend(src, _admit.StagedLiveCount, _liveCount, ref appendFrom))
                {
                    rebuilt = true;
                }
                if (!rebuilt)
                {
                    bool stood = _gN == 0
                                 || VkGatherBegin(_gN, src, _gInc.DirtyOverflow,
                                                  _gInc.DirtyRecs.AsSpan(0, _gInc.DirtyRecN), appendFrom);
                    _gDrawN = stood ? _gN : 0;
                    if (stood) { _submitMasked += _gMasked; StageDynamicSource(); }
                    else StandDynamicSource();
                    return stood;
                }
            }
        }
        int n = 0, creatures = 0, maskedN = 0;
        _gCollectSeq = _collectSeq; _gListVer = _listVer; _gN = 0; _gMasked = 0;
        _gInc.ResetFull();
        // SL1: the staging is being rebuilt, so every entry's words are about to be correct and the standing
        // changed set is spent. Live indices mean something different after a collect, so the marks go too.
        for (int q = 0; q < _gDirtyN; q++) _gDirtyMark[_gDirty[q]] = false;
        _gDirtyN = 0;
        Array.Fill(_gAt, -1, 0, _liveCount);
        for (int i = 0; i < _liveCount; i++)
        {
            StageEntryKey(i, tally: true, out long key, out bool isMasked, out bool skip);
            if (skip) continue;
            if (isMasked) maskedN++;
            _gLive[n] = i;
            _gKey[n] = key;
            n++;
            if (_liveSkinned[i]) creatures++;
        }
        _gDrawN = 0;
        if (n == 0) { _gGroups = 0; _gCreatures = 0; _admit.StagedLiveCount = _liveCount; return true; }   // an empty world is a coherent staging: every view bakes a clear
        Array.Sort(_gKey, _gLive, 0, n);
        int g2 = -1;
        fixed (CasterSrcRec* src = _gSrc)
            for (int d = 0; d < n; d++)
            {
                int i = _gLive[d];
                if (g2 < 0 || _gKey[d] != _gKey[d - 1])
                {
                    g2++;
                    _gStart[g2] = d; _gVao[g2] = _liveVao[i]; _gPrim[g2] = _livePrim[i];
                    int stage = StageOfKey(_gKey[d]);
                    _gStage[g2] = (byte)stage;
                    if (IsContentStage(stage))
                    {
                        _gContent[g2] = (int)(_gKey[d] & 0xffffffffL);
                        _gTex[g2] = 0;
                        _gTexId[g2] = default;
                        _gCut[g2] = (CasterCut)((_gKey[d] >> KeyCut) & 7L);
                    }
                    else
                    {
                        _gContent[g2] = 0;
                        _gTex[g2] = 0;
                        _gTexId[g2] = default;
                        _gCut[g2] = stage == StageSolid ? CasterCut.Cutout : (CasterCut)((_gKey[d] >> KeyCut) & 7L);
                    }
                    _gDynN[g2] = 0;
                    _gInc.GroupKey[g2] = _gKey[d];
                }
                _gLen[g2] = d - _gStart[g2] + 1;
                _gAt[i] = d;
                if (_liveDyn[i]) _gDynN[g2]++;
                StageOne(src, d, i, g2, _gStart[g2]);
            }
        _gGroups = g2 + 1; _gCreatures = creatures; _gN = n; _gMasked = maskedN; _admit.StagedLiveCount = _liveCount;
        bool ok;
        fixed (CasterSrcRec* src = _gSrc)
        {
            ok = VkGatherBegin(n, src, full: true, ReadOnlySpan<int>.Empty, appendFrom: -1);
        }
        if (ok) { _gDrawN = n; _submitMasked += maskedN; StageDynamicSource(); }
        else StandDynamicSource();
        return ok;
    }

    /// <summary>The period's triangles baked per detail level, per sampled view -- the bake's twin of
    /// <c>MeshLod.Drew</c>, off the gather's own latent count sample. Empty where no view was sampled, so a
    /// driver without the readback entry points loses the figure and nothing else.</summary>
    private static string SampledTriLine()
    {
        long n = CasterGather.Samples + CasterGather.SamplesDyn;
        if (n <= 0) return "";
        long[] t = CasterGather.SampledTris;
        if (t[0] + t[1] + t[2] == 0) return ", no triangles baked in the sampled views";
        return $", baked {t[0] / n}/{t[1] / n}/{t[2] / n} tris per sampled view at detail 0/1/2"
             + (Shadows.Detail.V ? "" : " (per-view detail OFF: /shadow detail 1)");
    }

    /// <summary>Is a caster sphere outside this cube face's 90deg pyramid? <paramref name="t"/> is its depth
    /// along the face forward and <paramref name="dSq"/> its squared distance from the light, so the
    /// perpendicular offset is the third side of that right triangle -- no per-face basis needed, and a cone
    /// cannot clip a corner a mis-rotated square would. Conservative by construction, which SelfCheck pins.</summary>
    private static bool FaceCulls(float dSq, float t, float r)
    {
        if (t < -r) return true;                          // wholly behind the face
        float lim = t * FaceConeSlope + 2f * r;
        return lim < 0f || dSq - t * t > lim * lim;
    }

    // The layered gather already clips against the four planes of the
    // 90 degree face (cx_recvcull.glsl). Match its side test for event
    // masks with an extra outward tolerance, retaining the cone at the apex.
    private static bool EventFaceCulls(float dd, float t, float r, float major)
        => FaceCulls(dd, t, r) ||
           (t > 0f && major > t + FaceConeSlope * r + 0.002f + 0.00002f * major);

    /// <summary>The faces of a cube at <paramref name="pos"/> a sphere sits in, as a bit per face in
    /// <c>CubeFaceForward</c> order; 0 when it is out of the light's reach. The same cone test the caster
    /// submission culls by, so a face this says is empty is one the gather would have found empty.</summary>
    private static int FacesOf(Vector3 pos, float far, float cx, float cy, float cz, float r)
    {
        float dx = cx - pos.X, dy = cy - pos.Y, dz = cz - pos.Z;
        float dd = dx * dx + dy * dy + dz * dz, mr = far + r;
        if (dd > mr * mr) return 0;
        float major = MathF.Max(MathF.Max(MathF.Abs(dx), MathF.Abs(dy)), MathF.Abs(dz));
        int m = 0;
        if (!EventFaceCulls(dd, dx, r, major)) m |= 1; if (!EventFaceCulls(dd, -dx, r, major)) m |= 2;
        if (!EventFaceCulls(dd, dy, r, major)) m |= 4; if (!EventFaceCulls(dd, -dy, r, major)) m |= 8;
        if (!EventFaceCulls(dd, dz, r, major)) m |= 16; if (!EventFaceCulls(dd, -dz, r, major)) m |= 32;
        return m;
    }

    /// <summary>The faces of this light's cube that hold an EVENT this frame -- a mover, a static-set flip, a
    /// ghost -- which is what a dynamic page's content can differ by from last frame. Reads per-owner coarse
    /// event spheres built once per frame so multi-part crowds test one sphere per moving object.</summary>
    private static int EventFaceMask(Vector3 pos, float far)
        => EventFaces(pos, far, 0, true);

    private static int EventFaces(Vector3 pos, float far, int start, bool ghosts)
    {
        int mask = 0;
        MoverSphere[] ev = _moverClusters.Ev;
        int evN = _moverClusters.EvCount;
        for (int q = 0; q < evN && mask != AllFaces; q++)
        {
            ref readonly MoverSphere s = ref ev[q];
            mask |= FacesOf(pos, far, s.Center.X, s.Center.Y, s.Center.Z, s.Radius);
        }
        for (int q = start; q < _sMoverCount && mask != AllFaces; q++)
        { int m = _sMoverIdx[q]; mask |= FacesOf(pos, far, _liveCx[m], _liveCy[m], _liveCz[m], _liveR[m]); }
        for (int q = 0; ghosts && q < _ghostCount && mask != AllFaces; q++)
            mask |= FacesOf(pos, far, _ghostCx[q], _ghostCy[q], _ghostCz[q], _ghostR[q]);
        return mask;
    }

    // The directional pass retains the exact ghost and static-set membership verdict for this fit.
    private static bool MovingEventInFit(Vector3 c, Vector3 dir, float radius, float margin)
    {
        MoverSphere[] ev = _moverClusters.Ev;
        int evN = _moverClusters.EvCount;
        for (int q = 0; q < evN; q++)
        {
            ref readonly MoverSphere s = ref ev[q];
            if (InFit(s.Center.X - c.X, s.Center.Y - c.Y, s.Center.Z - c.Z, s.Radius, dir, radius, radius + margin))
                return true;
        }
        return false;
    }
}
