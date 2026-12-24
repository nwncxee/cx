using System;
using System.Collections.Generic;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    /// <summary>The longest a texture that can be read again may stay away, in milliseconds. Oracle: a first refusal waits a
    /// second, and a frame of this check is a twentieth of one.</summary>
    private const long BackWithinMs = 1500;

    /// <summary>Found test: a texture whose upload was refused once, or whose store was locked for longer than the reads wait,
    /// comes back for a holder that asked for it once and never again; a missing or broken one is not read twice. Oracle: a
    /// device and a store that fail as often as the check says, and the reads it counts.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void HeldComesBackSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.HeldComesBack.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the registry holds the session's own textures"); return; }
        using (var on = new OracleHost(static _ => { }))
        {
            void Frame() { on.Clock.Step(50); on.Work(); Drain(); Tick(); }
            long Until(Func<bool> done, long most)
            {
                long from = on.Clock.NowMs;
                while (!done() && on.Clock.NowMs - from < most) Frame();
                return on.Clock.NowMs - from;
            }

            on.Files["cx_again_wall"] = new OracleFile();
            TexId wall = Acquire("cx_again_wall");
            on.Gpu.RefuseUpload = 1;
            Frame();
            check.Expect(StateOf(wall) == TexState.Failed, $"precondition: a refused upload leaves {StateOf(wall)}");
            int serial = InvalidateSerial;
            long took = Until(() => Resident(wall), 60_000);
            check.Expect(Resident(wall) && took <= BackWithinMs, $"one refused upload, and the held texture is {StateOf(wall)} after {took} ms");
            check.Expect(InvalidateSerial != serial, "the records that settled on the stand-in are not told to look again");

            var store = on.Files["cx_again_tile"] = new OracleFile { Busy = int.MaxValue };
            TexId tile = Acquire("cx_again_tile");
            Until(static () => false, 2000);
            check.Expect(StateOf(tile) == TexState.Failed, $"precondition: a store locked for 2 s leaves {StateOf(tile)}");
            store.Busy = 0;
            took = Until(() => Resident(tile), 60_000);
            check.Expect(Resident(tile), $"the store is free again, and the held texture is {StateOf(tile)} after {took} ms");

            int reads = 0;
            var files = on.Files;
            files["cx_again_bad"] = new OracleFile { Bad = "not an image" };
            TexId bad = Acquire("cx_again_bad"), none = Acquire("cx_again_none");
            Frame();
            var decode = _stand.Decode;
            _stand.Decode = j => { reads++; return decode!(j); };
            Until(static () => false, 200_000);
            check.Expect(reads == 0 && StateOf(bad) == TexState.Failed && StateOf(none) == TexState.Failed,
                         $"a broken and a missing file: read {reads} times more, {StateOf(bad)} and {StateOf(none)}");

            files["cx_again_gone"] = new OracleFile();
            TexId gone = Acquire("cx_again_gone");
            on.Gpu.RefuseUpload = 1;
            Frame();
            bool waits = !GaveUp(gone);
            files.Remove("cx_again_gone");
            Until(() => GaveUp(gone), 3000);
            check.Expect(waits && GaveUp(gone), "a refused texture whose file went meanwhile is looked for again and again");
            foreach (TexId id in (TexId[])[wall, tile, bad, none, gone]) Release(id);
            EvictIdle(); Frame(); DropQueued();
        }
        log.Info(check.Ok ? "TexRegistry.HeldComesBack.SelfCheck: passed" : "TexRegistry.HeldComesBack.SelfCheck: FAILED");
    }

    /// <summary>Found test: whoever holds a texture whose first uploads were refused is served once there is room, by asking as it
    /// asks each frame, and holds it once; nobody takes the refusal for a texture that will never come. Oracle: every kind of
    /// holder there is, a device that refuses twice (a panel has two loads under way at once), and the references counted over the table's slots.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void HoldersComeBackSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.HoldersComeBack.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the registry holds the session's own textures"); return; }
        TexHolderCase[] cases =
        [
            AlloyRenderer.FlowMapHolder(), DbGui.EnvMapHolder(), Halos.FlareHolder(), GobGlow.GlowHolder(), FrameSnapshot.NoiseHolder(),
            EmitterSim.EmitterHolder(log), Weather.StormHolder(), CX.Services.Radial.RadialIconsPlt.IconHolder(),
        ];
        using (var on = new OracleHost(static _ => { }))
        {
            Action<string>? tap = log.Tap;
            foreach (TexHolderCase c in cases)
            {
                var heard = new List<string>();
                on.Files[c.Resref] = new OracleFile { Type = c.What == "the radial icons" ? PltResType : DdsResType };
                on.Gpu.RefuseUpload = 2;
                // These two make do without for now: the icon looks again at each draw, the lightning when the serial moves.
                bool makesDo = c.What is "the radial icons" or "the lightning's colour";
                int serial = InvalidateSerial;
                bool gaveUp = false, failed = false;
                int frames = 0;
                log.Tap = heard.Add;
                try
                {
                    for (; frames < 100; frames++)
                    {
                        c.Ask();
                        on.Clock.Step(50); on.Work(); Drain(); Tick();
                        TexState st = StateOf(Named(c.Resref));
                        failed |= st == TexState.Failed;
                        if (st == TexState.Resident) break;
                        if (!makesDo) gaveUp |= c.GaveUp?.Invoke() == true && !Resident(Named(c.Resref));
                    }
                    c.Ask();
                }
                finally { log.Tap = tap; }
                int refs = RefsOf(c.Resref);
                heard.RemoveAll(static l => l.Contains("did not load --", StringComparison.Ordinal) || l.Contains("texcov:", StringComparison.Ordinal));
                check.Expect(failed && Resident(Named(c.Resref)) && refs == 1, $"{c.What}: refused {failed}, then {StateOf(Named(c.Resref))} after {frames} frames, held {refs} times");
                check.Expect(InvalidateSerial != serial, $"{c.What}: what settled without it is not told that it came");
                check.Expect(!gaveUp && heard.Count == 0, $"{c.What}: gave the texture up for good{(heard.Count > 0 ? $", and said \"{heard[0]}\"" : "")}");
                c.Drop();
            }
            AlloyEnvMap.RefusedSelfCheck(check, log, name => on.Files[name] = new OracleFile(), n => on.Gpu.RefuseUpload = n,
                                         () => { on.Clock.Step(50); on.Work(); Drain(); Tick(); });
            EvictIdle(); Drain(); Tick(); DropQueued();
        }
        log.Info(check.Ok ? $"TexRegistry.HoldersComeBack.SelfCheck: passed ({cases.Length + 1} holders)" : "TexRegistry.HoldersComeBack.SelfCheck: FAILED");
    }

    /// <summary>Many textures refused at once: a frame with none due does nothing and allocates nothing, and what is due is spread
    /// over the frames. Oracle: the bound of <see cref="AgainPerFrame"/>, the loads counted, and the clock for the line it logs.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void ManyRefusedSelfCheck(ExtenderLog log)
    {
        const int many = 15_000, quiet = 20_000;
        var check = new Checker(log, "TexRegistry.ManyRefused.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the registry holds the session's own textures"); return; }
        double none = 0, held = 0, busiest = 0;
        using (var on = new OracleHost(static _ => { }))
        {
            double Idle()
            {
                double least = double.MaxValue;
                for (int round = 0; round < 5; round++)
                {
                    long t = System.Diagnostics.Stopwatch.GetTimestamp();
                    for (int k = 0; k < quiet; k++) LoadFailedAgain();
                    least = Math.Min(least, System.Diagnostics.Stopwatch.GetElapsedTime(t).TotalNanoseconds / quiet);
                }
                return least;
            }
            none = Idle();
            var ids = new TexId[many];
            for (int k = 0; k < many; k++)
            {
                on.Files[$"cx_many_{k}"] = new OracleFile { Bytes = 16 };
                ids[k] = Acquire($"cx_many_{k}", priority: false);
            }
            int refused = 0;
            for (int k = 0; k < 2000 && refused < many; k++)
            {
                on.Gpu.RefuseUpload = int.MaxValue;
                on.Work(); Drain(); Tick();
                refused = 0;
                foreach (TexId id in ids) if (StateOf(id) == TexState.Failed) refused++;
            }
            check.Expect(refused == many, $"precondition: {refused} of {many} refused");
            AllocMark mark = AllocMark.Start();
            held = Idle();
            long bytes = mark.Delta();
            check.Expect(bytes == 0, $"{bytes} bytes allocated by frames with nothing due");

            on.Gpu.RefuseUpload = 0;
            on.Clock.Step(1000);
            int most = 0, frames = 0, back = 0;
            for (; frames < 4000 && back < many; frames++)
            {
                long t = System.Diagnostics.Stopwatch.GetTimestamp();
                LoadFailedAgain();
                busiest += System.Diagnostics.Stopwatch.GetElapsedTime(t).TotalNanoseconds;
                int queued = Queued(WorkList.In).Length;
                most = Math.Max(most, queued);
                on.Clock.Step(16); on.Work(); Drain(); FileLanded();
                back += queued;
            }
            busiest /= Math.Max(frames, 1);
            int here = 0;
            foreach (TexId id in ids) if (Resident(id)) here++;
            check.Expect(here == many && most <= AgainPerFrame, $"{here} of {many} came back over {frames} frames, at most {most} in one");
            foreach (TexId id in ids) Release(id);
            EvictIdle(); Drain(); Tick(); DropQueued();
        }
        log.Info(check.Ok ? $"TexRegistry.ManyRefused.SelfCheck: passed (a frame with none due {none:F0} ns with none held, {held:F0} ns with {many}; one with {AgainPerFrame} due {busiest / 1000:F1} us)"
                          : "TexRegistry.ManyRefused.SelfCheck: FAILED");
    }

    /// <summary>The live texture of that name, or none.</summary>
    private static TexId Named(string resref)
    {
        for (int i = 1; i < Watermark; i++)
            if (_state[i] != TexState.Free && string.Equals(_called[i], resref, StringComparison.OrdinalIgnoreCase)) return TexId.Make(i, _gen[i]);
        return default;
    }
}

