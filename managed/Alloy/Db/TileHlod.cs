using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Automatic static distant 4x4 tile-chunk HLOD (<c>40m x 40m</c> chunks). Merges and simplifies
/// eligible opaque static tile geometry per chunk and material into coarse world-space proxy draws that
/// swap atomically with their source tiles in <c>cx_cull_c.glsl</c> at <see cref="Lod.HlodDist"/>.</summary>
internal static partial class TileHlod
{
    /// <summary>Maximum vertices per merged proxy bucket, safely under 16-bit index limit.</summary>
    internal const int MaxBucketVerts = 65000;
    /// <summary>Minimum eligible static tile slots required in a 4x4 chunk before building HLOD for it.</summary>
    internal const int MinChunkMembers = 4;
    /// <summary>Minimum eligible chunks required in an area before activating HLOD (skips small interior rooms).</summary>
    internal const int MinAreaChunks = 4;
    /// <summary>Consecutive frames with unchanged <see cref="AlloyRenderer.StaticTileSetGen"/> before scanning.</summary>
    internal const int SettleFrames = 20;

    private const double BuildBudgetMs = 1.0;
    /// <summary>How far a proxy's surface may be off, in metres: some two pixels at the nearest distance one is drawn at
    /// (<see cref="Lod.HlodDist"/>), as a mesh's own levels are (<c>cx_core::alloy::assets::levels</c>).</summary>
    private const float SimplifyError = 0.12f;
    private const ulong HlodHashSalt = 0x484C_4F44_5449_4C45UL;   // not-an-offset: "HLODTILE" hash salt, disjoint from MeshChart keys

    /// <summary>Recipe flags disallowed on HLOD members. Note: <see cref="RecipeFlag.Wash"/> marks any flat
    /// single-sheet mesh (including opaque terrain/floor/wall tiles) and is NOT excluded here; actual see-through
    /// washes are excluded by requiring <c>cls == Opaque</c> and <c>wash == 0</c>.</summary>
    private const RecipeFlag DisallowedRecipeFlags =
        RecipeFlag.Fades | RecipeFlag.Dangly | RecipeFlag.Skinned | RecipeFlag.AnimMesh
        | RecipeFlag.Coverage | RecipeFlag.TwoSided | RecipeFlag.Beaming;

    private enum BuildPhase : byte { Idle, Building, Committed }

    /// <summary>Interleaved static vertex matching <see cref="MeshArena.Fmt.Static"/> (12 floats = 48 B).</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct StaticVertex
    {
        public Vector3 Pos;
        public Vector3 Nrm;
        public Vector2 Uv;
        public Vector2 Chart;
        public uint Tan;
        public uint Paint;
    }

    private readonly struct MaterialKey : IEquatable<MaterialKey>
    {
        public readonly uint T0, T1, T2, T3, T4, T5, T6, T7;
        public readonly Vector4 Ambient, Diffuse;
        public readonly int Slots;
        public readonly ParamRow Params;
        public readonly bool EnvMapped, IsBorder;

        public MaterialKey(int recipe, bool envMapped, bool isBorder)
        {
            T0 = DrawRecipe.Tex(recipe, 0).Value;
            T1 = DrawRecipe.Tex(recipe, 1).Value;
            T2 = DrawRecipe.Tex(recipe, 2).Value;
            T3 = DrawRecipe.Tex(recipe, 3).Value;
            T4 = DrawRecipe.Tex(recipe, 4).Value;
            T5 = DrawRecipe.Tex(recipe, 5).Value;
            T6 = DrawRecipe.Tex(recipe, 6).Value;
            T7 = DrawRecipe.Tex(recipe, 7).Value;
            Ambient = DrawRecipe.Ambient(recipe);
            Diffuse = DrawRecipe.Diffuse(recipe);
            Slots = DrawRecipe.Slots(recipe);
            Params = DrawRecipe.Params(recipe);
            EnvMapped = envMapped;
            IsBorder = isBorder;
        }

        public bool Equals(MaterialKey o)
            => T0 == o.T0 && T1 == o.T1 && T2 == o.T2 && T3 == o.T3
               && T4 == o.T4 && T5 == o.T5 && T6 == o.T6 && T7 == o.T7
               && Ambient == o.Ambient && Diffuse == o.Diffuse
               && Slots == o.Slots && EnvMapped == o.EnvMapped && IsBorder == o.IsBorder
               && SameParams(in Params, in o.Params);

        public override bool Equals(object? obj) => obj is MaterialKey o && Equals(o);

        public override int GetHashCode()
        {
            var h = new HashCode();
            h.Add(T0); h.Add(T1); h.Add(T2); h.Add(T3);
            h.Add(T4); h.Add(T5); h.Add(T6); h.Add(T7);
            h.Add(Ambient); h.Add(Diffuse);
            h.Add(Slots); h.Add(EnvMapped); h.Add(IsBorder);
            AddParamHash(ref h, in Params);
            return h.ToHashCode();
        }
    }

    private readonly struct MemberCand
    {
        public readonly int Slot, Part, VertCount, TriCount;
        public readonly RecipeId Recipe;
        public readonly float Cos, Sin;
        public readonly bool IsBorder;
        public readonly MaterialKey Mat;

        public MemberCand(int slot, int part, int recipe, int vertCount, int triCount,
                          float cos, float sin, bool isBorder, MaterialKey mat)
        {
            Slot = slot; Part = part; Recipe = DrawRecipe.IdOf(recipe);
            VertCount = vertCount; TriCount = triCount;
            Cos = cos; Sin = sin; IsBorder = isBorder; Mat = mat;
        }
    }

    private readonly struct MemberRef
    {
        public readonly int Slot, Part;
        public readonly RecipeId Recipe;
        public MemberRef(int slot, int part, RecipeId recipe) { Slot = slot; Part = part; Recipe = recipe; }
    }

    private sealed class PendingBucket
    {
        public int Cx, Cy, TotalVerts, TotalTris;
        public RecipeId TemplateRecipe;
        public bool IsBorder;
        public readonly List<MemberCand> Members = new(8);
    }

    private sealed class BuiltBucket
    {
        public int Cx, Cy, Range, TrisBefore, TrisAfter;
        public RecipeId TemplateRecipe;
        public bool IsBorder;
        public Vector3 BMin, BMax;
        public readonly List<MemberRef> Members = new(8);
    }

    private readonly struct ProxyRec
    {
        public readonly DbId PartId;
        public readonly int Slot;
        public readonly RecipeId Recipe;

        public ProxyRec(DbId partId, int slot, RecipeId recipe)
        {
            PartId = partId; Slot = slot; Recipe = recipe;
        }
    }

    private sealed class CommittedChunk
    {
        public int Cx, Cy;
        public bool Invalidated;
        public readonly List<MemberRef> Members = new(16);
        public readonly List<ProxyRec> Proxies = new(4);
    }

