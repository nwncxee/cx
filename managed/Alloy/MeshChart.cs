using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The <c>lightmap</c> group: baked static lighting -- the charter, the bake and the
/// loading-screen hold.</summary>
internal static class Lightmap
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<int> Density, Disk, Vram, Window, Near, Tiers, HoldSeconds;
    internal static readonly Knob<float> Gi;
    internal static readonly Knob<bool> Movers, MoverTaps;

    static Lightmap()
    {
        G = KnobGroup.Declare("lightmap", "Graphics", "Lighting", master: "Baked static lighting",
            masterHelp: "Static geometry -- tiles and placeables that never move -- gets its lights baked into a "
                      + "lightmap as the area loads, and the frame stops re-shading them. Off is the live light loop.",
            masterDefault: true, masterTier: Tier.ChatOnly, order: 626, title: "Baked lighting", alloyOnly: true);
        G.Master!.AllowServer();
        G.Status = MeshChart.Describe;
        Density = G.Slider("density", "Lightmap resolution", 2, 32, 1, 8, "px/m", tier: Tier.Advanced,
                           help: "Detail of pre-calculated lighting on walls and floors. Higher makes static light and shadows sharper and re-bakes the area.",
                           changed: LightmapBake.RekeyAll).AllowServer();
        Gi = G.Slider("gi", "Indirect light bounce", 0f, 1f, 0.05f, 0.35f, tier: Tier.Advanced,
                      help: "Strength of soft bounced light and crevice shading in static areas. 0 uses direct light only and re-bakes the area.",
                      changed: LightmapBake.RekeyAll).AllowServer();
        // one page is 48 MiB, so the range is whole pages: 2 to MaxPages
        Vram = G.Slider("vram", "Lightmap memory", 96, 1536, 48, 480, "MiB", tier: Tier.ChatOnly,
                        help: "Video memory the baked lighting holds, whatever the area's size: 4096x4096 pages of 48 MiB, allocated once. At most a quarter of the card is used. Pages farthest from the player make room first; only a window that still overflows bakes at a lower density.");
        Window = G.Slider("window", "Baked radius", 40, 640, 10, 160, "m", tier: Tier.ChatOnly,
                          help: "Metres around the player whose surfaces are baked and kept. Past it a surface uses the live light loop until the player nears, so the memory stays the same however large the area.").AllowServer();
        Near = G.Slider("near", "Full-density radius", 10, 200, 5, 40, "m", tier: Tier.ChatOnly,
                        help: "Metres from the player baked at the full density; each tier out doubles the radius and halves the density. The last tier covers the whole area and bakes first.").AllowServer();
        Tiers = G.Slider("tiers", "Density tiers", 1, LightmapBake.MaxTiers, 1, 3, tier: Tier.ChatOnly,
                         help: "Density steps between the player and the far area: 1 bakes everything at the full density, 3 is full / half / quarter. A change re-bakes the area.",
                         changed: LightmapBake.RekeyAll).AllowServer();
        HoldSeconds = G.Slider("hold", "Loading hold", 0, 40, 1, 3, "s", Tier.ChatOnly,
                               help: "Maximum seconds CX keeps a loading screen drawn over a new area while its baked lighting lands. It is a picture only: the server and the game go on as usual underneath, and any key or click lifts it (the bake finishes in the background). 0 disables it.");
        Movers = G.Toggle("movers", "Creature shadows on baked ground", true, Tier.Advanced,
                          help: "Lets characters and creatures cast shadows from static lamps onto baked floors and walls. Turn off to improve frame rate.").AllowServer();
        MoverTaps = G.Toggle("movertaps", "movertaps", true, Tier.ChatOnly,
                             help: "Diagnostic: 0 keeps creature-hot baked lights in the light loop (the ray test) but skips their light body and shadow reads, so /alloy bench splits the creature-shadow cost.");
        // 2048: a smaller budget prunes the live files of the area being walked
        Disk = G.Slider("disk", "Chart cache size", 64, 8192, 64, 2048, "MiB", tier: Tier.ChatOnly,
                        help: "Disk the chart and bake caches may hold; the oldest files go first. One area's lightmap is roughly 500 MiB.");
    }
}

/// <summary>
/// The charter: every static mesh gets a lightmap UV chart, cut by the vendored xatlas on a background worker and
/// cached on disk by mesh CONTENT, so the second load of an area is a file read. A chart splits vertices at every
/// seam, so the worker emits the WHOLE mesh -- pos, normal, UV, chart UV -- as a <see cref="CX.Alloy.Db.MeshArena"/>
/// range with its chart lane filled; a mesh with no chart keeps drawing its own range, unlit by the bake.
/// </summary>
internal static unsafe partial class MeshChart
{
    /// <summary>The mesh atlas's own density: charts are cut once at unit scale and the per-instance record
    /// folds the density knob and the transform in at bake time. Chart UVs are in these
    /// texel units; changing this invalidates every chart file (see <see cref="LedgerVersion"/>).</summary>
    internal const float AtlasTexelsPerUnit = 8f;
    /// <summary>Texels xatlas leaves between charts inside the mesh atlas: a two-texel gutter.</summary>
    internal const uint Padding = 2;
    /// <summary>Widest rebased extent, in atlas texels, a mesh may have on any axis: 1024 m, three times a
    /// 32x32-tile area. xatlas's chart images grow with it; native/cxatlas.cpp holds the same cap.</summary>
    internal const double MaxExtentTexels = 8192;
    /// <summary>Most surface, in atlas texels, one mesh may chart: 2^25, about 724 m square. Bounds the many
    /// moderately large triangles the extent cap lets through; native/cxatlas.cpp holds the same cap.</summary>
    internal const double MaxSurfaceTexels = 1 << 25;
    /// <summary>Floats per arena vertex in <see cref="CX.Alloy.Db.MeshArena.Fmt.Static"/>. Taken from the
    /// arena rather than restated, because the charted interleave below writes exactly that layout -- which is
    /// why a charted mesh needs no format of its own.</summary>
    internal static int Stride => CX.Alloy.Db.MeshArena.StrideBytes(CX.Alloy.Db.MeshArena.Fmt.Static) / 4;
    /// <summary>Alloy attribute location of the chart UV stream (0/1/2 pos/uv/nrm, 4/5 tangent/paint, 8/9 bones).</summary>
    internal const uint LocChartUv = 3;