internal static unsafe partial class TexRegistry
{
    /// <summary>Runs <paramref name="body"/> on a table of its own where every name is a good cutout texture, and gives it a
    /// frame to call and the device's refusals to set.</summary>
    internal static void WithEveryFile(Action<Action, Action<int>> body)
    {
        using var on = new OracleHost(static _ => { });
        _stand.Locate = static (string resref, ushort? t, bool _, out TexLocation loc, out TexKind found, out string? why) =>
        {
            (loc, found, why) = (default, TexKind.Plain, null);
            if (t == TextFontLoad.ResTxi) return false;
            loc = new TexLocation(KindErf, 1, resref, 0, 64, 64, false, DdsResType);
            return true;
        };
        _stand.Decode = static j => { j.W = j.H = 4; j.Levels = 1; j.Bytes = 64; j.Compressed = true; j.Cov = TexCoverage.Cutout; return null; };
        body(() => { on.Clock.Step(50); on.Work(); Drain(); Tick(); }, n => on.Gpu.RefuseUpload = n);
        DropQueued();
    }
}

internal static partial class DbSelfCheck
{
    /// <summary>Found test: a model stays in memory, and the texture of one of its parts whose upload was refused comes back,
    /// though a recipe asks for it once; its part is then sorted by the alpha it turned out to have. Oracle: a hand-built model
    /// of four textured parts, and the three whose upload was not refused.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void RecipeComesBackSelfCheck(ExtenderLog log)
    {
        EvictionSuite(log, "DbSelfCheck.RecipeComesBack.SelfCheck", static check =>
        {
            RecipeFloor();
            var src = new ResidencySource();
            string[] names = Models(src, "cx_agm", 1, 4);
            ModelCache.SetSource(src);
            try
            {
                TexRegistry.WithEveryFile((frame, refuse) =>
                {
                    ModelDef m = ModelCache.Acquire(names[0])!;
                    var recipes = new int[m.Nodes.Length - 1];
                    for (int n = 1; n < m.Nodes.Length; n++) recipes[n - 1] = DrawRecipe.Intern(m, n, plan: false);
                    int There(TexState st) => Array.FindAll(recipes, r => TexRegistry.StateOf(DrawRecipe.Tex(r, 0)) == st).Length;
                    void Frame() { frame(); DrawRecipe.Pump(); DrawRecipe.Reclassify(); }
                    refuse(1);
                    Frame();
                    check.Expect(There(TexState.Failed) == 1 && There(TexState.Resident) == 3, $"precondition: {There(TexState.Failed)} of 4 refused, {There(TexState.Resident)} there");
                    for (int k = 0; k < 30; k++) Frame();
                    check.Expect(There(TexState.Resident) == 4, $"a second and a half later {There(TexState.Resident)} of 4 parts have their texture");
                    var classes = new HashSet<int>();
                    foreach (int r in recipes) classes.Add(DrawRecipe.Cls(r));
                    check.Expect(classes.Count == 1 && classes.Contains((int)AlloyClass.Cutout), $"the four cutout parts are of class {string.Join(", ", classes)}, not {(int)AlloyClass.Cutout}");
                    ModelCache.Release(m);
                    while (ModelCache.EvictLeastRecent()) { }
                    for (int k = 0; k < 4; k++) Frame();
                });
            }
            finally { EndEviction(TexturesOf(names, 4)); }
        });
    }
}