    private sealed class HlodState
    {
        public readonly bool[] ProxySlots = new bool[AlloyRenderer.MaxOwned];
        public readonly int[] MemberChunk = FillMinus1(new int[AlloyRenderer.MaxOwned]);
        public readonly HashSet<int> ProxyPartSet = new();
        public readonly List<PendingBucket> Pending = new(64);
        public readonly List<BuiltBucket> Built = new(64);
        public readonly List<CommittedChunk> Chunks = new(32);
        public readonly List<ProxyRec> Proxies = new(64);
        public readonly List<MemberRef> AllMembers = new(512);

        public DbId Scene, SynthObj;
        public BuildPhase Phase;
        public bool Committed, Dirty, SettledNoWork, Revoking, ProxiesHidden;
        public int BuiltGen, SettleGen, SettleCount, BuildCursor;
        public long LastPartClock = -1, LastTileClock = -1;
        public int LastReclassSlots = -1;

        public int LastChunks, LastProxies, LastMembers, LastTrisBefore, LastTrisAfter;

        /// <summary>The period's tallies for the [alloy] line's <c>hlod:</c> clause: frames pumped, frames with
        /// committed proxies to check, frames the member walk ran past its clock gate, and the members it read.</summary>
        public long PeriodPumps, PeriodChecks, PeriodWalks, PeriodWalked;

        // Reusable build scratch arrays to avoid per-bucket allocations.
        public Vector3[] LocalPos = Array.Empty<Vector3>();
        public Vector3[] LocalNrm = Array.Empty<Vector3>();
        public Vector2[] LocalUv = Array.Empty<Vector2>();
        public uint[] LocalTan = Array.Empty<uint>();
        public uint[] LocalPaint = Array.Empty<uint>();
        public ushort[] LocalIdx = Array.Empty<ushort>();

        public Vector3[] MergedPos = Array.Empty<Vector3>();
        public Vector3[] MergedNrm = Array.Empty<Vector3>();
        public Vector2[] MergedUv = Array.Empty<Vector2>();
        public uint[] MergedTan = Array.Empty<uint>();
        public uint[] MergedPaint = Array.Empty<uint>();
        public ushort[] MergedIdx = Array.Empty<ushort>();
        public ushort[] SimpleIdx = Array.Empty<ushort>();

        public int[] VertRemap = Array.Empty<int>();
        public StaticVertex[] CompactVerts = Array.Empty<StaticVertex>();
        public ushort[] CompactIdx = Array.Empty<ushort>();

        private static int[] FillMinus1(int[] a) { Array.Fill(a, -1); return a; }
    }

    private static readonly HlodState _s = new();

    /// <summary>True when ownership slot <paramref name="slot"/> holds a committed HLOD proxy draw.</summary>
    internal static bool IsProxySlot(int slot)
        => (uint)slot < (uint)_s.ProxySlots.Length && _s.ProxySlots[slot];

    /// <summary>True when scene-DB part index <paramref name="part"/> is a synthetic HLOD proxy part.</summary>
    internal static bool IsProxyPart(int part) => _s.ProxyPartSet.Count != 0 && _s.ProxyPartSet.Contains(part);

    /// <summary>Names a part a proxy, or no longer: here, and to the seat table, whose clock of the tiles is not moved for one.</summary>
    private static void StandIn(int part, bool does)
    {
        if (does) _s.ProxyPartSet.Add(part); else _s.ProxyPartSet.Remove(part);
        SeatTable.StandIn(part, does);
    }

    /// <inheritdoc cref="StandIn"/>
    internal static void StandInForCheck(int part, bool does) => StandIn(part, does);

    /// <summary>Off-device only: the seat <paramref name="slot"/> holds a proxy's draw, or no longer.</summary>
    internal static void ProxySlotForCheck(int slot, bool does) => _s.ProxySlots[slot] = does;

    /// <summary>True while an area's HLOD proxies are committed.</summary>
    internal static bool Active => _s.Committed;

    /// <summary>Hide or show committed HLOD proxy draws when compute culling stands down (e.g. probe capture or
    /// <c>/alloy cull 0</c>), preventing proxies and source tiles from overlapping without compute switching.</summary>
    internal static void SetProxiesHidden(bool hide)
    {
        HlodState st = _s;
        if (st.ProxiesHidden == hide) return;
        st.ProxiesHidden = hide;
        if (st.Committed && !st.SynthObj.IsNull && SceneDb.Objects.Valid(st.SynthObj))
        {
            int oi = st.SynthObj.Index;
            bool wantVis = !hide;
            if (SceneDb.ObjVisible[oi] != wantVis)
            {
                SceneDb.ObjVisible[oi] = wantVis;
                AlloyRenderer.StaticSetChanged();
            }
        }
    }

    /// <summary>Per-frame driver on the main world pass. Allocation-free on idle/settled frames.</summary>
    internal static void Pump(DbId scene)
    {
        HlodState st = _s;
        st.PeriodPumps++;
        if (scene.IsNull || !SceneDb.Scenes.Valid(scene) || !SceneDb.SceneIsWorld[scene.Index])
        {
            if (st.Committed || st.Phase != BuildPhase.Idle || st.Built.Count > 0) Revoke();
            return;
        }

        int staticGen = AlloyRenderer.StaticTileSetGen;

        if (st.Committed)
        {
            if (st.Scene.Value != scene.Value || st.Dirty || staticGen != st.BuiltGen)
            {
                Revoke();
                ResetWait(st, scene, AlloyRenderer.StaticTileSetGen);
                return;
            }
            CheckLiveMembers(st);
            if (st.Dirty)
            {
                Revoke();
                ResetWait(st, scene, AlloyRenderer.StaticTileSetGen);
            }
            return;
        }

        if (!Lod.Hlod.V)
        {
            if (st.Phase == BuildPhase.Building)
            {
                ReleaseBuiltRanges(st);
                st.Pending.Clear();
                st.BuildCursor = 0;
                st.Phase = BuildPhase.Idle;
            }
            return;
        }

        if (st.Scene.Value != scene.Value)
            ResetWait(st, scene, staticGen);

        if (st.Phase == BuildPhase.Building)
        {
            if (staticGen != st.SettleGen)
            {
                ReleaseBuiltRanges(st);
                st.Pending.Clear();
                st.BuildCursor = 0;
                st.Phase = BuildPhase.Idle;
                st.SettleGen = staticGen;
                st.SettleCount = 0;
                return;
            }
            StepBuild(st, scene, budgeted: true);
            return;
        }

        if (st.SettledNoWork && staticGen == st.BuiltGen)
            return;

        if (staticGen != st.SettleGen)
        {
            st.SettleGen = staticGen;
            st.SettleCount = 0;
            st.SettledNoWork = false;
            return;
        }

        if (++st.SettleCount < SettleFrames)
            return;

        if (!ScanAndQueue(st, scene, MinAreaChunks))
        {
            st.SettledNoWork = true;
            st.BuiltGen = staticGen;
            return;
        }

        StepBuild(st, scene, budgeted: true);
    }

