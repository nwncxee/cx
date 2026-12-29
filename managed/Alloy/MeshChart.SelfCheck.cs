using System;
using System.IO;
using System.IO.Compression;
using System.Threading;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>Headless: the charter over two fixtures and the ledger's round trip. A subdivided cube (every
/// triangle charted, no overlap, one chart per planar face, byte-identical across runs) and one real curved
/// placeable -- <c>plc_x0_jar</c>'s <c>jar_base</c> trimesh, extracted offline and embedded gzipped as
/// <c>Alloy/ChartFixture.bin.gz</c> (verts, indices, positions, normals, ushort indices).</summary>
internal static partial class MeshChart
{
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var cube = Cube(4);
        Chart(cube, useLedger: false);
        check.Expect(cube.Refused == Refusal.None, $"the cube was refused ({RefusalName[(int)cube.Refused]})");
        if (cube.Refused == Refusal.None)
        {
            check.Expect(cube.Out0N == cube.IdxCount, "the cube lost triangles in the chart");
            check.Expect(cube.Out1N > 0 && cube.Out1N < cube.Out0N && cube.Out2N > 0 && cube.Out2N < cube.Out1N,
              $"a 192-tri charted cube did not produce both LOD runs ({cube.Out1N / 3}/{cube.Out2N / 3} of {cube.Out0N / 3} tris)");
            check.Expect(ValidRun(cube.Out1, cube.Out1N, cube.OutVerts) && ValidRun(cube.Out2, cube.Out2N, cube.OutVerts),
              "the cube's LOD runs contain an out-of-range or degenerate triangle");
            check.Expect(cube.Charts == 6, $"a cube's six planar faces are {cube.Charts} charts, not six");
            check.Expect(cube.W > 0 && cube.H > 0, "the cube atlas has no size");
            check.Expect(Covered(cube, out int over) && over == 0, $"chart UVs fall outside the atlas, or {over} texels are drawn twice");
            var again = Cube(4);
            Chart(again, useLedger: false);
            check.Expect(Serialize(cube).AsSpan().SequenceEqual(Serialize(again)), "two runs over the same cube differ");
            var moved = Cube(4);
            for (int i = 0; i < moved.VertCount; i++) { moved.Pos[i * 3] += 1234.5f; moved.Pos[i * 3 + 2] -= 77.25f; }
            Chart(moved, useLedger: false);
            check.Expect(moved.Content == cube.Content && Serialize(moved).AsSpan().SequenceEqual(Serialize(cube)),
              "the same mesh placed elsewhere in the world is not the same content");

            var fresh = Cube(4);
            fresh.Content = ContentKey(fresh);
            byte[] blob = Serialize(cube);
            check.Expect(Deserialize(blob, fresh, out bool hasLods) == null && hasLods, "the ledger round trip refused its own bytes or missed cached LODs");
            check.Expect(fresh.OutVerts == cube.OutVerts && fresh.Out0N == cube.Out0N && fresh.Out1N == cube.Out1N && fresh.Out2N == cube.Out2N && fresh.W == cube.W
              && fresh.ChartUv.AsSpan(0, fresh.OutVerts * 2).SequenceEqual(cube.ChartUv.AsSpan(0, cube.OutVerts * 2))
              && fresh.Out1.AsSpan(0, fresh.Out1N).SequenceEqual(cube.Out1.AsSpan(0, cube.Out1N))
              && fresh.Out2.AsSpan(0, fresh.Out2N).SequenceEqual(cube.Out2.AsSpan(0, cube.Out2N)),
              "the ledger round trip changed the chart or LODs");
            byte[] v3 = (byte[])blob.Clone(); BitConverter.GetBytes(3).CopyTo(v3, 4);
            var upgraded = Cube(4);
            upgraded.Content = ContentKey(upgraded);
            check.Expect(Deserialize(v3, upgraded, out bool v3Lods) == null && !v3Lods
              && upgraded.OutVerts == cube.OutVerts && upgraded.Out0N == cube.Out0N
              && upgraded.Out1N == 0 && upgraded.Out2N == 0,
              "a v3 chart file did not keep its cached xatlas chart while clearing stale LOD runs");
            byte[] v4 = (byte[])blob.Clone(); BitConverter.GetBytes(4).CopyTo(v4, 4);
            var upgradedV4 = Cube(4);
            upgradedV4.Content = ContentKey(upgradedV4);
            check.Expect(Deserialize(v4, upgradedV4, out bool v4Lods) == null && !v4Lods
              && upgradedV4.OutVerts == cube.OutVerts && upgradedV4.Out0N == cube.Out0N
              && upgradedV4.Out1N == 0 && upgradedV4.Out2N == 0,
              "a v4 chart file did not keep its cached xatlas chart while clearing stale LOD runs");
            byte[] v5 = (byte[])blob.Clone(); BitConverter.GetBytes(5).CopyTo(v5, 4);
            var upgradedV5 = Cube(4);
            upgradedV5.Content = ContentKey(upgradedV5);
            check.Expect(Deserialize(v5, upgradedV5, out bool v5Lods) == null && !v5Lods
              && upgradedV5.OutVerts == cube.OutVerts && upgradedV5.Out0N == cube.Out0N
              && upgradedV5.Out1N == 0 && upgradedV5.Out2N == 0,
              "a v5 chart file did not keep its cached xatlas chart while clearing stale LOD runs");
            byte[] v8 = (byte[])blob.Clone(); BitConverter.GetBytes(8).CopyTo(v8, 4);
            var upgradedV8 = Cube(4);
            upgradedV8.Content = ContentKey(upgradedV8);
            check.Expect(Deserialize(v8, upgradedV8, out bool v8Lods) == null && !v8Lods
              && upgradedV8.OutVerts == cube.OutVerts && upgradedV8.Out0N == cube.Out0N
              && upgradedV8.Out1N == 0 && upgradedV8.Out2N == 0,
              "a v8 chart file did not keep its cached xatlas chart while clearing stale LOD runs");
            byte[] v1 = (byte[])blob.Clone(); BitConverter.GetBytes(1).CopyTo(v1, 4);
            check.Expect(Deserialize(v1, fresh) == "version", "a v1 file is not refused as 'version'");
            byte[] old = (byte[])blob.Clone(); BitConverter.GetBytes(LedgerVersion + 1).CopyTo(old, 4);
            check.Expect(Deserialize(old, fresh) == "version", "a newer file is not refused as 'version'");
            fresh.Content ^= 1;
            check.Expect(Deserialize(blob, fresh) == "key", "another mesh's file is not refused as 'key'");
            fresh.Content ^= 1;
            check.Expect(Deserialize(blob.AsSpan(0, blob.Length - 7).ToArray(), fresh) == "truncation", "a short file is not refused as 'truncation'");
            check.Expect(Deserialize(blob.AsSpan(0, 12).ToArray(), fresh) == "truncation", "a file cut inside the header is not refused as 'truncation'");
        }

