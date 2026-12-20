using CX.Engine;
using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary><b><c>StagePart</c> for a database slot:</b> resolve this part's textures and draw arguments,
/// write its persistent record, its two spheres and its batch row, with every term a column or an interned
/// recipe read instead of a pointer chase. No part, material or VDO pointer is walked and no texture is
/// polled -- a texture is a <see cref="TexId"/> and geometry an arena range of three draw integers.</summary>
public sealed unsafe partial class AlloyRenderer
{
    private const int RecWhyModel = 0, RecWhyPrev = 1, RecWhyDissolve = 2, RecWhyAlpha = 3, RecWhyAmb = 4, RecWhyDif = 5,
                      RecWhyEmi = 6, RecWhySlots = 7, RecWhyFeat = 8, RecWhyStale = 9, RecWhyReveal = 10, RecWhyWet = 11, RecWhyCount = 12;
    private static readonly string[] RecWhyName = { "model", "prev", "dissolve", "alpha", "amb", "dif", "emi", "slots", "feat", "stale", "reveal", "wet" };
    /// <summary>Per-period counts of the record fields that differed when a DB record was rewritten (one record
    /// can count under several), and one sample of a non-moving rewrite. Diagnostic for the per-frame churn.</summary>
    private static readonly long[] _recWhy = new long[RecWhyCount];
    private static int _recWhySampled;
    /// <summary>DB cast-admission flips this period, on and off.</summary>
    private static long _dbCastOn, _dbCastOff;
    private static string _recWhySample = "";

    /// <summary>Which of <see cref="WritePerFrame"/>'s inputs differ from what record <paramref name="r"/> holds.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int RecWhy(in DrawRecordBlock r, in RecordFrameState f, bool modelMoved)
    {
        int m = modelMoved ? 1 << RecWhyModel : 0;
        if (!modelMoved && r.Prev != r.Model) m |= 1 << RecWhyPrev;
        if (r.Dissolve != f.Dissolve) m |= 1 << RecWhyDissolve;
        if (r.Alpha != f.Alpha) m |= 1 << RecWhyAlpha;
        if (f.Lit)
        {
            if (r.AmbR != f.AmbR || r.AmbG != f.AmbG || r.AmbB != f.AmbB) m |= 1 << RecWhyAmb;
            if (r.DifR != f.DifR || r.DifG != f.DifG || r.DifB != f.DifB) m |= 1 << RecWhyDif;
            if (r.EmiR != f.EmiR || r.EmiG != f.EmiG || r.EmiB != f.EmiB) m |= 1 << RecWhyEmi;
            if (r.Slots != f.Slots) m |= 1 << RecWhySlots;
        }
        if (r.FeatX != f.FeatX || r.FeatY != f.FeatY) m |= 1 << RecWhyFeat;
        return m;
    }

    private static void NoteRecWhy(int why, int part, in DrawRecordBlock r, in RecordFrameState f)
    {
        for (int b = 0; b < RecWhyCount; b++) if ((why & (1 << b)) != 0) System.Threading.Interlocked.Increment(ref _recWhy[b]);
        if ((why & ((1 << RecWhyModel) | (1 << RecWhyStale))) != 0 || System.Threading.Interlocked.Exchange(ref _recWhySampled, 1) != 0) return;
        DbId o = SceneDb.PartObj[part];
        _recWhySample = $" sample part={part} obj={o.Index} flags={SceneDb.ObjFlags[o.Index]} why=0x{why:x}"
                      + $" alpha {r.Alpha:G6}->{f.Alpha:G6} amb ({r.AmbR:G6},{r.AmbG:G6},{r.AmbB:G6})->({f.AmbR:G6},{f.AmbG:G6},{f.AmbB:G6})"
                      + $" dif ({r.DifR:G6})->({f.DifR:G6}) emi ({r.EmiR:G6})->({f.EmiR:G6}) slots {r.Slots}->{f.Slots}";
    }

    /// <summary>The period's rewrite reasons and sample, then reset.</summary>
    internal static string RecWhyStats(int frames)
    {
        float fr = MathF.Max(frames, 1);
        var sb = new System.Text.StringBuilder(" [why/frame:");
        for (int b = 0; b < RecWhyCount; b++)
        {
            long n = System.Threading.Interlocked.Exchange(ref _recWhy[b], 0);
            if (n != 0) sb.Append(' ').Append(RecWhyName[b]).Append('=').Append((n / fr).ToString("F1"));
        }
        sb.Append("] cast admission flips on ").Append(System.Threading.Interlocked.Exchange(ref _dbCastOn, 0))
          .Append(" off ").Append(System.Threading.Interlocked.Exchange(ref _dbCastOff, 0)).Append(_recWhySample);
        _recWhySample = ""; _recWhySampled = 0;
        return sb.ToString();
    }

    /// <summary>Per-slot registration bitmap and lock-free worker queue for <see cref="TexRegistry.AddDependent"/>:
    /// prevents stage workers from deferring visible parts on every frame while their textures stream.</summary>
    private sealed class StageDepState
    {
        public const int Cap = 8192;
        public readonly byte[] RegMask = new byte[MaxOwned];
        public readonly uint[] TexVal = new uint[Cap];
        public readonly int[] Part = new int[Cap];
        public int Count;
    }

    private static readonly StageDepState _stageDep = new();

    private static void ClearStageDepMask(int slot)
    {
        if ((uint)slot < (uint)_stageDep.RegMask.Length) _stageDep.RegMask[slot] = 0;
    }

    private static bool QueueStageDep(TexId id, int part)
    {
        int idx = System.Threading.Interlocked.Increment(ref _stageDep.Count) - 1;
        if ((uint)idx >= (uint)_stageDep.TexVal.Length) return false;
        _stageDep.TexVal[idx] = id.Value;
        _stageDep.Part[idx] = part;
        return true;
    }

    private static void DrainStageDeps()
    {
        StageDepState d = _stageDep;
        int n = Math.Min(d.Count, d.TexVal.Length);
        d.Count = 0;
        for (int k = 0; k < n; k++)
            TexRegistry.AddDependent(new TexId(d.TexVal[k]), d.Part[k]);
    }

