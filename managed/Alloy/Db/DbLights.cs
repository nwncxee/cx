using CX.Engine;
using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><b>The light rig, fed from the scene database:</b> the area-light terms, the local-light set and
/// the bake's static set, as <c>FrameInputs</c> calls, with the engine's lighting arithmetic ported
/// explicitly (<see cref="Adjust"/>) and pinned by the self-check. A light's part index is the id
/// <c>RecordAreaLight</c> stores and compares: stable for its life, unique, and never recycled.</summary>
internal static partial class DbLights
{
    /// <summary>A light at or past this range is the engine's DIRECTIONAL pair (the area's sun and ambient),
    /// not a local light: the same test the engine walk makes, through the same layout constant.</summary>
    private static float DirectionalRange => EngineLayout.DirectionalRange;

    private static int _walked, _admitted, _skipped;

    private struct FlickerEntry
    {
        public IntPtr Id;
        public int AreaIdx, LocalIdx;
        public Vector3 BaseCol;
        public float BaseRange, BaseMul, Keep, Phase;
    }

    private struct LightRef
    {
        public int Index, Obj, Part;
        public DbId ObjId;
        public byte Tile;
    }

    private struct StaticAdmittedLight
    {
        public IntPtr Id;
        public Vector3 Pos, BaseCol;
        public float BaseRange, BaseMul, Keep, Phase;
        public byte Flags; // bit0=Ambient, bit1=StaticFlag, bit2=Casts, bit3=Flickered, bit4=Blinded, bit5=Tile, bit6=Carried
    }

    private struct StaticFlickerEntry
    {
        public StaticAdmittedLight Light;
        public int AreaIdx, LocalIdx;
    }

    private sealed class LightCacheState
    {
        public FlickerEntry[] Flickers = new FlickerEntry[32];
        public int FlickerCount;
        public bool FlickerZeroSkipped;

        public LightRef[] StaticRefs = new LightRef[64];
        public int StaticRefCount;
        public LightRef[] DynRefs = new LightRef[32];
        public int DynRefCount;
        public LightRef[] OffSceneRefs = new LightRef[16];
        public int OffSceneRefCount;
        public StaticAdmittedLight[] StaticAdmitted = new StaticAdmittedLight[64];
        public int StaticAdmittedCount;

        public StaticFlickerEntry[] StaticFlickers = new StaticFlickerEntry[16];
        public int StaticFlickerCount;
        public Vector4[] StaticOutPosRange = new Vector4[64];
        public Vector3[] StaticOutCol = new Vector3[64];
        public IntPtr[] StaticOutId = new IntPtr[64];
        public bool[] StaticOutAmb = new bool[64];
        public bool[] StaticOutStatic = new bool[64];
        public int[] StaticOutSetIdx = new int[64];
        public IntPtr[] StaticOutLocalId = new IntPtr[64];
        public Vector3[] StaticOutLocalPos = new Vector3[64];
        public float[] StaticOutLocalRange = new float[64];
        public Vector3[] StaticOutLocalCol = new Vector3[64];
        public bool[] StaticOutLocalCarried = new bool[64];
        public int StaticOutAreaCount, StaticOutLocalCount;
        public int StaticAdmittedWalked, StaticAdmittedDone, StaticStaticDone, StaticTileAdmitted;
        public bool StaticOutValid, StaticBakeSynced;

        public bool TableValid, HadStaticFlickerZeroSkipped;
        public uint SceneVal, BlindVal;
        public float RadiusMult, FlickerVar;
        public uint LightRev;
        public int LightCount, LitHigh, LitLive, TileHigh, TileLive;
        public long LitMark;
        public bool HaveArea, Night, BakeProduces;
        public ulong BakeSetHash;
        public Vector3 AreaDiffuse, AreaAmbient, SunAmb, SunDif;
        public long BuildPartClock, BuildObjClock;
        public ulong DynSig;

        public int StaticWalkedSkip, StaticTileSkip, StaticSkipped, StaticSkipOff, StaticSkipReach,
                   StaticSkipMul, StaticSkipBlack, StaticSkipAnim, StaticDeduped;

        public readonly int[] DemotedObjs = new int[64];
        public int DemotedCount;

        public void AddStaticRef(in LightRef r)
        {
            if (StaticRefCount == StaticRefs.Length) Array.Resize(ref StaticRefs, StaticRefs.Length * 2);
            StaticRefs[StaticRefCount++] = r;
        }

        public void AddDynRef(in LightRef r)
        {
            if (DynRefCount == DynRefs.Length) Array.Resize(ref DynRefs, DynRefs.Length * 2);
            DynRefs[DynRefCount++] = r;
        }

        public void AddOffSceneRef(int obj, DbId objId)
        {
            if (OffSceneRefCount == OffSceneRefs.Length) Array.Resize(ref OffSceneRefs, OffSceneRefs.Length * 2);
            OffSceneRefs[OffSceneRefCount++] = new LightRef { Obj = obj, ObjId = objId };
        }

        public void AddStaticAdmitted(in StaticAdmittedLight s)
        {
            if (StaticAdmittedCount == StaticAdmitted.Length) Array.Resize(ref StaticAdmitted, StaticAdmitted.Length * 2);
            StaticAdmitted[StaticAdmittedCount++] = s;
        }

        public bool IsDemoted(int objIdx)
        {
            for (int i = 0; i < DemotedCount; i++)
                if (DemotedObjs[i] == objIdx) return true;
            return false;
        }

        public void Demote(int objIdx)
        {
            if (IsDemoted(objIdx) || DemotedCount >= DemotedObjs.Length) return;
            DemotedObjs[DemotedCount++] = objIdx;
        }
    }

    private static readonly LightCacheState _cache = new();