    /// <summary>Called from <see cref="AlloyRenderer.DbRelease"/> when ownership slot <paramref name="slot"/> is
    /// vacated. Immediately untags surviving members of the slot's chunk and hides that chunk's proxy so no hole
    /// can ever appear for even a single frame.</summary>
    internal static void OnSlotReleased(int slot)
    {
        HlodState st = _s;
        if ((uint)slot >= (uint)st.ProxySlots.Length) return;
        if (st.ProxySlots[slot])
        {
            st.ProxySlots[slot] = false;
            if (!st.Revoking && st.Committed) st.Dirty = true;
        }
        if (st.Revoking) return;
        int chunkIdx = st.MemberChunk[slot];
        if (chunkIdx < 0) return;
        st.MemberChunk[slot] = -1;
        if ((uint)chunkIdx < (uint)st.Chunks.Count)
            InvalidateChunk(st, chunkIdx);
    }

    /// <summary>Release every HLOD proxy slot, dynamic recipe, arena range, synthetic part/object, and member tag.
    /// Safe to call at area edges, teardown, or before rebuilding.</summary>
    internal static void Revoke()
    {
        HlodState st = _s;
        ReleaseBuiltRanges(st);
        st.Pending.Clear();
        st.BuildCursor = 0;

        for (int i = 0; i < st.AllMembers.Count; i++)
        {
            int slot = st.AllMembers[i].Slot;
            if ((uint)slot < (uint)st.MemberChunk.Length) st.MemberChunk[slot] = -1;
            if (AlloyRenderer.DbSlot(slot))
                AlloyRenderer.SetSlotHlod(slot, 0f);
        }
        st.AllMembers.Clear();

        bool releasedAny = false;
        st.Revoking = true;
        try
        {
            for (int i = 0; i < st.Proxies.Count; i++)
            {
                ProxyRec pr = st.Proxies[i];
                if ((uint)pr.Slot < (uint)st.ProxySlots.Length) st.ProxySlots[pr.Slot] = false;
                int pi = pr.PartId.Index;
                StandIn(pi, false);
                if (!pr.PartId.IsNull && SceneDb.Parts.Valid(pr.PartId))
                {
                    AlloyRenderer.DbRelease(pi);
                    releasedAny = true;
                    DrawRecipe.Assign(pi, -1);
                    SceneDb.Parts.Free(pr.PartId);
                }
                DrawRecipe.RetireDynamic(pr.Recipe);
            }
            st.Proxies.Clear();
            st.Chunks.Clear();

            if (!st.SynthObj.IsNull && SceneDb.Objects.Valid(st.SynthObj))
                SceneDb.Objects.Free(st.SynthObj);
            st.SynthObj = default;
        }
        finally
        {
            st.Revoking = false;
        }

        st.Committed = false;
        st.Dirty = false;
        st.SettledNoWork = false;
        st.Phase = BuildPhase.Idle;
        st.Scene = default;
        st.BuiltGen = 0;
        st.SettleGen = 0;
        st.SettleCount = 0;
        st.LastPartClock = -1;
        st.LastTileClock = -1;
        st.LastReclassSlots = -1;
        st.LastChunks = 0;
        st.LastProxies = 0;
        st.LastMembers = 0;
        st.LastTrisBefore = 0;
        st.LastTrisAfter = 0;

        if (releasedAny)
            AlloyRenderer.DbOrder();
    }

    /// <summary>Synchronous scan, build, and commit entry point for headless self-checks.</summary>
    internal static bool BuildImmediateForCheck(DbId scene, int minAreaChunks = 1)
    {
        HlodState st = _s;
        Revoke();
        if (scene.IsNull || !SceneDb.Scenes.Valid(scene) || !SceneDb.SceneIsWorld[scene.Index])
            return false;
        st.Scene = scene;
        st.SettleGen = AlloyRenderer.StaticTileSetGen;
        if (!ScanAndQueue(st, scene, minAreaChunks))
            return false;
        StepBuild(st, scene, budgeted: false);
        return st.Committed;
    }

    private static void ResetWait(HlodState st, DbId scene, int staticGen)
    {
        ReleaseBuiltRanges(st);
        st.Pending.Clear();
        st.BuildCursor = 0;
        st.Phase = BuildPhase.Idle;
        st.Scene = scene;
        st.SettleGen = staticGen;
        st.SettleCount = 0;
        st.SettledNoWork = false;
        st.Dirty = false;
    }

    private static void ReleaseBuiltRanges(HlodState st)
    {
        for (int i = 0; i < st.Built.Count; i++)
        {
            int r = st.Built[i].Range;
            if (r >= 0) MeshArena.Release(r);
            st.Built[i].Range = -1;
        }
        st.Built.Clear();
    }

    private static void InvalidateChunk(HlodState st, int chunkIdx)
    {
        CommittedChunk c = st.Chunks[chunkIdx];
        if (c.Invalidated) return;
        c.Invalidated = true;

        for (int i = 0; i < c.Members.Count; i++)
        {
            int mSlot = c.Members[i].Slot;
            if ((uint)mSlot < (uint)st.MemberChunk.Length) st.MemberChunk[mSlot] = -1;
            if (AlloyRenderer.DbSlot(mSlot))
                AlloyRenderer.SetSlotHlod(mSlot, 0f);
        }

        for (int i = 0; i < c.Proxies.Count; i++)
        {
            ProxyRec pr = c.Proxies[i];
            if (!pr.PartId.IsNull && SceneDb.Parts.Valid(pr.PartId))
            {
                int pi = pr.PartId.Index;
                SceneDb.PartFade[pi] = 0f;
                SceneDb.PartEnabled[pi] = false;
            }
            if (AlloyRenderer.DbSlot(pr.Slot))
                AlloyRenderer.SetSlotHlod(pr.Slot, 0f);
        }

        st.Dirty = true;
        AlloyRenderer.StaticSetChanged();
    }

