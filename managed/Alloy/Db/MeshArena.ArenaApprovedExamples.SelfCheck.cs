using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

public static partial class MeshArena
{
    /// <summary>Approved-spec: V1 to V3, where a mesh lands and what the arena holds across loads and frees.
    /// Oracles: hand-written vertex counts and the places they add up to.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void ArenaSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MeshArena.ArenaSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        { check.Skip("in a session: the suite's area hops build half a gigabyte of meshes, which a player's boot does not pay for"); return; }
        if (!ResetForCheck()) { check.Skip("the arena holds live meshes: the suite runs in run-demo, not in a session"); return; }
        try
        {
            ReuseGap(check);
            check.Expect(ResetForCheck(), "V1 left a mesh held");
            Hop(check);
            check.Expect(ResetForCheck(), "V2 left a mesh held");
            Full(check);
            check.Expect(ResetForCheck(), "V3 left a mesh held");
            LiveUsageTracking(check);
            check.Expect(ResetForCheck(), "LiveUsageTracking left a mesh held");
            ReclaimEpochGating(check);
        }
        finally
        {
            VertCapOverrideForCheck = null;
            check.Expect(ResetForCheck(), "ReclaimEpochGating left a mesh held");
        }
        log.Info(check.Ok ? "MeshArena.ArenaSelfCheck: passed" : "MeshArena.ArenaSelfCheck: FAILED");
    }

    private static readonly ushort[] Tri = [0, 1, 2];

    /// <summary>A static mesh of <paramref name="nv"/> vertices keyed by <paramref name="content"/>, every vertex the same.</summary>
    private static int Mesh(ulong content, int nv, float[] verts)
        => AcquireRaw(content, Fmt.Static, nv, verts.AsSpan(0, nv * StrideOf[(int)Fmt.Static]), Tri, 3, null, 0, null, 0, Vector3.Zero, Vector3.One);

    private static float[] Verts(int nv) => new float[nv * StrideOf[(int)Fmt.Static]];

    /// <summary>V1: B's gap takes D, A and C stay put; a mesh larger than any gap goes after C. The three
    /// 1000-vertex meshes land at 0, 1000 and 2000, so B's gap is at 1000 and the tail starts at 3000.</summary>
    private static void ReuseGap(Checker check)
    {
        float[] v = Verts(2000);
        int a = Mesh(0xA378_0001, 1000, v), b = Mesh(0xA378_0002, 1000, v), c = Mesh(0xA378_0003, 1000, v);
        check.Expect(PlaceForCheck(a).Base == 0 && PlaceForCheck(b).Base == 1000 && PlaceForCheck(c).Base == 2000,
            $"V1: the three meshes landed at {PlaceForCheck(a).Base}/{PlaceForCheck(b).Base}/{PlaceForCheck(c).Base}, not at 0/1000/2000");
        Release(b);
        FrameEdgeForCheck();
        int d = Mesh(0xA378_0004, 800, v);
        check.Expect(PlaceForCheck(d).Base == 1000, $"V1: D landed at vertex {PlaceForCheck(d).Base}, not in B's place at 1000");
        check.Expect(PlaceForCheck(a).Base == 0 && PlaceForCheck(c).Base == 2000, "V1: A or C moved when D was loaded");
        int e = Mesh(0xA378_0005, 2000, v);
        check.Expect(PlaceForCheck(e).Base == 3000, $"V1: a mesh larger than any gap landed at {PlaceForCheck(e).Base}, not after C's end at 3000");
        foreach (int r in (int[])[a, c, d, e]) if (r > 0) Release(r);
        FrameEdgeForCheck();
    }

    /// <summary>V2: a 3-million-vertex area left for another of the same size holds one area; going back, the
    /// same. Oracle: 60 x 50,000 vertices at 48 B a static vertex, plus 60 runs of three 2-byte indices.</summary>
    private static void Hop(Checker check)
    {
        const int Meshes = 60, Each = 50_000;
        const long Area = (long)Meshes * Each * 48 + (long)Meshes * 3 * 2;
        float[] v = Verts(Each);
        var held = new int[Meshes];
        void Load(ulong salt)
        {
            for (int i = 0; i < Meshes; i++) held[i] = Mesh(salt + (ulong)i, Each, v);
        }
        void Leave()
        {
            foreach (int r in held) if (r > 0) Release(r);
            FrameEdgeForCheck();
        }
        Load(0xB378_0000);
        check.Expect(PlacedBytes == Area, $"V2: one area holds {PlacedBytes} bytes, not the {Area} its vertices and indices add up to");
        Leave();
        Load(0xB378_1000);
        check.Expect(PlacedBytes == Area, $"V2: the second area holds {PlacedBytes} bytes against one area's {Area}");
        Leave();
        Load(0xB378_0000);
        check.Expect(PlacedBytes == Area, $"V2: returning to the first area holds {PlacedBytes} bytes, not one area's {Area}");
        Leave();
    }

    /// <summary>V3: a full arena refuses a mesh and counts it section-full; once a mesh is freed, one that fits its gap loads.</summary>
    private static void Full(Checker check)
    {
        VertCapOverrideForCheck = 1 << 23;
        check.Expect(ResetForCheck(), "V3: reset with 8M cap override failed");
        try
        {
            const int Each = 65_536, Meshes = 128;
            float[] v = Verts(Each);
            var held = new int[Meshes];
            for (int i = 0; i < Meshes; i++) held[i] = Mesh(0xC378_0000 + (ulong)i, Each, v);
            check.Expect(Array.TrueForAll(held, r => r > 0), "V3: the arena refused a mesh before 8M vertices were held");
            int over = Mesh(0xC378_1000, 1000, v);
            check.Expect(over <= 0, "V3: a full arena loaded a mesh that does not fit");
            check.Expect(Stats(1).Contains("section-full", StringComparison.Ordinal), "V3: the period line does not count the refusal as section-full");
            Release(held[17]);
            FrameEdgeForCheck();
            int fits = Mesh(0xC378_1001, 1000, v);
            check.Expect(fits > 0, "V3: a mesh that fits a freed gap in a full arena was refused");
            foreach (int r in held) if (r > 0 && r != held[17]) Release(r);
            foreach (int r in (int[])[over, fits]) if (r > 0) Release(r);
            FrameEdgeForCheck();
        }
        finally
        {
            VertCapOverrideForCheck = null;
        }
    }

    /// <summary>Live vertex/index tracking matches exact 0↔1 refcount transitions across acquire, dedup AddRef,
    /// release to zero, and resurrection before DrainFrees.</summary>
    private static void LiveUsageTracking(Checker check)
    {
        float[] v = Verts(1000);
        int a = Mesh(0xD378_0001, 1000, v);
        (long i1, long v1) = LiveUsageForCheck(Fmt.Static);
        check.Expect(a > 0 && i1 == 3 && v1 == 1000 && !Short(16) && !AboveShare(2),
                     $"LiveUsageTracking: initial acquire recorded ({i1} indices, {v1} verts), expected (3, 1000)");
        AddRef(a);
        (long i2, long v2) = LiveUsageForCheck(Fmt.Static);
        check.Expect(i2 == 3 && v2 == 1000, "LiveUsageTracking: AddRef on a live range double-counted live elements");
        Release(a);
        (long i3, long v3) = LiveUsageForCheck(Fmt.Static);
        check.Expect(i3 == 3 && v3 == 1000, "LiveUsageTracking: releasing 2->1 subtracted live elements early");
        Release(a);
        (long i4, long v4) = LiveUsageForCheck(Fmt.Static);
        check.Expect(i4 == 0 && v4 == 0, "LiveUsageTracking: releasing 1->0 did not subtract live elements synchronously");
        AddRef(a);
        (long i5, long v5) = LiveUsageForCheck(Fmt.Static);
        check.Expect(i5 == 3 && v5 == 1000, "LiveUsageTracking: resurrecting 0->1 before DrainFrees did not restore live elements");
        Release(a);
        FrameEdgeForCheck();
        (long i6, long v6) = LiveUsageForCheck(Fmt.Static);
        check.Expect(i6 == 0 && v6 == 0, "LiveUsageTracking: live usage did not stay zero after DrainFrees");

        // Dynamic range resurrection (0->1 via AcquireDynamic before DrainFrees) must restore live counters too.
        var dynMesh = new CX.Alloy.Mdl.MeshDef
        {
            Positions = [Vector3.Zero, Vector3.UnitX, Vector3.UnitY],
            Indices = [0, 1, 2],
        };
        const ulong dynKey = 0xD378_9001; // not-an-offset: synthetic dynamic mesh content key
        int d1 = AcquireDynamic(dynMesh, dynKey);
        (long di1, long dv1) = LiveUsageForCheck(Fmt.Static);
        check.Expect(d1 > 0 && di1 == 3 && dv1 == 3,
                     $"LiveUsageTracking: AcquireDynamic recorded ({di1}, {dv1}), expected (3, 3)");
        Release(d1);
        (long di2, long dv2) = LiveUsageForCheck(Fmt.Static);
        check.Expect(di2 == 0 && dv2 == 0, "LiveUsageTracking: dynamic release 1->0 did not subtract live elements");
        int d2 = AcquireDynamic(dynMesh, dynKey);
        (long di3, long dv3) = LiveUsageForCheck(Fmt.Static);
        check.Expect(d2 == d1 && di3 == 3 && dv3 == 3,
                     "LiveUsageTracking: dynamic AcquireDynamic resurrection 0->1 did not restore live elements");
        Release(d2);
        FrameEdgeForCheck();
        (long di4, long dv4) = LiveUsageForCheck(Fmt.Static);
        check.Expect(di4 == 0 && dv4 == 0, "LiveUsageTracking: dynamic live usage did not return to zero after DrainFrees");
    }

    /// <summary>ReclaimEpoch only advances when freed ranges return to a block: unrelated acquires keep a refused
    /// mesh stamped on the same reclaim epoch so DrawRecipe.Pump never thrashes on section-full.</summary>
    private static void ReclaimEpochGating(Checker check)
    {
        VertCapOverrideForCheck = 2048;
        check.Expect(ResetForCheck(), "ReclaimEpochGating: reset with small cap failed");
        try
        {
            int re0 = ReclaimEpoch;
            float[] v = Verts(1024);
            int a = Mesh(0xE378_0001, 1024, v);
            int b = Mesh(0xE378_0002, 1020, v);
            check.Expect(a > 0 && b > 0 && ReclaimEpoch == re0,
                         "ReclaimEpochGating: acquiring ranges must not advance ReclaimEpoch");
            var big = new CX.Alloy.Mdl.MeshDef
            {
                Positions = new Vector3[16],
                Indices = [0, 1, 2],
            };
            int fail1 = Acquire(big);
            int secAfter1 = _refusedBy[(int)Refusal.Section];
            int againAfter1 = _refusedBy[(int)Refusal.Again];
            // An unrelated small range fits into the remaining 4 vertices and bumps Epoch, NOT ReclaimEpoch.
            int tiny = Mesh(0xE378_0003, 4, v);
            check.Expect(tiny > 0 && ReclaimEpoch == re0,
                         "ReclaimEpochGating: unrelated acquire advanced ReclaimEpoch");
            int fail2 = Acquire(big);
            check.Expect(fail1 < 0 && fail2 < 0
                         && _refusedBy[(int)Refusal.Section] == secAfter1
                         && _refusedBy[(int)Refusal.Again] == againAfter1 + 1,
                         "ReclaimEpochGating: refused mesh re-hashed instead of returning Again after unrelated acquire");
            Release(b);
            ReclaimAtEdge();
            check.Expect(ReclaimEpoch > re0, "ReclaimEpochGating: ReclaimAtEdge did not advance ReclaimEpoch");
            int ok = Acquire(big);
            check.Expect(ok > 0, "ReclaimEpochGating: refused mesh did not acquire after space was reclaimed");
            Release(a);
            Release(tiny);
            Release(ok);
            ReclaimAtEdge();
        }
        finally
        {
            VertCapOverrideForCheck = null;
        }
    }
}