    /// <summary>The part's eight material handles onto its record, the only way a lit stage reaches its textures: an
    /// empty diffuse draws the white stand-in. <paramref name="slots"/> loses each map with no handle, which draws
    /// unbound. False when a worker met what only the main thread may do: register an arrival on overflow, or mint the stand-in.</summary>
    private static bool DbStageHandles(int i, int part, int recipe, int tid, bool main, ref int slots, ref bool settled, ref StageCounters c, bool registerDeps = true)
    {
        ref TexHandles hh = ref _dTexH[i];
        bool moved = false;
        byte regMask = _stageDep.RegMask[i];
        for (int s = 0; s < TexHandles.MaterialSlots; s++)
        {
            TexId id = DbTexOf(part, recipe, s);
            ulong h = TexRegistry.Handle(id);
            // 0 on the diffuse draws the white stand-in, 0 on a map slot draws it unbound; either way the
            // record is told when the real one lands, which replaces a per-frame re-resolve of every slot.
            // ...and a slot still LOADING with a handle is drawing its preview: the full chain is on its way.
            if (!id.IsNull && (h == 0 || TexRegistry.StateOf(id) == TexState.Loading))
            {
                if (!TexRegistry.Final(id))
                {
                    settled = false;
                    byte bit = (byte)(1 << s);
                    if (registerDeps && (regMask & bit) == 0)
                    {
                        if (main)
                        {
                            TexRegistry.AddDependent(id, part);
                            regMask |= bit;
                        }
                        else if (QueueStageDep(id, part))
                        {
                            regMask |= bit;
                        }
                        else
                        {
                            _stageDep.RegMask[i] = regMask;
                            return false;
                        }
                    }
                }
            }
            if (s == 0 && h == 0)
            {
                h = Handle(tid, main);
                if (h == 0 && !main && Renderer.OnVulkan && tid != 0 && (!OwnedTextures.Armed || OwnedTextures.IsOwned(tid)))
                    h = VkTextures.HandleOf((uint)tid);
                if (h == 0 && !main) { _stageDep.RegMask[i] = regMask; return false; }
                if (h == 0) settled = false;
            }
            // stock's texture{N}Bound is enabled AND bound: a map with no handle (failed, loading) is unbound, not a 0 texel
            if (h == 0) slots &= ~DrawRecipe.MaskBitOf(s, (int)DrawRecipe.FeatF(recipe, 0));
            if (hh[s] != (uint)h) { hh[s] = (uint)h; moved = true; }
        }
        if (registerDeps) _stageDep.RegMask[i] = regMask;
        // only a moved handle dirties the table, and its slot goes on the list: a static part is on no other
        if (moved) { _texHDirty = true; MarkRecordDirty(i, ref c); }
        if (main)   // diagnostics: shared statics, main only
        {
            TileTexProbe(part, recipe, hh[0]);
            DbBlackProbe(part, recipe, hh[0]);
        }
        return true;
    }

    /// <summary>The diffuse handle staging leaves on a record of <paramref name="part"/>, off a scratch slot put back
    /// after. A worker's stage, so no diagnostic runs and nothing registers.</summary>
    internal static uint SelfCheckStagedDiffuse(int part)
    {
        const int Slot = 0;
        TexHandles saved = _dTexH[Slot];
        int dirtyN = _recDirtyN;
        bool texDirty = _texHDirty;
        _dTexH[Slot] = default;
        int slots = 0;
        bool settled = true;
        var c = default(StageCounters);
        uint h = DbStageHandles(Slot, part, SceneDb.PartRecipe[part], 0, false, ref slots, ref settled, ref c, registerDeps: false) ? _dTexH[Slot][0] : 0;
        _dTexH[Slot] = saved;
        _recDirtyN = dirtyN;
        _texHDirty = texDirty;
        return h;
    }