    private static void CheckLiveMembers(HlodState st)
    {
        st.PeriodChecks++;
        long partClk = SceneDb.Parts.MarkClock;
        long tileClk = SceneDb.Tiles.MarkClock;
        int reclass = AlloyRenderer.DbReclassSlots;
        if (partClk == st.LastPartClock && tileClk == st.LastTileClock && reclass == st.LastReclassSlots)
            return;
        st.LastPartClock = partClk;
        st.LastTileClock = tileClk;
        st.LastReclassSlots = reclass;
        st.PeriodWalks++;
        st.PeriodWalked += st.AllMembers.Count;
        long tWalk = FrameZones.Now;

        for (int i = 0; i < st.AllMembers.Count; i++)
        {
            MemberRef m = st.AllMembers[i];
            int chunkIdx = st.MemberChunk[m.Slot];
            if (chunkIdx < 0) continue;

            bool ok = AlloyRenderer.DbSlot(m.Slot)
                      && AlloyRenderer._oDbPart[m.Slot] == m.Part
                      && AlloyRenderer._oDbRecipe[m.Slot] == m.Recipe.Slot   // a slot that moves on lets the chunk go (OnSlotReleased)
                      && AlloyRenderer.DbSlotCls(m.Slot) == (byte)AlloyClass.Opaque
                      && SceneDb.Parts.LiveAt(m.Part)
                      && SceneDb.PartEnabled[m.Part]
                      && !SceneDb.PartMerged[m.Part]
                      && SceneDb.PartFade[m.Part] == 1f
                      && SceneDb.PartReveal[m.Part] == 1f
                      && SceneDb.PartAlpha[m.Part] == 1f;
            if (ok)
            {
                DbId obj = SceneDb.PartObj[m.Part];
                ok = SceneDb.Objects.Valid(obj) && SceneDb.ObjVisible[obj.Index];
            }
            if (ok)
            {
                ReadOnlySpan<int> partTex = SceneDb.PartTexId.AsSpan(m.Part * 4, 4);
                ok = (partTex[0] | partTex[1] | partTex[2] | partTex[3]) == 0;
            }

            if (!ok)
                InvalidateChunk(st, chunkIdx);
        }
        FrameZones.Add(FrameZones.Zone.HlodWalk, tWalk);
    }

    /// <summary>The HLOD clause of the [alloy] period line, and its reset: of the frames the pump ran, how many
    /// had committed proxies to check and on how many of those the member walk ran past its clock gate. A walk
    /// count near the committed count says something moves the part or tile clock every frame.</summary>
    internal static string Stats()
    {
        HlodState st = _s;
        string note = $"hlod: member walk ran {st.PeriodWalks} of {st.PeriodChecks} committed frame(s) "
                    + $"({st.PeriodWalked} member reads, {st.AllMembers.Count} members held, {st.PeriodPumps} pumped)";
        st.PeriodPumps = 0; st.PeriodChecks = 0; st.PeriodWalks = 0; st.PeriodWalked = 0;
        return note;
    }

    private static bool IsEligible(int slot, DbId scene, out int cx, out int cy, out MemberCand cand)
    {
        cx = 0; cy = 0; cand = default;
        if (IsProxySlot(slot)) return false;
        if (!AlloyRenderer.DbHlodFacts(slot, out int part, out int recipe, out byte cls, out bool lit, out int bone,
                                       out float feat0, out byte wash, out byte decal, out bool a2c, out bool noCull,
                                       out float cos, out float sin, out int slotsMask, out ParamRow param, out Box worldBox))
            return false;

        if ((uint)part >= SceneDb.MaxParts || !SceneDb.Parts.LiveAt(part)) return false;
        if ((uint)recipe >= DrawRecipe.Max || !DrawRecipe.Held(recipe)) return false;
        // two different maps the full table refused are one null id, and so would be one material
        if (DrawRecipe.AwaitsTexture(recipe)) return false;
        // a proxy is a simplified copy, and simplified ground rises over the road sheet lying on it
        if (AlloyRenderer.DbDecalGround(slot)) return false;

        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return false;
        int objIdx = obj.Index;
        if (SceneDb.ObjScene[objIdx].Value != scene.Value) return false;

        ObjFlag of = SceneDb.ObjFlags[objIdx];
        if ((of & (ObjFlag.Tile | ObjFlag.Static)) != (ObjFlag.Tile | ObjFlag.Static)) return false;
        if ((of & (ObjFlag.Sky | ObjFlag.Creature)) != 0) return false;

        if (!SceneDb.ObjVisible[objIdx] || !SceneDb.PartEnabled[part] || SceneDb.PartMerged[part]) return false;
        if (SceneDb.PartFade[part] != 1f || SceneDb.PartReveal[part] != 1f || SceneDb.PartAlpha[part] != 1f) return false;
        if (SceneDb.ObjTint[objIdx] != Vector4.One || SceneDb.ObjEmissive[objIdx] != Vector3.Zero
            || SceneDb.PartSelfIllum[part] != Vector3.Zero)
            return false;
        if (SceneDb.ObjEnvMap[objIdx] != null || SceneDb.PartLodTree[part] != 0
            || SceneDb.ObjSeamLodModel1[objIdx] != null)
            return false;

        if (cls != (byte)AlloyClass.Opaque || !lit || bone >= 0) return false;
        if (feat0 != 0f || DrawRecipe.Feat(recipe) != 0) return false;
        if (wash != 0 || decal != 0 || a2c || noCull) return false;
        if ((DrawRecipe.Flags(recipe) & DisallowedRecipeFlags) != 0) return false;

        ReadOnlySpan<int> partTex = SceneDb.PartTexId.AsSpan(part * 4, 4);
        if ((partTex[0] | partTex[1] | partTex[2] | partTex[3]) != 0) return false;
        if (TexRegistry.KindOf(DrawRecipe.Tex(recipe, 0)) == TexKind.Plt) return false;

        ParamRow recParam = DrawRecipe.Params(recipe);
        if (!SameParams(in param, in recParam)) return false;

        int range = DrawRecipe.Range(recipe);
        if (range < 0 || MeshArena.FormatOf(range) != MeshArena.Fmt.Static) return false;
        if (!MeshArena.Runs(range, 0, out _, out _, out int idxCount, out _) || idxCount < 3) return false;

        MeshDef? mesh = DrawRecipe.Mesh(recipe);
        int vertCount = mesh != null ? mesh.Positions.Length : 0;
        if (vertCount <= 0 || vertCount > MaxBucketVerts) return false;

        bool hasBox = worldBox.Min.X <= worldBox.Max.X && worldBox.Min.Y <= worldBox.Max.Y
                      && worldBox.Min.Z <= worldBox.Max.Z
                      && (worldBox.Min != Vector3.Zero || worldBox.Max != Vector3.Zero);
        Vector3 center = hasBox ? (worldBox.Min + worldBox.Max) * 0.5f : SceneDb.PartWorld[part].Translation;
        if (!float.IsFinite(center.X) || !float.IsFinite(center.Y) || !float.IsFinite(center.Z)) return false;

        cx = (int)MathF.Floor(center.X / CullPass.HlodChunkSize);
        cy = (int)MathF.Floor(center.Y / CullPass.HlodChunkSize);
        if (cx < -128 || cx > 127 || cy < -128 || cy > 127) return false;

        bool isBorder = (of & ObjFlag.Border) != 0;
        bool envMapped = (slotsMask & AlloyRenderer.EnvSlot) != 0;
        var matKey = new MaterialKey(recipe, envMapped, isBorder);
        cand = new MemberCand(slot, part, recipe, vertCount, idxCount / 3, cos, sin, isBorder, matKey);
        return true;
    }