        var bad = new Job { VertCount = 3, IdxCount = 3, Pos = new float[9], Idx = new ushort[] { 0, 1, 2 } };
        try { Chart(bad, useLedger: false); check.Expect(bad.Refused != Refusal.None, "a degenerate mesh was charted"); }
        catch (Exception e) { check.Expect(false, $"a degenerate mesh threw ({e.GetType().Name})"); }

        // a server's content picks every position: one quad 32771 x 16383 m overran xatlas's heap, a 1000 m
        // square is past the surface cap, a NaN is not a position. Each is refused before xatlas runs, and
        // the native entry refuses the oversized ones on its own.
        var huge = Quad(32771f, 16383f);
        Chart(huge, useLedger: false);
        check.Expect(huge.Refused == Refusal.Size, $"a 32 km quad was not refused as 'size' ({RefusalName[(int)huge.Refused]})");
        check.Expect(Unwrap(huge) == Refusal.Size, "cx_chart charted a 32 km quad past its own extent cap");
        var square = Quad(1000f, 1000f);
        Chart(square, useLedger: false);
        check.Expect(square.Refused == Refusal.Size, $"a 1000 m square was not refused as 'size' ({RefusalName[(int)square.Refused]})");
        check.Expect(Unwrap(square) == Refusal.Size, "cx_chart charted a 1000 m square past its own surface cap");
        var nan = Quad(1f, 1f);
        nan.Pos[4] = float.NaN;
        Chart(nan, useLedger: false);
        check.Expect(nan.Refused == Refusal.Input, $"a NaN position was not refused as 'input' ({RefusalName[(int)nan.Refused]})");
        var room = Quad(300f, 300f);
        Chart(room, useLedger: false);
        check.Expect(room.Refused == Refusal.None, $"a 300 m quad, inside both caps, was refused ({RefusalName[(int)room.Refused]})");