    /// <summary>One database part staged. Verdicts are <c>StagePart</c>'s: <c>Staged</c>, <c>Skipped</c> (this
    /// pass draws nothing for it) or <c>Deferred</c> (a worker could not take it; the main thread re-runs it).</summary>
    private static byte StageDbPart(int k, int i, bool lightingOn, ref StageCounters c, bool main)
    {
        int part = _oDbPart[i], recipe = _oDbRecipe[i];
        if (StaleAuditArmed(i)) _saEnter[i] = _frameSeq;
        if (part < 0 || recipe < 0) return Skipped;
        int cls = _passCls[k];
        if (cls == (int)AlloyClass.Water && !_waterArmed) return Skipped;
        bool lit = _oLit[i];
        if (lit && !lightingOn) { Inc(ref Counters._skipNoLight); return Skipped; }
        bool wasSettled = StageSettled(i, part, cls, k);
        if (wasSettled && ((i + _frameSeq) & (SettledAuditEvery - 1)) != 0)
        {
            StageFromSettled(k, i, ref c);
            return Staged;
        }
        // PltColors' dirty range is unsynchronised, so mutating or clearing a slot's PLT rows stays on the main
        // thread. When a worker verifies the slot already carries the exact target rows and flags (the steady state
        // for moving/animating creatures), it stages the whole part in parallel without deferring.
        TexId diffuse = DbTexOf(part, recipe, 0);
        bool isPlt = TexRegistry.KindOf(diffuse) == TexKind.Plt;
        bool readsPlt = !isPlt && ContentPrograms.ReadsPlt((int)_oFeat[i * 4]);
        if (!main && (isPlt ? PltColors.NeedsStage(i, SceneDb.PartObj[part], part)
                      : readsPlt ? PltColors.NeedsStage(i, SceneDb.PartObj[part], part, rowsOnly: true)
                      : PltColors.Flagged(i)))
            return Deferred;
        StageCounters snap = c;

        // ---- geometry: three integers off the arena, and the VAO its format shares ----
        // CX-50: the BASE run, always. The level this frame draws is the batch row's -- picked off the cull
        // sphere, which only this slot's own record block below makes current, and applied by the batch walk
        // (ArenaLevelRuns) on the main thread. A shadow view picks its own level per caster in the gather.
        if (!MeshArena.Draw(DrawRecipe.Range(recipe), 0, out int baseVertex,
                            out nint off, out int idxCount, out int level) || idxCount <= 0)
        { _dbNoRange++; Inc(ref Counters._skipRange); return Skipped; }
        _cOff[i] = off; _cBase[i] = baseVertex; _cIdx[i] = idxCount;
        // CX-120: the first few DB draws, once. "296 draws kept and 0 samples shaded" can only be answered by
        // the actual arguments and the actual placement, and a counter cannot carry them.
        if (_dbDumped < 6)
        {
            _dbDumped++;
            Matrix4x4 w0 = SceneDb.PartWorld[part];
            MeshArena.Bounds(DrawRecipe.Range(recipe), out Vector3 bmin, out Vector3 bmax, out _, out float brad);
            _log?.Info($"AlloyRenderer: [db] draw {_dbDumped} part={part} recipe={recipe} "
                       + $"range={DrawRecipe.Range(recipe)} count={idxCount} off={(long)off} base={baseVertex} "
                       + $"lvl={level} cls={_oCls[i]} lit={_oLit[i]} "
                       + $"pos=({w0.M41:F2},{w0.M42:F2},{w0.M43:F2}) "
                       + $"m11={w0.M11:F3} m22={w0.M22:F3} m33={w0.M33:F3} "
                       + $"meshbox=({bmin.X:F2},{bmin.Y:F2},{bmin.Z:F2})..({bmax.X:F2},{bmax.Y:F2},{bmax.Z:F2}) r={brad:F2} "
                       + $"eye=({_eyePos.X:F2},{_eyePos.Y:F2},{_eyePos.Z:F2})");
        }
        _oDbLevel[i] = (byte)level;

        // ---- textures: a handle per slot, no re-fetch and no poll ----
        int slots = _oSlots[i];
        // CX-188: and on a frame no texture moved, not even that. Every answer the block below derives comes
        // from two places -- the registry's per-slot arrays (name, handle, kind, env bit, validity), which
        // only change under TexRegistry.TableSerial, and this part's own override column, which only changes
        // under a Dirty.Texture fold (DbTexDirty). A slot stamped with the current serial therefore holds
        // exactly what the block would recompute, so it is served from _recTid/_dTexH instead. Measured
        // before: 8 DbTexOf + 8 Handle + 8 TryResident per part per frame, 12,7k parts, nothing changing.
        int tid = _recTid[i];
        bool attrRewrote = false;
        if (_recTexStamp[i] != _stageTexSerial)
        {
            // a worker may not move the class, so a slot whose class moved (an env map named since the seat) waits for main
            if (!main && DbClsOf(part, recipe, WashPulls(_oWash[i]), _oDecal[i] != 0) != _oCls[i]) { c = snap; return Deferred; }
            bool env = DbEnvMapped(part, diffuse);
            if (env != ((slots & EnvSlot) != 0))
            {
                // #328: the bit rides _oSlots, which the caster pass reads as EnvAlpha -- its record rewrite is
                // tracked in attrRewrote (without clearing RecGen so static slots do not re-stamp motion) and the
                // casters re-bake, as the engine path does. A recycled slot is why the clearing half exists.
                slots = env ? (slots | EnvSlot) : (slots & ~EnvSlot);
                _oSlots[i] = slots;
                attrRewrote = true;
                CasterGen++;
                if (env) _dbEnv++;
            }
            // main only: the route is shared, and a slot that is or was a PLT never stages on a worker (refused above)
            byte slotCls = main ? DbClsOf(part, recipe, WashPulls(_oWash[i]), _oDecal[i] != 0) : _oCls[i];
            if (slotCls != _oCls[i]) { _oCls[i] = slotCls; attrRewrote = true; if (!IsMover(i)) InvalidateStaticOrder(); DbSetGen++; }
            // ...and the split mode with it, both for a palette body and a flat wash whose diffuse reclassified to blended
            byte slotWash = main ? DbWashOf(part, recipe, WashPulls(_oWash[i]), _oCls[i], _oDecal[i] != 0) : _oWash[i];
            if (slotWash != _oWash[i]) { _oWash[i] = slotWash; attrRewrote = true; if (!IsMover(i)) InvalidateStaticOrder(); DbSetGen++; }
            // the owned name, not the registry id: `tid` is the batch sort key AND what the bind path binds
            TexRegistry.TryDrawable(diffuse, out uint diffuseName, out _);
            tid = (int)diffuseName;
            // CX-188: is this resolve FINAL -- can its answer change without a TableSerial bump? Only a
            // final resolve is memoised; one still waiting on an arrival is re-asked next frame, which keeps
            // the arrival window live and leaves the skip to the steady state.
            // A resolve that is final the OTHER way counts too, or it re-resolves for ever: a part with no
            // diffuse at all (`bitmap null`) and one whose load FAILED both draw the white texel, and neither
            // can improve -- Fail bumps the serial once and the slot then answers the same for the session.
            // That is a real population, not a corner (junk material names on placeables: "2", NullTex,
            // Standardmaterial -- docs/missing-parts-triage.md), and leaving it unsettled put every one of
            // them back on the per-frame re-resolve the skip exists to end.
            bool settled = (diffuseName != 0 && TexRegistry.StateOf(diffuse) != TexState.Loading) || TexRegistry.Final(diffuse);
            // No diffuse (`bitmap null`) or one still in flight draws on the white texel, as the engine does
            // (OwnedTextures.WhiteTid): handle 0 and GL name 0 sample transparent/opaque BLACK, which hid a door's sam.
            if (tid == 0)
            {
                if (!main && OwnedTextures.WhiteName == 0) { c = snap; return Deferred; }
                tid = main ? OwnedTextures.WhiteTid() : OwnedTextures.WhiteName;
            }
            if (!DbStageHandles(i, part, recipe, tid, main, ref slots, ref settled, ref c)) { c = snap; return Deferred; }
            // CX-188: the record's own texture memos, written beside the resolve that produced them (they used to
            // sit at the tail of the function, which is the same point in the frame -- nothing between reads them).
            // The batch audit compares row.Tid against _recTid[i], and leaving it unwritten made every DB draw
            // report a "diffuse tid" mismatch -- 3333 of them, a false alarm that looked exactly like the real
            // texture fault it was sitting next to.
            _recTid[i] = tid;
            _recSlotMask[i] = slots;
            for (int s = 0; s < MapSlots; s++)
            {
                TexRegistry.TryDrawable(DbTexOf(part, recipe, s + 1), out uint mapName, out _);
                _recTidS[i * MapSlots + s] = (int)mapName;
            }
            // cleared only here, after all three things a retire invalidates: the handle row, the tid, the map tids
            _gate[i].TexStale = false;
            // The memo's own invalidation edges, both named on _recTexStamp: a registry write (TableSerial) and
            // this part's override column (DbTexDirty, from the Dirty.Texture fold). A resolve that did not
            // settle stamps 0, i.e. "ask again".
            _recTexStamp[i] = settled ? _stageTexSerial : 0;
        }
        else slots = _recSlotMask[i];   // the memo holds the mask with its unbound maps dropped; _oSlots names them
        // The PLT resolve is per INSTANCE: the atlas is one RG8 upload shared by every creature wearing it,
        // and the ten palette rows that colour it live on the part (a per-part scheme) or its object's record. Staged per draw slot here;
        // cleared when this slot's diffuse is not a PLT, so a slot that stops being one stops resolving.
        // Off the main thread we already proved above that the slot's PLT words and flags match, so no write is needed.
        if (main)
        {
            if (isPlt) PltColors.Stage(i, SceneDb.PartObj[part], part);
            // ...and for a content pair that reads the engine's PLTscheme feed the rows go up off an ORDINARY diffuse
            // too: its stage reads the wearer's scheme while its diffuse may carry palette intensity rather than a
            // composite. The flag says "rows, not a resolve", so nothing starts resolving.
            else if (readsPlt)
                PltColors.Stage(i, SceneDb.PartObj[part], part, rowsOnly: true);
            else PltColors.Clear(i);
        }
        if (StaleAuditArmed(i)) _saPltAt[i] = _frameSeq;

        // ---- the record ----
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) { _dbOrphan++; return Skipped; }
        int o = obj.Index;
        bool dis = cls <= (int)AlloyClass.Blended ? _passDis[k] : Dissolves(i, _oTri[i], ref c);
        if (dis) c.OwnDissolve++;