    private static bool ScanAndQueue(HlodState st, DbId scene, int minAreaChunks)
    {
        st.Pending.Clear();
        st.BuildCursor = 0;
        ReleaseBuiltRanges(st);

        int ownCount = AlloyRenderer.DbOwnCount;
        if (ownCount <= 0) return false;

        var byChunk = new Dictionary<int, List<MemberCand>>(64);
        for (int slot = 0; slot < ownCount; slot++)
        {
            if (!IsEligible(slot, scene, out int cx, out int cy, out MemberCand cand)) continue;
            int chunkKey = RustHost.P17DbHlodChunkKeyPack(cx, cy);
            if (!byChunk.TryGetValue(chunkKey, out List<MemberCand>? list))
            {
                list = new List<MemberCand>(16);
                byChunk[chunkKey] = list;
            }
            list.Add(cand);
        }

        if (byChunk.Count < minAreaChunks) return false;

        var byMat = new Dictionary<MaterialKey, List<MemberCand>>(16);
        int validChunks = 0;

        foreach (KeyValuePair<int, List<MemberCand>> kv in byChunk)
        {
            List<MemberCand> members = kv.Value;
            if (members.Count < MinChunkMembers) continue;

            if (!RustHost.P17DbHlodChunkKeyUnpack(kv.Key, out int cx, out int cy)) continue;

            byMat.Clear();
            for (int i = 0; i < members.Count; i++)
            {
                MemberCand mc = members[i];
                if (!byMat.TryGetValue(mc.Mat, out List<MemberCand>? group))
                {
                    group = new List<MemberCand>(8);
                    byMat[mc.Mat] = group;
                }
                group.Add(mc);
            }

            int chunkBuckets = 0;
            foreach (KeyValuePair<MaterialKey, List<MemberCand>> mk in byMat)
            {
                List<MemberCand> group = mk.Value;
                PendingBucket? cur = null;
                for (int i = 0; i < group.Count; i++)
                {
                    MemberCand mc = group[i];
                    if (cur != null && !RustHost.P17DbHlodBucketCanAdd(cur.TotalVerts, mc.VertCount, cur.TotalTris, mc.TriCount))
                    {
                        if (AcceptBucket(cur)) { st.Pending.Add(cur); chunkBuckets++; }
                        cur = null;
                    }
                    if (cur == null)
                    {
                        cur = new PendingBucket
                        {
                            Cx = cx,
                            Cy = cy,
                            TemplateRecipe = mc.Recipe,
                            IsBorder = mc.IsBorder,
                        };
                    }
                    cur.Members.Add(mc);
                    cur.TotalVerts += mc.VertCount;
                    cur.TotalTris += mc.TriCount;
                }
                if (cur != null && AcceptBucket(cur))
                {
                    st.Pending.Add(cur);
                    chunkBuckets++;
                }
            }

            if (chunkBuckets > 0) validChunks++;
        }

        if (validChunks < minAreaChunks || st.Pending.Count == 0)
        {
            st.Pending.Clear();
            return false;
        }

        st.Phase = BuildPhase.Building;
        return true;
    }

    private static bool AcceptBucket(PendingBucket b)
        => RustHost.P17DbHlodAcceptBucket(b.Members.Count, b.TotalTris);

    private static void StepBuild(HlodState st, DbId scene, bool budgeted)
    {
        long startTicks = budgeted ? Stopwatch.GetTimestamp() : 0;
        long budgetTicks = budgeted ? Math.Max(1L, (long)(Stopwatch.Frequency * (BuildBudgetMs / 1000.0))) : long.MaxValue;

        while (st.BuildCursor < st.Pending.Count)
        {
            BuildOneBucket(st, st.Pending[st.BuildCursor++]);
            if (budgeted && Stopwatch.GetTimestamp() - startTicks >= budgetTicks)
                break;
        }

        if (st.BuildCursor >= st.Pending.Count)
            Commit(st, scene);
    }

