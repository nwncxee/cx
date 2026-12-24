using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    /// <summary>The rows <see cref="TexOracle"/> compares. With <paramref name="said"/>, every slot a step moved is written
    /// there too. <paramref name="kept"/> hears of each scene that kept a seat of the jobs or the notes.</summary>
    internal static List<string> OracleRows(StringBuilder? said, Action<string>? kept = null) => new OracleScript(said, kept).Run();

    /// <summary>The fixed script: each scene starts from an empty table, and each step of it is three rows.</summary>
    private sealed class OracleScript(StringBuilder? said, Action<string>? kept)
    {
        private readonly List<string> _rows = [];
        private readonly StringBuilder _answers = new();
        private string _scene = "";
        private OracleHost _on = null!;
        private OracleDevice Gpu => _on.Gpu;

        internal List<string> Run()
        {
            Scene("names", Names);
            Scene("sources", Sources);
            Scene("order", Order);
            Scene("reload", Reload);
            Scene("preview", Preview);
            Scene("lanes", () => Lanes(hold: false));
            Scene("lanes held", () => Lanes(hold: true));
            Scene("lanes without previews", Waits);
            Scene("drain time", DrainTime);
            Scene("room", Room);
            Scene("busy", Busy);
            Scene("refusals", Refusals);
            Scene("bad files", BadFiles);
            Scene("idle", Idle);
            Scene("budget", Budgets);
            Scene("module", Module);
            Scene("reset all", ResetAll);
            Scene("loss", Loss);
            Scene("sampler", Sampler);
            Scene("urgent", Urgent);
            Scene("at once", AtOnce);
            Scene("masks", Masks);
            Scene("coverage", CoverageList);
            Scene("flipbook", Flipbook);
            Scene("sole", Sole);
            Scene("recycled", Recycled);
            Scene("full", Full);
            return _rows;
        }

        private void Scene(string name, Action play)
        {
            _scene = name;
            _answers.Clear();
            (int Jobs, int Notes) had = SeatsTaken();
            using (_on = new OracleHost(Say))
            {
                play();
                _on.Back();
                DropQueued();
            }
            (int jobs, int notes) = SeatsTaken();
            if ((jobs, notes) != had) kept?.Invoke($"scene \"{name}\" kept {jobs - had.Jobs} jobs and {notes - had.Notes} notes out of their seats");
        }

        private void Say(string what) => _answers.Append(_answers.Length == 0 ? "" : ", ").Append(what);

        private void Step(string name)
        {
            string key = $"{_scene}: {name}", answers = _answers.Length == 0 ? "-" : _answers.ToString();
            _answers.Clear();
            said?.Append(key).Append('\n');
            if (answers.Length > 1200) { said?.Append("    ").Append(answers).Append('\n'); answers = $"{answers[..400]} .. {answers[^200..]} ({answers.Length} characters, {OracleHost.Digest(answers)})"; }
            _rows.Add($"answers\t{key}\t{answers}");
            _rows.Add($"slots\t{key}\t{_on.Slots(said)}");
            _rows.Add($"books\t{key}\t{_on.Books()}");
        }

        // ---- shorthand ----

        private TexId Get(string resref, bool priority = true, TexKind kind = TexKind.Auto, int cell = 0, bool cuts = false)
        {
            TexId id = Acquire(resref, kind, cell, cuts, priority);
            Say($"{resref}={OracleHost.Id(id)}");
            return id;
        }

        private TexId[] Many(string stem, int n, OracleFile like, bool priority)
        {
            var ids = new TexId[n];
            for (int k = 0; k < n; k++)
            {
                string name = $"{stem}{k:d3}";
                _on.Files[name] = new OracleFile { Source = like.Source, Type = like.Type, Bytes = like.Bytes, Tail = like.Tail, Cov = like.Cov };
                ids[k] = Acquire(name, priority: priority);
            }
            Say($"{stem}: {n} from {OracleHost.Id(ids[0])} to {OracleHost.Id(ids[^1])}");
            return ids;
        }

        /// <summary>One whole frame: the workers do what they may, the drain uploads, the tick files.</summary>
        private void Frame(string name)
        {
            _on.Work(); Drain(); Tick();
            Step(name);
        }

        private void Frames(int n) { for (; n > 0; n--) { _on.Work(); Drain(); Tick(); } }

        /// <summary><paramref name="name"/> resident, with no step of its own.</summary>
        private TexId Loaded(string name, long bytes = 1 << 16, OracleFile? f = null)
        {
            _on.Files[name] = f ?? new OracleFile { Bytes = bytes };
            TexId id = Acquire(name);
            Frames(2);
            return id;
        }

        private void Draws(params TexId[] ids) { foreach (TexId id in ids) Say(OracleHost.Draw(id)); }

        private static int Part() => SceneDb.Parts.Alloc().Index;

        // ---- the scenes ----

        private void Names()
        {
            _on.Files["orc_a"] = new(); _on.Files["orc_b"] = new();
            TexId a = Get("orc_a"), upper = Get("ORC_A"), cell = Get("orc_a", cell: 3);
            Step("one name, one name in capitals, one of its cells");
            Get(""); Get("orc_a", cell: MaxCells); Get("orc_a", cell: -1);
            Step("no name, a cell past the last, a cell below 0");
            TexId b = Get("orc_b", kind: TexKind.Plain, cuts: true);
            Say($"forgets a held one {Forget("orc_a")}, one nobody has {Forget("orc_none")}");
            Step("a second name, and names forgotten");
            Frame("both load");
            Release(upper); Release(a); Release(a);
            Step("let go, and once too often");
            Say($"forgets {Forget("orc_A")}, again {Forget("orc_a")}, its cell {Forget("orc_a", 3)}");
            Draws(a, cell);
            Step("an idle one forgotten");
            TexId c = Swap(b, "orc_a");
            Say($"swapped to {OracleHost.Id(c)}");
            Release(a);
            Draws(a, b, c);
            Step("a swap onto the slot just freed, and the old handle let go again");
            Release(default); Release(new TexId(0xFFFF_FFFF));
            Say($"slot 0 is {Valid(TexId.Make(0, 1))}, a slot nothing took {Valid(TexId.Make(77, 1))}");
            Step("handles that name nothing");
            Frame("the new one loads");
        }

        private void Sources()
        {
            (string, byte)[] sources = [("bif", KindBif), ("erf", KindErf), ("loose", KindLoose), ("sync", KindNwSync)];
            (string, ushort)[] types = [("dds", DdsResType), ("tga", TgaResType), ("plt", PltResType)];
            foreach ((string sn, byte s) in sources)
                foreach ((string tn, ushort t) in types)
                    _on.Files[$"orc_{sn}_{tn}"] = new OracleFile { Source = s, Type = t, Layers = (ushort)(t == PltResType ? 0x2A : 0), Cov = t == TgaResType ? TexCoverage.Cutout : TexCoverage.Opaque };
            foreach (string name in new List<string>(_on.Files.Keys)) Get(name);
            Step("one of each, wanted now");
            Frame("they load at once");
            Gpu.Lane = true;
            foreach (string name in new List<string>(_on.Files.Keys)) Get(name, priority: false, cell: 1);
            Step("one of each, wanted some time");
            Frame("they are staged");
            Frame("they land");
            TexId plt = Get("orc_bif_dds", kind: TexKind.Plt, cell: 2), plain = Get("orc_bif_plt", kind: TexKind.Plain, cell: 2), none = Get("orc_nobody");
            Draws(plt, plain, none);
            Step("a kind the file is not, and a name with no file");
            Frame("what the odd ones came to");
        }

        private void Order()
        {
            Many("orc_o", 6, new(), priority: false);
            Step("six asked for");
            _on.Take(4); _on.Back(reversed: true);
            Step("four done, handed back last first");
            Drain();
            Step("uploaded in the order they came back");
            _on.Take(2);
            Release(TexId.Make(5, 1));
            TexId again = Get("orc_o004");
            _on.Back(); Drain(); Tick();
            Draws(again);
            Step("one let go and asked for again while a worker had it");
            Release(TexId.Make(1, 1)); Forget("orc_o000");
            TexId other = Loaded("orc_other");
            Draws(TexId.Make(1, 1), other);
            Step("a slot given to another name");
            _on.Arrive(TexId.Make(1, 1), 900); _on.Arrive(other, 901); _on.Arrive(TexId.Make(2, 1), 902, preview: true);
            Tick(); Drain();
            Step("results for the old name, a second for the new one, a preview after the whole");
            _on.Files["orc_gone"] = new();
            TexId gone = Get("orc_gone", priority: false);
            _on.Take(1);
            Release(gone); Say($"forgotten {Forget("orc_gone")}");
            _on.Files["orc_heir"] = new();
            TexId heir = Get("orc_heir", priority: false);
            _on.Back(); Drain(); Tick();
            Draws(gone, heir);
            Step("a result for a slot that changed hands while it was read");
            Frame("the heir loads");
        }

        private void Reload()
        {
            TexId a = Loaded("orc_r"), cell = Get("orc_r", cell: 1);
            int part = Part();
            Frames(2);
            Step("a texture and its cell");
            _on.Put("orc_r", new OracleFile { Bytes = 1 << 17, Cov = TexCoverage.Blended });
            QueueReset("ORC_R"); QueueReset("orc_unknown"); QueueReset("orc_r");
            Step("a server puts another file under the name");
            Tick();
            AddDependent(a, part); AddDependent(a, part); AddDependent(cell, part);
            Draws(a, cell);
            Step("the tick reloads both");
            _on.Take(8);
            _on.Put("orc_r", new OracleFile { Bytes = 1 << 18 });
            QueueReset("orc_r"); Tick();
            Step("and a third file while the second is read");
            _on.Back(); Drain(); Tick();
            Draws(a, cell);
            Step("the second file's results come in");
            Frame("the third file");
            Draws(a, cell);
            _on.Work(); Drain();
            QueueReset("orc_r"); FlushResets();
            Step("a reset with nothing in the way");
            _on.Work(); Drain();
            _on.Put("orc_r", new OracleFile { Cov = TexCoverage.Cutout });
            QueueReset("orc_r"); Tick();
            Draws(a);
            Step("a reset before the tick files a result");
            Gpu.Lane = true; Gpu.Finishes = 0;
            Frame("staged");
            QueueReset("orc_r"); Tick();
            Gpu.Finishes = 9; Drain(); Tick();
            Step("a reset while it was in transfer");
            Frames(3);
            Draws(a, cell);
            Step("settled");
            Release(cell);
            QueueResetMany(["orc_r", "", "orc_r"]); Tick();
            Step("a reset lets an idle one go");
        }

        private void Preview()
        {
            _on.Files["orc_p"] = new OracleFile { Bytes = 1 << 20, Tail = 5000, Cov = TexCoverage.Cutout };
            _on.Files["orc_q"] = new OracleFile { Source = KindNwSync, Bytes = 1 << 20, Tail = 5000 };
            _on.Files["orc_v"] = new OracleFile { Bytes = 1 << 20, Tail = 5000 };
            TexId p = Get("orc_p"), q = Get("orc_q"), v = Get("orc_v");
            int one = Part(), two = Part();
            AddDependent(p, one); AddDependent(p, two); AddDependent(q, two); AddDependent(v, one);
            Step("three with previews, one from the store that gives none");
            _on.Work(); Drain();
            Step("uploaded");
            Tick();
            Draws(p, q, v);
            Step("the previews are filed");
            AddDependent(p, one); AddDependent(q, two);
            _on.Work(); Drain(); Tick();
            Draws(p, q, v);
            Step("the whole chains");
            Drain();
            Step("the previews' images go");
            _on.Files["orc_w"] = new OracleFile { Bytes = 1 << 20, Tail = 5000 };
            TexId w = Get("orc_w");
            _on.Work(); Drain(); Tick();
            _on.Files["orc_w"].Bad = "the file is broken";
            _on.Work(); Drain(); Tick();
            Draws(w);
            Step("a preview whose whole chain cannot be read");
            Release(w); w = Get("orc_w");
            Draws(w);
            Step("let go and asked for again");
            _on.Files["orc_y"] = new(); _on.Files["orc_z"] = new();
            TexId y = Get("orc_y");
            AddDependent(y, one); Release(y); Say($"forgotten {Forget("orc_y")}");
            TexId z = Get("orc_z");
            AddDependent(z, one); AddDependent(z, two);
            Step("a slot let go while parts waited on it, and its next name");
            Frame("which loads and tells its own");
            Renderer.TexPreview.V = false;
            _on.Files["orc_x"] = new OracleFile { Bytes = 1 << 20, Tail = 5000 };
            Get("orc_x");
            Frame("with previews off");
        }

        private void Lanes(bool hold)
        {
            LightmapBake.Hold = hold;
            Many("orc_f", 80, new OracleFile { Bytes = 300 << 10 }, priority: true);
            Many("orc_s", 150, new OracleFile { Bytes = 1 << 20 }, priority: false);
            Step("80 wanted now, 150 wanted some time");
            _on.Work();
            Step("the workers fill the lanes");
            Drain();
            Step("one drain");
            Tick();
            Step("the tick offers more");
            for (int k = 0; k < 4; k++) Frame($"frame {k}");
            Frames(40);
            Step("until nothing is left");
            Many("orc_h", 6, new OracleFile { Bytes = 20 << 20 }, priority: false);
            for (int k = 0; k < 3; k++) Frame($"huge ones {k}");
            Say($"in flight {InFlight}, fast {FastInFlight}");
            Many("orc_g", 4, new OracleFile { Bytes = 9 << 20 }, priority: true);
            Many("orc_i", 4, new OracleFile { Bytes = 9 << 20 }, priority: false);
            for (int k = 0; k < 3; k++) Frame($"two lanes over one frame's bytes {k}");
        }

        private void Waits()
        {
            Renderer.TexPreview.V = false;
            Many("orc_a", 200, new(), priority: true);
            Step("200 with one lane");
            for (int k = 0; k < 6; k++) Frame($"frame {k}");
        }

        private void DrainTime()
        {
            Gpu.UploadMs = 1.25;
            Many("orc_t", 7, new(), priority: false);
            Many("orc_u", 5, new(), priority: true);
            for (int k = 0; k < 4; k++) Frame($"slow uploads {k}");
            LightmapBake.Hold = true;
            Many("orc_v", 7, new(), priority: false);
            Frame("slow uploads under the hold");
            LightmapBake.Hold = false;
            Gpu.UploadMs = 5;
            Many("orc_w", 2, new(), priority: true); Many("orc_x", 2, new(), priority: false);
            for (int k = 0; k < 4; k++) Frame($"each past the frame's time {k}");
        }

        private void Room()
        {
            Gpu.Lane = true; Gpu.Room = 200 << 10; Gpu.Finishes = 1;
            TexId[] ids = Many("orc_m", 6, new OracleFile { Bytes = 64 << 10 }, priority: false);
            for (int k = 0; k < 3; k++) Frame($"little room {k}");
            Gpu.Room = 1 << 30; Gpu.Finishes = 9; Gpu.NewestFirst = true;
            Frame("room again, the newest first");
            Release(ids[5]); Forget("orc_m005");
            Frame("one forgotten in transfer");
            Many("orc_n", 2, new OracleFile { Bytes = 64 << 10 }, priority: true);
            Gpu.Room = 10;
            Frame("none for the first of a lane");
            Gpu.Room = 1 << 30; Gpu.Parks = true;
            Many("orc_k", 1, new(), priority: true);
            Frame("parked in memory");
            Gpu.Parks = false; Gpu.Finishes = 0;
            Many("orc_l", 2, new(), priority: true);
            Frame("in transfer");
            LightmapBake.Hold = true; Gpu.Finishes = 9;
            Many("orc_j", 1, new(), priority: true);
            Frame("the hold uploads at once, and polls");
        }

        private void Busy()
        {
            _on.Files["orc_b"] = new OracleFile { Busy = 2 };
            _on.Files["orc_c"] = new OracleFile { Busy = 99 };
            TexId b = Get("orc_b"), c = Get("orc_c");
            Frame("the store is locked");
            _on.Clock.Step(99); Frame("99 ms");
            _on.Clock.Step(1); Frame("100 ms");
            _on.Clock.Step(199); Frame("199 more");
            _on.Clock.Step(1); Frame("200 more");
            Frame("one loads");
            for (int k = 3; k <= 6; k++) { _on.Clock.Step(100 * k); Frames(2); Step($"try {k}"); }
            Draws(b, c);
            _on.Clock.Step(1000);
            _on.Files["orc_c"].Busy = 0;
            c = Get("orc_c");
            Frame("given up, and asked for again a second later");
            _on.Files["orc_d"] = new OracleFile { Busy = 1 }; _on.Files["orc_e"] = new OracleFile { Busy = 1 };
            TexId d = Get("orc_d"), e = Get("orc_e");
            Frames(1);
            PromoteUrgent(d);
            Step("wanted by a panel while it waits");
            Release(e); Forget("orc_e");
            Step("another forgotten while it waits");
            _on.Clock.Step(50);
            _on.Files["orc_heir"] = new OracleFile { Busy = 1 };
            TexId heir = Get("orc_heir");
            Frames(1);
            Step("a waiting slot given to another that waits too");
            PromoteUrgent(heir);
            _on.Clock.Step(50); Tick();
            Step("the first one's wait ends");
            _on.Clock.Step(50); Tick();
            Step("the second one's");
            Frame("both load");
            Frame("settled");
            _on.Files["orc_z"] = new OracleFile { Busy = 1 };
            TexId z = Get("orc_z");
            Frames(1);
            QueueReset("orc_z"); Tick();
            Step("a reset while it waits");
            _on.Clock.Step(100); Frame("its wait ends");
            Draws(d, heir, z);
            Step("what they draw");
        }

        private void Refusals()
        {
            Gpu.RefuseUpload = 1;
            _on.Files["orc_a"] = new();
            TexId a = Get("orc_a");
            int part = Part();
            AddDependent(a, part);
            Frame("the device refuses it");
            Draws(a);
            _on.Clock.Step(999); Get("orc_a");
            Step("asked for 999 ms on");
            _on.Clock.Step(1); Get("orc_a"); Get("orc_a");
            Step("and at a second, twice");
            Frame("it loads");
            Gpu.Lane = true; Gpu.RefuseBegin = 1;
            _on.Files["orc_b"] = new();
            Get("orc_b");
            Frame("staging refused");
            Gpu.RefuseSubmit = 1;
            Many("orc_c", 3, new(), priority: false);
            Frame("the queue refuses three");
            _on.Clock.Step(1000);
            Get("orc_c001"); Get("orc_b");
            Gpu.Changed = true;
            Frames(1); Frame("the device changed under two");
            Gpu.Changed = false; Gpu.New = true;
            _on.Clock.Step(1000);
            Get("orc_c001");
            Frames(1);
            Frame("it loads on the new one");
            Gpu.New = true; Get("orc_b"); Frames(1); Gpu.New = true;
            Frame("a new device while one was in transfer");
            Gpu.Lane = false; Gpu.NoHandles = true;
            _on.Files["orc_d"] = new();
            TexId d = Get("orc_d");
            Frame("a device that mints no handle");
            Release(d); d = Get("orc_d");
            Frame("let go and back");
            Draws(d);
            Step("draws by name");
        }

        private void BadFiles()
        {
            _on.Files["orc_a"] = new OracleFile { Bad = "not a texture" };
            TexId a = Get("orc_a"), none = Get("orc_none");
            int part = Part();
            AddDependent(a, part); AddDependent(none, part);
            Frame("a broken file and a missing one");
            _on.Clock.Step(100_000);
            Get("orc_a"); Get("orc_none"); PromoteUrgent(a);
            Frame("asked for much later");
            _on.Files["orc_a"].Bad = null; _on.Files["orc_none"] = new();
            Release(a); Release(a); a = Get("orc_a");
            Frame("mended, let go and asked for again");
            Draws(a, none);
            QueueReset("orc_a"); QueueReset("orc_none");
            Frame("both reset");
            Frame("and loaded");
            Draws(a, none);
            Step("what they draw");
        }

        private void Idle()
        {
            var ids = new TexId[6];
            for (int k = 0; k < 6; k++) ids[k] = Loaded($"orc_i{k}", (k + 1) << 20);
            Step("six textures of 1 to 6 MiB");
            foreach (int k in (int[])[2, 0, 4, 1]) Release(ids[k]);
            Drain();
            Step("four let go");
            TexId back = Get("orc_i0");
            Release(back);
            Drain();
            Step("one seen again and let go");
            Say($"held {HeldBytes >> 20} MiB");
            _on.Budget(15); Tick();
            Step("a budget of 15");
            _on.Budget(14); Tick();
            Step("of 14");
            _on.Budget(13); Tick();
            Step("of just what is there");
            _on.Budget(12); Tick();
            Step("of one less");
            _on.Budget(5); Tick(); Drain();
            Step("of 5, under what is held");
            _on.Budget(100);
            Release(ids[3]); Release(ids[5]);
            Say($"let go {EvictIdle() >> 20} MiB");
            Drain();
            Step("every idle one, whatever the budget");
            TexId f = Get("orc_i0");
            _on.Take(1); Release(f); _on.Budget(0); Tick();
            _on.Back(); Drain(); Tick();
            Step("an idle one still being read, under no budget");
        }

        private void Budgets()
        {
            var ids = new TexId[8];
            for (int k = 0; k < 8; k++) ids[k] = Loaded($"orc_b{k}", 10 << 20);
            for (int k = 0; k < 6; k++) { int at = k; if (k < 3) Release(ids[k]); else _on.Models.Enqueue(() => { if (at != 4) Release(ids[at]); }); }
            Step("80 MiB, three idle, three more under models");
            TexBudget.BeginPeriod(TexBudget.InputsFrom(-1, 0, 100L << 20, 0));
            Say($"budget {BudgetBytes()}"); Tick();
            Step("nine tenths of a heap of 100");
            TexBudget.BeginPeriod(TexBudget.InputsFrom(-1, 100L << 20, 200L << 20, 25L << 20));
            Say($"budget {BudgetBytes()}"); Tick();
            Step("less 25 that are not textures");
            RefusedForRoom(20 << 20);
            Step("20 refused for room");
            _on.Budget(50); Tick();
            Step("a budget of just what is held");
            _on.Budget(45); Tick();
            Step("models go, one of them holding nothing alone");
            _on.Budget(5); Tick();
            Say(BudgetLine());
            Step("past every model");
            Drain();
            _on.Budget(100); Tick();
            Say(BudgetLine());
            Step("a period with room again");
        }

        private void Module()
        {
            TexId held = Loaded("orc_h"), idle = Loaded("orc_i"), failed;
            _on.Files["orc_f"] = new OracleFile { Bad = "broken" };
            failed = Get("orc_f"); Frames(1);
            Release(idle);
            _on.Files["orc_l"] = new();
            TexId loading = Get("orc_l", priority: false);
            QueueReset("orc_h");
            Step("one held, one idle, one failed, one loading, one reset");
            (int r, int d) = ModuleEdge();
            Say($"retired {r}, out of the index {d}");
            Draws(held, idle, failed, loading);
            Step("the module changes");
            _on.Put("orc_h", new OracleFile { Bytes = 1 << 18 });
            TexId fresh = Get("orc_h"), i2 = Get("orc_i");
            QueueReset("orc_h");
            Frame("the next one's own of the same names, and a reset");
            Frame("loaded");
            Draws(held, fresh, i2, loading);
            Say($"forgets the held one {Forget("orc_h")}");
            (r, d) = ModuleEdge();
            Say($"retired {r}, out of the index {d}");
            Step("and once more");
            Release(held); Release(failed); Release(loading); Release(fresh);
            Draws(held, failed, loading, fresh);
            Drain();
            Step("the held ones let go");
        }

        private void ResetAll()
        {
            TexId a = Loaded("orc_a"), b = Loaded("orc_b"), c = Loaded("orc_c");
            Release(c); ModuleEdge();
            TexId d = Loaded("orc_d"), e = Loaded("orc_e");
            Release(e);
            _on.Files["orc_x"] = new OracleFile { Bad = "broken" };
            Get("orc_x"); Frames(1);
            Step("two of the last module, one held, one idle, one failed");
            QueueResetAllLive();
            Step("everything is to be read again");
            Tick();
            Draws(a, b, d, e);
            Step("the tick");
            Frames(2);
            Draws(a, b, d);
            Step("settled");
        }

        private void Loss()
        {
            TexId a = Loaded("orc_a"), idle = Loaded("orc_idle"), dead = Loaded("orc_dead"), failed;
            _on.Files["orc_bad"] = new OracleFile { Bad = "broken" };
            failed = Get("orc_bad"); Frames(1);
            Release(idle);
            Gpu.Lane = true; Gpu.Finishes = 0;
            Many("orc_m", 2, new(), priority: false);
            Frames(1);
            Gpu.Lane = false;
            Many("orc_l", 1, new(), priority: false);
            _on.Work(); Drain();
            Many("orc_o", 1, new(), priority: false); Many("orc_p", 1, new(), priority: true);
            _on.Work();
            Many("orc_h", 1, new(), priority: false);
            _on.Take(1);
            Many("orc_w", 1, new(), priority: false);
            _on.Files["orc_u"] = new(); TexId u = Get("orc_u"); PromoteUrgent(u);
            _on.Files["orc_y"] = new OracleFile { Busy = 1 };
            RequestSampler(a, clamp: true, nearest: null, mipmap: null);
            Release(dead); Forget("orc_dead");
            Step("something in every hand");
            Gpu.Lose(); ContextLost();
            Draws(a, idle, failed, u);
            Step("the device is lost");
            _on.Back(); Drain();
            Step("a result read before it comes back");
            Tick();
            Step("the tick after it");
            for (int k = 0; k < 3; k++) Frame($"reloading {k}");
            Draws(a, failed, u);
            Step("what they draw");
            Get("orc_y"); Frames(1);
            Gpu.Lose(); ContextLost();
            _on.Clock.Step(100); Frame("lost again with a retry due");
            Frames(3);
            Gpu.Lose(); ContextLost(); Gpu.Lose(); ContextLost();
            Step("lost twice over");
            Frames(3);
            Step("settled");
        }

        private void Sampler()
        {
            TexId a = Loaded("orc_a");
            int part = Part();
            Say($"nothing new {RequestSampler(a, false, false, true)}, clamp {RequestSampler(a, true, null, null)}, again {RequestSampler(a, true, null, null)}");
            Step("asked to clamp");
            Drain();
            Step("the drain copies it");
            Tick(); Drain();
            Step("and the old image goes");
            Gpu.RefuseClone = 1; RequestSampler(a, null, true, null); Drain();
            Step("a copy refused");
            Drain(); Tick(); Drain();
            Step("and made");
            Gpu.RefuseName = 1; RequestSampler(a, null, null, false); Drain();
            Step("no name for a copy");
            Release(a); Drain();
            TexId b = Get("orc_a");
            AddDependent(b, part);
            Draws(b);
            Step("let go and back: its handle is due");
            Drain(); Tick();
            Draws(b);
            Step("minted, and its part told");
            _on.Files["orc_c"] = new OracleFile { Txi = "clamp 3\nfilter 0\nmipmap 0\n" };
            TexId c = Get("orc_c");
            Say($"{RequestSampler(c, false, true, null)} {RequestSampler(c, true, null, null)} {RequestSampler(c, false, null, null)}");
            Step("asked before it loads, over a .txi that says otherwise");
            Frame("the .txi keeps to what was not asked");
            QueueReset("orc_c"); QueueReset("orc_a"); Tick();
            Step("reset, what was asked stays");
            Frames(3);
            Step("and is read again");
            RequestSampler(c, true, null, null); Release(c); Drain();
            Step("asked, then let go");
            Say($"{RequestSampler(c, null, false, null)}"); Forget("orc_c"); Drain();
            Say($"{RequestSampler(c, null, true, null)}");
            Step("asked while idle, then forgotten");
        }

        private void Urgent()
        {
            _on.Files["orc_w"] = new OracleFile { Tail = 4000 };
            Many("orc_s", 3, new(), priority: true);
            TexId w = Get("orc_w");
            PromoteUrgent(w); PromoteUrgent(w); PromoteUrgent(default);
            Step("a panel wants the last of four");
            _on.Take(1); _on.Back();
            Step("it is read first");
            Drain(); Tick(); PromoteUrgent(w);
            Draws(w);
            Step("and drawn whole");
            Frame("its other read comes to nothing");
            Gpu.RefuseUpload = 2;
            _on.Files["orc_f"] = new();
            TexId f = Get("orc_f", priority: false); PromoteUrgent(f);
            Frames(1); PromoteUrgent(f);
            Draws(f);
            Step("refused by the device");
            _on.Clock.Step(1000); PromoteUrgent(f);
            Step("a second on");
            Frame("and drawn");
            TexId[] many = Many("orc_g", 40, new OracleFile { Bytes = 1 << 20 }, priority: false);
            foreach (TexId id in many) PromoteUrgent(id);
            Frame("forty panels' worth");
            Frames(8);
            Step("settled");
            _on.Files["orc_v"] = new OracleFile { Tail = 4000 };
            TexId v = Get("orc_v");
            _on.Work(); PromoteUrgent(v); Drain(); Tick();
            Draws(v);
            Step("a preview lands on one a panel wants");
            Frame("the whole of it");
        }

        private void AtOnce()
        {
            // a 4x4 TGA of four bytes a pixel, which the real decode reads
            var tga = new byte[18 + 64];
            (tga[2], tga[12], tga[14], tga[16], tga[17]) = (2, 4, 4, 32, 8);
            tga.AsSpan(18).Fill(200);
            StandInRead? files = ResourceStandIn;
            Func<Job, (uint Name, ulong Handle, string? Why)>? upload = _sync.StandIn;
            try
            {
                ResourceStandIn = (string n, ushort t, out string? why) => { why = null; return t == TgaResType && _on.Files.ContainsKey(n) ? tga : null; };
                _sync.StandIn = j => { uint n = Gpu.Upload(j, out string? why); return (n, Gpu.HandleOf(n), why); };
                foreach (string n in (string[])["orc_a", "orc_b", "orc_c"]) _on.Files[n] = new OracleFile { Tail = 4000 };
                TexId a = Get("orc_a"), b = Get("orc_b"), c = Get("orc_c"), none = Get("orc_none");
                _on.Take(1);
                Say($"{EnsureResidentSync(a)}, again {EnsureResidentSync(a)}, no slot {EnsureResidentSync(default)}, no file {EnsureResidentSync(none)}");
                Draws(a);
                Step("one a worker has, and one with no file");
                _on.Back(); Drain(); Tick();
                Step("the worker's comes to nothing");
                _on.Work(); Drain(); Tick();
                Say($"{EnsureResidentSync(b)}");
                Draws(b, c);
                Step("one that drew its preview");
                Gpu.RefuseUpload = 1;
                Say($"{EnsureResidentSync(c)}, at once again {EnsureResidentSync(c)}");
                _on.Clock.Step(1000);
                Say($"a second on {EnsureResidentSync(c)}");
                Step("the device refuses one");
                Frames(2);
                Draws(a, b, c, none);
                Step("settled");
            }
            finally { ResourceStandIn = files; _sync.StandIn = upload; }
        }

        private void Masks()
        {
            foreach (string n in (string[])["orc_a", "orc_b", "orc_c", "orc_d", "orc_e"]) _on.Files[n] = new();
            TexId a = Get("orc_a"), b = Get("orc_b"), c = Get("orc_c"), d = Get("orc_d"), e = Get("orc_e");
            WatchStreamMask(a); WatchStreamMask(b); WatchStreamMask(c, anyArrival: true); WatchStreamMask(c); WatchStreamMask(d);
            WatchMask(e); WatchMask(default); WatchStreamMask(default);
            Step("watched");
            foreach (uint n in (uint[])[701, 702, 703, 704, 705, 706]) Gpu.Made(n);
            Land(a, 701, 64, Gpu.HandleOf(701), TexCoverage.Opaque);
            Land(b, 702, 64, Gpu.HandleOf(702), TexCoverage.Cutout, holes: 7, graded: 9);
            Land(c, 703, 64, Gpu.HandleOf(703), TexCoverage.Opaque, bumpyShiny: true);
            LandPreview(d, 704, Gpu.HandleOf(704), TexCoverage.Opaque);
            LandPreview(e, 705, Gpu.HandleOf(705), TexCoverage.Blended, 1, 2);
            Step("an opaque one, a cut one, one watched for anything, two previews");
            Taken();
            Fail(d.Index, "the script says so");
            Land(e, 706, 64, Gpu.HandleOf(706), TexCoverage.Blended, envMap: true);
            Land(e, 707, 64, 0);
            Step("a preview that fails, one made whole twice");
            Taken();
            WatchStreamMask(e); WatchStreamMask(a, anyArrival: true); WatchMask(a);
            Release(a); Forget("orc_a");
            Step("a watched one retires");
            Taken();
            Step("nothing more");
        }

        private void Taken()
        {
            var ids = new List<TexId>();
            Say($"a mask landed {TakeMaskLanded()}, routed {TakeStreamMaskChanged(ids)} {OracleHost.List(ids.ConvertAll(OracleHost.Id))}");
        }

        private void CoverageList()
        {
            var got = new List<int>();
            Many("orc_a", 3, new OracleFile { Cov = TexCoverage.Cutout }, priority: true);
            Frames(2);
            Say($"{TakeCovChanged(got, out bool full)} {full} {OracleHost.List(got.ConvertAll(i => $"{i}"))}, again {TakeCovChanged(got, out _)}");
            Step("three cut-outs land");
            _on.Files["orc_t"] = new OracleFile { Txi = "blending additive\ndecal 1\nenvmaptexture orc_env\n" };
            TexId t = Get("orc_t");
            _on.Work();
            Say($"noted {TakeCovChanged(got, out full)} {full} {OracleHost.List(got.ConvertAll(i => $"{i}"))}, additive {TxiAdditive(t)}, decal {TxiDecal(t)}");
            Step("a worker reads a .txi's words");
            Drain(); Tick();
            Say($"env {EnvMapped(t)}, bumpy {BumpyShiny(t)}, graded {Graded(t)}");
            Step("and it lands");
            TakeCovChanged(got, out _);
            Many("orc_c", 257, new OracleFile { Cov = TexCoverage.Blended }, priority: true);
            Frames(8);
            Say($"{TakeCovChanged(got, out full)} {full} {got.Count}, again {TakeCovChanged(got, out _)}");
            Step("more than the list holds");
        }

        private void Flipbook()
        {
            _on.Files["orc_fire"] = new OracleFile { Type = TgaResType, Side = 64, Txi = "proceduretype cycle\nnumx 2\nnumy 2\nfps 10\nblending punchthrough\n" };
            TexId f = Get("orc_fire");
            Frame("a flame of four cells");
            Gpu.Advance(50); Drain(); Gpu.Advance(60); Drain();
            Say($"animated {Animated(f)}, punched {TxiPunchthrough(f)}");
            Step("a cell on");
            for (int k = 0; k < 4; k++) { Gpu.Advance(110); Drain(); }
            Step("round once");
            Release(f); Gpu.Advance(500); Drain();
            Step("let go, it stands");
            Get("orc_fire"); Gpu.Advance(110); Drain(); Drain();
            Step("and goes on");
            QueueReset("orc_fire"); Tick(); Drain();
            Say($"animated {Animated(f)}");
            Step("a reset takes its cells");
        }

        private void Sole()
        {
            TexId a = Loaded("orc_a", 100), b = Loaded("orc_b", 1000), c = Loaded("orc_c", 10_000);
            Get("orc_b");
            Tally(a); Tally(b); Tally(c); Tally(default);
            Say($"{TakeSoleBytes()}, then {TakeSoleBytes()}");
            Tally(b); Tally(b); Release(c); Tally(c);
            Say($"{TakeSoleBytes()}");
            Say($"short of one {SlotsShort(1)}, of every slot {SlotsShort(MaxSlots)}, never used {NeverUsed}");
            Step("the bytes only the tallied hold");
        }

        private void Recycled()
        {
            _on.Files["orc_n"] = new(); _on.Files["orc_m"] = new();
            var ids = new StringBuilder();
            TexId early = default, id = default;
            for (int k = 0; k < 5000; k++)
            {
                id = Acquire((k & 1) == 0 ? "orc_n" : "orc_m", priority: false);
                if (k == 1) early = id;
                ids.Append(id.Value.ToString("x8", System.Globalization.CultureInfo.InvariantCulture));
                if (k == 10) _on.Take(1);
                if (k is >= 4094 and <= 4097) Say($"the {k + 1}th is {OracleHost.Id(id)}, and {OracleHost.Id(early)} is {(Valid(early) ? "valid" : "dead")}");
                Release(id); Forget((k & 1) == 0 ? "orc_n" : "orc_m");
            }
            Say($"ids {OracleHost.Digest(ids.ToString())}, the last {OracleHost.Id(id)}");
            Step("five thousand textures through one slot");
            _on.Back(); Drain(); Tick();
            Frame("what was left of their reads");
        }

        private void Full()
        {
            var like = new OracleFile();
            var ids = new TexId[MaxSlots - 1];
            for (int k = 0; k < ids.Length; k++)
            {
                string name = $"orc_{k:d5}";
                _on.Files[name] = like;
                ids[k] = Acquire(name, priority: false);
            }
            Say($"{ids.Length} held, the last {OracleHost.Id(ids[^1])}, short of one {SlotsShort(1)}");
            Step("the table filled");
            _on.Files["orc_more"] = new(); _on.Files["orc_two"] = new();
            Get("orc_more"); Get("orc_more"); Get("orc_00007");
            Step("one more, twice, and one it holds");
            Release(ids[7]);
            Say($"short of one {SlotsShort(1)}");
            Release(ids[7]); Release(ids[100]);
            Say($"short of two {SlotsShort(2)}, of three {SlotsShort(3)}");
            TexId more = Get("orc_more");
            Draws(ids[7], ids[100], more);
            Step("two let go, and one more comes in");
            Get("orc_two"); Get("orc_three");
            Step("a second, and a third there is no slot for");
            Frame("a frame");
            for (int k = 200; k < 400; k++) Release(ids[k]);
            Say($"freed {EvictIdle()}");
            Step("two hundred let go");
            var late = new List<string>();
            for (int k = 0; k < 5; k++) { _on.Files[$"orc_late{k}"] = new(); late.Add(OracleHost.Id(Acquire($"orc_late{k}", priority: false))); }
            Say(OracleHost.List(late));
            Step("the slots freed last are used first");
            (int r, int d) = ModuleEdge();
            Say($"retired {r}, out of the index {d}");
            Step("the module changes under a full table");
            foreach (TexId id in ids) Release(id);
            Step("all let go");
        }
    }
}
