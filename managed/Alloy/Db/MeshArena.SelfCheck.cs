using System;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

public static partial class MeshArena
{
    /// <summary>A freed place while a submit that may still draw it is in flight, and the bytes one load
    /// sends. Oracles: hand-written vertex counts, the places they add up to, and the byte ranges those
    /// places and a static vertex's 48 bytes give.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MeshArena.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        { check.Skip("in a session: the arena holds the world's meshes and no check may reset it"); return; }
        if (!ResetForCheck()) { check.Skip("the arena holds live meshes"); return; }
        try
        {
            HeldInFlight(check);
            check.Expect(ResetForCheck(), "the in-flight example left a mesh held");
            OwnBytesOnly(check);
            RefusedSpanStaysDirty(check);
            PagedMirrorCrossPageAndTrim(check);
        }
        finally { check.Expect(ResetForCheck(), "the upload-span example left a mesh held"); }
        log.Info(check.Ok ? "MeshArena.SelfCheck: passed" : "MeshArena.SelfCheck: FAILED");
    }

    /// <summary>Of three spans the pump sent, the refused middle one is all that is left for the next pump.</summary>
    private static void RefusedSpanStaysDirty(Checker check)
    {
        var d = new Spans();
        d.Add(0, 10); d.Add(20, 30); d.Add(40, 50);
        d.Keep(0, 1);
        d.Cut(1);
        check.Expect(d.Count == 1 && d.At(0) == (20, 30), $"a refused span stays dirty: one span, 20..30 (got {d.Count})");
    }

    /// <summary>Paged mirrors back only occupied pages, read/write cleanly across page boundaries, trim unused tail
    /// pages while keeping one spare page for live data, and regrow cleanly without moving earlier records.</summary>
    private static void PagedMirrorCrossPageAndTrim(Checker check)
    {
        const int Stride = 3;
        const int Shift = 2; // 4 records per page
        var m = new MirrorPages<float>(Stride, Shift);
        // Reserve 16 records (4 pages) but only need 2 records -> only 1 page (4 records) backed.
        m.Ensure(2, 16);
        check.Expect(m.Reserved == 16 * Stride && m.Length == 4 * Stride,
            $"lazy page backing reserves 48 floats and backs 12 (got reserved={m.Reserved}, len={m.Length})");
        // Grow to 15 records -> all 4 pages backed (16 records).
        m.Ensure(15, 16);
        check.Expect(m.Length == 16 * Stride, $"grown mirror backs 48 floats (got {m.Length})");
        // Write 6 records starting at record 2 (straddles pages 0 and 1).
        float[] src = new float[6 * Stride];
        for (int i = 0; i < src.Length; i++) src[i] = i + 1;
        m.Write(2, src);
        float[] dst = new float[src.Length];
        m.Read(2, dst);
        check.Expect(src.AsSpan().SequenceEqual(dst), "cross-page write/read round-trips identically");
        // Trim to 3 live records (page 0): keeps page 0 + 1 spare page (page 1), drops pages 2 and 3.
        int freed = m.TrimTail(3);
        check.Expect(freed == 8 * Stride && m.Length == 8 * Stride && m.Reserved == 16 * Stride,
            $"TrimTail(3) frees 2 tail pages while preserving reservation (freed={freed}, len={m.Length}, res={m.Reserved})");
        // Regrow back to 14 records and verify earlier data survived and new tail is writable.
        m.Ensure(14, 16);
        m.Read(2, dst);
        check.Expect(m.Length == 16 * Stride && src.AsSpan().SequenceEqual(dst),
            "regrow after TrimTail preserves existing records");
        // Trim to 0 live records drops all pages.
        int freedAll = m.TrimTail(0);
        check.Expect(freedAll == 16 * Stride && m.Length == 0 && m.Reserved == 16 * Stride,
            $"TrimTail(0) releases all host pages (freed={freedAll}, len={m.Length})");
    }

    /// <summary>B's place is not handed on while the submit that could still draw it is in flight: D lands
    /// after C instead. Three 1000-vertex meshes land at 0, 1000 and 2000, so the tail is 3000.</summary>
    private static void HeldInFlight(Checker check)
    {
        float[] v = Verts(1000);
        FlightForCheck(7, 6);   // submit 7 is the one being recorded; 6 and below have finished
        int a = Mesh(0xD378_0001, 1000, v), b = Mesh(0xD378_0002, 1000, v), c = Mesh(0xD378_0003, 1000, v);
        check.Expect(PlaceForCheck(a).Base == 0 && PlaceForCheck(b).Base == 1000 && PlaceForCheck(c).Base == 2000,
            $"the three meshes landed at {PlaceForCheck(a).Base}/{PlaceForCheck(b).Base}/{PlaceForCheck(c).Base}, not 0/1000/2000");
        Release(b);
        FrameEdgeForCheck();
        int d = Mesh(0xD378_0004, 800, v);
        check.Expect(PlaceForCheck(d).Base == 3000,
            $"D took vertex {PlaceForCheck(d).Base} while submit 7 may still draw B's 1000..2000 -- it must land at 3000");
        FlightForCheck(8, 7);   // the submit that could have drawn B has finished
        FrameEdgeForCheck();
        int e = Mesh(0xD378_0005, 800, v);
        check.Expect(PlaceForCheck(e).Base == 1000,
            $"E landed at vertex {PlaceForCheck(e).Base}, not in B's place at 1000 once the submit that held it had passed");
        foreach (int r in (int[])[a, c, d, e]) if (r > 0) Release(r);
        FlightForCheck(0, long.MaxValue);
        FrameEdgeForCheck();
    }

    /// <summary>One load sends its own bytes and no others: the fourth 1000-vertex static mesh dirties
    /// vertices 3000..3800 (144,000..182,400 B at 48 B a vertex) and indices 9..12 (18..24 B), and one placed
    /// in a freed gap below them dirties that gap alone.</summary>
    private static void OwnBytesOnly(Checker check)
    {
        float[] v = Verts(1000);
        FlightForCheck(0, long.MaxValue);   // nothing in flight: a freed place is the next mesh's at once
        check.Expect(PendingVertexBytesForCheck(Fmt.Static) == (0, 0L, 0L), "the reset arena has spans pending");
        int a = Mesh(0xE378_0001, 1000, v), b = Mesh(0xE378_0002, 1000, v), c = Mesh(0xE378_0003, 1000, v);
        check.Expect(a > 0 && b > 0 && c > 0, "the three meshes the example loads were refused");
        SentForCheck();
        int d = Mesh(0xE378_0004, 800, v);
        check.Expect(PendingVertexBytesForCheck(Fmt.Static) == (1, 144_000L, 182_400L),
            $"loading D sends {PendingVertexBytesForCheck(Fmt.Static)}, not one span of 144,000..182,400 B");
        check.Expect(PendingIndexBytesForCheck() == (1, 18L, 24L),
            $"loading D sends {PendingIndexBytesForCheck()} of the element arena, not one span of 18..24 B");
        Release(b);
        FrameEdgeForCheck();
        SentForCheck();
        int e = Mesh(0xE378_0005, 800, v);
        check.Expect(PendingVertexBytesForCheck(Fmt.Static) == (1, 48_000L, 86_400L),
            $"loading E into B's gap sends {PendingVertexBytesForCheck(Fmt.Static)}, not one span of 48,000..86,400 B");
        check.Expect(PendingIndexBytesForCheck() == (1, 6L, 12L),
            $"loading E into B's gap sends {PendingIndexBytesForCheck()} of the element arena, not one span of 6..12 B");
        foreach (int r in (int[])[a, c, d, e]) if (r > 0) Release(r);
        FrameEdgeForCheck();
    }
}