    private static void BuildOneBucket(HlodState st, PendingBucket bucket)
    {
        int estVerts = bucket.TotalVerts;
        int estIdx = bucket.TotalTris * 3;
        if (estVerts <= 0 || estVerts > MaxBucketVerts || estIdx < 3) return;

        EnsureMergedCap(st, estVerts, estIdx);

        int mergedV = 0;
        int mergedI = 0;
        var built = new BuiltBucket
        {
            Cx = bucket.Cx,
            Cy = bucket.Cy,
            TemplateRecipe = bucket.TemplateRecipe,
            IsBorder = bucket.IsBorder,
            Range = -1,
        };

        for (int m = 0; m < bucket.Members.Count; m++)
        {
            MemberCand mc = bucket.Members[m];
            if (!AlloyRenderer.DbSlot(mc.Slot)
                || AlloyRenderer._oDbPart[mc.Slot] != mc.Part
                || AlloyRenderer._oDbRecipe[mc.Slot] != mc.Recipe.Slot
                || !SceneDb.Parts.LiveAt(mc.Part)
                || !DrawRecipe.Live(mc.Recipe))
                continue;

            int srcRange = DrawRecipe.Range(mc.Recipe.Slot);
            if (srcRange < 0 || MeshArena.FormatOf(srcRange) != MeshArena.Fmt.Static) continue;
            if (!MeshArena.Runs(srcRange, 0, out _, out _, out int ni, out _) || ni < 3) continue;

            MeshDef? mesh = DrawRecipe.Mesh(mc.Recipe.Slot);
            int nv = mesh != null ? mesh.Positions.Length : 0;
            if (nv <= 0 || mergedV + nv > MaxBucketVerts) continue;

            EnsureLocalCap(st, nv, ni);
            if (!MeshArena.HostMeshCopy(
                    srcRange,
                    MemoryMarshal.Cast<Vector3, float>(st.LocalPos.AsSpan(0, nv)),
                    MemoryMarshal.Cast<Vector3, float>(st.LocalNrm.AsSpan(0, nv)),
                    MemoryMarshal.Cast<Vector2, float>(st.LocalUv.AsSpan(0, nv)),
                    st.LocalTan.AsSpan(0, nv),
                    st.LocalPaint.AsSpan(0, nv),
                    st.LocalIdx.AsSpan(0, ni),
                    Span<float>.Empty))
                continue;

            EnsureMergedCap(st, mergedV + nv, mergedI + ni);

            Matrix4x4 world = SceneDb.PartWorld[mc.Part];
            Vector3 r0 = new(world.M11, world.M12, world.M13);
            Vector3 r1 = new(world.M21, world.M22, world.M23);
            Vector3 r2 = new(world.M31, world.M32, world.M33);
            Vector3 c0 = Vector3.Cross(r1, r2);
            Vector3 c1 = Vector3.Cross(r2, r0);
            Vector3 c2 = Vector3.Cross(r0, r1);
            float det = Vector3.Dot(r0, c0);
            bool flipWinding = det < 0f;
            if (flipWinding) { c0 = -c0; c1 = -c1; c2 = -c2; }
            bool rotUv = mc.Cos != 1f || mc.Sin != 0f;

            for (int v = 0; v < nv; v++)
            {
                int dst = mergedV + v;
                st.MergedPos[dst] = Vector3.Transform(st.LocalPos[v], world);

                Vector3 ln = st.LocalNrm[v];
                Vector3 wn = ln.X * c0 + ln.Y * c1 + ln.Z * c2;
                float nLenSq = wn.LengthSquared();
                st.MergedNrm[dst] = nLenSq > 1e-12f ? wn * (1f / MathF.Sqrt(nLenSq)) : Vector3.UnitZ;

                Vector2 uv = st.LocalUv[v];
                st.MergedUv[dst] = rotUv
                    ? new Vector2(mc.Cos * uv.X - mc.Sin * uv.Y, mc.Sin * uv.X + mc.Cos * uv.Y)
                    : uv;

                uint tanWord = st.LocalTan[v];
                if (tanWord != 0u)
                {
                    Vector4 tu = MeshArena.UnpackTangent(tanWord);
                    Vector3 aT = new(tu.X, tu.Y, tu.Z);
                    if (rotUv)
                    {
                        Vector3 aB = Vector3.Cross(ln, aT) * tu.W;
                        aT = mc.Cos * aT - mc.Sin * aB;
                    }
                    Vector3 wT = Vector3.TransformNormal(aT, world);
                    st.MergedTan[dst] = MeshArena.PackTangent(new Vector4(wT, flipWinding ? -tu.W : tu.W));
                }
                else
                {
                    st.MergedTan[dst] = 0u;
                }

                st.MergedPaint[dst] = st.LocalPaint[v];
            }

            int baseV = mergedV;
            int t = 0;
            while (t + 2 < ni)
            {
                ushort i0 = st.LocalIdx[t];
                ushort i1 = st.LocalIdx[t + 1];
                ushort i2 = st.LocalIdx[t + 2];
                t += 3;
                if (i0 >= nv || i1 >= nv || i2 >= nv) continue;
                st.MergedIdx[mergedI++] = (ushort)(baseV + i0);
                if (flipWinding)
                {
                    st.MergedIdx[mergedI++] = (ushort)(baseV + i2);
                    st.MergedIdx[mergedI++] = (ushort)(baseV + i1);
                }
                else
                {
                    st.MergedIdx[mergedI++] = (ushort)(baseV + i1);
                    st.MergedIdx[mergedI++] = (ushort)(baseV + i2);
                }
            }

            mergedV += nv;
            built.Members.Add(new MemberRef(mc.Slot, mc.Part, mc.Recipe));
        }

        if (built.Members.Count == 0 || mergedV <= 0 || mergedI < 3) return;

        int mergedTris = mergedI / 3;
        int targetTris = Math.Max(mergedTris / 5, 16);
        if (st.SimpleIdx.Length < mergedI) st.SimpleIdx = new ushort[NextCap(st.SimpleIdx.Length, mergedI)];

        int simpI = MeshOpt.Simplify(
            st.MergedIdx.AsSpan(0, mergedI),
            st.MergedPos.AsSpan(0, mergedV),
            st.MergedUv.AsSpan(0, mergedV),
            targetTris,
            SimplifyError,
            st.SimpleIdx,
            MeshOpt.SimplifyOptions.LockBorder | MeshOpt.SimplifyOptions.ErrorAbsolute);

        bool useSimple = simpI >= 3 && simpI < mergedI && (simpI % 3) == 0;
        if (!useSimple)
            MeshOpt.OptimizeIndices(st.MergedIdx.AsSpan(0, mergedI), st.MergedPos.AsSpan(0, mergedV));
        ReadOnlySpan<ushort> srcIdx = useSimple
            ? st.SimpleIdx.AsSpan(0, simpI)
            : st.MergedIdx.AsSpan(0, mergedI);

        EnsureCompactCap(st, mergedV, srcIdx.Length);
        Array.Fill(st.VertRemap, -1, 0, mergedV);

        int compactV = 0;
        int compactI = 0;
        var bmin = new Vector3(float.MaxValue);
        var bmax = new Vector3(float.MinValue);

        int k = 0;
        while (k + 2 < srcIdx.Length)
        {
            ushort a = srcIdx[k];
            ushort b = srcIdx[k + 1];
            ushort c = srcIdx[k + 2];
            k += 3;
            if (a >= mergedV || b >= mergedV || c >= mergedV || a == b || b == c || a == c) continue;

            st.CompactIdx[compactI++] = RemapVertex(st, a, ref compactV, ref bmin, ref bmax);
            st.CompactIdx[compactI++] = RemapVertex(st, b, ref compactV, ref bmin, ref bmax);
            st.CompactIdx[compactI++] = RemapVertex(st, c, ref compactV, ref bmin, ref bmax);
        }

        if (compactV <= 0 || compactI < 3) return;

        ReadOnlySpan<StaticVertex> vertsSpan = st.CompactVerts.AsSpan(0, compactV);
        ReadOnlySpan<ushort> idxSpan = st.CompactIdx.AsSpan(0, compactI);
        ulong hash = ComputeContentHash(vertsSpan, idxSpan);
        ReadOnlySpan<float> interleaved = MemoryMarshal.Cast<StaticVertex, float>(vertsSpan);

        int range = MeshArena.AcquireRaw(
            hash, MeshArena.Fmt.Static, compactV, interleaved,
            st.CompactIdx, compactI, null, 0, null, 0, bmin, bmax);
        if (range < 0) return;

        built.Range = range;
        built.BMin = bmin;
        built.BMax = bmax;
        built.TrisBefore = mergedTris;
        built.TrisAfter = compactI / 3;
        st.Built.Add(built);
    }

    private static ushort RemapVertex(HlodState st, ushort oldV, ref int compactV, ref Vector3 bmin, ref Vector3 bmax)
    {
        int mapped = st.VertRemap[oldV];
        if (mapped >= 0) return (ushort)mapped;
        int nv = compactV++;
        st.VertRemap[oldV] = nv;
        Vector3 p = st.MergedPos[oldV];
        bmin = Vector3.Min(bmin, p);
        bmax = Vector3.Max(bmax, p);
        st.CompactVerts[nv] = new StaticVertex
        {
            Pos = p,
            Nrm = st.MergedNrm[oldV],
            Uv = st.MergedUv[oldV],
            Chart = Vector2.Zero,
            Tan = st.MergedTan[oldV],
            Paint = st.MergedPaint[oldV],
        };
        return (ushort)nv;
    }