        var f = default(RecordFrameState);
        f.HasModel = true;
        f.Model = SceneDb.PartWorld[part];
        if (FluidWater.HasAnyBob) FluidWater.ApplyBuoyancyModel(WetRootObj(o), ref f.Model);
        f.Dissolve = dis ? 1f : 0f;
        Vector4 tint = SceneDb.ObjTint[o];
        f.Alpha = SceneDb.PartAlpha[part] * SceneDb.PartFade[part] * GhostAlpha(i, cls, Unseen.Alpha(o, tint.W, lit));
        f.Lit = lit;
        if (lit)
        {
            Vector4 amb = DrawRecipe.Ambient(recipe), dif = DrawRecipe.Diffuse(recipe);
            f.AmbR = amb.X * tint.X; f.AmbG = amb.Y * tint.Y; f.AmbB = amb.Z * tint.Z;
            f.DifR = dif.X * tint.X; f.DifG = dif.Y * tint.Y; f.DifB = dif.Z * tint.Z;
            Vector3 emi = SceneDb.PartSelfIllum[part] + SceneDb.ObjEmissive[o];
            f.EmiR = emi.X; f.EmiG = emi.Y; f.EmiB = emi.Z;
            int slotMask = Unseen.Slots(o, (cls == (int)AlloyClass.Blended && DbUntextured(i) ? slots | NoShadowBit : slots) | _oParam[i].SlotFlags);
            f.Slots = slotMask & 0x00FF_FFFF;
        }
        int feat = (int)_oFeat[i * 4];
        f.FeatX = ShaderFeatures.WithPose(feat, _oBone[i] >= 0);
        f.FeatY = _oBone[i] >= 0 ? _oBone[i] : _oFeat[i * 4 + 1];

        // CX-120 (integration 4): the tile's fog-of-war REVEAL, in the record's one spare lane. Vanilla fogs
        // an unexplored interior tile toward black (RenderDrawBucket @0x46d060: fog colour x f^2, fog end x f)
        // rather than fading its alpha, which is why this is a fog term and PartFade stays plain alpha.
        ref DrawRecordBlock r = ref _dData[i];
        float prevExt2Y = r.Ext.Ext2.Y;
        float prevExt2W = r.Ext.Ext2.W;
        bool stale = _gate[i].RecGen != _recEpoch || _gate[i].RecEnroll != _gate[i].EnrollGen;
        if (stale) DbWriteStable(ref r, i);
        // Write AFTER DbWriteStable (which copies p.Ext and would otherwise zero Ext2.W on stale lit records).
        // HIDDEN, not reveal -- see RevealFloat: an unwritten lane is 0 and 0 must mean explored.
        float hidden = 1f - SceneDb.PartReveal[part];
        bool revealMoved = prevExt2W != hidden;
        r.Ext.Ext2.W = hidden;
        bool wetMoved = false;
        if (lit)
        {
            float wantExt2Y = FluidWater.PackExt2Y(_oParam[i].Ext.Ext2.Y, WetRootObj(o));
            wetMoved = prevExt2Y != wantExt2Y;
            r.Ext.Ext2.Y = wantExt2Y;
        }
        // #302, as the engine path: the mover level wants GEOMETRY motion compared before the write consumes it,
        // not "the record was re-sent" -- alpha, ambient and reveal rewrites charged as movers re-bake shadows.
        EvalMoveLevels(in r.Model, in f.Model, out bool casterMoved, out bool moverMoved, out bool teleported);
        bool roll = _gate[i].RecFrame != _frameSeq;
        bool trackWhy = StaleAuditOn;
        int why = (trackWhy || wasSettled)
            ? RecWhy(in r, in f, moverMoved) | (stale ? 1 << RecWhyStale : 0) | (revealMoved ? 1 << RecWhyReveal : 0) | (wetMoved ? 1 << RecWhyWet : 0)
            : 0;
        if (trackWhy && why != 0 && (roll || (why & ~(1 << RecWhyPrev)) != 0))
            NoteRecWhy(why, part, in r, in f);
        bool rec = WritePerFrameCore(ref r, in f, roll: roll, fresh: stale || teleported, modelMoved: moverMoved);
        rec |= stale | revealMoved | wetMoved | attrRewrote;
        if (rec)
        {
            DbWriteWorldBox(i, recipe, in f.Model);
            DbWriteSphere(i, in f);
            NoteCasterTouched(i);
            MarkRecordDirty(i, ref c);
            StampCasterMove(i, in f.Model, casterMoved, moverMoved, _gate[i].RecEnroll != _gate[i].EnrollGen);
            if (moverMoved) _mvMovedAt[i] = _frameSeq;
            System.Threading.Interlocked.Increment(ref moverMoved ? ref _dbRecModel : ref _dbRecOther);
        }
        else c.RecStable++;
        _gate[i].RecGen = _recEpoch; _gate[i].RecFrame = _frameSeq; _gate[i].RecEnroll = _gate[i].EnrollGen;
        // R1-19: a DB part CASTS. The admission is the engine path's own rule -- a part that writes depth, or
        // a blended one that is not posed (it casts at its record alpha through the masked stage's dither).
        // R1-33 honoured ObjFlag.NoShadow (AurDisableShadowing) AND the mesh's own `shadow 0`. CX-120
        // withdraws the mesh flag, measured. `shadow 0` is the engine's STENCIL-VOLUME class and the
        // tileset's TERRAIN carries it, so reading it as a verdict about Alloy's depth maps left the GROUND
        // out of the cascades: 227 casters in this area where the engine's own caster set has 3138. A ground with no depth of its
        // own in the map has nothing to win the comparison at its own texels, so every trunk, rock and bank
        // beside it shadowed it instead -- a FALSE 1,5..3,4u gap over whole tiles, which is the stepped slab
        // that lay across the forest path.
        // What settled it was the receiver's own lookup, run on the CPU over a ground grid around the player
        // against a readback of the very texels the shader samples: with the flag read, the cells around the
        // player reported 1,6..2,7u of occlusion where a ground that casts reads -0,03u (its own surface);
        // with it withdrawn the two grids agree cell for cell over 9x9 at 6u, every real cliff gap (3..17u)
        // included.
        // The OBJECT flag stays: AurDisableShadowing is an explicit per-object opt-out, not a statement
        // about which shadow system is running.
        bool castOk = DbCastAdmission(i, part, o, lit, out bool fading, out bool faded);
        if (fading != _oFading[i] || faded != _castFaded[i] || castOk != _castOk[i])
            _sphDirty.CastKey[i] = 0;
        _oFading[i] = fading;
        if (faded != _castFaded[i]) { _castFaded[i] = faded; c.CastChanged = true; }
        if (castOk != _castOk[i]) System.Threading.Interlocked.Increment(ref castOk ? ref _dbCastOn : ref _dbCastOff);
        SetCastOk(i, castOk, ref c);