    /// <summary>Gather this scene's lights into <c>FrameInputs</c>; once per world frame, before the draw.</summary>
    /// <param name="h">The frame's hoisted engine terms -- the area's VALUES, not a live <c>CNWCArea</c>, so
    /// this walk reads no engine memory.</param>
    internal static void Walk(DbId scene, in FrameHoist h)
    {
        float radiusMult = h.RadiusMult;
        DbId only = SceneFeed.BlindLights;
        bool staticValid = ValidateStaticTable(scene, radiusMult, in h, only, out ulong dynSig, out bool mustFullWalk, out bool unchanged);
        if (unchanged) { _reused++; return; }

        _cache.FlickerCount = 0;
        _cache.FlickerZeroSkipped = false;
        int parts = DbInputs.LightCount, lits = SceneDb.Lights.High;

        // When only dynamic/carried lights moved and the bake does not ask for a fresh walk, replay the
        // cached static area rig directly without re-evaluating static world transforms or CarriedByCreature.
        if (staticValid && !mustFullWalk && !LightmapBake.NeedsWalk(h.Area) && !_cache.HadStaticFlickerZeroSkipped)
        {
            if (TryPartialDynamicWalk(scene, radiusMult, in h, only, parts + lits, dynSig))
                return;
        }

        FrameInputs.BeginAreaLights(parts + lits);
        FrameInputs.LightScene = scene.Value;
        FrameInputs.ResetLocalLights(parts + lits);
        _walked = 0; _admitted = 0; _skipped = 0; _static = 0; _areaAmb = 0; _areaDif = 0; _tile = 0; _deduped = 0;
        _skipOff = 0; _skipReach = 0; _skipMul = 0; _skipBlack = 0; _skipAnimated = 0;
        // Cleared per walk: an area pair that is no longer in the scene must stop lighting it. The SUN is
        // deliberately NOT cleared -- see AreaTerm.
        FrameInputs.HasAreaAmbient = false; FrameInputs.HasAreaDiffuse = false;
        FrameInputs.Blind = !only.IsNull;
        // The bake's own walk opens with ours: it closes a STATIC set over the lights it is told about, and a
        // walk that never began leaves every light dynamic and every tile unbaked.
        bool bakeWasSynced = !LightmapBake.NeedsWalk(h.Area) && _cache.BakeProduces == LightmapBake.Produces
                             && _cache.BakeSetHash == LightmapBake.SetHash
                             && (!LightmapBake.Produces || LightmapBake.SetHash != 0);
        LightmapBake.BeginWalkDb(h.Area, h.PlaceableLights);

        _cache.StaticRefCount = 0;
        _cache.DynRefCount = 0;
        _cache.OffSceneRefCount = 0;
        _cache.StaticAdmittedCount = 0;
        _cache.StaticFlickerCount = 0;
        _cache.StaticOutValid = false;
        _cache.StaticBakeSynced = false;
        _cache.HadStaticFlickerZeroSkipped = false;
        _cache.StaticWalkedSkip = 0; _cache.StaticTileSkip = 0; _cache.StaticSkipped = 0;
        _cache.StaticSkipOff = 0; _cache.StaticSkipReach = 0; _cache.StaticSkipMul = 0;
        _cache.StaticSkipBlack = 0; _cache.StaticSkipAnim = 0; _cache.StaticDeduped = 0;
        if (!_cache.TableValid || _cache.SceneVal != scene.Value) _cache.DemotedCount = 0;

        // The TILE lights, from SceneDb.Lights -- the authoritative set. A tile's light node is not a part in
        // most tile trees, so the part-registered enumeration below saw only the few that happened to have
        // one (4 of 22 live) and the rest of the area simply never lit.
        for (int lit = 1; lit < lits; lit++)
        {
            if (!DbInputs.LitLight(lit, out DbLight l)) continue;
            // Same scene filter the object lights get: a GUI scene's 3D view must not be lit by the world's
            // tile lamps, and the table is one table for every scene.
            if (!SceneDb.Objects.Valid(l.Obj)) continue;
            if (SceneDb.ObjScene[l.Obj.Index].Value != scene.Value)
            {
                _cache.AddOffSceneRef(l.Obj.Index, l.Obj);
                continue;
            }
            int objIdx = l.Obj.Index;
            int part = l.Part;
            bool isStaticSource = IsStaticLightSource(in l, objIdx, part);
            var lr = new LightRef { Index = lit, Obj = objIdx, Part = part, ObjId = l.Obj, Tile = 1 };
            if (isStaticSource) _cache.AddStaticRef(in lr);
            else _cache.AddDynRef(in lr);
            Admit(in l, radiusMult, in h, tile: true, only, recordStatic: isStaticSource);
        }

        // ...and the OBJECT lights, from the part registry. A tile light that DID become a part is in both
        // enumerations; it carries its Lit index, so it is dropped here rather than counted twice.
        for (int k = 0; k < parts; k++)
        {
            if (!DbInputs.Light(k, out DbLight l)) continue;
            if (l.Lit >= 0) { _deduped++; _cache.StaticDeduped++; continue; }
            if (!SceneDb.Objects.Valid(l.Obj)) { _skipped++; _cache.StaticSkipped++; continue; }
            if (SceneDb.ObjScene[l.Obj.Index].Value != scene.Value)
            {
                _cache.AddOffSceneRef(l.Obj.Index, l.Obj);
                continue;
            }
            int objIdx = l.Obj.Index;
            int part = l.Part;
            bool isStaticSource = IsStaticLightSource(in l, objIdx, part);
            var lr = new LightRef { Index = k, Obj = objIdx, Part = part, ObjId = l.Obj, Tile = 0 };
            if (isStaticSource) _cache.AddStaticRef(in lr);
            else _cache.AddDynRef(in lr);
            Admit(in l, radiusMult, in h, tile: false, only, recordStatic: isStaticSource);
        }

        // Blind lights fade the area pair out as well, so the grey stand-in an unread ambient gets is wrong here.
        if (!only.IsNull && !FrameInputs.HasAreaAmbient) { FrameInputs.AreaAmbient = Vector3.Zero; FrameInputs.HasAreaAmbient = true; }

        // The same tail the engine walk closes with: a light that left the rig has to fade rather than vanish,
        // and the bake's static set is only a set once it is closed.
        SceneInputs.FinishWalk();

        if (bakeWasSynced && !LightmapBake.NeedsWalk(h.Area)
            && _cache.BakeProduces == LightmapBake.Produces && _cache.BakeSetHash == LightmapBake.SetHash
            && _cache.DynRefCount == 0)
            _cache.StaticBakeSynced = true;

        SnapshotStaticHeader(scene, radiusMult, in h, only);
        DbInputs.SuppressFlickerWave = true;
        try { _cache.DynSig = DynamicSignature(scene, in h); }
        finally { DbInputs.SuppressFlickerWave = false; }
        _sig = _cache.DynSig;
        _sigValid = true;
        _sinceResync = 0;
    }

    private static bool IsStaticLightSource(in DbLight l, int objIdx, int part)
        => l.Static
        && (SceneDb.ObjFlags[objIdx] & (ObjFlag.Static | ObjFlag.Tile)) != 0
        && l.Radius < DirectionalRange
        && (part < 0 || SceneDb.PartLitAnim[part] == 0)
        && !_cache.IsDemoted(objIdx);

    private static void SnapshotStaticHeader(DbId scene, float radiusMult, in FrameHoist h, DbId only)
    {
        _cache.SceneVal = scene.Value;
        _cache.BlindVal = only.Value;
        _cache.RadiusMult = radiusMult;
        _cache.FlickerVar = Lighting.Flicker.V;
        _cache.LightRev = DbInputs.LightRev;
        _cache.LightCount = DbInputs.LightCount;
        _cache.LitHigh = SceneDb.Lights.High;
        _cache.LitLive = SceneDb.Lights.Live;
        _cache.LitMark = SceneDb.Lights.DirtyMark;
        _cache.TileHigh = SceneDb.Tiles.High;
        _cache.TileLive = SceneDb.Tiles.Live;
        _cache.HaveArea = h.HaveArea;
        _cache.Night = h.Night;
        _cache.AreaDiffuse = h.Diffuse;
        _cache.AreaAmbient = h.Ambient;
        _cache.SunAmb = new Vector3(_sunAmb[0], _sunAmb[1], _sunAmb[2]);
        _cache.SunDif = new Vector3(_sunDif[0], _sunDif[1], _sunDif[2]);
        _cache.BakeProduces = LightmapBake.Produces;
        _cache.BakeSetHash = LightmapBake.SetHash;
        _cache.BuildPartClock = SceneDb.Parts.MarkClock;
        _cache.BuildObjClock = SceneDb.Objects.MarkClock;
        _cache.TableValid = true;
    }