    private static void Commit(HlodState st, DbId scene)
    {
        st.Pending.Clear();
        st.BuildCursor = 0;

        if (st.Built.Count == 0)
        {
            st.Phase = BuildPhase.Idle;
            st.SettledNoWork = true;
            st.BuiltGen = AlloyRenderer.StaticTileSetGen;
            return;
        }

        DbId synthObj = SceneDb.Objects.Alloc();
        if (synthObj.IsNull)
        {
            ReleaseBuiltRanges(st);
            st.Phase = BuildPhase.Idle;
            return;
        }

        int oi = synthObj.Index;
        DbFeed.InitObject(oi);
        SceneDb.ObjKindOf[oi] = ObjKind.Model;
        SceneDb.ObjModel[oi] = null;
        SceneDb.ObjScene[oi] = scene;
        SceneDb.ObjFlags[oi] = ObjFlag.Static | ObjFlag.Tile | ObjFlag.NoShadow;
        SceneDb.ObjVisible[oi] = !st.ProxiesHidden;
        SceneDb.ObjWorld[oi] = Matrix4x4.Identity;
        SceneDb.ObjPos[oi] = Vector3.Zero;
        SceneDb.ObjRot[oi] = Quaternion.Identity;
        SceneDb.ObjScale[oi] = 1f;
        SceneDb.ObjTint[oi] = Vector4.One;
        SceneDb.ObjEmissive[oi] = Vector3.Zero;
        SceneDb.ObjLodShown[oi] = 0;
        SceneDb.ObjPartFirst[oi] = 0;
        SceneDb.ObjPartCount[oi] = 0;

        var chunkLookup = new Dictionary<int, int>(32);
        var unionMin = new Vector3(float.MaxValue);
        var unionMax = new Vector3(float.MinValue);

        int proxiesCommitted = 0;
        int membersCovered = 0;
        int trisBefore = 0;
        int trisAfter = 0;

        for (int bIdx = 0; bIdx < st.Built.Count; bIdx++)
        {
            BuiltBucket b = st.Built[bIdx];
            if (b.Range < 0) continue;

            // Every member baked into this proxy must still be live and untouched, or skip the bucket cleanly.
            bool allAlive = b.Members.Count > 0;
            for (int m = 0; m < b.Members.Count && allAlive; m++)
            {
                MemberRef mr = b.Members[m];
                allAlive = AlloyRenderer.DbSlot(mr.Slot)
                           && !IsProxySlot(mr.Slot)
                           && st.MemberChunk[mr.Slot] < 0
                           && AlloyRenderer._oDbPart[mr.Slot] == mr.Part
                           && AlloyRenderer._oDbRecipe[mr.Slot] == mr.Recipe.Slot
                           && DrawRecipe.Live(mr.Recipe)
                           && SceneDb.Parts.LiveAt(mr.Part)
                           && SceneDb.PartEnabled[mr.Part]
                           && !SceneDb.PartMerged[mr.Part]
                           && SceneDb.PartFade[mr.Part] == 1f
                           && SceneDb.PartReveal[mr.Part] == 1f
                           && SceneDb.PartAlpha[mr.Part] == 1f;
            }
            if (!allAlive)
            {
                MeshArena.Release(b.Range);
                b.Range = -1;
                continue;
            }

            int hlodRecipe = DrawRecipe.InternHlod(DrawRecipe.Live(b.TemplateRecipe) ? b.TemplateRecipe.Slot : -1, b.Range, b.BMin, b.BMax, b.IsBorder);
            if (hlodRecipe < 0)
            {
                MeshArena.Release(b.Range);
                b.Range = -1;
                continue;
            }
            // Ownership of b.Range transferred to hlodRecipe.
            b.Range = -1;
            RecipeId hlodId = DrawRecipe.IdOf(hlodRecipe);

            DbId partId = SceneDb.Parts.Alloc();
            if (partId.IsNull)
            {
                DrawRecipe.RetireDynamic(hlodId);
                continue;
            }

            int pi = partId.Index;
            DbFeed.InitPart(pi);
            SceneDb.PartObj[pi] = synthObj;
            SceneDb.PartKindOf[pi] = PartKind.Mesh;
            SceneDb.PartModel[pi] = null;
            SceneDb.PartMeshDef[pi] = null;
            SceneDb.PartNode[pi] = -1;
            SceneDb.PartParent[pi] = -1;
            SceneDb.PartWorld[pi] = Matrix4x4.Identity;
            SceneDb.PartEnabled[pi] = true;
            SceneDb.PartMerged[pi] = false;
            SceneDb.PartFade[pi] = 1f;
            SceneDb.PartReveal[pi] = 1f;
            SceneDb.PartAlpha[pi] = 1f;
            SceneDb.PartDissolve[pi] = 1f;
            SceneDb.PartSelfIllum[pi] = Vector3.Zero;
            SceneDb.PartLodTree[pi] = 0;
            SceneDb.PartMtl[pi] = default;
            SceneDb.PartTexId.AsSpan(pi * 4, 4).Clear();
            DrawRecipe.Assign(pi, hlodRecipe);

            StandIn(pi, true);
            int proxySlot = AlloyRenderer.DbSeat(pi, hlodRecipe);
            if (proxySlot < 0)
            {
                StandIn(pi, false);
                DrawRecipe.Assign(pi, -1);
                DrawRecipe.RetireDynamic(hlodId);
                SceneDb.Parts.Free(partId);
                continue;
            }

            st.ProxySlots[proxySlot] = true;
            AlloyRenderer.DbStage(proxySlot);
            float proxyTag = CullPass.EncodeHlod(b.Cx, b.Cy, CullPass.HlodProxy);
            AlloyRenderer.SetSlotHlod(proxySlot, proxyTag);

            int chunkKey = RustHost.P17DbHlodChunkKeyPack(b.Cx, b.Cy);
            if (!chunkLookup.TryGetValue(chunkKey, out int chunkIdx))
            {
                chunkIdx = st.Chunks.Count;
                st.Chunks.Add(new CommittedChunk { Cx = b.Cx, Cy = b.Cy });
                chunkLookup[chunkKey] = chunkIdx;
            }

            CommittedChunk chunk = st.Chunks[chunkIdx];
            var pr = new ProxyRec(partId, proxySlot, hlodId);
            chunk.Proxies.Add(pr);
            st.Proxies.Add(pr);

            float memberTag = CullPass.EncodeHlod(b.Cx, b.Cy, CullPass.HlodMember);
            for (int m = 0; m < b.Members.Count; m++)
            {
                MemberRef mr = b.Members[m];
                AlloyRenderer.SetSlotHlod(mr.Slot, memberTag);
                st.MemberChunk[mr.Slot] = chunkIdx;
                chunk.Members.Add(mr);
                st.AllMembers.Add(mr);
            }

            unionMin = Vector3.Min(unionMin, b.BMin);
            unionMax = Vector3.Max(unionMax, b.BMax);
            proxiesCommitted++;
            membersCovered += b.Members.Count;
            trisBefore += b.TrisBefore;
            trisAfter += b.TrisAfter;
        }

        st.Built.Clear();

        if (proxiesCommitted == 0)
        {
            SceneDb.Objects.Free(synthObj);
            st.SynthObj = default;
            st.Phase = BuildPhase.Idle;
            st.SettledNoWork = true;
            st.BuiltGen = AlloyRenderer.StaticTileSetGen;
            return;
        }

        Vector3 uCenter = (unionMin + unionMax) * 0.5f;
        float uRad = MathF.Max(0.5f * (unionMax - unionMin).Length(), 1f);
        SceneDb.ObjSphere[oi] = new Vector4(uCenter, uRad);

        AlloyRenderer.DbOrder();

        st.SynthObj = synthObj;
        st.Committed = true;
        st.Dirty = false;
        st.SettledNoWork = false;
        st.Phase = BuildPhase.Committed;
        // Record StaticTileSetGen AFTER seating our own proxies so our commit does not trigger a rebuild.
        st.BuiltGen = AlloyRenderer.StaticTileSetGen;
        st.LastPartClock = SceneDb.Parts.MarkClock;
        st.LastTileClock = SceneDb.Tiles.MarkClock;
        st.LastReclassSlots = AlloyRenderer.DbReclassSlots;
        st.LastChunks = st.Chunks.Count;
        st.LastProxies = proxiesCommitted;
        st.LastMembers = membersCovered;
        st.LastTrisBefore = trisBefore;
        st.LastTrisAfter = trisAfter;

        AlloyRenderer._log?.Info(
            $"TileHlod: built {st.Chunks.Count} chunk(s), {proxiesCommitted} proxy draw(s) covering "
            + $"{membersCovered} tile part(s) ({trisBefore} -> {trisAfter} tris)");
    }

