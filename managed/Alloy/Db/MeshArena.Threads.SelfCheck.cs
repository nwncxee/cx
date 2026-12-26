using System;
using System.Collections.Generic;
using System.Numerics;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class MeshArena
{
    /// <summary>How long a check here waits for another thread before it calls it stuck.</summary>
    private const int StuckMs = 20_000;

    /// <summary>What crosses threads: a row read while it is written, and levels cut on the arena's own threads. Oracles:
    /// hand-written places and counts. No wait here is without an end, and the threads it starts keep no process alive.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void ThreadsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MeshArena.ThreadsSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        { check.Skip("in a session: the arena holds the world's meshes and no check may reset it"); return; }
        if (!ResetForCheck()) { check.Skip("the arena holds live meshes"); return; }
        ExtenderLog? was = Log;
        Log = null;
        try
        {
            ReadsWaitForTheWrite(check);
            check.Expect(ResetForCheck(), "the row example left a mesh held");
            LevelsComeFromThreads(check);
            FailedCutLeavesNothing(check);
        }
        finally
        {
            LodOnThreadsForCheck(false);
            check.Expect(ResetForCheck(), "the level example left a mesh held");
            Log = was;
        }
        log.Info(check.Ok ? "MeshArena.ThreadsSelfCheck: passed" : "MeshArena.ThreadsSelfCheck: FAILED");
    }

    /// <summary>A row is held in the middle of a write, with another mesh's words in it, first under the range's own id and
    /// then under another's. Each read begun meanwhile answers after the write, and with the row's true words. The mesh
    /// lies past one of 10 vertices and 3 indices: its vertices at 10, its runs of 12, 6 and 3 at 3, 15 and 21.</summary>
    private static void ReadsWaitForTheWrite(Checker check)
    {
        ushort[] i0 = [0, 1, 2, 1, 2, 3, 2, 3, 4, 3, 4, 5], i1 = [0, 1, 2, 3, 4, 5], i2 = [0, 1, 2];
        int before = AcquireRaw(0xF378_0001, Fmt.StaticUv, 10, new float[10 * StrideOf(Fmt.StaticUv)], Tri, 3, null, 0, null, 0, Vector3.Zero, Vector3.One);
        int r = AcquireRaw(0xF378_0002, Fmt.StaticUv, 10, new float[10 * StrideOf(Fmt.StaticUv)], i0, 12, i1, 6, i2, 3, new(1, 2, 3), new(3, 4, 5));
        FakeResidentForCheck(Fmt.StaticUv);
        string sig = $"{WordsForCheck(r).Sig:x}";
        (string Name, Func<string> Read, string Wanted)[] reads =
        [
            ("FormatOf", () => $"{FormatOf(r)}", "StaticUv"),
            ("SigOf", () => $"{SigOf(r):x}", sig),
            ("Runs", () => $"{Runs(r, 2, out int at, out nint off, out int n, out int level)} {at} {off} {n} {level}", "True 10 42 3 2"),
            ("Draw", () => $"{Draw(r, 1, out int at, out nint off, out int n, out int level)} {at} {off} {n} {level}", "True 10 30 6 1"),
            ("LeafLevels", () => $"{LeafLevels(r, out nint o1, out int n1, out byte g1, out nint o2, out int n2, out byte g2)} {o1} {n1} {g1} {o2} {n2} {g2}", "True 30 6 0 42 3 0"),
            ("Bounds", () => Bounds(r, out Vector3 lo, out Vector3 hi, out Vector3 mid, out _) ? $"{lo.X} {hi.Y} {mid.Z}" : "none", "1 4 4"),
        ];
        foreach (var (name, read, wanted) in reads)
            check.Expect(read() == wanted, $"{name} says {read()} of a row nobody writes, not {wanted}");
        foreach (uint tenant in (uint[])[(uint)r, (uint)before])
        {
            var got = new string?[reads.Length];
            var on = new Thread[reads.Length];
            Row* row = RowOf(r);
            Row whole = *row;
            uint seq = whole.Hot.Seq;
            Volatile.Write(ref row->Hot.Seq, seq + 1);
            try
            {
                Hot other = whole.Hot;
                (other.Seq, other.Id, other.Format, other.Sig) = (seq + 1, tenant, Fmt.Skinned, 77);
                (other.Base, other.Cnt0, other.Cnt1, other.Cnt2, other.First0, other.First1, other.First2) = (70, 71, 72, 73, 74, 75, 76);
                row->Hot = other;
                row->Bound = new Bound { Min = new(70), Max = new(71), Center = new(72), Radius = 73 };
                for (int k = 0; k < reads.Length; k++)
                {
                    int me = k;
                    on[k] = new Thread(() => Volatile.Write(ref got[me], reads[me].Read())) { IsBackground = true };
                    on[k].Start();
                }
                BlockingWait.Sleep(50, "a self-check: the reads it began must still wait");
                for (int k = 0; k < reads.Length; k++)
                    check.Expect(Volatile.Read(ref got[k]) == null, $"{reads[k].Name} says {got[k]} in the middle of a write");
            }
            finally
            {
                Hot back = whole.Hot;
                back.Seq = seq + 1;
                row->Hot = back;
                row->Bound = whole.Bound;
                Volatile.Write(ref row->Hot.Seq, seq + 2);
            }
            for (int k = 0; k < reads.Length; k++)
                check.Expect(on[k].Join(StuckMs) && got[k] == reads[k].Wanted, $"{reads[k].Name} says {got[k] ?? "nothing"} after a write, not {reads[k].Wanted}");
        }
        Release(before); Release(r);
        FrameEdgeForCheck();
    }

    /// <summary>Four sheets of 8 x 8 cells, 128 triangles, loaded as a session loads them: each draws in full at once, and
    /// both levels come with a later pump, fewer triangles in each, with nobody else to cut them.</summary>
    private static void LevelsComeFromThreads(Checker check)
    {
        LodOnThreadsForCheck(true);
        var waits = new List<int>();
        var all = new List<int>();
        for (int k = 1; k <= 4; k++) all.Add(Acquire(FlatSheet(k)));
        waits.AddRange(all);
        for (long end = Environment.TickCount64 + StuckMs; waits.Count > 0 && Environment.TickCount64 < end;)
        {
            PumpOn(null);
            waits.RemoveAll(r => Levels(r, out _, out int n1, out _, out int n2) && n1 is > 0 and < 384 && n2 > 0 && n2 < n1);
            if (waits.Count > 0) BlockingWait.Sleep(2, "a self-check: the arena's threads cut the levels");
        }
        check.Expect(waits.Count == 0, $"{waits.Count} of 4 meshes had no levels after {StuckMs / 1000} s: no thread cuts them");
        LodOnThreadsForCheck(false);
        foreach (int r in all) if (r > 0) Release(r);
        FrameEdgeForCheck();
    }

    private static MeshDef FlatSheet(int z)
    {
        var m = new MeshDef { Positions = new Vector3[81], Indices = new uint[384] };
        for (int v = 0; v < 81; v++) m.Positions.Own[v] = new Vector3(v % 9, v / 9, z);
        for (int cell = 0; cell < 64; cell++)
        {
            uint v = (uint)(cell / 8 * 9 + cell % 8);
            ((uint[])[v, v + 1, v + 9, v + 1, v + 10, v + 9]).CopyTo(m.Indices.Own[(cell * 6)..]);
        }
        return m;
    }

    /// <summary>A cut that throws, here on a length below zero, leaves no level behind, whatever was in the answer.</summary>
    private static void FailedCutLeavesNothing(Checker check)
    {
        ushort* idx = stackalloc ushort[MeshLod.MinTris * 3], runs = stackalloc ushort[MeshLod.MinTris * 3];
        Vector3 at = default;
        var left = new CutSizes { N1 = 7, N2 = 8, G1 = 9, G2 = 10 };
        delegate* unmanaged[Cdecl]<ushort*, int, Vector3*, int, Vector2*, int, float*, int, ushort*, ushort*, CutSizes*, void> cut = &CutLevels;
        cut(idx, MeshLod.MinTris * 3, &at, 1, null, -1, null, 0, runs, runs, &left);
        check.Expect(left is { N1: 0, N2: 0, G1: 0, G2: 0 }, $"a cut that failed says {left.N1} and {left.N2} indices, gains {left.G1} and {left.G2}");
    }
}