    private static bool TryPartialDynamicWalk(DbId scene, float radiusMult, in FrameHoist h, DbId only,
                                              int capacity, ulong dynSig)
    {
        float amp = Lighting.Flicker.V;
        float t = amp > 0f ? DbInputs.FlickerTime() * Lighting.FlickerSpeed.V : 0f;
        bool skipBake = _cache.StaticOutValid && _cache.StaticBakeSynced;
        bool checkBakeClosed = false;

        if (_cache.StaticOutValid && skipBake)
        {
            int sa = _cache.StaticOutAreaCount, sl = _cache.StaticOutLocalCount;
            FrameInputs.BeginAreaLights(Math.Max(capacity, sa));
            FrameInputs.LightScene = scene.Value;
            FrameInputs.ResetLocalLights(Math.Max(capacity, sl));
            if (sa > 0)
            {
                Array.Copy(_cache.StaticOutPosRange, FrameInputs.AreaLightPosRange, sa);
                Array.Copy(_cache.StaticOutCol, FrameInputs.AreaLightColor, sa);
                Array.Copy(_cache.StaticOutId, FrameInputs.AreaLightId, sa);
                Array.Copy(_cache.StaticOutAmb, FrameInputs.AreaLightAmbient, sa);
                Array.Copy(_cache.StaticOutStatic, FrameInputs.AreaLightStatic, sa);
                Array.Copy(_cache.StaticOutSetIdx, FrameInputs.AreaLightSetIndex, sa);
                Array.Fill(FrameInputs.AreaLightSlot, -1, 0, sa);
                FrameInputs.LightCount = sa;
                FrameInputs.LiveLightCount = sa;
            }
            if (sl > 0)
            {
                Array.Copy(_cache.StaticOutLocalId, FrameInputs.LocalLightId, sl);
                Array.Copy(_cache.StaticOutLocalPos, FrameInputs.LocalLightPos, sl);
                Array.Copy(_cache.StaticOutLocalRange, FrameInputs.LocalLightRange, sl);
                Array.Copy(_cache.StaticOutLocalCol, FrameInputs.LocalLightColor, sl);
                Array.Copy(_cache.StaticOutLocalCarried, FrameInputs.LocalLightCarried, sl);
                FrameInputs.LocalLightCount = sl;
            }
            _walked = _cache.StaticWalkedSkip + _cache.StaticAdmittedWalked;
            _admitted = _cache.StaticAdmittedDone;
            _skipped = _cache.StaticSkipped;
            _static = _cache.StaticStaticDone;
            _areaAmb = 0; _areaDif = 0;
            _tile = _cache.StaticTileSkip + _cache.StaticTileAdmitted;
            _deduped = _cache.StaticDeduped;
            _skipOff = _cache.StaticSkipOff;
            _skipReach = _cache.StaticSkipReach;
            _skipMul = _cache.StaticSkipMul;
            _skipBlack = _cache.StaticSkipBlack;
            _skipAnimated = _cache.StaticSkipAnim;
            FrameInputs.HasAreaAmbient = false; FrameInputs.HasAreaDiffuse = false;
            FrameInputs.Blind = !only.IsNull;

            if (amp > 0f)
            {
                int sfc = _cache.StaticFlickerCount;
                StaticFlickerEntry[] sfe = _cache.StaticFlickers;
                for (int k = 0; k < sfc; k++)
                {
                    ref readonly StaticFlickerEntry sf = ref sfe[k];
                    ref readonly StaticAdmittedLight e = ref sf.Light;
                    float wave = DbInputs.Wave(t, e.Phase, MathF.Min(1f, (1f - e.Keep) * amp));
                    Vector3 rgb = e.BaseCol * wave;
                    if (rgb.X == 0f && rgb.Y == 0f && rgb.Z == 0f)
                    {
                        _cache.TableValid = false;
                        _cache.StaticOutValid = false;
                        _cache.StaticBakeSynced = false;
                        return false;
                    }
                    Adjust(e.BaseRange, e.BaseMul, radiusMult, ref rgb, out float adjR);
                    bool ambient = (e.Flags & 1) != 0;
                    bool staticFlag = (e.Flags & 2) != 0;
                    bool blinded = (e.Flags & 16) != 0;
                    bool subtracts = Subtracts(rgb);
                    int setIndex = -1;
                    bool isStatic = !subtracts && LightmapBake.RecordDb(e.Id, e.Pos, adjR, rgb, ambient, staticFlag, out setIndex);
                    if (blinded) continue;
                    int areaIdx = sf.AreaIdx;
                    if (isStatic != FrameInputs.AreaLightStatic[areaIdx])
                        _static += isStatic ? 1 : -1;
                    FrameInputs.AreaLightPosRange[areaIdx].W = adjR;
                    FrameInputs.AreaLightColor[areaIdx] = rgb;
                    FrameInputs.AreaLightStatic[areaIdx] = isStatic && !ambient;
                    FrameInputs.AreaLightSetIndex[areaIdx] = setIndex;
                    if (sf.LocalIdx >= 0 && !subtracts)
                    {
                        FrameInputs.LocalLightRange[sf.LocalIdx] = adjR;
                        FrameInputs.LocalLightColor[sf.LocalIdx] = rgb;
                    }
                    if (_cache.FlickerCount == _cache.Flickers.Length)
                        Array.Resize(ref _cache.Flickers, _cache.Flickers.Length * 2);
                    _cache.Flickers[_cache.FlickerCount++] = new FlickerEntry
                    {
                        Id = e.Id,
                        AreaIdx = areaIdx,
                        LocalIdx = sf.LocalIdx,
                        BaseCol = e.BaseCol,
                        BaseRange = e.BaseRange,
                        BaseMul = e.BaseMul,
                        Keep = e.Keep,
                        Phase = e.Phase,
                    };
                }
            }
        }
        else
        {
            FrameInputs.BeginAreaLights(capacity);
            FrameInputs.LightScene = scene.Value;
            FrameInputs.ResetLocalLights(capacity);
            _walked = _cache.StaticWalkedSkip;
            _admitted = 0;
            _skipped = _cache.StaticSkipped;
            _static = 0; _areaAmb = 0; _areaDif = 0;
            _tile = _cache.StaticTileSkip;
            _deduped = _cache.StaticDeduped;
            _skipOff = _cache.StaticSkipOff;
            _skipReach = _cache.StaticSkipReach;
            _skipMul = _cache.StaticSkipMul;
            _skipBlack = _cache.StaticSkipBlack;
            _skipAnimated = _cache.StaticSkipAnim;
            FrameInputs.HasAreaAmbient = false; FrameInputs.HasAreaDiffuse = false;
            FrameInputs.Blind = !only.IsNull;
            checkBakeClosed = !LightmapBake.NeedsWalk(h.Area) && _cache.BakeProduces == LightmapBake.Produces
                              && _cache.BakeSetHash == LightmapBake.SetHash
                              && (!LightmapBake.Produces || LightmapBake.SetHash != 0);
            LightmapBake.BeginWalkDb(h.Area, h.PlaceableLights);

            _cache.StaticFlickerCount = 0;
            int staticWalked = 0, staticTileAdmitted = 0;
            int n = _cache.StaticAdmittedCount;
            StaticAdmittedLight[] stat = _cache.StaticAdmitted;
            for (int s = 0; s < n; s++)
            {
                ref readonly StaticAdmittedLight e = ref stat[s];
                _walked++;
                staticWalked++;
                bool tile = (e.Flags & 32) != 0;
                if (tile) { _tile++; staticTileAdmitted++; }
                Vector3 rgb = e.BaseCol;
                bool flickered = (e.Flags & 8) != 0;
                if (flickered && amp > 0f)
                {
                    float wave = DbInputs.Wave(t, e.Phase, MathF.Min(1f, (1f - e.Keep) * amp));
                    rgb *= wave;
                    if (rgb.X == 0f && rgb.Y == 0f && rgb.Z == 0f)
                    {
                        _cache.TableValid = false;
                        _cache.StaticOutValid = false;
                        _cache.StaticBakeSynced = false;
                        return false;
                    }
                }
                Adjust(e.BaseRange, e.BaseMul, radiusMult, ref rgb, out float adjR);
                bool ambient = (e.Flags & 1) != 0;
                bool staticFlag = (e.Flags & 2) != 0;
                bool casts = (e.Flags & 4) != 0;
                bool blinded = (e.Flags & 16) != 0;
                bool subtracts = Subtracts(rgb);
                int setIndex = -1;
                bool isStatic = !subtracts && LightmapBake.RecordDb(e.Id, e.Pos, adjR, rgb, ambient, staticFlag, out setIndex);
                if (blinded) continue;
                int areaIdx = FrameInputs.LightCount;
                FrameInputs.RecordAreaLight(e.Id, e.Pos, adjR, rgb, ambient, isStatic, setIndex);
                _admitted++;
                if (isStatic) _static++;
                int localIdx = -1;
                if (!ambient && casts && !subtracts)
                {
                    localIdx = FrameInputs.LocalLightCount;
                    FrameInputs.RecordLocalLight(e.Id, e.Pos, adjR, rgb, carried: (e.Flags & 64) != 0);
                }
                if (flickered)
                {
                    if (_cache.FlickerCount == _cache.Flickers.Length)
                        Array.Resize(ref _cache.Flickers, _cache.Flickers.Length * 2);
                    _cache.Flickers[_cache.FlickerCount++] = new FlickerEntry
                    {
                        Id = e.Id,
                        AreaIdx = areaIdx,
                        LocalIdx = localIdx,
                        BaseCol = e.BaseCol,
                        BaseRange = e.BaseRange,
                        BaseMul = e.BaseMul,
                        Keep = e.Keep,
                        Phase = e.Phase,
                    };
                    if (_cache.StaticFlickerCount == _cache.StaticFlickers.Length)
                        Array.Resize(ref _cache.StaticFlickers, _cache.StaticFlickers.Length * 2);
                    _cache.StaticFlickers[_cache.StaticFlickerCount++] = new StaticFlickerEntry
                    {
                        Light = e,
                        AreaIdx = areaIdx,
                        LocalIdx = localIdx,
                    };
                }
            }

            int sa = FrameInputs.LightCount, sl = FrameInputs.LocalLightCount;
            if (sa > _cache.StaticOutPosRange.Length)
            {
                int cap = Math.Max(sa, _cache.StaticOutPosRange.Length * 2);
                Array.Resize(ref _cache.StaticOutPosRange, cap);
                Array.Resize(ref _cache.StaticOutCol, cap);
                Array.Resize(ref _cache.StaticOutId, cap);
                Array.Resize(ref _cache.StaticOutAmb, cap);
                Array.Resize(ref _cache.StaticOutStatic, cap);
                Array.Resize(ref _cache.StaticOutSetIdx, cap);
            }
            if (sa > 0)
            {
                Array.Copy(FrameInputs.AreaLightPosRange, _cache.StaticOutPosRange, sa);
                Array.Copy(FrameInputs.AreaLightColor, _cache.StaticOutCol, sa);
                Array.Copy(FrameInputs.AreaLightId, _cache.StaticOutId, sa);
                Array.Copy(FrameInputs.AreaLightAmbient, _cache.StaticOutAmb, sa);
                Array.Copy(FrameInputs.AreaLightStatic, _cache.StaticOutStatic, sa);
                Array.Copy(FrameInputs.AreaLightSetIndex, _cache.StaticOutSetIdx, sa);
            }
            if (sl > _cache.StaticOutLocalId.Length)
            {
                int cap = Math.Max(sl, _cache.StaticOutLocalId.Length * 2);
                Array.Resize(ref _cache.StaticOutLocalId, cap);
                Array.Resize(ref _cache.StaticOutLocalPos, cap);
                Array.Resize(ref _cache.StaticOutLocalRange, cap);
                Array.Resize(ref _cache.StaticOutLocalCol, cap);
                Array.Resize(ref _cache.StaticOutLocalCarried, cap);
            }
            if (sl > 0)
            {
                Array.Copy(FrameInputs.LocalLightId, _cache.StaticOutLocalId, sl);
                Array.Copy(FrameInputs.LocalLightPos, _cache.StaticOutLocalPos, sl);
                Array.Copy(FrameInputs.LocalLightRange, _cache.StaticOutLocalRange, sl);
                Array.Copy(FrameInputs.LocalLightColor, _cache.StaticOutLocalCol, sl);
                Array.Copy(FrameInputs.LocalLightCarried, _cache.StaticOutLocalCarried, sl);
            }
            _cache.StaticOutAreaCount = sa;
            _cache.StaticOutLocalCount = sl;
            _cache.StaticAdmittedWalked = staticWalked;
            _cache.StaticAdmittedDone = _admitted;
            _cache.StaticStaticDone = _static;
            _cache.StaticTileAdmitted = staticTileAdmitted;
            _cache.StaticOutValid = true;
        }

        int staticAfter = _static;
        int dn = _cache.DynRefCount;
        LightRef[] dyn = _cache.DynRefs;
        for (int k = 0; k < dn; k++)
        {
            ref readonly LightRef r = ref dyn[k];
            if (r.Tile != 0)
            {
                if (!DbInputs.LitLight(r.Index, out DbLight l)) continue;
                if (!SceneDb.Objects.Valid(l.Obj) || SceneDb.ObjScene[l.Obj.Index].Value != scene.Value) continue;
                Admit(in l, radiusMult, in h, tile: true, only, recordStatic: false);
            }
            else
            {
                if (!DbInputs.Light(r.Index, out DbLight l) || l.Lit >= 0) continue;
                if (!SceneDb.Objects.Valid(l.Obj) || SceneDb.ObjScene[l.Obj.Index].Value != scene.Value) continue;
                Admit(in l, radiusMult, in h, tile: false, only, recordStatic: false);
            }
        }
        // Only skip LightmapBake.BeginWalkDb/RecordDb while no DynRef participates in the static set
        // (e.g. a dynamic-flagged placeable lamp); any static DynRef disappearance needs Gone() in EndWalk().
        if (skipBake && _static != staticAfter)
        {
            _cache.StaticBakeSynced = false;
            return false;
        }

        if (!only.IsNull && !FrameInputs.HasAreaAmbient) { FrameInputs.AreaAmbient = Vector3.Zero; FrameInputs.HasAreaAmbient = true; }
        SceneInputs.FinishWalk();
        if (checkBakeClosed && _static == staticAfter && !LightmapBake.NeedsWalk(h.Area)
            && _cache.BakeProduces == LightmapBake.Produces && _cache.BakeSetHash == LightmapBake.SetHash)
            _cache.StaticBakeSynced = true;
        _cache.DynSig = dynSig;
        _sig = dynSig;
        _sigValid = true;
        return true;
    }