    private const int MaxPending = 512;
    /// <summary>xatlas threads: a job is one mesh on its own atlas, so the meshes of an area chart in parallel.
    /// Two cores stay with the game and render threads.</summary>
    private static int Workers => Math.Clamp(Environment.ProcessorCount - 2, 1, 8);
    private const int MaxEntries = 1 << 16;   // the plaza filled 1 << 14 exactly and the rest stayed magenta
    private const int LogCap = 8;

    private static ExtenderLog? _log;

    /// <summary>Why a mesh has no chart. Indexes <see cref="RefusalName"/>; 0 is charted. The first four are
    /// the worker's; <c>Arena</c> is the ceiling; <c>Corners</c> (past <see cref="MeshSimplify.MaxCorners"/>)
    /// is refused at the offer, before any copy; <c>Size</c> is past <see cref="MaxExtentTexels"/> or
    /// <see cref="MaxSurfaceTexels"/>.</summary>
    internal enum Refusal : byte { None, Input, Xatlas, Uncharted, Overflow, Arena, Corners, Size }
    internal static readonly string[] RefusalName = { "none", "input", "xatlas", "uncharted", "overflow", "arena", "corners", "size" };

    /// <summary>One charted mesh: its <see cref="CX.Alloy.Db.MeshArena"/> range (which carries the base vertex
    /// and the three index runs) and the atlas size in texels.</summary>
    private struct Entry : ISlotEntry
    {
        /// <summary>The arena range, -1 for a refused entry. Every holder of one owns a reference to it.</summary>
        internal int Range;
        internal ushort W, H;
        internal ulong Content;
        /// <summary>The mesh's bounds in ITS OWN space (world space for a tile part): the engine's part
        /// bbox is unpopulated on tile parts (min == max), so the bake sizes its light reach from these.</summary>
        internal Vector3 Bmin, Bmax;
        internal bool Done;
        internal Refusal Refused;
        /// <summary>The range's signature at offer time (<c>AlloyRenderer.RangeSig</c>): a pool item the engine
        /// freed and refilled keeps its (slot, item) key, and without this the new tenant drew the OLD mesh
        /// out of the arena -- the floating nonsense after an area change.</summary>
        public ulong Sig { get; set; }
        /// <summary>Charted vertices, for the log line.</summary>
        internal int NV;
    }

    private static readonly SlotJobTable<Job, Entry> _jobs = new(MaxEntries, MaxPending, static j => -j.IdxCount);
    private static Dictionary<long, Entry> _table => _jobs.Entries;

    /// <summary>Bumped by every edit that can change a <see cref="Range"/> answer (file, drop, the
    /// world edge): a <see cref="RangeMemo"/> stamped with an older one re-probes. Starts at 1 so a
    /// zeroed memo is stale.</summary>
    private static int _epoch = 1;

    /// <summary>One caller slot's cached <see cref="Range"/> answer, valid while the table epoch, the key and
    /// the asked LOD all match: the per-part draw skips the dictionary probe and its Entry copy.</summary>
    internal struct RangeMemo
    {
        internal long Key;
        internal nint Off;
        internal int Epoch, Base, Count;
        internal byte Lod, Level;
        internal bool Hit;
    }

    /// <summary>One mesh handed to the worker and back. Input arrays are DENSE: <see cref="Offer"/> remaps
    /// the engine's indices to first-use order, so the content key sees no stale pool bytes and two parts
    /// of one mesh hash the same.</summary>
    internal sealed class Job
    {
        internal long Key;
        internal ulong Sig;
        /// <summary>The arena range it was read from.</summary>
        internal int Range;
        internal ulong AreaEpoch;
        internal ulong Content;
        internal int IdxCount, VertCount;
        internal bool HasNrm, HasUv;
        /// <summary>The source range carried the arena's two packed words (<see cref="Tan"/>,
        /// <see cref="Paint"/>), so the charted copy re-emits them instead of zeroing them.</summary>
        internal bool HasPacked;
        /// <summary>The source range's layout, which the charted copy files back into: a mesh with UV sets 1..3
        /// keeps them (<see cref="UvSets"/>, six floats a vertex) through the chart.</summary>
        internal CX.Alloy.Db.MeshArena.Fmt Format;
        internal float[] UvSets = Array.Empty<float>();
        internal ushort[] Idx = Array.Empty<ushort>();
        internal float[] Pos = Array.Empty<float>(), Nrm = Array.Empty<float>(), Uv = Array.Empty<float>();
        internal uint[] Tan = Array.Empty<uint>(), Paint = Array.Empty<uint>();
        /// <summary>How far each vertex may move in a coarser level, infinite where nothing is near.</summary>
        internal float[] Room = Array.Empty<float>();
        internal bool HasRoom;
        // the charted result
        internal int OutVerts, Out0N, Out1N, Out2N, Charts, Loose;
        /// <summary>The two levels' opacity gains (<see cref="MeshSimplify.LeafGain"/>), read off the runs whether cut or cached.</summary>
        internal byte Gain1, Gain2;
        internal ushort W, H;
        internal ushort[] Xref = Array.Empty<ushort>();
        internal float[] ChartUv = Array.Empty<float>();
        internal ushort[] Out0 = Array.Empty<ushort>(), Out1 = Array.Empty<ushort>(), Out2 = Array.Empty<ushort>();
        internal Vector3[] OutPos = Array.Empty<Vector3>();
        internal Vector2[] OutUv = Array.Empty<Vector2>();
        internal float[] OutRoom = Array.Empty<float>();
        /// <summary>Positions rebased to the mesh's min corner and quantised to <see cref="Grid"/> -- what the
        /// content key and xatlas see. Tile geometry arrives in WORLD space, so without the rebase every placement
        /// of one tile model is its own content; a chart is translation-invariant, so the rebased mesh's chart is
        /// the placed mesh's.</summary>
        internal float[] Local = Array.Empty<float>();
        internal Vector3 Bmin, Bmax;
        internal Refusal Refused;
        internal bool Hit, Stale;
    }