    private static ulong ComputeContentHash(ReadOnlySpan<StaticVertex> verts, ReadOnlySpan<ushort> idx)
    {
        const ulong FnvPrime = 1099511628211UL;
        ulong h = 14695981039346656037UL ^ HlodHashSalt;
        h = (h ^ (ulong)(uint)verts.Length) * FnvPrime;
        h = (h ^ (ulong)(uint)idx.Length) * FnvPrime;
        ReadOnlySpan<uint> words = MemoryMarshal.Cast<StaticVertex, uint>(verts);
        for (int i = 0; i < words.Length; i++)
            h = (h ^ words[i]) * FnvPrime;
        for (int i = 0; i < idx.Length; i++)
            h = (h ^ idx[i]) * FnvPrime;
        return h;
    }

    private static bool SameParams(in ParamRow a, in ParamRow b)
        => a.Specularity == b.Specularity
           && a.Roughness == b.Roughness
           && a.Metallicness == b.Metallicness
           && a.SlotFlags == b.SlotFlags
           && a.CustomR == b.CustomR
           && a.CustomG == b.CustomG
           && a.CustomB == b.CustomB
           && a.CustomDeclared == b.CustomDeclared
           && a.Ext.Ext0 == b.Ext.Ext0
           && a.Ext.Ext1 == b.Ext.Ext1
           && a.Ext.Ext2 == b.Ext.Ext2
           && a.DisplacementOffset == b.DisplacementOffset
           && a.DisplacementMultiplier == b.DisplacementMultiplier
           && a.Glass == b.Glass
           && a.GlassColour == b.GlassColour
           && a.Pane == b.Pane
           && a.Backing == b.Backing
           && a.BackingGlow == b.BackingGlow
           && a.Body == b.Body;

    private static void AddParamHash(ref HashCode h, in ParamRow p)
    {
        h.Add(p.Specularity);
        h.Add(p.Roughness);
        h.Add(p.Metallicness);
        h.Add(p.SlotFlags);
        h.Add(p.CustomR);
        h.Add(p.CustomG);
        h.Add(p.CustomB);
        h.Add(p.CustomDeclared);
        h.Add(p.Ext.Ext0);
        h.Add(p.Ext.Ext1);
        h.Add(p.Ext.Ext2);
        h.Add(p.DisplacementOffset);
        h.Add(p.DisplacementMultiplier);
        h.Add(p.Glass);
        h.Add(p.GlassColour);
        h.Add(p.Pane);
        h.Add(p.Backing);
        h.Add(p.BackingGlow);
        h.Add(p.Body);
    }

    private static int NextCap(int cur, int need)
        => RustHost.P17DbHlodNextCap(cur <= 0 ? 256 : cur, need);

    private static void EnsureLocalCap(HlodState st, int nv, int ni)
    {
        if (st.LocalPos.Length < nv)
        {
            int cap = NextCap(st.LocalPos.Length, nv);
            st.LocalPos = new Vector3[cap];
            st.LocalNrm = new Vector3[cap];
            st.LocalUv = new Vector2[cap];
            st.LocalTan = new uint[cap];
            st.LocalPaint = new uint[cap];
        }
        if (st.LocalIdx.Length < ni)
            st.LocalIdx = new ushort[NextCap(st.LocalIdx.Length, ni)];
    }

    private static void EnsureMergedCap(HlodState st, int nv, int ni)
    {
        if (st.MergedPos.Length < nv)
        {
            int cap = NextCap(st.MergedPos.Length, nv);
            Array.Resize(ref st.MergedPos, cap);
            Array.Resize(ref st.MergedNrm, cap);
            Array.Resize(ref st.MergedUv, cap);
            Array.Resize(ref st.MergedTan, cap);
            Array.Resize(ref st.MergedPaint, cap);
        }
        if (st.MergedIdx.Length < ni)
            Array.Resize(ref st.MergedIdx, NextCap(st.MergedIdx.Length, ni));
    }

    private static void EnsureCompactCap(HlodState st, int maxVerts, int maxIdx)
    {
        if (st.VertRemap.Length < maxVerts)
            st.VertRemap = new int[NextCap(st.VertRemap.Length, maxVerts)];
        if (st.CompactVerts.Length < maxVerts)
            st.CompactVerts = new StaticVertex[NextCap(st.CompactVerts.Length, maxVerts)];
        if (st.CompactIdx.Length < maxIdx)
            st.CompactIdx = new ushort[NextCap(st.CompactIdx.Length, maxIdx)];
    }
}