    private static bool ValidateStaticTable(DbId scene, float radiusMult, in FrameHoist h, DbId only,
                                            out ulong dynSig, out bool mustFullWalk, out bool unchanged)
    {
        mustFullWalk = false;
        unchanged = false;
        dynSig = 0;

        bool resync = ++_sinceResync >= ResyncFrames;
        if (!_sigValid || resync || !_cache.TableValid
            || _cache.SceneVal != scene.Value
            || _cache.BlindVal != only.Value
            || _cache.RadiusMult != radiusMult
            || _cache.FlickerVar != Lighting.Flicker.V
            || _cache.LightRev != DbInputs.LightRev
            || _cache.LightCount != DbInputs.LightCount
            || _cache.LitHigh != SceneDb.Lights.High
            || _cache.LitLive != SceneDb.Lights.Live
            || _cache.LitMark != SceneDb.Lights.DirtyMark
            || _cache.TileHigh != SceneDb.Tiles.High
            || _cache.TileLive != SceneDb.Tiles.Live
            || _cache.HaveArea != h.HaveArea
            || (h.HaveArea && (_cache.Night != h.Night || _cache.AreaDiffuse != h.Diffuse || _cache.AreaAmbient != h.Ambient))
            || _cache.SunAmb != new Vector3(_sunAmb[0], _sunAmb[1], _sunAmb[2])
            || _cache.SunDif != new Vector3(_sunDif[0], _sunDif[1], _sunDif[2])
            || _cache.BakeProduces != LightmapBake.Produces
            || _cache.BakeSetHash != LightmapBake.SetHash)
        {
            mustFullWalk = true;
            return false;
        }

        int offN = _cache.OffSceneRefCount;
        LightRef[] off = _cache.OffSceneRefs;
        for (int i = 0; i < offN; i++)
        {
            if (SceneDb.Objects.Valid(off[i].ObjId) && SceneDb.ObjScene[off[i].Obj].Value == scene.Value)
            {
                mustFullWalk = true;
                return false;
            }
        }

        long partClk = SceneDb.Parts.MarkClock;
        long objClk = SceneDb.Objects.MarkClock;
        if (partClk != _cache.BuildPartClock || objClk != _cache.BuildObjClock)
        {
            int sn = _cache.StaticRefCount;
            LightRef[] sr = _cache.StaticRefs;
            long bp = _cache.BuildPartClock, bo = _cache.BuildObjClock;
            bool ok = true;
            for (int i = 0; i < sn; i++)
            {
                ref readonly LightRef r = ref sr[i];
                if (!SceneDb.Objects.Valid(r.ObjId)
                    || SceneDb.Objects.MarkAt(r.Obj) > bo
                    || (SceneDb.ObjFlags[r.Obj] & (ObjFlag.Static | ObjFlag.Tile)) == 0
                    || (r.Part >= 0 && (!SceneDb.Parts.LiveAt(r.Part) || SceneDb.Parts.MarkAt(r.Part) > bp || SceneDb.PartLitAnim[r.Part] != 0)))
                {
                    _cache.Demote(r.Obj);
                    ok = false;
                }
            }
            if (!ok)
            {
                mustFullWalk = true;
                return false;
            }
        }

        DbInputs.SuppressFlickerWave = true;
        try { dynSig = DynamicSignature(scene, in h); }
        finally { DbInputs.SuppressFlickerWave = false; }

        bool mustWalk = _cache.FlickerZeroSkipped || SceneInputs.HasFadingLights || LightmapBake.NeedsWalk(h.Area);
        if (!mustWalk && dynSig == _cache.DynSig && PatchFlickers(radiusMult))
        {
            unchanged = true;
            return true;
        }
        return true;
    }