    /// <summary>The interleave scratch one charted mesh is built in before it goes to the arena. Render
    /// thread only, reused: the collect is one mesh at a time.</summary>
    private static float[] _stage = Array.Empty<float>();

    private static int _offered, _hit, _missed, _built, _refused, _stale, _tableFull, _logLeft = LogCap;
    /// <summary>Charted meshes at or past <see cref="MeshLod.MinTris"/>, and those that kept a generated level.</summary>
    private static int _lodBig, _lodKept;
    private static readonly int[] _refusedBy = new int[RefusalName.Length];

    /// <summary>Meshes offered, meshes answered (hit or built), and the difference still on the worker.</summary>
    internal static int Offered => _offered;
    internal static int Done => _hit + _missed + _cancel.Current.Withdrawn;
    internal static int InFlight => _offered - Done;

    [AreaState]
    private struct CancelState
    {
        public int Withdrawn;
    }
    private static readonly AreaSlot<CancelState> _cancel = new();
    /// <summary>A mesh refused before the worker ever saw it: counted, so the period line's refused total
    /// names every static mesh that has no chart, not only the ones that reached xatlas.</summary>
    internal static void Skip(Refusal why) { _refused++; _refusedBy[(int)why]++; }
    private static long _drawn;

    /// <summary>Is a charted range available to pick this frame? False leaves every draw on its own uncharted
    /// arena range -- the stand-down, not a second code path.</summary>
    internal static bool Armed => ArenaResident && Lightmap.G.Master is { V: true };