        // CX-120: one TILE record and one OBJECT record, in full, once each. Tiles render near-black while
        // objects light normally through the same shader, so the answer is whichever record lane differs --
        // and no counter carries a lane.
        if (_dbRecDump < 2)
        {
            bool isTile = (SceneDb.ObjFlags[o] & ObjFlag.Tile) != 0;
            if (isTile != _dbDumpedTile || _dbRecDump == 0)
            {
                _dbDumpedTile = isTile;
                _dbRecDump++;
                _log?.Info($"AlloyRenderer: [db] {(isTile ? "TILE" : "OBJ ")} part={part} lit={lit} "
                           + $"amb=({r.AmbR:F3},{r.AmbG:F3},{r.AmbB:F3},{r.AmbW:F3}) "
                           + $"dif=({r.DifR:F3},{r.DifG:F3},{r.DifB:F3},{r.DifW:F3}) "
                           + $"emi=({r.EmiR:F3},{r.EmiG:F3},{r.EmiB:F3},w={r.EmiW:F1}) "
                           + $"slots={slots} feat=({r.FeatX:F1},{r.FeatY:F1},{r.FeatZ:F1},{r.FeatW:F1}) "
                           + $"alpha={f.Alpha:F3} dissolve={f.Dissolve:F3} hidden={r.Ext.Ext2.W:F3} "
                           + $"pbr=({r.PbrR:F2},{r.PbrG:F2},{r.PbrB:F2}) texH0={DrawRecipe.TexHandle(recipe, 0) != 0} "
                           + $"lmrect={LightmapBake.HasRecordForSelfCheck(i)}");
            }
        }
        _pkDis[k] = dis ? (byte)1 : (byte)0;
        WriteBatchRow(k, i, cls, lit, dis, tid, slots, idxCount, feat);
        if (wasSettled && rec) NoteSettledMiss(i, part, why);
        NoteSettled(k, i, o, rec);
        return Staged;
    }

    /// <summary>One frame in this many, a settled slot takes the full stage anyway, and a record it then rewrites
    /// is a writer that changed a column without a mark. Power of two.</summary>
    private const int SettledAuditEvery = 64;
    private const int SettledMissLines = 8;

    /// <summary>What a static part's last stable stage produced: the row it wrote and the mark clocks it read at.
    /// A slot whose marks, record epoch and texture memo still agree would write this row again.</summary>
    private struct SettledStage
    {
        public BatchRow Row;
        public long PartClock, ObjClock;
        public int RecGen, Enroll, Part, ComposeGen, LodEpoch;
        public bool Valid;
    }
    /// <summary>One per ownership slot, so the worst case is resident rather than allocated in the walk.</summary>
    private static readonly SettledStage[] _settled = new SettledStage[MaxOwned];
    /// <summary>The mark clocks of this stage phase, and the settled audit's lifetime count of writers it caught.</summary>
    private sealed class SettledClocks { public long Part, Obj, Misses; }
    private static readonly SettledClocks _settledAt = new();

    /// <summary>Would a full stage rewrite nothing for slot <paramref name="i"/>? Every column the stage reads for a
    /// part is written beside a part or object mark (except unseen dimming), and the rest sit behind the epoch and the texture stamp.</summary>
    private static bool StageSettled(int i, int part, int cls, int k)
    {
        ref SettledStage s = ref _settled[i];
        ref RouteGate g = ref _gate[i];
        int o = SceneDb.PartObj[part].Index;
        return s.Valid && s.Part == part && cls <= (int)AlloyClass.Blended && s.Row.Cls == cls && s.Row.Dis == _passDis[k]
            && s.RecGen == _recEpoch && g.RecGen == _recEpoch && s.Enroll == g.EnrollGen && g.RecEnroll == g.EnrollGen
            && _recTexStamp[i] == _stageTexSerial && _recTexStamp[i] != 0
            && (uint)o < (uint)SceneDb.MaxObjects && SceneDb.ObjUnseen[o].Amount == 0f && !SceneDb.ObjUnseen[o].In
            && _oBone[i] < 0 && DbAnim.ComposeCount[o] == s.ComposeGen && s.LodEpoch == MeshArena.LodEpoch
            && SceneDb.Parts.MarkAt(part) <= s.PartClock
            && SceneDb.Objects.MarkAt(o) <= s.ObjClock
            && ((!FluidWater.HasAnyWet && ((int)_dData[i].Ext.Ext2.Y >> 4) == 0)
                || !_oLit[i]
                || _dData[i].Ext.Ext2.Y == FluidWater.PackExt2Y(_oParam[i].Ext.Ext2.Y, WetRootObj(o)))
            && (!FluidWater.HasAnyBob || !FluidWater.IsObjectBobbing(WetRootObj(o)));
    }

    /// <summary>Root object carrying shared submersion wetness for <paramref name="o"/> (creature body for
    /// attached armour/head/cloak/weapon riders, or <paramref name="o"/> itself for standalone objects).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int WetRootObj(int o)
    {
        DbId root = SceneDb.ObjRunRoot[o];
        return SceneDb.Objects.Valid(root) ? root.Index : o;
    }

    /// <summary>The stage's outputs for a settled slot: its row, with only the camera-dependent level redone.</summary>
    private static void StageFromSettled(int k, int i, ref StageCounters c)
    {
        ref BatchRow row = ref _bRow[k];
        row = _settled[i].Row;
        row.Lvl = RowLevel(i);
        _pkDis[k] = row.Dis ? (byte)1 : (byte)0;
        _gate[i].RecFrame = _frameSeq;
        c.RecStable++; c.RecSettled++;
    }

    /// <summary>Keep a settled part's row once a stage rewrote nothing for it (static, non-posed dynamic, or PLT already
    /// staged into <see cref="PltColors"/>). A mover, a posed/dangly part, an unseen fade, or an active rewrite stays out,
    /// so a settled row always follows a frame whose previous matrix rolled.</summary>
    private static void NoteSettled(int k, int i, int o, bool rec)
    {
        ref BatchRow row = ref _bRow[k];
        ref SettledStage s = ref _settled[i];
        ref RouteGate g = ref _gate[i];
        if (rec || row.Moved || row.Posed || row.Dangly
            || SceneDb.ObjUnseen[o].Amount != 0f || SceneDb.ObjUnseen[o].In
            || _recTexStamp[i] != _stageTexSerial) { s.Valid = false; return; }
        s.Row = row;
        s.PartClock = _settledAt.Part; s.ObjClock = _settledAt.Obj;
        s.RecGen = g.RecGen; s.Enroll = g.RecEnroll; s.Part = row.Item; s.ComposeGen = DbAnim.ComposeCount[o];
        s.LodEpoch = MeshArena.LodEpoch;
        s.Valid = true;
    }

    /// <summary>A settled slot's audit rewrote its record, so a writer skipped its mark: named, because the
    /// skip would have drawn the old record for as long as the slot's audit turn took to come round.</summary>
    private static void NoteSettledMiss(int i, int part, int why)
    {
        long n = System.Threading.Interlocked.Increment(ref _settledAt.Misses);
        if (n <= SettledMissLines) _log?.Info($"AlloyRenderer: [settled] MISS slot {i} part {part}: the record changed with no mark (why 0x{why:x})");
    }

    /// <summary>How many [db tiletex] lines the probe prints before it is done.</summary>
    private const int TileTexLines = 4;
    private static int _tileTexProbed;
    private static int _tileStages;
    private static float _tileMaxR;
    private static int _tileMaxPart = -1, _tileMaxRecipe = -1;
    private static Vector3 _tileMaxLo, _tileMaxHi, _tileMaxWc;
    private static float _tileMaxD, _tileMaxRad;
    private static bool _saidTileMax;

    /// <summary>Why a TILE record carries the white stand-in while the census says its recipe resolved.
    /// Prints the whole chain once the records have settled: the recipe's diffuse id, the registry's state
    /// for it, whether a handle exists, the per-part override, and how many times this population has been
    /// staged at all -- a record that is staged ONCE and never again cannot pick up a late arrival.</summary>
    private static void TileTexProbe(int part, int recipe, uint h0)
    {
        // Both one-shots have printed: there is nothing left to measure, and this runs per part per frame
        // for the rest of the session (review #5).
        if (_saidTileMax && _tileTexProbed >= TileTexLines) return;
        DbId po = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(po)) return;
        bool isTile = (SceneDb.ObjFlags[po.Index] & ObjFlag.Tile) != 0;
        if (isTile) _tileStages++;
        // The pale wedge is geometry and it is BIG: track the widest tile surface staged and name it once,
        // with everything needed to find it in the content.
        // Rank by PROJECTED size, not world radius: every tile is ~7u across, so world radius names nothing.
        // What covers a third of the frame is a surface that is large AND close.
        if (!_saidTileMax
            && MeshArena.Bounds(DrawRecipe.Range(recipe), out Vector3 blo, out Vector3 bhi, out Vector3 bc, out float brad))
        {
            Vector3 wc = Vector3.Transform(bc, SceneDb.PartWorld[part]);
            float d = (wc - _eyePos).Length();
            float screen = d > 0.01f ? brad / d : brad;
            if (screen > _tileMaxR)
            {
                _tileMaxR = screen;
                _tileMaxPart = part; _tileMaxRecipe = recipe;
                _tileMaxLo = blo; _tileMaxHi = bhi;
                _tileMaxWc = wc; _tileMaxD = d; _tileMaxRad = brad;
            }
        }
        if (_dbPasses < 600) { _tileMaxR = 0f; _tileMaxPart = -1; }
        if (_dbPasses >= 600 && !_saidTileMax && _tileMaxPart >= 0)
        {
            _saidTileMax = true;
            CX.Alloy.Mdl.MeshDef? bm = DrawRecipe.Mesh(_tileMaxRecipe);
            DbId bo = SceneDb.PartObj[_tileMaxPart];
            _log?.Info($"AlloyRenderer: [db tilemax] the widest DRAWN surface: part={_tileMaxPart} "
                       + $"model='{SceneDb.PartModel[_tileMaxPart]?.Name}' node={SceneDb.PartNode[_tileMaxPart]} "
                       + $"flags={(SceneDb.Objects.Valid(SceneDb.PartObj[_tileMaxPart]) ? SceneDb.ObjFlags[SceneDb.PartObj[_tileMaxPart].Index] : ObjFlag.None)} "
                       + $"kind={SceneDb.PartKindOf[_tileMaxPart]} cls={_oCls[SceneDb.PartSlot[_tileMaxPart] >= 0 ? SceneDb.PartSlot[_tileMaxPart] : 0]} "
                       + $"screenR={_tileMaxR:F3} worldR={_tileMaxRad:F1} dist={_tileMaxD:F1} "
                       + $"centre=({_tileMaxWc.X:F1},{_tileMaxWc.Y:F1},{_tileMaxWc.Z:F1}) lo=({_tileMaxLo.X:F1},{_tileMaxLo.Y:F1},{_tileMaxLo.Z:F1}) "
                       + $"hi=({_tileMaxHi.X:F1},{_tileMaxHi.Y:F1},{_tileMaxHi.Z:F1}) "
                       + $"objWorld.t=({(SceneDb.Objects.Valid(bo) ? SceneDb.ObjWorld[bo.Index].Translation : default)}) "
                       + $"| tex0='{(bm != null ? bm.Textures[0] : "?")}' verts={(bm != null ? bm.Positions.Length : 0)} "
                       + $"handle={(TexRegistry.Handle(DbTexOf(_tileMaxPart, _tileMaxRecipe, 0)) != 0 ? "yes" : "NO")}");
        }
        if (!isTile || _tileTexProbed >= TileTexLines || _dbPasses < 600) return;
        _tileTexProbed++;
        TexId id = DbTexOf(part, recipe, 0);
        CX.Alloy.Mdl.MeshDef? m = DrawRecipe.Mesh(recipe);
        _log?.Info($"AlloyRenderer: [db tiletex] part={part} recipe={recipe} tileStages={_tileStages} "
                   + $"| recipeTex0={DrawRecipe.Tex(recipe, 0).Value} override={SceneDb.PartTexId[part * 4]} "
                   + $"used={id.Value} state={TexRegistry.StateOf(id)} handle={(TexRegistry.Handle(id) != 0 ? "yes" : "NO")} "
                   + $"h0={(h0 != 0 ? "yes" : "NO")} resident={TexRegistry.TryResident(id, out uint nm, out _)} glname={nm} "
                   + $"| mesh tex0='{(m != null ? m.Textures[0] : "?")}' lm={(m != null && m.Lightmapped)} "
                   + $"| cov={TexRegistry.Coverage(id)} cls={(AlloyClass)DrawRecipe.Cls(recipe)} "
                   + $"lit={_oLit[SceneDb.PartSlot[part] >= 0 ? SceneDb.PartSlot[part] : 0]} "
                   + $"alpha={SceneDb.PartAlpha[part]:F2} fade={SceneDb.PartFade[part]:F2} "
                   + $"count={_cIdx[SceneDb.PartSlot[part] >= 0 ? SceneDb.PartSlot[part] : 0]}");
    }

    /// <summary>Does this DB slot's part declare no diffuse at all (<c>bitmap null</c>)?</summary>
    internal static bool DbUntextured(int slot)
    {
        int part = _oDbPart[slot];
        return DbTexOf(part, SceneDb.PartRecipe[part], 0).IsNull;
    }

    /// <summary>The texture this part draws in <paramref name="slot"/> -- <see cref="SceneDb.PartTex"/>, the
    /// one selection the sampler and <c>.txi</c> paths resolve too.</summary>
    private static TexId DbTexOf(int part, int recipe, int slot) => SceneDb.PartTex(part, recipe, slot);

    /// <summary>Is this part environment-mapped? The engine's own routing condition,
    /// <c>Material::HasEnvMap(material) || GobHasEnvMap(gob)</c>: the INSTANCE was given one
    /// (<see cref="SceneDb.PartEnvMapped"/>) or the DIFFUSE declares one in its <c>.txi</c>
    /// (<c>envmaptexture</c>, <c>Material::ParseField</c> @0x5c5850).</summary>
    internal static bool DbEnvMapped(int part, TexId diffuse)
        => SceneDb.PartEnvMapped(part) || TexRegistry.EnvMapped(diffuse);

    private sealed class DbPltCacheState
    {
        public readonly ulong[] Entry = new ulong[DrawRecipe.Max];
    }

    private static readonly DbPltCacheState _pltCache = new();

    /// <summary>Drop any cached PLT verdict for <paramref name="recipe"/> after it is bound or mutated.</summary>
    internal static void DbInvalidatePltRecipe(int recipe)
    {
        if ((uint)recipe < (uint)DrawRecipe.Max)
            System.Threading.Volatile.Write(ref _pltCache.Entry[recipe], 0UL);
    }

    /// <summary>Does any slot of this recipe resolve through the PLT shader? Cached per recipe and stamped with
    /// <see cref="_stageTexSerial"/> (and invalidated on dynamic recipe mutation) so workers avoid looping 12 slots.</summary>
    private static bool DbPartHasPlt(int recipe)
    {
        if ((uint)recipe < (uint)DrawRecipe.Max)
        {
            ulong tag = (ulong)(uint)_stageTexSerial << 2;
            ulong e = System.Threading.Volatile.Read(ref _pltCache.Entry[recipe]);
            if ((e & ~3UL) == tag && (e & 3UL) != 0)
                return (e & 3UL) == 2UL;
            bool has = false;
            for (int s = 0; s < DrawRecipe.TexSlots; s++)
                if (DrawRecipe.TexIsPlt(recipe, s)) { has = true; break; }
            System.Threading.Volatile.Write(ref _pltCache.Entry[recipe], tag | (has ? 2UL : 1UL));
            return has;
        }
        for (int s = 0; s < DrawRecipe.TexSlots; s++) if (DrawRecipe.TexIsPlt(recipe, s)) return true;
        return false;
    }

    /// <summary>Single-pass 16-float matrix motion classifier matching <c>cx_core::alloy::renderer_scene::move_levels</c>:
    /// computes caster/mover steps, guards non-finite entries, and detects >50m teleports so <c>prev</c> snaps cleanly.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void EvalMoveLevels(in Matrix4x4 was, in Matrix4x4 now,
                                       out bool casterMoved, out bool moverMoved, out bool teleported)
    {
        const float TeleportDistSq = 2500f;
        float maxDiff = 0f;
        bool nonFinite = false, wasNonFinite = false;
        fixed (Matrix4x4* pWas = &was, pNow = &now)
        {
            float* a = (float*)pWas, b = (float*)pNow;
            for (int k = 0; k < 16; k++)
            {
                float x = a[k], y = b[k];
                if (!float.IsFinite(x)) { wasNonFinite = true; nonFinite = true; }
                if (!float.IsFinite(y)) nonFinite = true;
                float d = MathF.Abs(x - y);
                if (d > maxDiff) maxDiff = d;
            }
            if (nonFinite)
            {
                casterMoved = true; moverMoved = true; teleported = wasNonFinite;
                return;
            }
            float dx = b[12] - a[12], dy = b[13] - a[13], dz = b[14] - a[14];
            float distSq = dx * dx + dy * dy + dz * dz;
            casterMoved = maxDiff > CasterStep;
            moverMoved = maxDiff > MoveStep;
            teleported = !float.IsFinite(distSq) || distSq > TeleportDistSq;
        }
    }

    /// <summary>The slot's WORLD box, which is what the area index files on. The recipe's box is model space
    /// (that is what lets one range serve every instance), so it goes through the part's matrix here -- the
    /// engine path read a box <c>ComputePartBBox</c> had already filled in world space at tile spawn.</summary>
    internal static void DbWriteWorldBox(int i, int recipe, in Matrix4x4 m)
    {
        Box b = DrawRecipe.ModelBox(recipe);
        ref Box held = ref _oBox[i];
        bool finite = float.IsFinite(b.Min.X) && float.IsFinite(b.Min.Y) && float.IsFinite(b.Min.Z)
                   && float.IsFinite(b.Max.X) && float.IsFinite(b.Max.Y) && float.IsFinite(b.Max.Z)
                   && float.IsFinite(m.M11) && float.IsFinite(m.M12) && float.IsFinite(m.M13)
                   && float.IsFinite(m.M21) && float.IsFinite(m.M22) && float.IsFinite(m.M23)
                   && float.IsFinite(m.M31) && float.IsFinite(m.M32) && float.IsFinite(m.M33)
                   && float.IsFinite(m.M41) && float.IsFinite(m.M42) && float.IsFinite(m.M43);
        Vector3 lo, hi;
        bool validModelBox;
        if (!finite)
        {
            lo = held.Min; hi = held.Max; validModelBox = false;
        }
        else
        {
            validModelBox = b.Min.X <= b.Max.X && b.Min.Y <= b.Max.Y && b.Min.Z <= b.Max.Z && b.Min != b.Max;
            // Arvo's O(1) row-major AABB transform, matching cx_core::alloy::renderer_scene::world_box_transform_and_diff.
            float ax0 = m.M11 * b.Min.X, bx0 = m.M11 * b.Max.X;
            float ay0 = m.M21 * b.Min.Y, by0 = m.M21 * b.Max.Y;
            float az0 = m.M31 * b.Min.Z, bz0 = m.M31 * b.Max.Z;
            float loX = m.M41 + MathF.Min(ax0, bx0) + MathF.Min(ay0, by0) + MathF.Min(az0, bz0);
            float hiX = m.M41 + MathF.Max(ax0, bx0) + MathF.Max(ay0, by0) + MathF.Max(az0, bz0);

            float ax1 = m.M12 * b.Min.X, bx1 = m.M12 * b.Max.X;
            float ay1 = m.M22 * b.Min.Y, by1 = m.M22 * b.Max.Y;
            float az1 = m.M32 * b.Min.Z, bz1 = m.M32 * b.Max.Z;
            float loY = m.M42 + MathF.Min(ax1, bx1) + MathF.Min(ay1, by1) + MathF.Min(az1, bz1);
            float hiY = m.M42 + MathF.Max(ax1, bx1) + MathF.Max(ay1, by1) + MathF.Max(az1, bz1);

            float ax2 = m.M13 * b.Min.X, bx2 = m.M13 * b.Max.X;
            float ay2 = m.M23 * b.Min.Y, by2 = m.M23 * b.Max.Y;
            float az2 = m.M33 * b.Min.Z, bz2 = m.M33 * b.Max.Z;
            float loZ = m.M43 + MathF.Min(ax2, bx2) + MathF.Min(ay2, by2) + MathF.Min(az2, bz2);
            float hiZ = m.M43 + MathF.Max(ax2, bx2) + MathF.Max(ay2, by2) + MathF.Max(az2, bz2);

            lo = new Vector3(loX, loY, loZ);
            hi = new Vector3(hiX, hiY, hiZ);
            if (held.Min != lo || held.Max != hi)
            {
                if (StaticBoxMoved(i, in held, in lo, in hi))
                {
                    _staticBox.Gen++;
                    if (InStaticBatch(i)) _staticBox.BatchGen++;
                }
                held.Min = lo; held.Max = hi;
                BoxGen++;
            }
        }
        ref CullBox cb = ref _dBox[i];
        Vector4 wantMin = validModelBox ? new Vector4(lo, cb.Min.W) : new Vector4(1f, 0f, 0f, cb.Min.W);
        Vector4 wantMax = validModelBox ? new Vector4(hi, cb.Max.W) : new Vector4(-1f, 0f, 0f, cb.Max.W);
        if (cb.Min != wantMin || cb.Max != wantMax)
        {
            cb.Min = wantMin; cb.Max = wantMax;
            MarkSphereDirty(i);
        }
    }

    private const float StaticBoxEps = 0.01f;

    private static bool StaticBoxMoved(int i, in Box prev, in Vector3 lo, in Vector3 hi)
    {
        int part = _oDbPart[i];
        if ((uint)part >= SceneDb.MaxParts) return false;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj) || (SceneDb.ObjFlags[obj.Index] & (ObjFlag.Tile | ObjFlag.Static)) == 0)
            return false;
        if (FluidWater.HasAnyBob && FluidWater.IsObjectBobbing(WetRootObj(obj.Index)))
            return false;
        return MathF.Abs(prev.Min.X - lo.X) > StaticBoxEps || MathF.Abs(prev.Min.Y - lo.Y) > StaticBoxEps
            || MathF.Abs(prev.Min.Z - lo.Z) > StaticBoxEps || MathF.Abs(prev.Max.X - hi.X) > StaticBoxEps
            || MathF.Abs(prev.Max.Y - hi.Y) > StaticBoxEps || MathF.Abs(prev.Max.Z - hi.Z) > StaticBoxEps;
    }

    private sealed class StaticBoxGenState { public int Gen, BatchGen; }
    private static readonly StaticBoxGenState _staticBox = new();

    /// <summary>Bumped when a tile or static part's <see cref="_oBox"/> moves past <see cref="StaticBoxEps"/>;
    /// what <c>DbKeyhole</c> reads instead of <see cref="BoxGen"/> so moving creatures do not re-sweep static
    /// keyhole columns every frame.</summary>
    internal static int StaticBoxGen { get => _staticBox.Gen; set => _staticBox.Gen = value; }

    /// <summary><see cref="StaticBoxGen"/> for the batch cache alone: only a box of a slot it HOLDS counts. A tile's
    /// animated parts (a swaying mast, a flag) move theirs every few frames and are routed live, so counting them
    /// threw the whole area's batches away each time.</summary>
    private static int StaticBatchGen => _staticBox.BatchGen;

    /// <summary>The static draw set changed under its readers by something other than a part's own move.</summary>
    internal static void StaticSetChanged() { _staticBox.Gen++; _staticBox.BatchGen++; }

    /// <summary>Bumped wherever a slot's <see cref="_oBox"/> actually CHANGES -- which is
    /// <see cref="DbWriteWorldBox"/> and nothing else -- so a reader whose answer is a function of those boxes
    /// (<c>DbKeyhole.Write</c>'s dissolve verdict) re-derives only when this moves. Not interlocked on purpose:
    /// the staging walk runs on worker threads and this is only ever COMPARED, never counted.</summary>
    internal static int BoxGen;

    /// <summary>This slot's batch VAO key -- the arena SECTION its range lives in, so the static and skinned
    /// formats cut apart and nothing else does. Taken from the RANGE, not the recipe's skin flag: the arena
    /// decides the section, and a key from a second opinion binds the batch to the wrong buffers when they
    /// disagree.</summary>
    private static int DbVaoKey(int i)
        => (int)MeshArena.FormatOf(DrawRecipe.Range(_oDbRecipe[i]));

    /// <summary>The mesh-LOD level the arena gave this slot's last stage; the batch cut reads it back.</summary>
    internal static readonly byte[] _oDbLevel = new byte[MaxOwned];

    /// <summary>Chart offers left this frame. An area's whole tile set would otherwise be read off the arena
    /// in one pass -- each offer takes the arena lock and allocates the job's arrays -- so the enrolment is
    /// dripped over frames.</summary>
    internal static int _dbOfferBudget;
    /// <summary>Offers one frame may make. Small: the charter's own queue is the real throttle and a miss
    /// costs the next frame nothing.</summary>
    private const int DbOffersPerFrame = 8;
    /// <summary>Called once per world pass, before any part stages.</summary>
    internal static void DbChartFrame() => _dbOfferBudget = DbOffersPerFrame;
    /// <summary>DB slots staged whose object had already been freed -- a feed bug, counted rather than drawn
    /// against object 0.</summary>
    internal static int _dbOrphan;
    /// <summary>Records the DB stage has turned the env-map bit on for, for the <c>[db]</c> census.</summary>
    internal static int _dbEnv;
    private static int _dbDumped;
    private static int _dbRecDump;
    private static bool _dbDumpedTile;
}