    private static bool PatchFlickers(float radiusMult)
    {
        int n = _cache.FlickerCount;
        if (n == 0) return true;
        float amp = Lighting.Flicker.V;
        if (amp <= 0f) return true;
        float t = DbInputs.FlickerTime() * Lighting.FlickerSpeed.V;
        int areaCount = FrameInputs.LightCount;
        int localCount = FrameInputs.LocalLightCount;
        FlickerEntry[] entries = _cache.Flickers;
        for (int k = 0; k < n; k++)
        {
            ref readonly FlickerEntry e = ref entries[k];
            if ((uint)e.AreaIdx >= (uint)areaCount || FrameInputs.AreaLightId[e.AreaIdx] != e.Id)
                return false;
            float wave = DbInputs.Wave(t, e.Phase, MathF.Min(1f, (1f - e.Keep) * amp));
            Vector3 rgb = e.BaseCol * wave;
            if (rgb.X == 0f && rgb.Y == 0f && rgb.Z == 0f)
            {
                _cache.FlickerZeroSkipped = true;
                return false;
            }
            Adjust(e.BaseRange, e.BaseMul, radiusMult, ref rgb, out float adjR);
            FrameInputs.AreaLightColor[e.AreaIdx] = rgb;
            FrameInputs.AreaLightPosRange[e.AreaIdx].W = adjR;
            if ((uint)e.LocalIdx < (uint)localCount && FrameInputs.LocalLightId[e.LocalIdx] == e.Id)
            {
                FrameInputs.LocalLightColor[e.LocalIdx] = rgb;
                FrameInputs.LocalLightRange[e.LocalIdx] = adjR;
            }
        }
        return true;
    }

    /// <summary>Frames between unconditional rebuilds. Safety resync when static/dynamic tracking is steady.</summary>
    private const int ResyncFrames = 300;
    private static int _sinceResync;
    private static ulong _sig;
    private static bool _sigValid;
    /// <summary>Frames the rig was reused rather than rebuilt; on the period line.</summary>
    private static long _reused;

