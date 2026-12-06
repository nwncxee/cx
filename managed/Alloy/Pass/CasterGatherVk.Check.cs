using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static unsafe partial class CasterGatherVk
{
    /// <summary>Casters the fixture stages, and the batches they fall in.</summary>
    private const int FixtureDraws = 6, FixtureGroups = 2;

    /// <summary>The fixture view's reach and extent along the light, chosen so the cull's two directional tests
    /// each reject exactly one staged caster.</summary>
    private const float FixtureReach = 5f, FixtureAlong = 20f;

    /// <summary>Both dispatches on this device over a fixed six-caster list, read back and held against counts,
    /// commands and tallies worked out by hand. Oracle: the hand-counted survivors below -- one caster off the
    /// light axis, one past its extent, one admitted only through the caster-sphere exemption, one only by the
    /// dynamic half of the set filter -- with the detail level and the layered command packing counted the same way.</summary>
    private static bool DeviceCheck(VkBackend vk, ExtenderLog log)
    {
        var check = new Checker(log, "CasterGatherVk.DeviceCheck");
        var src = new CasterSrcRec[FixtureDraws];
        var cull = new Sphere[FixtureDraws];
        var cast = new Sphere[FixtureDraws];
        for (int n = 0; n < FixtureDraws; n++)
        {
            src[n] = new CasterSrcRec
            {
                IndexCount = (uint)(30 + 3 * n), FirstIndex = (uint)n, BaseVertex = (uint)(2 * n), Slot = (uint)n,
                Batch = (uint)(n / 3), OutBase = (uint)(n / 3 * 3),
            };
            cull[n] = new Sphere { Center = new Vector3(0f, 0f, -10f), Radius = 1f };
            cast[n] = cull[n];
        }
        // caster 1 is far off the light axis; caster 5 is past the fit's extent along it
        cull[1].Center.X = 500f; cast[1].Center.X = 500f;
        cull[5].Center.Z = -40f; cast[5].Center.Z = -40f;
        // caster 2's colour-cull bound is exempt, so the cull has to fall back to its geometric caster sphere
        cull[2].Radius = AlloyRenderer.NeverCull;
        // caster 4 is this frame's mover: the static half of the set filter drops it and the dynamic half keeps it
        src[4].SetFlag = 1u;
        // ...and caster 0 has two coarse runs, so the detail pick has something to choose
        src[0].Count1 = 12u; src[0].First1 = 100u;
        src[0].Count2 = 6u; src[0].First2 = 200u;

        var cnt = new uint[FixtureGroups + CasterGather.CountExtra];
        var cmd = new DrawCmdRec[FixtureDraws * 2];
        bool ok = true;

        ok &= Fixture(vk, check, src, cull, cast, CasterGather.SetStatic, 1, 0f, 0f, cnt, cmd);
        check.Expect(!ok || cnt[0] == 2 && cnt[1] == 1,
            $"the static half admits casters 0 and 2 in batch 0 and caster 3 in batch 1 -- 1 is off axis, 5 past the "
          + $"extent, 4 a mover (got {cnt[0]}, {cnt[1]})");
        check.Expect(!ok || cmd[0].InstanceCount == 1u && cmd[3].Count == src[3].IndexCount
                     && cmd[3].FirstIndex == src[3].FirstIndex && cmd[3].BaseVertex == src[3].BaseVertex
                     && cmd[3].BaseInstance == 3u,
            "batch 1's one command is caster 3's own range, one instance, with its ownership slot as the base instance");
        check.Expect(!ok || cnt[CasterGather.TriWord(FixtureGroups, 0)] == (30u + 36u + 39u) / 3u,
            $"every survivor bakes its base run, so the level-0 triangle tally is their index counts over three "
          + $"(got {cnt[CasterGather.TriWord(FixtureGroups, 0)]})");

        ok &= Fixture(vk, check, src, cull, cast, CasterGather.SetDynamic, 1, 0f, 0f, cnt, cmd);
        check.Expect(!ok || cnt[0] == 0 && cnt[1] == 1 && cmd[3].BaseInstance == 4u,
            $"the dynamic half admits caster 4 alone (got {cnt[0]}, {cnt[1]})");

        ok &= Fixture(vk, check, src, cull, cast, CasterGather.SetAll, 0, 0f, 0f, cnt, cmd);
        check.Expect(!ok || cnt[0] == 3 && cnt[1] == 3,
            $"with the cull waived every staged caster of every batch is admitted (got {cnt[0]}, {cnt[1]})");

        // the detail pick: caster 0's bound of 1 clears the first threshold and not the second, so it bakes its
        // middle run -- 12 indices at index 100, four triangles
        ok &= Fixture(vk, check, src, cull, cast, CasterGather.SetStatic, 1, 2f, 0.5f, cnt, cmd);
        check.Expect(!ok || cmd[0].Count == 12u && cmd[0].FirstIndex == 100u || cmd[1].Count == 12u && cmd[1].FirstIndex == 100u,
            "the caster whose bound clears the first threshold bakes its level-1 run, at that run's own first index");
        check.Expect(!ok || cnt[CasterGather.TriWord(FixtureGroups, 1)] == 4u,
            $"...and its four triangles tally at level 1 (got {cnt[CasterGather.TriWord(FixtureGroups, 1)]})");

        ok &= ShortGeneration(vk, check, src, cast, cnt, cmd);

        ok &= DeltaAndTail(vk, check, src, cull, cast);

        ok &= Layered(vk, check, src, cull, cast, cnt, cmd);
        log.Info(check.Ok ? "CasterGatherVk.DeviceCheck: passed" : "CasterGatherVk.DeviceCheck: FAILED -- see above");
        return check.Ok;
    }

    /// <summary>Delta-upload of a single mutated source record and tail-append of a newly opened batch group without
    /// re-uploading untouched records.</summary>
    private static bool DeltaAndTail(VkBackend vk, Checker check, CasterSrcRec[] baseSrc, Sphere[] baseCull, Sphere[] baseCast)
    {
        const int total = FixtureDraws + 1;
        const int groups = FixtureGroups + 1;
        var src = new CasterSrcRec[total];
        var cull = new Sphere[total];
        var cast = new Sphere[total];
        Array.Copy(baseSrc, src, FixtureDraws);
        Array.Copy(baseCull, cull, FixtureDraws);
        Array.Copy(baseCast, cast, FixtureDraws);
        // Leave slot 6 empty during pre-size so step 3 genuinely proves tail-append uploads record 6 to the GPU.
        src[6] = default;
        cull[6] = new Sphere { Center = new Vector3(0f, 0f, -10f), Radius = 1f };
        cast[6] = cull[6];

        var cnt = new uint[groups + CasterGather.CountExtra];
        var cmd = new DrawCmdRec[total];

        // 1. Seed the persistent source buffer with the initial 6 records (reserve capacity for 7 so tail append does not grow).
        CommandList cl = _s.Cmds!;
        cl.Reset();
        if (!CullPassVk.PublishSpheres(vk, cl, cull)) return false;
        fixed (Sphere* g = cast) RecordSpheres(vk, cl, g, total);
        bool ok;
        fixed (CasterSrcRec* s = src)
        {
            ok = Begin(vk, cl, total, groups, s, full: true, ReadOnlySpan<int>.Empty, appendFrom: -1);
            if (!ok) { check.Expect(false, "delta fixture pre-sized source"); return false; }
            ok = Begin(vk, cl, FixtureDraws, FixtureGroups, s, full: true, ReadOnlySpan<int>.Empty, appendFrom: -1);
            if (!ok) { check.Expect(false, "delta fixture seeded 6 records"); return false; }
        }
        if (!vk.Submit(cl)) return false;

        // 2. Flip caster 4 from dynamic -> static and delta-upload ONLY record 4 (no full upload).
        src[4].SetFlag = 0u;
        cl.Reset();
        ReadOnlySpan<int> dirty = [4];
        fixed (CasterSrcRec* s = src)
            ok = Begin(vk, cl, FixtureDraws, FixtureGroups, s, full: false, dirty, appendFrom: -1);
        check.Expect(ok, "delta Begin accepts a single dirty record");
        if (!ok) return false;
        _s.At = (_s.At + 1) % Rotation;
        CasterGather.View(ref _s.Block, FixtureDraws, FixtureGroups, CullPassVk.PublishedSphereSlots, Vector3.Zero,
                          new Vector3(0f, 0f, -1f), FixtureReach, FixtureAlong, false, 0f, 0f, CasterGather.SetStatic, false, 1);
        cl.ZeroBuffer(_s.Cnt[_s.At], 0, CountBytes(FixtureGroups));
        Block(cl);
        cl.SetPipeline(_s.Prog);
        Bind(cl, _s.Src, _s.Cmd[_s.At], _s.Cnt[_s.At], default);
        cl.Dispatch((FixtureDraws + GroupSize - 1) / GroupSize);
        if (!Read(vk, check, _s.Cnt[_s.At], _s.Cmd[_s.At], cnt, cmd, FixtureDraws)) return false;
        check.Expect(cnt[0] == 2 && cnt[1] == 2,
            $"delta upload flipped caster 4 into the static set without re-uploading the whole source (got {cnt[0]}, {cnt[1]})");

        // 3. Populate caster 6 now and append it in new tail group 2 via appendFrom = 6 (no full upload).
        src[6] = new CasterSrcRec
        {
            IndexCount = 24u, FirstIndex = 60u, BaseVertex = 12u, Slot = 6u,
            Batch = 2u, OutBase = 6u, SetFlag = 0u,
        };
        cl.Reset();
        fixed (CasterSrcRec* s = src)
            ok = Begin(vk, cl, total, groups, s, full: false, ReadOnlySpan<int>.Empty, appendFrom: FixtureDraws);
        check.Expect(ok, "tail-append Begin accepts a newly appended batch");
        if (!ok) return false;
        _s.At = (_s.At + 1) % Rotation;
        CasterGather.View(ref _s.Block, total, groups, CullPassVk.PublishedSphereSlots, Vector3.Zero,
                          new Vector3(0f, 0f, -1f), FixtureReach, FixtureAlong, false, 0f, 0f, CasterGather.SetStatic, false, 1);
        cl.ZeroBuffer(_s.Cnt[_s.At], 0, CountBytes(groups));
        Block(cl);
        cl.SetPipeline(_s.Prog);
        Bind(cl, _s.Src, _s.Cmd[_s.At], _s.Cnt[_s.At], default);
        cl.Dispatch((total + GroupSize - 1) / GroupSize);
        if (!Read(vk, check, _s.Cnt[_s.At], _s.Cmd[_s.At], cnt, cmd, total)) return false;
        check.Expect(cnt[0] == 2 && cnt[1] == 2 && cnt[2] == 1 && cmd[6].BaseInstance == 6u && cmd[6].Count == 24u,
            $"tail append uploaded record 6 into batch 2 while keeping earlier records intact (got {cnt[0]}, {cnt[1]}, {cnt[2]})");
        return true;
    }

    /// <summary>One per-view fixture submit: the list staged, one dispatch run with <paramref name="cullOn"/>
    /// overriding the live dial, and its counts and commands read back.</summary>
    private static bool Fixture(VkBackend vk, Checker check, CasterSrcRec[] src, Sphere[] cull, Sphere[] cast,
                                int set, int cullOn, float lodR1, float lodR2, uint[] cnt, DrawCmdRec[] cmd,
                                int pubN = -1)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        if (!Stage(vk, cl, src, cull, cast, pubN)) { check.Expect(false, "the fixture's list stages"); return false; }
        _s.At = (_s.At + 1) % Rotation;
        CasterGather.View(ref _s.Block, FixtureDraws, FixtureGroups, CullPassVk.PublishedSphereSlots, Vector3.Zero,
                          new Vector3(0f, 0f, -1f), FixtureReach, FixtureAlong, false, lodR1, lodR2, set, false, cullOn);
        cl.ZeroBuffer(_s.Cnt[_s.At], 0, CountBytes(FixtureGroups));
        Block(cl);
        cl.SetPipeline(_s.Prog);
        Bind(cl, _s.Src, _s.Cmd[_s.At], _s.Cnt[_s.At], default);
        cl.Dispatch((FixtureDraws + GroupSize - 1) / GroupSize);
        return Read(vk, check, _s.Cnt[_s.At], _s.Cmd[_s.At], cnt, cmd, FixtureDraws);
    }

    /// <summary>The bake over a generation SHORTER than the slots it names: a frame whose ownership table grew
    /// with no colour build publishing. Oracle: these spheres put batch 1 off the light axis, so the whole
    /// generation admits nothing there, while over three slots batch 1 falls back to its on-axis geometric
    /// caster spheres and caster 3 bakes -- a stand-down admits nothing either way.</summary>
    private static bool ShortGeneration(VkBackend vk, Checker check, CasterSrcRec[] src, Sphere[] cast,
                                        uint[] cnt, DrawCmdRec[] cmd)
    {
        const int PubSlots = 3;
        var cull = new Sphere[FixtureDraws];
        for (int n = 0; n < FixtureDraws; n++)
            cull[n] = new Sphere { Center = new Vector3(n == 1 || n >= PubSlots ? 500f : 0f, 0f, -10f), Radius = 1f };

        bool ok = Fixture(vk, check, src, cull, cast, CasterGather.SetStatic, 1, 0f, 0f, cnt, cmd);
        check.Expect(!ok || cnt[0] == 2 && cnt[1] == 0,
            $"over the whole generation batch 1's casters are off the light axis and none is admitted "
          + $"(got {cnt[0]}, {cnt[1]})");

        ok &= Fixture(vk, check, src, cull, cast, CasterGather.SetStatic, 1, 0f, 0f, cnt, cmd, PubSlots);
        check.Expect(!ok || cnt[0] == 2 && cnt[1] == 1 && cmd[3].BaseInstance == 3u,
            $"over a three-slot generation the bake still runs, culls slots 0..2 against it, and admits caster 3 "
          + $"on its geometric caster sphere (got {cnt[0]}, {cnt[1]})");
        return ok;
    }

    /// <summary>The layered dispatch over two copies of the same view: the batch regions scale by the view count
    /// and each survivor's command carries its view index above the ownership slot.</summary>
    private static bool Layered(VkBackend vk, Checker check, CasterSrcRec[] src, Sphere[] cull, Sphere[] cast,
                                uint[] cnt, DrawCmdRec[] cmd)
    {
        const int viewN = 2;
        var views = new CasterViewRec[viewN];
        for (int v = 0; v < viewN; v++)
            views[v] = new CasterViewRec
            {
                Vp = Matrix4x4.Identity, Focus = Vector3.Zero, Reach = FixtureReach,
                Dir = new Vector3(0f, 0f, -1f), Along = FixtureAlong, Set = CasterGather.SetStatic, Layer = v,
            };
        CommandList cl = _s.Cmds!;
        cl.Reset();
        if (!Stage(vk, cl, src, cull, cast)) { check.Expect(false, "the layered fixture's list stages"); return false; }
        bool ran;
        fixed (CasterViewRec* vs = views) ran = DispatchLayer(vk, cl, vs, viewN, false, viewN, cull: 1);
        check.Expect(ran, "the layered fixture's dispatch records");
        if (!ran) return false;
        if (!Read(vk, check, _s.LyCnt[_s.LyAt], _s.LyCmd[_s.LyAt], cnt, cmd, FixtureDraws * viewN)) return false;
        check.Expect(cnt[0] == 4 && cnt[1] == 2,
            $"two views of the static half admit the same three casters each, counted over both views (got {cnt[0]}, {cnt[1]})");
        int tagged = 0, plain = 0;
        for (int i = 0; i < 4; i++)
            if ((cmd[i].BaseInstance >> CasterGather.ViewShift) == 1u) tagged++;
            else if (cmd[i].BaseInstance >> CasterGather.ViewShift == 0u) plain++;
        check.Expect(tagged == 2 && plain == 2,
            $"batch 0's four commands are two per view, each tagged with its own view index (got {tagged} of view 1, {plain} of view 0)");
        check.Expect((cmd[6].BaseInstance & ((1u << CasterGather.ViewShift) - 1u)) == 3u,
            "batch 1's region starts at its staged base scaled by the view count, and its command still names caster 3");
        return true;
    }

    /// <summary>The decoy generation the fixture's bounds are published over: every sphere far off the fixture
    /// light's axis, so a dispatch that bound the slot beside the live one admits no caster at all.</summary>
    private static Sphere[] Decoy(int n)
    {
        var d = new Sphere[n];
        for (int i = 0; i < n; i++) d[i] = new Sphere { Center = new Vector3(5000f, 0f, -10f), Radius = 1f };
        return d;
    }

    /// <summary>The fixture's bounds and source into <paramref name="cl"/>, sized for it: a <see cref="Decoy"/>
    /// generation first and the fixture's own over it, since what a bake binds is the generation standing when it
    /// records. <paramref name="pubN"/> publishes a generation SHORTER than the slots the bake names.</summary>
    private static bool Stage(VkBackend vk, CommandList cl, CasterSrcRec[] src, Sphere[] cull, Sphere[] cast, int pubN = -1)
    {
        ReadOnlySpan<Sphere> pub = cull.AsSpan(0, pubN < 0 ? cull.Length : pubN);
        if (!CullPassVk.PublishSpheres(vk, cl, Decoy(cull.Length))) return false;
        // a SHORT generation lands on a slot whose tail still holds the decoy's off-axis spheres, so a dispatch
        // that read past the generation's own count would cull what the exemption admits
        if (pubN >= 0 && !CullPassVk.PublishSpheres(vk, cl, Decoy(cull.Length))) return false;
        if (!CullPassVk.PublishSpheres(vk, cl, pub)) return false;
        fixed (Sphere* g = cast) RecordSpheres(vk, cl, g, cull.Length);
        _s.SrcDirty = true;
        bool ok;
        fixed (CasterSrcRec* s = src) ok = Begin(vk, cl, src.Length, FixtureGroups, s, true);
        return ok;
    }

    /// <summary>Submit the fixture's list and read its counts and commands back.</summary>
    private static bool Read(VkBackend vk, Checker check, BufferId cntBuf, BufferId cmdBuf, uint[] cnt,
                             DrawCmdRec[] cmd, int cmds)
    {
        bool ran = vk.Submit(_s.Cmds!);
        check.Expect(ran, "the fixture's submit runs");
        Array.Clear(cmd);
        bool read = ran && vk.ReadBack(cntBuf, MemoryMarshal.AsBytes(cnt.AsSpan()))
                        && vk.ReadBack(cmdBuf, MemoryMarshal.AsBytes(cmd.AsSpan(0, cmds)));
        check.Expect(!ran || read, "the fixture's counts and commands read back");
        return read;
    }

}