    /// <summary>Is the arena's static section on the device? False until the first mesh lands in it.</summary>
    internal static bool ArenaResident => CX.Alloy.Db.MeshArena.Resident(CX.Alloy.Db.MeshArena.Fmt.Static);

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        _ = Lightmap.G;
        if (_jobs.Running) return;
        _jobs.Start("cx-chart", Work, Workers);
        log.Info($"MeshChart: {Workers} worker(s) up -- static meshes are charted as they enrol while lightmap.enabled is on");
    }

    internal static long KeyOf(int slot, int item) => SlotJobTable<Job, Entry>.KeyOf(slot, slot == DbSlot ? CX.Alloy.Db.MeshArena.SeatOf(item) : item);

    /// <summary>The slot half of a mesh's chart key, shared by every scene-DB mesh: the item half is the SEAT of its
    /// arena range, so a seat's next mesh takes the entry of the one before (<see cref="Current"/> tells them apart). The
    /// range is an identity the arena already dedups by content, so one range is one distinct mesh and two
    /// instances of it share a chart. Negative, so it can never collide with a real VDO slot index.</summary>
    internal const int DbSlot = -1;

    /// <summary>Offer the arena's unoffered static ranges, a few per frame, from the GAME thread's frame fold.
    /// The draw cannot be the only offer site: the bake's loading-screen hold waits for charts while holding back
    /// the very frames the batch build would offer from, so it would wait out its whole cap. The arena has the
    /// geometry as soon as the area is built, which is the creation edge the offers belong on.</summary>
    internal static void DripDb(int budget)
    {
        if (!_jobs.Running || !Lightmap.G.Master!.V) return;
        for (int n = 0; n < budget; n++)
        {
            if (!HasRoom()) return;
            int range = CX.Alloy.Db.MeshArena.NextOfferable(ref _dripCursor);
            if (range < 0) return;
            OfferDb(range);
        }
    }

    /// <inheritdoc cref="DripDb"/>
    private static int _dripCursor;

    /// <summary>Offer an arena range to the charter, reading its geometry off the arena's own host mirror --
    /// already dense and already interleaved in the layout the chart files back into, so nothing is re-indexed.
    /// False = nothing to do (no room, already charted, skinned or dead). Cold: once per mesh, on the enrolment
    /// path, and it allocates the job's arrays.</summary>
    internal static bool OfferDb(int range)
    {
        if (LightmapBake.NoStaticLights) return false;
        if (!CX.Alloy.Db.MeshArena.HostMeshSize(range, out int nv, out int ni, out ulong content, out uint gen,
                                                out CX.Alloy.Db.MeshArena.Fmt fmt))
            return false;
        // The signature is the content hash and the range's hand-out generation: a recycled range index is a
        // DIFFERENT mesh under the same item, and Wanted re-charts on a signature change.
        ulong sig = CX.Alloy.Db.MeshArena.Sig(content, gen);
        if (!Wanted(DbSlot, range, ni, sig, out _)) return false;
        Job j = _jobs.Rent();
        j.Key = KeyOf(DbSlot, range); j.Range = range; j.Sig = sig;
        j.AreaEpoch = AreaClock.Epoch;
        j.IdxCount = ni; j.HasNrm = true; j.HasUv = true; j.HasPacked = true; j.Format = fmt;
        j.Refused = Refusal.None; j.Hit = false; j.Stale = false;
        j.Out0N = j.Out1N = j.Out2N = 0; j.OutVerts = 0; j.Charts = 0; j.Loose = 0;
        j.Gain1 = j.Gain2 = 0;
        Grow(ref j.Idx, ni);
        if (j.Pos.Length < nv * 3) j.Pos = new float[nv * 3];
        if (j.Nrm.Length < nv * 3) j.Nrm = new float[nv * 3];
        if (j.Uv.Length < nv * 2) j.Uv = new float[nv * 2];
        if (j.Tan.Length < nv) j.Tan = new uint[nv];
        if (j.Paint.Length < nv) j.Paint = new uint[nv];
        if (j.Room.Length < nv) j.Room = new float[nv];
        if (CX.Alloy.Db.MeshArena.CarriesUvSets(fmt) && j.UvSets.Length < nv * 6) j.UvSets = new float[nv * 6];
        if (!CX.Alloy.Db.MeshArena.HostMeshCopy(range, j.Pos, j.Nrm, j.Uv, j.Tan, j.Paint, j.Idx, j.UvSets, j.Room))
        { _jobs.Recycle(j); Skip(Refusal.Input); return false; }
        j.VertCount = nv;
        j.HasRoom = j.Room.AsSpan(0, nv).ContainsAnyExcept(float.PositiveInfinity);
        _offered++;
        CX.Alloy.Db.MeshArena.MarkOffered(range);
        _jobs.Offer(j, j.Key, sig);
        return true;
    }


    /// <summary>Asked before anything is read: a mesh on file, queued or past a budget costs one probe.
    /// <paramref name="later"/> = not now but not refused either: the worker's queue is full (an area's whole
    /// tile set enrols in one walk). The caller MUST re-offer when it drains, or the mesh stays uncharted.</summary>
    internal static bool Wanted(int slot, int item, int idxCount, ulong sig, out bool later)
    {
        later = false;
        if (!_jobs.Running || idxCount < 3 || !Lightmap.G.Master!.V) return false;
        if (_table.TryGetValue(KeyOf(slot, item), out Entry have))
        {
            if (have.Sig == sig) return false;
            _table.Remove(KeyOf(slot, item));   // the item was refilled under the same key: chart the new mesh
            _epoch++;
            Drop(have);
        }
        if (_table.Count >= MaxEntries) { _tableFull++; return false; }
        if (idxCount > MeshSimplify.MaxCorners) { Skip(Refusal.Corners); return false; }
        later = !_jobs.QueueHasRoom;
        return !later;
    }

    /// <summary>Both the loading drip and the draw fallback consult this before locking the queue.
    /// An open census needs its first offer to classify lights, even while SetHash is zero.</summary>
    internal static bool HasRoom() => !LightmapBake.NoStaticLights && _jobs.QueueHasRoom;

    private static void Grow(ref ushort[] a, int n) { if (a.Length < n) a = new ushort[n]; }
    private static void Grow(ref float[] a, int n) { if (a.Length < n) a = new float[n]; }
    private static void Grow(ref Vector3[] a, int n) { if (a.Length < n) a = new Vector3[n]; }
    private static void Grow(ref Vector2[] a, int n) { if (a.Length < n) a = new Vector2[n]; }

    /// <summary>A worker: content key, ledger probe, xatlas on a miss, then the two LOD runs over the charted mesh.
    /// No GL and no engine memory -- everything it reads was copied at the offer, and its only calls out are xatlas
    /// (pure, one single-threaded atlas per mesh, so byte-identical across runs) and the ledger files. Results file
    /// in completion order, which nothing downstream depends on.</summary>
    private static void Work(Job j)
    {
        try { Chart(j); }
        catch (Exception e) { j.Refused = Refusal.Input; _log?.Info($"MeshChart: worker fault -- {e.Message}"); }
    }

    /// <summary>Quantum of <see cref="Job.Local"/>: 1/1024 m, under any texel at the densest knob, coarse
    /// enough that two placements' float rounding lands on one grid point.</summary>
    private const float Grid = 1024f;

    /// <summary>Chart one job in place: the pure step the self-check drives on a fixture too.</summary>
    internal static void Chart(Job j, bool useLedger = true)
    {
        j.Content = ContentKey(j);
        j.Refused = Bounded(j);
        if (j.Refused != Refusal.None) return;
        if (useLedger && LedgerLoad(j, out bool hasLods))
        {
            j.Hit = true;
            Expand(j);
            if (hasLods)
            {
                // A mesh cached with no level may be a leaf-card crown filed before those had levels: the one cut
                // a newer build can still make of it, and a mesh that is no such crown costs one walk of its pieces.
                if (j.Out1N == 0 && j.Out2N == 0 && LeafCut(j)) LedgerSave(j);
                LeafGains(j);
                return;
            }
            MeshOpt.OptimizeIndices(j.Out0.AsSpan(0, j.Out0N), j.OutPos.AsSpan(0, j.OutVerts));
            Simplify(j);
            LeafGains(j);
            LedgerSave(j);
            return;
        }
        j.Refused = Unwrap(j);
        if (j.Refused != Refusal.None) return;
        Expand(j);
        MeshOpt.OptimizeIndices(j.Out0.AsSpan(0, j.Out0N), j.OutPos.AsSpan(0, j.OutVerts));
        Simplify(j);
        LeafGains(j);
        if (useLedger) LedgerSave(j);
    }

    private static bool LeafCut(Job j)
    {
        if (j.Out0N / 3 < MeshLod.MinTris || !MeshLod.On) return false;
        Grow(ref j.Out1, j.Out0N); Grow(ref j.Out2, j.Out0N);
        MeshSimplify.LeafCut(j.Out0.AsSpan(0, j.Out0N), j.OutPos.AsSpan(0, j.OutVerts), j.Out1, out j.Out1N, j.Out2, out j.Out2N);
        return j.Out1N > 0 || j.Out2N > 0;
    }

    private static void LeafGains(Job j)
    {
        ReadOnlySpan<ushort> i0 = j.Out0.AsSpan(0, j.Out0N);
        ReadOnlySpan<Vector3> pos = j.OutPos.AsSpan(0, j.OutVerts);
        j.Gain1 = j.Out1N > 0 ? MeshSimplify.LeafGain(i0, j.Out1.AsSpan(0, j.Out1N), pos) : (byte)0;
        j.Gain2 = j.Out2N > 0 ? MeshSimplify.LeafGain(i0, j.Out2.AsSpan(0, j.Out2N), pos) : (byte)0;
    }

    private static void Rebase(Job j)
    {
        int n = j.VertCount * 3;
        Grow(ref j.Local, n);
        float mx = float.MaxValue, my = float.MaxValue, mz = float.MaxValue;
        float hx = float.MinValue, hy = float.MinValue, hz = float.MinValue;
        for (int i = 0; i < n; i += 3)
        {
            mx = MathF.Min(mx, j.Pos[i]); my = MathF.Min(my, j.Pos[i + 1]); mz = MathF.Min(mz, j.Pos[i + 2]);
            hx = MathF.Max(hx, j.Pos[i]); hy = MathF.Max(hy, j.Pos[i + 1]); hz = MathF.Max(hz, j.Pos[i + 2]);
        }
        j.Bmin = new Vector3(mx, my, mz); j.Bmax = new Vector3(hx, hy, hz);
        for (int i = 0; i < n; i += 3)
        {
            j.Local[i] = MathF.Round((j.Pos[i] - mx) * Grid) / Grid;
            j.Local[i + 1] = MathF.Round((j.Pos[i + 1] - my) * Grid) / Grid;
            j.Local[i + 2] = MathF.Round((j.Pos[i + 2] - mz) * Grid) / Grid;
        }
    }

    /// <summary>Input for a non-finite position, Size past the extent or surface caps, else None. Runs after
    /// <see cref="ContentKey"/> (it reads the rebased <see cref="Job.Local"/>); the cache is not consulted for
    /// a refused mesh, so a file can never bring one back.</summary>
    internal static Refusal Bounded(Job j)
    {
        for (int i = 0; i < j.VertCount * 3; i++)
            if (!float.IsFinite(j.Pos[i])) return Refusal.Input;
        if (((double)j.Bmax.X - j.Bmin.X) * AtlasTexelsPerUnit > MaxExtentTexels
            || ((double)j.Bmax.Y - j.Bmin.Y) * AtlasTexelsPerUnit > MaxExtentTexels
            || ((double)j.Bmax.Z - j.Bmin.Z) * AtlasTexelsPerUnit > MaxExtentTexels)
            return Refusal.Size;
        ReadOnlySpan<Vector3> p = MemoryMarshal.Cast<float, Vector3>(j.Local.AsSpan(0, j.VertCount * 3));
        double area2 = 0;
        for (int t = 0; t + 2 < j.IdxCount; t += 3)
        {
            int a = j.Idx[t], b = j.Idx[t + 1], c = j.Idx[t + 2];
            if (a >= j.VertCount || b >= j.VertCount || c >= j.VertCount) continue;   // xatlas refuses these
            area2 += Vector3.Cross(p[b] - p[a], p[c] - p[a]).Length();
        }
        return area2 * 0.5 * AtlasTexelsPerUnit * AtlasTexelsPerUnit > MaxSurfaceTexels ? Refusal.Size : Refusal.None;
    }

    /// <summary>SHA-256 truncated to 64 bits over the dense mesh: counts, rebased positions, normals, UVs, indices, and the
    /// room of a mesh that has a neighbour. The disk identity.</summary>
    internal static ulong ContentKey(Job j)
    {
        Rebase(j);
        Span<int> hdr = stackalloc int[4] { j.VertCount, j.IdxCount, j.HasNrm ? 1 : 0, j.HasUv ? 1 : 0 };
        bool hasUvSets = CX.Alloy.Db.MeshArena.CarriesUvSets(j.Format);
        var hasher = Sha256.Streamer.Create();
        hasher.Append(MemoryMarshal.AsBytes(hdr));
        hasher.Append(MemoryMarshal.AsBytes(j.Local.AsSpan(0, j.VertCount * 3)));
        if (j.HasNrm) hasher.Append(MemoryMarshal.AsBytes(j.Nrm.AsSpan(0, j.VertCount * 3)));
        if (j.HasUv) hasher.Append(MemoryMarshal.AsBytes(j.Uv.AsSpan(0, j.VertCount * 2)));
        if (hasUvSets) hasher.Append(MemoryMarshal.AsBytes(j.UvSets.AsSpan(0, j.VertCount * 6)));
        hasher.Append(MemoryMarshal.AsBytes(j.Idx.AsSpan(0, j.IdxCount)));
        // the levels in the file are cut by it
        if (j.HasRoom) hasher.Append(MemoryMarshal.AsBytes(j.Room.AsSpan(0, j.VertCount)));
        Span<byte> digest = stackalloc byte[32];
        hasher.Finish(digest);
        return BinaryPrimitives.ReadUInt64LittleEndian(digest);
    }

    /// <summary>The ARENA identity of a charted mesh: <see cref="ContentKey"/> is translation-invariant (the
    /// disk cache shares a chart between translated copies, which is right for UVs), but the arena range holds
    /// ABSOLUTE positions -- keyed on the content alone, a wall segment one storey up in another tile model drew
    /// out of the first one's range, a level too high. The origin it was rebased from goes into the key.</summary>
    internal static ulong PlacedKey(ulong content, Vector3 origin)
    {
        ulong h = content;
        foreach (float f in stackalloc float[3] { origin.X, origin.Y, origin.Z })
        { h ^= BitConverter.SingleToUInt32Bits(f); h *= 1099511628211UL; }
        return h;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ChartOut
    {
        internal void* Atlas; internal float* Uv; internal uint* Xref; internal uint* Index;
        internal uint VertexCount, IndexCount, ChartCount, Width, Height, LooseVerts;
    }

    [DllImport("cxatlas")]
    private static extern int cx_chart(float* pos, float* nrm, float* uv, uint vertCount, ushort* idx, uint idxCount,
                                       float texelsPerUnit, uint padding, ChartOut* result);
    [DllImport("cxatlas")]
    private static extern void cx_chart_free(ChartOut* result);

    /// <summary>xatlas over the job's input; fills Xref/ChartUv/Out0 and the atlas size. Refusal codes are
    /// the shim's, with Overflow for a result past 16-bit indexing.</summary>
    private static Refusal Unwrap(Job j)
    {
        ChartOut r;
        int rc;
        fixed (float* p = j.Local) fixed (float* n = j.Nrm) fixed (float* u = j.Uv) fixed (ushort* ix = j.Idx)
            rc = cx_chart(p, j.HasNrm ? n : null, j.HasUv ? u : null, (uint)j.VertCount, ix, (uint)j.IdxCount,
                          AtlasTexelsPerUnit, Padding, &r);
        if (rc != 0) return rc switch { 1 => Refusal.Input, 2 => Refusal.Xatlas, 4 => Refusal.Overflow, 5 => Refusal.Size, _ => Refusal.Uncharted };
        try
        {
            if (r.VertexCount > 65535 || r.IndexCount != (uint)j.IdxCount || r.Width > 65535 || r.Height > 65535)
                return Refusal.Overflow;
            int nv = (int)r.VertexCount, ni = (int)r.IndexCount;
            Grow(ref j.Xref, nv); Grow(ref j.ChartUv, nv * 2); Grow(ref j.Out0, ni);
            for (int i = 0; i < nv; i++)
            {
                if (r.Xref[i] >= (uint)j.VertCount) return Refusal.Xatlas;
                j.Xref[i] = (ushort)r.Xref[i];
                j.ChartUv[i * 2] = r.Uv[i * 2]; j.ChartUv[i * 2 + 1] = r.Uv[i * 2 + 1];
            }
            for (int i = 0; i < ni; i++)
            {
                if (r.Index[i] >= (uint)nv) return Refusal.Xatlas;
                j.Out0[i] = (ushort)r.Index[i];
            }
            j.OutVerts = nv; j.Out0N = ni; j.W = (ushort)r.Width; j.H = (ushort)r.Height; j.Charts = (int)r.ChartCount; j.Loose = (int)r.LooseVerts;
            return Refusal.None;
        }
        finally { cx_chart_free(&r); }
    }

    /// <summary>The charted vertices' rebased positions (and diffuse UVs and room when present), gathered through the chart's
    /// cross-reference, for the simplifier. Using <see cref="Job.Local"/> keeps generated LOD runs
    /// translation-invariant across placements.</summary>
    private static void Expand(Job j)
    {
        Grow(ref j.OutPos, j.OutVerts);
        ReadOnlySpan<Vector3> src = MemoryMarshal.Cast<float, Vector3>(j.Local.AsSpan(0, j.VertCount * 3));
        for (int i = 0; i < j.OutVerts; i++) j.OutPos[i] = src[j.Xref[i]];
        if (j.HasUv)
        {
            Grow(ref j.OutUv, j.OutVerts);
            ReadOnlySpan<Vector2> srcUv = MemoryMarshal.Cast<float, Vector2>(j.Uv.AsSpan(0, j.VertCount * 2));
            for (int i = 0; i < j.OutVerts; i++) j.OutUv[i] = srcUv[j.Xref[i]];
        }
        if (j.HasRoom)
        {
            Grow(ref j.OutRoom, j.OutVerts);
            for (int i = 0; i < j.OutVerts; i++) j.OutRoom[i] = j.Room[j.Xref[i]];
        }
    }

    /// <summary>MeshLod's two levels over the CHARTED mesh -- simplify runs after the chart, so every level carries
    /// chart UVs -- with MeshLod's targets, error budgets, per-level shift/UV caps and "kept only if it saves enough"
    /// rule. Matched 2-sided chart seams collapse in twin pairs so chart UVs stay crack-free.</summary>
    private static void Simplify(Job j)
    {
        int tris = j.Out0N / 3;
        j.Out1N = j.Out2N = 0;
        if (tris < MeshLod.MinTris) return;
        Grow(ref j.Out1, j.Out0N); Grow(ref j.Out2, j.Out0N);
        ReadOnlySpan<Vector2> uv = j.HasUv ? j.OutUv.AsSpan(0, j.OutVerts) : ReadOnlySpan<Vector2>.Empty;
        ReadOnlySpan<float> room = j.HasRoom ? j.OutRoom.AsSpan(0, j.OutVerts) : ReadOnlySpan<float>.Empty;
        MeshSimplify.CutLodPair(j.Out0.AsSpan(0, j.Out0N), j.OutPos.AsSpan(0, j.OutVerts), uv, room,
                                j.Out1, out j.Out1N, j.Out2, out j.Out2N);
    }

    private static void ReturnOffer(Job j)
    {
        if (!_table.TryGetValue(j.Key, out Entry claim) || claim.Sig != j.Sig || claim.Done) return;
        _table.Remove(j.Key);
        CX.Alloy.Db.MeshArena.ReturnBakeOffer(j.Range, j.Sig);
        _epoch++;
    }

    /// <summary>Collect what the worker finished into the arenas. Inside the frame, once a frame, before
    /// <c>BuildBatches</c>.</summary>
    internal static void Pump()
    {
        if (!_jobs.Running) return;
        // The census can close after the loading drip seeded the queue. Never wait for
        // running workers or discard a resident chart. Only withdraw unclaimed inputs.
        if (InFlight > 0 && LightmapBake.NoStaticLights)
        {
            while (_jobs.TryWithdraw(out Job pending))
            {
                if (pending.AreaEpoch == AreaClock.Epoch)
                {
                    ReturnOffer(pending);
                    _cancel.Current.Withdrawn++;
                }
                _jobs.Recycle(pending);
            }
        }
        while (_jobs.TryTake(out Job j))
        {
            // Revoke already cleared the old counters. A late answer must not satisfy
            // a new claim even if both areas happen to share the exact same mesh.
            if (j.AreaEpoch != AreaClock.Epoch) { _jobs.Recycle(j); continue; }
            var e = new Entry { Done = true, Refused = j.Refused, Content = j.Content, Bmin = j.Bmin, Bmax = j.Bmax, Sig = j.Sig, Range = -1 };
            if (j.Hit) _hit++; else _missed++;
            if (j.Stale) _stale++;
            int lod1 = 0, lod2 = 0;
            if (j.Refused == Refusal.None)
            {
                if (!j.Hit) _built++;
                if (LightmapBake.NoStaticLights)
                {
                    // A completed but uninstalled chart must not leave a permanent range -1.
                    ReturnOffer(j);
                    _jobs.Recycle(j);
                    continue;
                }
                e.Range = FileRange(j);
                if (e.Range < 0) e.Refused = Refusal.Arena;
                else
                {
                    CX.Alloy.Db.MeshArena.Runs(e.Range, 1, out _, out _, out lod1, out _);
                    CX.Alloy.Db.MeshArena.Runs(e.Range, 2, out _, out _, out lod2, out _);
                    if (j.Out0N / 3 >= MeshLod.MinTris) _lodBig++;
                    if (j.Out1N > 0 || j.Out2N > 0) _lodKept++;
                    e.W = j.W; e.H = j.H; e.NV = j.OutVerts;
                }
            }
            if (e.Refused != Refusal.None)
            {
                _refused++; _refusedBy[(int)e.Refused]++;
                if (_logLeft-- > 0)
                    _log?.Info($"MeshChart: REFUSED {RefusalName[(int)e.Refused]} -- mesh {j.IdxCount / 3} tris, {j.VertCount} verts, content {j.Content:x16}");
            }
            else if (_logLeft-- > 0)
                _log?.Info($"MeshChart: mesh {j.IdxCount / 3} tris {j.VertCount} verts -> {j.OutVerts} charted verts, atlas {j.W}x{j.H} ({(j.Hit ? "cache hit" : "built")}), lod {lod1 / 3}/{lod2 / 3}" + (j.Loose > 0 ? $", {j.Loose} loose verts (no face)" : ""));
            if (_jobs.File(j.Key, j.Sig, e)) _epoch++;
            else Drop(e);   // nobody claimed it: the reference goes straight back
            _jobs.Recycle(j);
        }
    }

    /// <summary>Interleave one charted mesh into its source's layout (<see cref="Job.Format"/>) and file it. The
    /// chart UVs are the stream the arena's fourth column exists for; two charted meshes with the same bytes
    /// come back as ONE range, refcounted, like every other mesh in the arena.</summary>
    private static int FileRange(Job j)
    {
        int n = j.OutVerts;
        if (n <= 0 || j.Out0N < 3) return -1;
        int stride = CX.Alloy.Db.MeshArena.StrideBytes(j.Format) / 4;
        if (_stage.Length < n * stride) _stage = new float[Math.Max(n * stride, (1 << 12) * stride)];
        int tanWord = CX.Alloy.Db.MeshArena.TanWord(j.Format);
        int setWord = CX.Alloy.Db.MeshArena.CarriesUvSets(j.Format) ? CX.Alloy.Db.MeshArena.UvSetWord(j.Format) : -1;
        for (int i = 0; i < n; i++)
        {
            int o = i * stride, src = j.Xref[i];
            _stage[o] = j.Pos[src * 3]; _stage[o + 1] = j.Pos[src * 3 + 1]; _stage[o + 2] = j.Pos[src * 3 + 2];
            if (j.HasNrm) { _stage[o + 3] = j.Nrm[src * 3]; _stage[o + 4] = j.Nrm[src * 3 + 1]; _stage[o + 5] = j.Nrm[src * 3 + 2]; }
            else _stage[o + 3] = _stage[o + 4] = _stage[o + 5] = 0f;
            if (j.HasUv) { _stage[o + 6] = j.Uv[src * 2]; _stage[o + 7] = j.Uv[src * 2 + 1]; }
            else _stage[o + 6] = _stage[o + 7] = 0f;
            _stage[o + 8] = j.ChartUv[i * 2]; _stage[o + 9] = j.ChartUv[i * 2 + 1];
            // ...and the arena's two packed words, straight off the source vertex the chart split this one
            // from. A job that never carried them (no packed source) writes the zero tangent -- the lit
            // stage's derivative fallback -- and GL's disabled-attrib black (0, 0, 0, 1) paint default.
            _stage[o + tanWord] = BitConverter.UInt32BitsToSingle(j.HasPacked ? j.Tan[src] : 0u);
            _stage[o + tanWord + 1] = BitConverter.UInt32BitsToSingle(
                j.HasPacked ? j.Paint[src] : CX.Alloy.Db.MeshArena.PaintDefault);
            if (setWord >= 0) j.UvSets.AsSpan(src * 6, 6).CopyTo(_stage.AsSpan(o + setWord, 6));
        }
        return CX.Alloy.Db.MeshArena.AcquireRaw(PlacedKey(j.Content, j.Bmin), j.Format, n,
                                                _stage.AsSpan(0, n * stride),
                                                j.Out0, j.Out0N, j.Out1, j.Out1N, j.Out2, j.Out2N,
                                                j.Bmin, j.Bmax, j.Gain1, j.Gain2);
    }

    /// <summary>Give one entry's arena reference back. The arena frees the range at its own frame edge once
    /// nothing holds it, so a key forgotten here never pulls geometry out from under a draw in flight.</summary>
    private static void Drop(in Entry e)
    {
        if (e.Done && e.Refused == Refusal.None && e.Range >= 0) CX.Alloy.Db.MeshArena.Release(e.Range);
    }

    /// <summary>This mesh's charted range at <paramref name="lod"/> (falling back to the finer level that
    /// exists). False = no chart; the caller draws the mesh's own uncharted range, which it must be able to do.</summary>
    internal static bool Range(int slot, int item, int lod, out int baseVertex, out nint off, out int count, out int level)
    {
        baseVertex = 0; off = 0; count = 0; level = 0;
        if (!ArenaResident || !_table.TryGetValue(KeyOf(slot, item), out Entry e) || !e.Done || e.Refused != Refusal.None
            || !Current(slot, item, in e)) return false;
        return CX.Alloy.Db.MeshArena.Runs(e.Range, lod, out baseVertex, out off, out count, out level);
    }

    /// <summary>The arena range an entry's charted mesh sits in, for its format on Vulkan; -1 = no chart.</summary>
    internal static int RangeOf(int slot, int item)
        => _table.TryGetValue(KeyOf(slot, item), out Entry e) && e.Done && e.Refused == Refusal.None ? e.Range : -1;

    /// <summary>Is a DB entry's chart still of the mesh its arena range holds? The key is the range's SEAT, and an
    /// area hop recycles seats: until the new tenant is re-offered, the old entry would hand its draws the
    /// previous tenant's charted geometry -- a whole roof drawn from another tile's mesh, lightmap on only.</summary>
    private static bool Current(int slot, int item, in Entry e)
        => slot != DbSlot || e.Sig == CX.Alloy.Db.MeshArena.SigOf(item);

    /// <summary><see cref="Range"/> through the caller's <paramref name="m"/>: one probe per (key, LOD) per
    /// table epoch instead of one per call.</summary>
    internal static bool Range(ref RangeMemo m, int slot, int item, int lod, out int baseVertex, out nint off, out int count, out int level)
    {
        if (!ArenaResident) { baseVertex = 0; off = 0; count = 0; level = 0; return false; }
        long key = KeyOf(slot, item);
        // the arena's epoch is part of this one: a free there retires every offset a memo cached
        int epoch = _epoch + CX.Alloy.Db.MeshArena.Epoch;
        if (m.Epoch != epoch || m.Key != key || m.Lod != lod)
        {
            m.Hit = Range(slot, item, lod, out m.Base, out m.Off, out m.Count, out int lvl);
            m.Key = key; m.Epoch = epoch; m.Lod = (byte)lod; m.Level = (byte)lvl;
        }
        baseVertex = m.Base; off = m.Off; count = m.Count; level = m.Level;
        return m.Hit;
    }

    /// <summary>The atlas size a charted mesh's UVs are in, its content key and its own-space bounds, for the
    /// bake. False = not charted (yet, or refused).</summary>
    internal static bool Atlas(int slot, int item, out int w, out int h, out ulong content, out Vector3 bmin, out Vector3 bmax)
    {
        w = h = 0; content = 0; bmin = bmax = default;
        if (!_table.TryGetValue(KeyOf(slot, item), out Entry e) || !e.Done || e.Refused != Refusal.None || e.Range < 0
            || !Current(slot, item, in e)) return false;
        w = e.W; h = e.H; content = e.Content; bmin = e.Bmin; bmax = e.Bmax;
        return true;
    }

    internal static void Drew(int indices) => _drawn += indices / 3;

    /// <summary>A VDO slot was vacated or re-pointed: every range keyed on it names geometry that is no
    /// longer there. Arena bytes stay until <see cref="Revoke"/>.</summary>
    internal static void ForgetSlot(int slot)
    {
        _jobs.ForgetSlot(slot, static e => Drop(e));
        _epoch++;
    }

    /// <summary>The world edge: every (slot, item) key means nothing, and every arena reference those keys
    /// held goes back. The arena itself keeps what OTHER holders still want -- its ranges are keyed on
    /// content, so an area change invalidates nothing in it.</summary>
    internal static void Revoke()
    {
        foreach (var kv in _table) Drop(kv.Value);
        _jobs.Revoke();
        _cancel.Current = default;
        // and the offer marks, or the next area charts nothing: the mark says a range is the charter's already
        CX.Alloy.Db.MeshArena.ClearOfferMarks();
        _epoch++;
        _offered = _hit = _missed = _built = _refused = _stale = _lodBig = _lodKept = 0; Array.Clear(_refusedBy);
        _logLeft = LogCap;
    }

    /// <summary>The context is gone. Nothing to do: the names, the mirrors and the re-upload are the arena's
    /// (<see cref="CX.Alloy.Db.MeshArena.ContextLost"/>, registered on its own pass), and this table holds
    /// range ids, which survive it.</summary>
    internal static void ContextLost() { }

    /// <summary>The <c>lod</c> panel's clause for the charted population, which never reaches <see cref="MeshLod"/>.</summary>
    internal static string LodNote()
        => !Armed ? "" : $"{_hit + _missed - _refused} charted meshes, {_lodBig} of them at least {MeshLod.MinTris} triangles, {_lodKept} simplified";

    internal static string Describe()
        => !_jobs.Running ? "not running"
         : !Lightmap.G.Master!.V ? "Off — every mesh draws from the game's own geometry"
         : $"{_offered} meshes offered: {_hit} charts from cache, {_built} built, {_refused} refused; "
           + CX.Alloy.Db.MeshArena.Describe() + "; " + LightmapBake.Describe();

    /// <summary>One clause of the Alloy period line: charts hit/missed/built/refused, and what drew from them.</summary>
    internal static string Stats(int frames)
    {
        long d = _drawn; _drawn = 0;
        if (_offered == 0 && d == 0) return "";
        if (frames <= 0) frames = 1;
        string why = "";
        for (int k = 1; k < RefusalName.Length; k++) if (_refusedBy[k] > 0) why += $" {RefusalName[k]} {_refusedBy[k]}";
        return $"charts {_hit} hit / {_missed} missed / {_built} built / {_refused} refused{(why.Length > 0 ? " (" + why.Trim() + ")" : "")}"
               + (_tableFull > 0 ? $", {_tableFull} offers PAST THE {MaxEntries}-MESH TABLE" : "")
               + (_stale > 0 ? $", {_stale} stale files replaced" : "")
               + (_cancel.Current.Withdrawn > 0 ? $", {_cancel.Current.Withdrawn} withdrawn without static lights" : "")
               + $", {d / frames} charted tris per frame";
    }
}