        var jar = Fixture(log);
        if (jar == null) check.Expect(false, "the curved placeable fixture is missing from the image");
        else
        {
            Chart(jar, useLedger: false);
            check.Expect(jar.Refused == Refusal.None, $"the curved placeable was refused ({RefusalName[(int)jar.Refused]})");
            if (jar.Refused == Refusal.None)
            {
                check.Expect(jar.Out0N == jar.IdxCount, "the curved placeable lost triangles");
                check.Expect(Covered(jar, out int over) && over == 0, $"the curved placeable's chart overlaps ({over} texels)");
                check.Expect(jar.OutVerts > jar.VertCount, "a closed curved mesh charted with no seam split at all");
                check.Expect(ValidRun(jar.Out1, jar.Out1N, jar.OutVerts) && ValidRun(jar.Out2, jar.Out2N, jar.OutVerts),
                  "the curved placeable's LOD runs contain an out-of-range or degenerate triangle");
            }
        }

        PruneSelfCheck(check);
        FullDiskSelfCheck(check);

        // what the bake and the batches read, over two real arena ranges (CX-114: the places are MeshArena's, so the fixture files
        // them there and asserts against what it hands back)
        CX.Alloy.Db.MeshArena.FakeResidentForCheck(CX.Alloy.Db.MeshArena.Fmt.Static);
        var stage = new float[4 * Stride];
        for (int i = 0; i < 4; i++) { stage[i * Stride] = i; stage[i * Stride + 1] = i * 2; }
        ushort[] i0 = { 0, 1, 2 }, i1 = { 0, 1, 2, 0, 2, 3 };
        int rTwo = CX.Alloy.Db.MeshArena.AcquireRaw(0xC114_0001, CX.Alloy.Db.MeshArena.Fmt.Static, 4, stage,
                                                    i0, 3, i1, 6, null, 0, default, default);
        int rOne = CX.Alloy.Db.MeshArena.AcquireRaw(0xC114_0002, CX.Alloy.Db.MeshArena.Fmt.Static, 4, stage,
                                                    i0, 3, null, 0, null, 0, default, default);
        CX.Alloy.Db.MeshArena.Runs(rTwo, 1, out int wantBase, out nint wantOff, out _, out _);
        _table[KeyOf(-7, 1)] = new Entry { Done = true, Range = rTwo };
        check.Expect(Range(-7, 1, 2, out int mb, out nint mo, out _, out int ml)
                     && mb == wantBase && mo == wantOff && ml == 1,
          "LOD 2 did not resolve to the finest level that exists");
        check.Expect(PlacedKey(0xC114, System.Numerics.Vector3.Zero) != PlacedKey(0xC114, new System.Numerics.Vector3(0f, 0f, 5f)),
          "two translated copies of one mesh share an arena range (the second draws at the first one's height)");
        // a DB chart is keyed by the plain range's INDEX: an entry filed for a previous tenant must not draw
        ulong tenant = CX.Alloy.Db.MeshArena.SigOf(rOne);
        long one = KeyOf(DbSlot, rOne);
        int seat = CX.Alloy.Db.MeshArena.SeatOf(rOne);
        void Set(in Entry e) { _table[one] = e; Tell(one); }
        bool Says(int known, int range, ulong sig) => BatchTable.Charts[seat] is var c && c.Known == known && c.Range == range && c.Sig == sig;
        Set(new Entry { Done = true, Range = rTwo, Sig = tenant });
        check.Expect(tenant != 0 && Range(DbSlot, rOne, 0, out _, out _, out _, out _) && Says(1, rTwo, tenant),
          "a DB chart filed for the range's current mesh does not draw");
        Set(new Entry { Done = true, Range = rTwo, Sig = tenant ^ (1UL << 48) });
        check.Expect(!Range(DbSlot, rOne, 0, out _, out _, out _, out _) && Says(1, rTwo, tenant ^ (1UL << 48)),
          "a DB chart filed for the range's PREVIOUS tenant still draws (recycled range index)");
        Set(new Entry { Sig = tenant });
        check.Expect(Says(1, 0, tenant), "a mesh that is with the charter reads as charted, or as never offered");
        Set(new Entry { Done = true, Refused = Refusal.Size, Range = -1, Sig = tenant });
        check.Expect(Says(1, 0, tenant), "a refused mesh reads as charted, or as never offered");
        Set(new Entry { Sig = tenant });
        ReturnOffer(new Job { Key = one, Sig = tenant, Range = rOne });
        check.Expect(Says(0, 0, 0) && !_table.ContainsKey(one), "a mesh whose offer came back is not offered again");
        Set(new Entry { Done = true, Sig = tenant ^ 1 });
        (bool ran, bool on) = (_jobs.Running, Lightmap.G.Master!.V);
        _jobs.ByHandForCheck(true); Lightmap.G.Master!.SetTransient(true);
        Wanted(DbSlot, rOne, 3, tenant, out _);
        _jobs.ByHandForCheck(ran); Lightmap.G.Master!.SetTransient(on);
        check.Expect(Says(0, 0, 0) && !_table.ContainsKey(one), "a mesh in the place of another is not offered");
        Set(new Entry { Done = true, Refused = Refusal.Size, Range = -1, Sig = tenant });
        ForgetSlot(-7);
        check.Expect(!Range(-7, 1, 0, out _, out _, out _, out _) && Says(1, 0, tenant), "a chart outlived its slot, or took another slot's with it");
        ForgetSlot(DbSlot);
        check.Expect(Says(0, 0, 0) && !_table.ContainsKey(one), "the batches still know of a chart that was forgotten");
        CX.Alloy.Db.MeshArena.Release(rOne);   // the other went with its slot
        CX.Alloy.Db.MeshArena.ResetForCheck();