    /// <summary>Signatures only dynamic/unsettled/directional lights plus hoisted frame lighting inputs; static
    /// area lights are dirty-tracked separately by <see cref="ValidateStaticTable"/>.</summary>
    private static ulong DynamicSignature(DbId scene, in FrameHoist t)
    {
        ulong h = 1469598103934665603UL;
        Mix(ref h, scene.Value);
        Mix(ref h, SceneFeed.BlindLights.Value);
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(_cache.RadiusMult));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(Lighting.Flicker.V));
        Mix(ref h, DbInputs.LightRev);
        if (t.HaveArea)
        {
            // CX-188: the palette PAIR used to be mixed and the day/night switch with it. The fold already
            // picked the side, so the resolved triple carries the same change: a day/night flip moves it, and
            // so does a scripted SetGlobalLight* on the side in use. The side NOT in use cannot change what
            // this frame lights with, so it is not a term of the rig.
            Mix(ref h, t.Night ? 1u : 0u);
            Mix(ref h, (uint)BitConverter.SingleToInt32Bits(t.Diffuse.X)); Mix(ref h, (uint)BitConverter.SingleToInt32Bits(t.Diffuse.Y)); Mix(ref h, (uint)BitConverter.SingleToInt32Bits(t.Diffuse.Z));
            Mix(ref h, (uint)BitConverter.SingleToInt32Bits(t.Ambient.X)); Mix(ref h, (uint)BitConverter.SingleToInt32Bits(t.Ambient.Y)); Mix(ref h, (uint)BitConverter.SingleToInt32Bits(t.Ambient.Z));
        }
        for (int k = 0; k < 3; k++)
        {
            Mix(ref h, (uint)BitConverter.SingleToInt32Bits(_sunAmb[k]));
            Mix(ref h, (uint)BitConverter.SingleToInt32Bits(_sunDif[k]));
        }
        int dn = _cache.DynRefCount;
        LightRef[] dyn = _cache.DynRefs;
        uint count = 0;
        for (int k = 0; k < dn; k++)
        {
            ref readonly LightRef r = ref dyn[k];
            if (r.Tile != 0)
            {
                if (!SceneDb.Lights.LiveAt(r.Index)) continue;
                DbId obj = SceneDb.LitObj[r.Index];
                if (!SceneDb.Objects.Valid(obj) || SceneDb.ObjScene[obj.Index].Value != scene.Value) continue;
                if (!DbInputs.LitLight(r.Index, out DbLight l)) continue;
                MixLight(ref h, in l);
                count++;
            }
            else
            {
                int p = DbInputs.LightPart(r.Index);
                if (p < 0 || !SceneDb.Parts.LiveAt(p)) continue;
                DbId obj = SceneDb.PartObj[p];
                if (!SceneDb.Objects.Valid(obj) || SceneDb.ObjScene[obj.Index].Value != scene.Value) continue;
                if (!DbInputs.Light(r.Index, out DbLight l) || l.Lit >= 0) continue;
                MixLight(ref h, in l);
                count++;
            }
        }
        Mix(ref h, count);
        return h;
    }

    private static void MixLight(ref ulong h, in DbLight l)
    {
        Mix(ref h, (uint)(long)l.Id);
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Position.X));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Position.Y));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Position.Z));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Colour.X));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Colour.Y));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Colour.Z));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Radius));
        Mix(ref h, (uint)BitConverter.SingleToInt32Bits(l.Multiplier));
        Mix(ref h, (l.Enabled ? 1u : 0u) | (l.Static ? 2u : 0u));
    }

    private static void Mix(ref ulong h, uint v) { h = RustHost.P17DbLightFnv1aMix(h, v); }

    /// <summary>One light into the frame's rig: the area-pair fork, the engine's admission tests, the
    /// adjusted radius/colour pair, and the bake's static verdict. Shared by both enumerations so a tile
    /// light and an object light cannot drift apart in how they are admitted. <paramref name="only"/> is the
    /// session's blind-lights object (<see cref="SceneFeed.BlindLights"/>), null when there is none.</summary>
    private static void Admit(in DbLight l, float radiusMult, in FrameHoist h, bool tile, DbId only, bool recordStatic)
    {
        bool flickered = DbInputs.TakeLastFlicker(out float keep, out float phase, out Vector3 baseCol);
        _walked++;
        if (tile) _tile++;
        if (!l.Enabled)
        {
            _skipped++; _skipOff++;
            if (recordStatic) { _cache.StaticWalkedSkip++; if (tile) _cache.StaticTileSkip++; _cache.StaticSkipped++; _cache.StaticSkipOff++; }
            return;
        }
        // Scene::SetBlindLights @0x45e010 -> m_pOnlyGob: PrioritizeLights @0x4c0940 and ControlLightsFade keep that
        // object's lights alone, area pair included. The bake still hears of every light: its static set is the area's.
        bool blinded = !only.IsNull && l.Obj != only;

        float range = l.Radius, inten = l.Multiplier;
        Vector3 rgb = l.Colour;
        // The two index -1 lights, picked exactly as LightManager::UpdateLights @0x4c06c0 picks them: a light
        // reaching DirectionalRange or further is the AREA pair -- kind 0 the directional diffuse (and, when
        // it reaches like one, the sun), anything else the ambient -- and the last of each wins.
        // Rust classifies NaN/Inf/non-positive/black cleanly so NaN lights can never bypass admission.
        byte admitKind = RustHost.P17DbLightClassifyAdmit(l.Enabled, range, inten, rgb, DirectionalRange);
        if (admitKind == RustHost.LightAdmitDir) { if (!blinded) AreaTerm(in l, in h); return; }
        if (admitKind == RustHost.LightAdmitReject)
        {
            _skipped++;
            if (!(range > 0f) || !float.IsFinite(range)) _skipReach++;
            else if (!(inten > 0f) || !float.IsFinite(inten)) _skipMul++;
            else _skipBlack++;
            if (l.Part >= 0 && SceneDb.PartLitAnim[l.Part] != 0) _skipAnimated++;
            bool zeroFlicker = flickered && range > 0f && inten > 0f && (baseCol.X != 0f || baseCol.Y != 0f || baseCol.Z != 0f);
            if (zeroFlicker) _cache.FlickerZeroSkipped = true;
            if (recordStatic)
            {
                _cache.StaticWalkedSkip++;
                if (tile) _cache.StaticTileSkip++;
                _cache.StaticSkipped++;
                if (!(range > 0f) || !float.IsFinite(range)) _cache.StaticSkipReach++;
                else if (!(inten > 0f) || !float.IsFinite(inten)) _cache.StaticSkipMul++;
                else _cache.StaticSkipBlack++;
                if (l.Part >= 0 && SceneDb.PartLitAnim[l.Part] != 0) _cache.StaticSkipAnim++;
                if (zeroFlicker) _cache.HadStaticFlickerZeroSkipped = true;
            }
            return;
        }

        bool ambient = DbInputs.AmbientOnly(in l) || DbInputs.TileLight(in l);
        Adjust(range, inten, radiusMult, ref rgb, out float adjR);
        Vector3 pos = l.Position;
        // The bake's verdict, asked the way the engine walk asks it -- except that the database, not a walk of
        // engine objects, says whether the light holds still. A static light is what a tile is LIT BY: tiles
        // are lit from the baked pages and objects dynamically.
        bool subtracts = Subtracts(rgb);
        int setIndex = -1;
        bool isStatic = !subtracts && LightmapBake.RecordDb(l.Id, pos, adjR, rgb, ambient, l.Static, out setIndex);
        bool casts = l.Lit >= 0 ? SceneDb.LitShadow[l.Lit] : l.Def is { Shadow: true };
        bool carried = casts && !ambient && DbInputs.Carried(in l);
        if (recordStatic)
        {
            _cache.AddStaticAdmitted(new StaticAdmittedLight
            {
                Id = l.Id,
                Pos = pos,
                BaseCol = flickered ? baseCol : l.Colour,
                BaseRange = range,
                BaseMul = inten,
                Keep = keep,
                Phase = phase,
                Flags = (byte)((ambient ? 1 : 0) | (l.Static ? 2 : 0) | (casts ? 4 : 0) | (flickered ? 8 : 0) | (blinded ? 16 : 0) | (tile ? 32 : 0) | (carried ? 64 : 0)),
            });
        }
        if (blinded) return;
        int areaIdx = FrameInputs.LightCount;
        FrameInputs.RecordAreaLight(l.Id, pos, adjR, rgb, ambient, isStatic, setIndex);
        _admitted++;
        if (isStatic) _static++;
        // A local (shadow-casting) light is a non-ambient one that asked to cast: a static placeable's says so in
        // its Lit record, an object light through its LightDef. A tile's own light is ambient, so never casts.
        int localIdx = -1;
        if (!ambient && casts && !subtracts)
        {
            localIdx = FrameInputs.LocalLightCount;
            FrameInputs.RecordLocalLight(l.Id, pos, adjR, rgb, carried);
        }
        if (flickered)
        {
            if (_cache.FlickerCount == _cache.Flickers.Length)
                Array.Resize(ref _cache.Flickers, _cache.Flickers.Length * 2);
            _cache.Flickers[_cache.FlickerCount++] = new FlickerEntry
            {
                Id = l.Id,
                AreaIdx = areaIdx,
                LocalIdx = localIdx,
                BaseCol = baseCol,
                BaseRange = range,
                BaseMul = inten,
                Keep = keep,
                Phase = phase,
            };
        }
    }

    /// <summary>A light with a negative channel subtracts (the Darkness spell's). Delegated to NaN-safe Rust.</summary>
    internal static bool Subtracts(Vector3 rgb) => RustHost.P17DbLightSubtracts(rgb);

    /// <summary>Route one area light to the term its own kind drives. The colour goes through the receiver's
    /// own gamma here (<c>AlloyLights.SrgbGamma</c>) because every consumer of <c>FrameInputs.Area*</c>
    /// expects it pre-compensated; handing it linear is a base term that looks washed out.</summary>
    private static void AreaTerm(in DbLight l, in FrameHoist h)
    {
        bool isAmbient = DbInputs.AmbientOnly(in l);
        Vector3 c = Palette(in h, isAmbient, l.Colour);
        var col = new Vector3(MathF.Pow(RustHost.P17DbLightAreaTermClamp(c.X), AlloyLights.SrgbGamma),
                              MathF.Pow(RustHost.P17DbLightAreaTermClamp(c.Y), AlloyLights.SrgbGamma),
                              MathF.Pow(RustHost.P17DbLightAreaTermClamp(c.Z), AlloyLights.SrgbGamma));
        if (isAmbient)
        {
            FrameInputs.AreaAmbient = col;
            FrameInputs.HasAreaAmbient = true;
            _areaAmb++;
            return;
        }
        Vector3 toLight = l.Position;
        if (toLight.LengthSquared() <= 1e-8f) return;
        FrameInputs.AreaDiffuse = col;
        FrameInputs.HasAreaDiffuse = true;
        _areaDif++;
        PublishDir(Vector3.Normalize(toLight), l.Radius > DirectionalRange);
    }

    /// <summary>The directional term's direction, and the sun's travel derived from the SAME vector so the
    /// cascades and the shading cannot disagree. A light reaching past <see cref="DirectionalRange"/> IS the
    /// sun; the light travels the way the to-light vector came from, and that is set but never cleared --
    /// an interior has no sun and the caster pass gates on <c>FrameInputs.Interior</c> for exactly that.</summary>
    private static void PublishDir(Vector3 toLight, bool sun)
    {
        FrameInputs.AreaDiffuseDir = toLight;
        if (!sun) return;
        Vector3 travel = -toLight;
        if (travel.Z < FrameRead.DownwardZ) { FrameInputs.SunDir = travel; FrameInputs.HasSun = true; }
    }

    /// <summary>The area's own colour for the palette it is on and the term asked for, which a light record
    /// does not carry: the game writes both into the Aurora "sun" model by script
    /// (<c>CNWCArea::SetGlobalLightDiffuse</c> @0x802510, <c>SetGlobalLightAmbient</c> @0x8022d0, as
    /// <c>controlpart sun</c>), so the last one sent wins (<see cref="SunColour"/>), else the ARE pair.</summary>
    private static Vector3 Palette(in FrameHoist h, bool ambient, Vector3 fallback)
    {
        if (ambient ? _sunAmbSet : _sunDifSet) return ambient ? _sunAmb : _sunDif;
        if (!h.HaveArea) return fallback;
        Vector3 c = ambient ? h.Ambient : h.Diffuse;
        return c == Vector3.Zero ? fallback : c;
    }

    private static int _areaAmb, _areaDif, _tile, _deduped, _static;
    /// <summary>Why <see cref="Admit"/> skipped a light: hidden object, no reach, no multiplier, black, and how
    /// many of those took the zero from an animation rather than the record (2026-10-08: a city skipped 1434 of
    /// 1444 tile lights with no way to tell which).</summary>
    private static int _skipOff, _skipReach, _skipMul, _skipBlack, _skipAnimated;

    /// <summary>The colour the game last set on the sun's ambient or diffuse part (<c>SunFns</c>, the seam's
    /// <c>controlpart</c>): the day/night blend and any scripted palette, which the ARE pair is only the
    /// load-time default of. Kept across areas -- the game sets it again on every day/night update.</summary>
    internal static void SunColour(bool ambient, Vector3 c)
    {
        if (ambient) { _sunAmb = c; _sunAmbSet = true; }
        else { _sunDif = c; _sunDifSet = true; }
    }

    private static Vector3 _sunAmb, _sunDif;
    private static bool _sunAmbSet, _sunDifSet;

    /// <summary>The engine's own lit radius and colour pair (<c>GetLightAdjustedRadius</c> @0x4c0c10 and
    /// <c>GetLightAdjustedColor</c> @0x4c0b60), ported: the radius is range x intensity times the global
    /// radius multiplier, boosted by the max colour channel when that exceeds 1, and the colour divided back
    /// down by the same max -- an overbright light spends its surplus on REACH, not on hue.</summary>
    internal static void Adjust(float range, float inten, float radiusMult, ref Vector3 rgb, out float adjR)
        => RustHost.P17DbLightAdjust(range, inten, radiusMult, AlloyLights.OverbrightScale, ref rgb, out adjR);

    internal static string Stats()
        => $"dblights: {_reused} frames reused, {_walked} walked ({_tile} tile, {_deduped} deduped), {_admitted} admitted "
         + $"({_static} static), {_skipped} skipped (hidden {_skipOff}, no reach {_skipReach}, no multiplier {_skipMul}, "
         + $"black {_skipBlack}; {_skipAnimated} of them posed by an animation), area amb/dif {_areaAmb}/{_areaDif}"
         + (FrameInputs.Blind ? " BLIND LIGHTS (one object's lights alone, no area pair, no baked pages)" : "")
         + (FrameInputs.HasAreaAmbient ? "" : " NO AREA AMBIENT")
         + (FrameInputs.HasAreaDiffuse ? "" : " NO AREA DIFFUSE");

    /// <summary>Off-device: the arithmetic, the admission (blind lights included) and the area pair's published
    /// direction. A light dropped here is an unlit area, and a radius that drifted from the engine's is every
    /// lit sphere the wrong size. Oracle: hand-written expected values over a synthetic database.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbLights.SelfCheck");
        // The fixture's hoisted terms are "no area, unit radius multiplier": off-device there is no CNWCArea
        // to read, which is also the main-menu state.
        var noArea = new FrameHoist { RadiusMult = 1f };

        // The area light arrives as console text (CNWCArea::SetGlobalLightDiffuse's own sprintf, %f format).
        check.Expect(CX.Alloy.Seam.SunFns.Parse("sun gidy_sun_diff color 0.250000 0.500000 1.000000"u8, out bool amb, out Vector3 sc)
                     == CX.Alloy.Seam.SunFns.Verdict.Colour && !amb && sc == new Vector3(0.25f, 0.5f, 1f),
                     "controlpart's sun diffuse line parses to its colour");
        check.Expect(CX.Alloy.Seam.SunFns.Parse("SUN gidy_sun_amb color 0.1 0.2 0.3"u8, out amb, out _)
                     == CX.Alloy.Seam.SunFns.Verdict.Colour && amb, "...the ambient part, case-blind as FindGob is");
        check.Expect(CX.Alloy.Seam.SunFns.Parse("lamp01 light color 1 1 1"u8, out _, out _)
                     == CX.Alloy.Seam.SunFns.Verdict.NoObject, "...and any other object answers as the engine's would");

        // A plain light: radius is range x intensity x the global multiplier, hue untouched.
        var rgb = new Vector3(0.5f, 0.6f, 0.7f);
        Adjust(10f, 2f, 1.5f, ref rgb, out float r);
        check.Expect(MathF.Abs(r - 30f) < 1e-4f, $"a plain light's radius is range x intensity x mult ({r})");
        check.Expect(rgb == new Vector3(0.5f, 0.6f, 0.7f), "...and its colour is untouched");

        // An overbright torch: the surplus goes to REACH and the hue is normalised back down.
        var torch = new Vector3(1.75f, 1.50f, 1.00f);
        Vector3 before = torch;
        Adjust(10f, 1f, 1f, ref torch, out float tr);
        check.Expect(MathF.Abs(tr - 17.5f) < 1e-3f,
                     $"an overbright light spends its surplus on reach ({tr}, expected range x maxc)");
        check.Expect(torch.X <= before.X && torch.Y <= before.Y && torch.Z <= before.Z,
                     "...and its colour comes back DOWN rather than tinting every lit surface");
        check.Expect(MathF.Abs(torch.X / torch.Y - before.X / before.Y) < 1e-3f,
                     "...keeping its hue exactly (the ratio between channels is unchanged)");

        // The admission rules, over a synthetic database. The departure FADE is off for the duration: the walk
        // closes with it (so a light that leaves is still emitted, shrinking, for Fadeout frames), which
        // SceneInputs.FadeSelfCheck owns.
        int fadeWas = Lighting.Fadeout.V;
        Lighting.Fadeout.V = 0;
        DbInputs.Reset();
        ModelDef m = LightModel();
        DbId scene = SceneDb.Scenes.Alloc();
        DbId obj = SceneDb.Objects.Alloc();
        DbFeed.InitObject(obj.Index);
        SceneDb.ObjScene[obj.Index] = scene;
        SceneDb.ObjVisible[obj.Index] = true;
        DbId h = SceneDb.Parts.Alloc();
        int p = h.Index;
        DbFeed.InitPart(p);
        SceneDb.PartObj[p] = obj;
        SceneDb.PartModel[p] = m;
        SceneDb.PartNode[p] = 1;
        SceneDb.PartEnabled[p] = true;
        SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(3f, 4f, 5f);
        DbInputs.PartCreated(p);

        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1, $"a live light of this scene is admitted ({FrameInputs.LightCount})");
        check.Expect(FrameInputs.AreaLightId[0] == (IntPtr)(p + 1),
                     "...under its part index as an identity, which no allocator recycles");

        // ...and another scene's is not.
        DbId other = SceneDb.Scenes.Alloc();
        Walk(other, in noArea);
        check.Expect(FrameInputs.LightCount == 0, "a light of another scene is not in this scene's rig");

        // An invisible object's light is off, which is what a door closing on a lit room looks like.
        SceneDb.ObjVisible[obj.Index] = false;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 0, "a light on an invisible object does not light");
        SceneDb.ObjVisible[obj.Index] = true;

        // Blind lights (a blindness effect's light): only the named object's lights light the scene.
        DbId blind = SceneDb.Objects.Alloc();
        SceneDb.BlindLights = blind;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.Blind && FrameInputs.LightCount == 0,
                     $"under another object's blind lights this light is out of the rig ({FrameInputs.LightCount})");
        check.Expect(FrameInputs.HasAreaAmbient && FrameInputs.AreaAmbient == Vector3.Zero,
                     "...and the area ambient is black, not the grey stand-in");
        SceneDb.BlindLights = obj;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1, $"...while the blind object's own light still lights ({FrameInputs.LightCount})");
        SceneDb.BlindLights = default;

        // The engine names the blind object and THEN attaches it to the creature, which takes it out of the
        // scene's member list; LightManager's one global keeps naming it, so the blind lights stay on.
        DbScene.Join(scene, blind);
        SceneDb.BlindLights = blind;
        DbScene.Leave(scene, blind);
        SceneDb.ObjScene[obj.Index] = scene;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.Blind && FrameInputs.LightCount == 0,
                     $"blind lights stay on after their object leaves the scene's member list ({FrameInputs.LightCount})");
        Walk(other, in noArea);
        check.Expect(FrameInputs.Blind, "...and hold for another scene too: the engine keeps one, not one per scene");
        SceneDb.BlindLights = default;
        Walk(scene, in noArea);
        check.Expect(!FrameInputs.Blind && FrameInputs.LightCount == 1,
                     $"cleared, every light lights again ({FrameInputs.LightCount})");
        SceneDb.Objects.Free(blind);

        // A TILE light, which is the case the part registry never saw: the Lit table is enumerated directly,
        // so a light node that never became a part still lights its area.
        DbId lid = SceneDb.Lights.Alloc();
        int lk = lid.Index;
        SceneDb.LitObj[lk] = obj;
        SceneDb.LitPart[lk] = -1;
        SceneDb.LitPos[lk] = new Vector3(9f, 8f, 7f);
        SceneDb.LitColour[lk] = new Vector3(1f, 1f, 1f);
        SceneDb.LitRange[lk] = 6f;
        SceneDb.LitMultiplier[lk] = 1f;
        SceneDb.LitDynamic[lk] = false;
        SceneDb.LitShadow[lk] = true;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 2, $"a tile light with no part is admitted ({FrameInputs.LightCount})");
        int at = FrameInputs.AreaLightId[0] == DbInputs.LitId(lk) ? 0 : 1;
        check.Expect(FrameInputs.AreaLightId[at] == DbInputs.LitId(lk), "...under its own Lit record as an identity");
        // ...and LitDynamic=false is what the bake is TOLD. Whether it comes back static is the bake's answer,
        // and it is "no" until the arena ranges are charted -- a static light with no page to be lit
        // from is an unlit one (LightmapBake.Produces).
        check.Expect(FrameInputs.AreaLightStatic[at] == LightmapBake.Produces,
                     $"LitDynamic=false reaches the bake as static, and the bake answers for its own ability to "
                   + $"produce a page (Produces={LightmapBake.Produces}, static={FrameInputs.AreaLightStatic[at]})");

        // ...but a TILE's own light is the ambient class whatever its record asks (LitShadow is true above).
        DbId tileId = SceneDb.Tiles.Alloc();
        SceneDb.LitTile[lk] = tileId;
        _sigValid = false;   // the rig's signature leaves out a light's tile, which never changes in its life
        Walk(scene, in noArea);
        at = FrameInputs.AreaLightId[0] == DbInputs.LitId(lk) ? 0 : 1;
        bool casting = false;
        for (int i = 0; i < FrameInputs.LocalLightCount; i++) casting |= FrameInputs.LocalLightId[i] == DbInputs.LitId(lk);
        check.Expect(FrameInputs.AreaLightId[at] == DbInputs.LitId(lk) && FrameInputs.AreaLightAmbient[at]
                     && !FrameInputs.AreaLightStatic[at] && !casting,
                     "a tile's own light lights as a local ambient: no shadow, and nothing for the bake");
        SceneDb.LitTile[lk] = default;
        SceneDb.Tiles.Free(tileId);

        // ...and the same light reached through a part is ONE light, not two.
        DbInputs.RegisterTileLight(p, lk);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1, $"a tile light that also has a part is admitted once ({FrameInputs.LightCount})");

        // ...and still reads its record once the record fold files the part again: reach 6 is the record's,
        // 12 the node's rest key. First a recycled index (destroyed and created while linked)...
        DbInputs.PartDestroyed(p);
        DbInputs.PartCreated(p);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1 && MathF.Abs(FrameInputs.AreaLightPosRange[0].W - 6f) < 1e-3f,
                     $"a tile light's part filed again still reads its record: one light, reach 6 "
                   + $"({FrameInputs.LightCount}, {(FrameInputs.LightCount > 0 ? FrameInputs.AreaLightPosRange[0].W : 0f)})");
        // ...then a part the tiles stream linked while it was a stub, filed once it is live.
        DbInputs.PartDestroyed(p);
        SceneDb.Parts.Free(h);
        DbInputs.RegisterTileLight(p, lk);
        h = SceneDb.Parts.Alloc();
        check.Expect(h.Index == p, $"the part table hands the freed index back ({h.Index}, {p})");
        DbFeed.InitPart(p);
        DbInputs.PartCreated(p);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1 && MathF.Abs(FrameInputs.AreaLightPosRange[0].W - 6f) < 1e-3f,
                     $"a tile light's part linked before it was live reads its record: one light, reach 6 "
                   + $"({FrameInputs.LightCount}, {(FrameInputs.LightCount > 0 ? FrameInputs.AreaLightPosRange[0].W : 0f)})");
        // ...but an index another object now holds is that object's light, not the tile's...
        DbId tenant = SceneDb.Objects.Alloc();
        SceneDb.PartObj[p] = tenant;
        check.Expect(DbInputs.LitOf(p) == -1, $"a part index another object took does not read the old tile's record ({DbInputs.LitOf(p)})");
        SceneDb.PartObj[p] = obj;
        SceneDb.Objects.Free(tenant);
        // ...nor is a record linked on to another part this one's...
        int q = p + 1;
        DbInputs.RegisterTileLight(q, lk);
        check.Expect(DbInputs.LitOf(p) == -1, $"a record linked to another part is not this part's ({DbInputs.LitOf(p)})");
        DbInputs.RegisterTileLight(q, -1);
        DbInputs.RegisterTileLight(p, lk);
        // ...nor a freed one.
        SceneDb.Lights.Free(lid); SceneDb.Lights.TakeDirty();
        check.Expect(DbInputs.LitOf(p) == -1, $"a part whose record was freed reads no record ({DbInputs.LitOf(p)})");
        DbInputs.RegisterTileLight(p, -1);

        // A NEGATIVE light (the Darkness spell's, colour -1): admitted with its colour signed, as the engine passes it,
        // but never baked into the pages and never a shadow caster -- the stock shader has no shadow term, so a
        // shadowed darkness would hand back the dark it takes wherever an object stands between it and a wall.
        DbId nid = SceneDb.Lights.Alloc();
        int nk = nid.Index;
        SceneDb.LitObj[nk] = obj;
        SceneDb.LitPart[nk] = -1;
        SceneDb.LitPos[nk] = new Vector3(1f, 2f, 3f);
        SceneDb.LitColour[nk] = new Vector3(-1f, -1f, -1f);
        SceneDb.LitRange[nk] = 6f;
        SceneDb.LitMultiplier[nk] = 8f;
        SceneDb.LitDynamic[nk] = false;
        SceneDb.LitShadow[nk] = true;
        SceneDb.LitAmbientOnly[nk] = false;
        Walk(scene, in noArea);
        int ni = -1;
        for (int i = 0; i < FrameInputs.LightCount; i++) if (FrameInputs.AreaLightId[i] == DbInputs.LitId(nk)) ni = i;
        bool negCasts = false;
        for (int i = 0; i < FrameInputs.LocalLightCount; i++) negCasts |= FrameInputs.LocalLightId[i] == DbInputs.LitId(nk);
        check.Expect(ni >= 0 && FrameInputs.AreaLightColor[ni] == new Vector3(-1f, -1f, -1f)
                     && MathF.Abs(FrameInputs.AreaLightPosRange[ni].W - 48f) < 1e-3f,
                     "a negative light is admitted with its colour signed and its reach range x multiplier (48)");
        check.Expect(ni >= 0 && !FrameInputs.AreaLightStatic[ni] && !negCasts,
                     $"...and is neither baked nor a shadow caster (static {ni >= 0 && FrameInputs.AreaLightStatic[ni]}, casts {negCasts})");
        SceneDb.Lights.Free(nid); SceneDb.Lights.TakeDirty();

        // The area PAIR's direction lands on the frame the engine moves it.
        Vector3 at0 = new(0f, 0f, 1f), at15 = new(0.0261769483f, 0f, 0.999657325f);   // sin/cos of 1.5 deg
        DbId sid = SceneDb.Lights.Alloc();
        int sk = sid.Index;
        SceneDb.LitObj[sk] = obj;
        SceneDb.LitPart[sk] = -1;
        SceneDb.LitPos[sk] = at0 * SunReach;
        SceneDb.LitColour[sk] = new Vector3(1f, 1f, 1f);
        SceneDb.LitRange[sk] = SunReach;
        SceneDb.LitMultiplier[sk] = 1f;
        SceneDb.LitAmbientOnly[sk] = false;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.HasAreaDiffuse && (FrameInputs.AreaDiffuseDir - at0).Length() < 1e-5f,
                     $"an area's sun is shown where the engine puts it ({FrameInputs.AreaDiffuseDir})");
        check.Expect(FrameInputs.HasSun && FrameInputs.SunDir == -FrameInputs.AreaDiffuseDir,
                     $"...and the sun travels the way the to-light vector came from ({FrameInputs.SunDir})");
        SceneDb.LitPos[sk] = at15 * SunReach;
        Walk(scene, in noArea);
        Vector3 dir = FrameInputs.AreaDiffuseDir;
        check.Expect((dir - at15).Length() < 1e-5f, $"a 1.5 deg step lands on its own frame ({dir})");
        check.Expect(FrameInputs.SunDir == -dir, "...with one direction behind both the cascades and the shading");
        SceneDb.Lights.Free(sid); SceneDb.Lights.TakeDirty();

        // A destroyed light leaves the rig in the same frame, with no sweep and no tombstone.
        DbInputs.PartDestroyed(p);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 0, "a destroyed light is out of the rig at once");

        SceneDb.Parts.Free(h); SceneDb.Objects.Free(obj);
        SceneDb.Scenes.Free(scene); SceneDb.Scenes.Free(other);
        SceneDb.Parts.TakeDirty(); SceneDb.Objects.TakeDirty(); SceneDb.Scenes.TakeDirty();
        DbInputs.Reset();
        Lighting.Fadeout.V = fadeWas;
        FrameInputs.BeginAreaLights(0);
        FrameInputs.ResetLocalLights(0);

        RemovalChecks(check);

        log.Info(check.Ok ? "DbLights.SelfCheck: passed"
                          : "DbLights.SelfCheck: FAILED -- a DB-mode area would be lit wrongly or not at all");
        return check.Ok;
    }

    /// <summary>The fixture sun's reach: past <see cref="DirectionalRange"/>, so the walk takes the light for
    /// the area pair and for the sun rather than for a lamp.</summary>
    private const float SunReach = 10000f;

    private static ModelDef LightModel()
    {
        var m = new ModelDef { Name = "cx_lightcheck", ContentHash = 0x11D11D };
        var root = new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy };
        var light = new NodeDef
        {
            Name = "lamp", Index = 1, Parent = 0, Kind = NodeKind.Light,
            Light = new LightDef { Dynamic = true, Shadow = true },
            Controllers = new[]
            {
                new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = new[] { 0f }, Values = new[] { 1f, 0.9f, 0.8f } },
                new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = new[] { 0f }, Values = new[] { 12f } },
                new ControllerTrack { Type = Ctl.LightMultiplier, Columns = 1, Times = new[] { 0f }, Values = new[] { 1f } },
            },
        };
        m.Nodes = new[] { root, light };
        m.NodeByName["root"] = 0; m.NodeByName["lamp"] = 1;
        return m;
    }
}