        // the job table's own round trip, no worker: claim, file under the claim, refuse a stale sig, forget one slot
        var t = new SlotJobTable<Job, Entry>(8, 1);
        t.Offer(t.Rent(), KeyOf(7, 1), 11); t.Offer(t.Rent(), KeyOf(8, 1), 12);
        check.Expect(!t.QueueHasRoom, "a full queue still has room");
        check.Expect(t.File(KeyOf(7, 1), 11, new Entry { Done = true, Sig = 11 }), "a result under its claim was refused");
        check.Expect(!t.File(KeyOf(7, 1), 99, default), "a result under a stale signature was filed");
        t.ForgetSlot(7);
        check.Expect(!t.Entries.ContainsKey(KeyOf(7, 1)) && t.Entries.ContainsKey(KeyOf(8, 1)), "ForgetSlot did not drop exactly its slot");
        t.Revoke();
        check.Expect(t.Entries.Count == 0 && t.QueueHasRoom, "Revoke left entries or queued jobs behind");

        log.Info(check.Ok ? "MeshChart.SelfCheck: passed" : "MeshChart.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>The cache folder's cleanup on its own thread, over made files (their sizes set, not written) and the least the
    /// setting allows: 16 MiB of charts and 48 of bakes.</summary>
    private static void PruneSelfCheck(Checker check)
    {
        string root = Path.Combine(Path.GetTempPath(), $"cx-chart-selfcheck-{Environment.ProcessId}"), dir = Path.Combine(root, "charts");
        DateTime longAgo = DateTime.UtcNow.AddDays(-20);
        string Put(string name, int mib, int day)
        {
            string f = Path.Combine(dir, name);
            using (FileStream s = File.Create(f)) s.SetLength((long)mib << 20);
            File.SetLastWriteTimeUtc(f, longAgo.AddDays(day));
            return f;
        }
        (long Charts, long Bakes) Tally()
            => CacheFile.Read(dir + ".tally") is { Length: 28 } t ? (BitConverter.ToInt64(t, 4), BitConverter.ToInt64(t, 12)) : (-1, -1);

        (bool hold, int disk) = (LightmapBake.Hold, Lightmap.Disk.V);
        using ManualResetEventSlim inside = new(), go = new();
        var p = new LedgerPruneState { GatherMs = 1, QuietMs = 40, OnStep = () => { inside.Set(); go.Wait(10_000); } };
        try
        {
            Directory.CreateDirectory(dir);
            Lightmap.Disk.SetTransient(64);
            string[] charts = new string[9];
            for (int i = 0; i < charts.Length; i++) charts[i] = Put($"{0xC0 - i:x16}.bin", 2, 5 + i);
            string[] others = [Put($"{1:x16}.lmp", 30, 0), Put($"{2:x16}.lma", 2, 1), Put("notes.bin", 1, 2)];

            // Given a cache folder with more charts than their share
            // When an area loads
            // Then nothing is deleted until it has loaded
            LightmapBake.Hold = true;
            LedgerWrote(p, dir, 1, 0);
            check.Expect(!inside.Wait(300) && Array.TrueForAll(charts, File.Exists), "the chart cache is cleaned up while an area loads");
            LightmapBake.Hold = false;
            check.Expect(inside.Wait(10_000), "the chart cache is not cleaned up after an area has loaded");

            // Given the cleanup is in the middle of its work
            // When a texture asks for its turn to read
            // Then it has it at once
            bool read = false;
            var texture = new Thread(() =>
            {
                NwSyncReader.WaitBackgroundIo(acquirePermit: true);
                read = true;
                NwSyncReader.ReleaseBackgroundIo();
            }) { IsBackground = true };
            texture.Start();
            check.Expect(texture.Join(5000) && read, "a texture waits for the chart cache's cleanup");
            go.Set();
            // 18 MiB are past 16, and 14 is the first sum within nine tenths of that; the bakes are older and within their 48
            check.Expect(WaitPruneIdleForCheck(p, 10_000) && !File.Exists(charts[0]) && !File.Exists(charts[1]) && Array.TrueForAll(charts[2..], File.Exists),
              "the cleanup did not delete the charts unused for longest, down to nine tenths of their share");
            check.Expect(Array.TrueForAll(others, File.Exists), "the cleanup of the charts deleted a bake, or a file that is not the cache's");
            check.Expect(Tally() == (14L << 20, 32L << 20), $"the tally does not say what the cleanup left ({Tally()})");

            // Given a new session, and a cache under its limit
            // When a chart is saved
            // Then the tally grows by that, and the folder is not listed
            p.Tally = null;
            Put($"{0xFF:x16}.bin", 1, 19);   // not told to the tally: only a list finds it
            LedgerWrote(p, dir, 1000, 0);
            check.Expect(WaitPruneIdleForCheck(p, 10_000) && Tally() == ((14L << 20) + 1000, 32L << 20),
              $"a session under the limit did not add to the saved tally ({Tally()})");

            // Given a new session, and no tally
            // When a chart is saved
            // Then the folder is counted
            p.Tally = null;
            File.Delete(dir + ".tally");
            LedgerWrote(p, dir, 1000, 0);
            check.Expect(WaitPruneIdleForCheck(p, 10_000) && Tally() == (15L << 20, 32L << 20), $"a folder with no tally was not counted ({Tally()})");
        }
        catch (Exception e) { check.Expect(false, $"the cleanup check could not run ({e.Message})"); }
        finally
        {
            go.Set();
            LightmapBake.Hold = hold;
            Lightmap.Disk.SetTransient(disk);
            try { Directory.Delete(root, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    /// <summary>The cleanup where charts cannot be written, on a disk that says what the check has it say. The cache is far under its
    /// limit, so nothing but that can have the cleanup delete anything.</summary>
    private static void FullDiskSelfCheck(Checker check)
    {
        string root = Path.Combine(Path.GetTempPath(), $"cx-chart-fulldisk-{Environment.ProcessId}"), dir = Path.Combine(root, "charts");
        string taken = Path.Combine(dir, $"{0xF0:x16}.bin");   // a folder has the chart's name
        (bool hold, int mib) = (LightmapBake.Hold, Lightmap.Disk.V);
        (long Size, long Free) disk = (0, 0);
        using ManualResetEventSlim deleting = new();
        var p = new LedgerPruneState { GatherMs = 50, QuietMs = 40, Disk = _ => disk, OnStep = deleting.Set };
        bool Fails() => !LedgerPut(p, taken, [1], bake: false);
        try
        {
            Directory.CreateDirectory(taken);
            Lightmap.Disk.SetTransient(1024);
            LightmapBake.Hold = false;
            string[] charts = new string[9];
            for (int i = 0; i < charts.Length; i++)
            {
                charts[i] = Path.Combine(dir, $"{0xC0 - i:x16}.bin");
                using (FileStream s = File.Create(charts[i])) s.SetLength(2L << 20);
                File.SetLastWriteTimeUtc(charts[i], DateTime.UtcNow.AddDays(i - 20));
            }

            // Given a mount that reports 0 for its size and 0 for what it has left
            // When a chart cannot be written
            // Then the cleanup counts the folder and deletes nothing
            check.Expect(Fails(), "precondition: a chart was written over a folder of its name");
            check.Expect(WaitPruneIdleForCheck(p, 10_000) && File.Exists(dir + ".tally"), "a failed write does not wake the cleanup");
            check.Expect(Array.TrueForAll(charts, File.Exists), "a disk that does not say what it has left is cleaned up as if it were full");

            // Given a disk that has a size, and nothing left
            // When the next chart cannot be written either
            // Then the cleanup is not woken again so soon
            disk = (1L << 40, 0);
            check.Expect(Fails() && WaitPruneIdleForCheck(p, 0), "every failed write wakes the cleanup");

            // Given the same disk, some time later, and a read that has the only permit
            // When a chart cannot be written while an area loads
            // Then the cleanup deletes the charts unused for longest, once the area has loaded, and needs no permit
            p.FailedMs = 0;
            LightmapBake.Hold = true;
            _ = Fails();
            check.Expect(!deleting.Wait(300) && Array.TrueForAll(charts, File.Exists), "a full disk is cleaned up while an area loads");
            NwSyncReader.WaitBackgroundIo(acquirePermit: true);
            LightmapBake.Hold = false;
            bool done = WaitPruneIdleForCheck(p, 10_000);
            NwSyncReader.ReleaseBackgroundIo();
            check.Expect(done, "the cleanup of a full disk waits for a read permit");
            // on a full disk 16 MiB of charts may stay; 18 are there, and 14 is the first sum within nine tenths of 16
            check.Expect(!File.Exists(charts[0]) && !File.Exists(charts[1]) && Array.TrueForAll(charts[2..], File.Exists),
              "the cleanup does not make room on a full disk");
        }
        catch (Exception e) { check.Expect(false, $"the full disk's check could not run ({e.Message})"); }
        finally
        {
            LightmapBake.Hold = hold;
            Lightmap.Disk.SetTransient(mib);
            try { Directory.Delete(root, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    /// <summary>Every triangle in an optional LOD index run is in range and non-degenerate.</summary>
    private static bool ValidRun(ushort[] idx, int n, int verts)
    {
        if (n < 0 || n % 3 != 0 || n > idx.Length) return false;
        for (int i = 0; i < n; i += 3)
        {
            int a = idx[i], b = idx[i + 1], c = idx[i + 2];
            if (a >= verts || b >= verts || c >= verts || a == b || b == c || a == c) return false;
        }
        return true;
    }

    /// <summary>One flat quad, <paramref name="w"/> by <paramref name="h"/> metres, as two triangles.</summary>
    private static Job Quad(float w, float h)
        => new() { VertCount = 4, IdxCount = 6, Pos = new[] { 0f, 0f, 0f, w, 0f, 0f, w, h, 0f, 0f, h, 0f }, Idx = new ushort[] { 0, 1, 2, 0, 2, 3 } };

    /// <summary>A cube of side 2 with each face an N x N grid, vertices shared within a face only.</summary>
    internal static Job Cube(int n)
    {
        int fv = (n + 1) * (n + 1);
        var j = new Job { VertCount = 6 * fv, IdxCount = 6 * n * n * 6, HasNrm = true };
        j.Pos = new float[j.VertCount * 3]; j.Nrm = new float[j.VertCount * 3]; j.Idx = new ushort[j.IdxCount];
        int vi = 0, ii = 0;
        for (int f = 0; f < 6; f++)
        {
            int ax = f / 2, u = (ax + 1) % 3, v = (ax + 2) % 3;
            float sgn = (f & 1) != 0 ? 1f : -1f;
            int b = vi;
            for (int y = 0; y <= n; y++)
                for (int x = 0; x <= n; x++)
                {
                    j.Pos[vi * 3 + ax] = sgn; j.Pos[vi * 3 + u] = -1f + 2f * x / n; j.Pos[vi * 3 + v] = -1f + 2f * y / n;
                    j.Nrm[vi * 3 + ax] = sgn;
                    vi++;
                }
            for (int y = 0; y < n; y++)
                for (int x = 0; x < n; x++)
                {
                    int a = b + y * (n + 1) + x, c = a + n + 1;
                    j.Idx[ii++] = (ushort)a; j.Idx[ii++] = (ushort)(a + 1); j.Idx[ii++] = (ushort)c;
                    j.Idx[ii++] = (ushort)(a + 1); j.Idx[ii++] = (ushort)(c + 1); j.Idx[ii++] = (ushort)c;
                }
        }
        return j;
    }

    /// <summary>Every chart UV inside the atlas, and no texel centre strictly inside two triangles.</summary>
    private static bool Covered(Job j, out int overlaps)
    {
        overlaps = 0;
        var hit = new byte[j.W * j.H];
        for (int i = 0; i < j.OutVerts; i++)
        {
            float u = j.ChartUv[i * 2], v = j.ChartUv[i * 2 + 1];
            if (u < 0f || v < 0f || u > j.W || v > j.H) return false;
        }
        for (int t = 0; t < j.Out0N; t += 3)
        {
            int a = j.Out0[t], b = j.Out0[t + 1], c = j.Out0[t + 2];
            float ax = j.ChartUv[a * 2], ay = j.ChartUv[a * 2 + 1], bx = j.ChartUv[b * 2], by = j.ChartUv[b * 2 + 1];
            float cx = j.ChartUv[c * 2], cy = j.ChartUv[c * 2 + 1];
            int x0 = (int)MathF.Floor(MathF.Min(ax, MathF.Min(bx, cx))), x1 = (int)MathF.Ceiling(MathF.Max(ax, MathF.Max(bx, cx)));
            int y0 = (int)MathF.Floor(MathF.Min(ay, MathF.Min(by, cy))), y1 = (int)MathF.Ceiling(MathF.Max(ay, MathF.Max(by, cy)));
            for (int y = Math.Max(y0, 0); y < Math.Min(y1, j.H); y++)
                for (int x = Math.Max(x0, 0); x < Math.Min(x1, j.W); x++)
                {
                    float px = x + 0.5f, py = y + 0.5f;
                    float e0 = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
                    float e1 = (cx - bx) * (py - by) - (cy - by) * (px - bx);
                    float e2 = (ax - cx) * (py - cy) - (ay - cy) * (px - cx);
                    bool inside = e0 > 1e-4f && e1 > 1e-4f && e2 > 1e-4f || e0 < -1e-4f && e1 < -1e-4f && e2 < -1e-4f;
                    if (inside && ++hit[y * j.W + x] > 1) overlaps++;
                }
        }
        return true;
    }

    private static Job? Fixture(ExtenderLog log)
    {
        try
        {
            using Stream? s = typeof(MeshChart).Assembly.GetManifestResourceStream("ChartFixture");
            if (s == null) return null;
            using var gz = new GZipStream(s, CompressionMode.Decompress);
            var r = new BinaryReader(gz);
            int nv = r.ReadInt32(), ni = r.ReadInt32();
            var j = new Job { VertCount = nv, IdxCount = ni, HasNrm = true, Pos = new float[nv * 3], Nrm = new float[nv * 3], Idx = new ushort[ni] };
            for (int i = 0; i < nv * 3; i++) j.Pos[i] = r.ReadSingle();
            for (int i = 0; i < nv * 3; i++) j.Nrm[i] = r.ReadSingle();
            for (int i = 0; i < ni; i++) j.Idx[i] = r.ReadUInt16();
            return j;
        }
        catch (Exception e) { log.Info($"MeshChart.SelfCheck: the fixture did not load -- {e.Message}"); return null; }
    }

    /// <summary>File a charted entry for (<paramref name="slot"/>, <paramref name="item"/>) as the charter would, taking
    /// over the caller's reference to arena <paramref name="range"/>: a golden's fixture mesh, charted by hand.</summary>
    internal static void FileFixture(int slot, int item, int range, int w, int h, ulong content, System.Numerics.Vector3 bmin, System.Numerics.Vector3 bmax)
    {
        _table[KeyOf(slot, item)] = new Entry { Done = true, Range = range, W = (ushort)w, H = (ushort)h, Content = content, Bmin = bmin, Bmax = bmax, NV = 3 };
        Tell(KeyOf(slot, item));
    }

    /// <summary>Forget a <see cref="FileFixture"/> entry and give its arena reference back.</summary>
    internal static void ForgetFixture(int slot, int item)
    {
        if (_table.Remove(KeyOf(slot, item), out Entry e)) Drop(e);
        Tell(KeyOf(slot, item));
    }
}
