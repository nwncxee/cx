using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Alloy.Mdl.ModelCache;

namespace CX.Alloy;

internal static partial class StoreOracle
{
    /// <summary>The fixed script: each scene starts from an empty store, and each step of it is three rows. The game thread's
    /// waits are answered by the store's own workers; every other job runs when the script says so.</summary>
    private sealed class Script
    {
        internal static List<string> Rows() => new Script().Run();

        private readonly List<string> _rows = [];
        /// <summary>What the calls answered and the source was asked, in order. A worker writes here only while the game thread
        /// waits for it.</summary>
        private readonly List<string> _answers = [];
        private string _scene = "";
        private Files _files = null!;

        private List<string> Run()
        {
            Scene("names", Names);
            Scene("references", References);
            Scene("reads ahead", ReadsAhead);
            Scene("queue order", QueueOrder);
            Scene("waits", Waits);
            Scene("slow parse", SlowParse);
            Scene("unasked", Unasked);
            Scene("budget", Budget);
            Scene("budget and chains", BudgetAndChains);
            Scene("room asked for", RoomAskedFor);
            Scene("chains", Chains);
            Scene("cycles", Cycles);
            Scene("missing supermodel", MissingSuper);
            Scene("long chain", LongChain);
            Scene("numbers", Numbers);
            Scene("animations", Animations);
            Scene("refusals", Refusals);
            Scene("failed reads", FailedReads);
            Scene("no memory", NoMemory);
            Scene("second path", SecondPath);
            Scene("file replaced", FileReplaced);
            Scene("moved under the read", Moved);
            Scene("reload", Reload);
            Scene("reload on its way", ReloadOnItsWay);
            Scene("reload of a chain", ReloadOfChain);
            Scene("module", Module);
            Scene("module with work on its way", ModuleWithWork);
            Scene("new source", NewSource);
            Scene("area", Area);
            Scene("eviction asks back", EvictionAsksBack);
            Scene("eviction throws", EvictionThrows);
            Scene("still in use", StillInUse);
            Scene("sizes", Sizes);
            Scene("placements", Placements);
            Scene("long session", LongSession);
            return _rows;
        }

        private void Scene(string name, Action play)
        {
            _scene = name;
            _answers.Clear();
            _files = new Files(Say);
            using (new SetAsideForCheck(_files, new ExtenderLog { Tap = line => Say($"\"{Regex.Replace(line, @" waitms=\S+", "")}\"") }))
            {
                SetSyncWaitHooks(() => Say("waits"), () => Say("waited"));
                Evicting = m => Say($"going {_files.Of(m)}");
                EvictingAfter = m => Say($"gone {_files.Of(m)}");
                play();
                // What is idle, in the order it would go.
                while (EvictLeastRecent()) { }
                Step("the idle, oldest first");
            }
            Say($"{HeldForCheck().Count} left");
            _rows.Add($"answers\t{_scene}: end\t{string.Join(", ", _answers)}");
        }

        private void Say(string what) { lock (_answers) _answers.Add(what); }

        private void Step(string name)
        {
            string key = $"{_scene}: {name}", answers;
            lock (_answers)
            {
                answers = _answers.Count == 0 ? "-" : string.Join(", ", _answers);
                _answers.Clear();
            }
            if (answers.Length > 1600) answers = $"{answers[..600]} .. {answers[^300..]} ({answers.Length} characters, {Digest(answers)})";
            _rows.Add($"answers\t{key}\t{answers}");
            List<string> held = [.. HeldForCheck().Select(Row)];
            string table = held.Count == 0 ? "-" : string.Join("; ", held);
            if (held.Count > 12) table = $"{held.Count} models, {Digest(table)}; {held[0]}; {held[^1]}";
            _rows.Add($"models\t{key}\t{table}");
            _rows.Add($"books\t{key}\t{BooksForCheck()}");
        }

        private string Row((ModelDef Model, bool Found, int Refs, int Depth) m)
            => $"{(m.Found ? "" : "unlisted ")}{_files.Of(m.Model)} refs {m.Refs} depth {m.Depth}{(m.Model.Super is { } s ? $" on {_files.Of(s)}" : "")}";

        private static string Digest(string of) => Convert.ToHexString(Sha256.HashData(Encoding.UTF8.GetBytes(of)))[..8].ToLowerInvariant();

        // ---- the source ----

        /// <summary>What a name stands for: its file's words, how often it was saved and what goes wrong with it.</summary>
        private sealed class Held
        {
            public Func<ModelDef> Make = () => new ModelDef();
            public int Saved = 1;
            /// <summary>The parser reads it and will not have it.</summary>
            public bool Broken;
            /// <summary>What a worker's read says instead of a model.</summary>
            public string? Unread;
            /// <summary>What a worker's parse throws.</summary>
            public Exception? Throws;
            /// <summary>The lookup lands elsewhere after the read.</summary>
            public bool Moved;
            /// <summary>The game thread's own read has it.</summary>
            public bool SecondPath;
            /// <summary>The lookup itself throws.</summary>
            public bool LookupThrows;
        }

        private sealed record Token(string Name, int Saved) { public bool Refused; }

        /// <summary>Files that answer from memory, and say what they are asked and on which thread.</summary>
        private sealed class Files(Action<string> say) : IModelSource
        {
            private readonly Dictionary<string, Held> _all = new(StringComparer.Ordinal);
            private readonly System.Runtime.CompilerServices.ConditionalWeakTable<ModelDef, string> _made = [];
            private readonly Dictionary<string, int> _parses = new(StringComparer.Ordinal);
            private readonly int _game = Environment.CurrentManagedThreadId;
            /// <summary>Set, a worker's parse of this name does not end.</summary>
            internal volatile string? Stuck;
            internal volatile bool Entered;
            /// <summary>Which lookup, if any, runs something first.</summary>
            internal Action<string>? OnLocate;

            internal Held this[string name] => _all[name];

            internal Held Put(string name, Func<ModelDef> make)
            {
                if (_all.TryGetValue(name, out Held? had)) had.Saved++;
                else _all[name] = had = new Held();
                had.Make = make;
                return had;
            }

            internal void Drop(string name) => _all.Remove(name);

            internal string Of(ModelDef m) => _made.TryGetValue(m, out string? s) ? s : $"{m.Name}#?";

            private string On => Environment.CurrentManagedThreadId == _game ? "here" : "worker";

            private ModelDef Make(string name)
            {
                ModelDef m = _all[name].Make();
                _parses.TryGetValue(name, out int n);
                _parses[name] = ++n;
                _made.Add(m, $"{name}#{n}");
                return m;
            }

            public object? Locate(string resref, out string? why)
            {
                say($"find {resref}{(On == "here" ? "" : " OFF THE GAME THREAD")}");
                OnLocate?.Invoke(resref);
                why = null;
                if (!_all.TryGetValue(resref, out Held? h)) { why = "no such file"; return null; }
                return h.LookupThrows ? throw new InvalidOperationException("the lookup broke") : new Token(resref, h.Saved);
            }

            public ModelDef? Parse(object token, out string? why)
            {
                var t = (Token)token;
                if (Stuck == t.Name)
                {
                    Entered = true;
                    while (Stuck == t.Name) BlockingWait.Sleep(1, "self-check: a parse that takes long");
                }
                Held h = _all[t.Name];
                why = null;
                say($"parse {t.Name} {On}");
                if (h.Throws != null) throw h.Throws;
                if (h.Unread != null) { why = h.Unread; return null; }
                if (h.Broken) { t.Refused = true; why = "not a model"; return null; }
                return Make(t.Name);
            }

            public bool StillValid(object token, out string? why)
            {
                var t = (Token)token;
                bool moved = _all.TryGetValue(t.Name, out Held? h) && h.Moved;
                say($"still there {t.Name} {(moved ? "no" : "yes")}{(On == "here" ? "" : " OFF THE GAME THREAD")}");
                why = moved ? "it moved" : null;
                return !moved;
            }

            public ModelDef? Recover(object token, out string? why)
            {
                var t = (Token)token;
                bool have = !t.Refused && _all.TryGetValue(t.Name, out Held? h) && h.SecondPath;
                say($"read again {t.Name} {On} {(have ? "yes" : "no")}");
                why = have ? null : "no second path";
                return have ? Make(t.Name) : null;
            }

            public bool StillRefused(object refused, object now)
            {
                Token a = (Token)refused, b = (Token)now;
                bool same = a.Refused && a == b with { Refused = true };
                say($"same file {b.Name} {(same ? "yes" : "no")}");
                return same;
            }
        }

        // ---- shorthand ----

        /// <summary>A model of <paramref name="nodes"/> nodes in a row under each other, as a text file makes it.</summary>
        private static ModelDef Plain(string name, string super, float scale, string[] anims, string[]? nodes = null, int[]? parents = null)
        {
            nodes ??= ["root"];
            parents ??= [.. Enumerable.Range(-1, nodes.Length)];
            var m = new ModelDef { Name = name, SuperName = super, AnimScale = scale, FromAscii = true, NodeIdNext = nodes.Length };
            m.Nodes = [.. nodes.Select((n, i) => new NodeDef { Name = n, Index = i, Parent = parents[i], FileIndex = i, PartNumber = i,
                                                              Children = [.. Enumerable.Range(0, nodes.Length).Where(k => parents[k] == i)] })];
            for (int i = 0; i < nodes.Length; i++) m.NodeByName.TryAdd(nodes[i], i);
            m.Anims = [.. anims.Select(a => new AnimDef { Name = a, Length = 1f, Nodes = [.. nodes.Select((n, i) => new AnimNode { Name = n, Parent = parents[i] })] })];
            return m;
        }

        private Held File(string name, string super = "", params string[] anims) => _files.Put(name, () => Plain(name, super, 1f, anims));

        /// <summary>A model whose only mesh takes <paramref name="kb"/> KB of positions.</summary>
        private Held Big(string name, int kb, string super = "") => _files.Put(name, () =>
        {
            ModelDef m = Plain(name, super, 1f, []);
            m.Nodes[0].Mesh = new MeshDef { Positions = new Vector3[kb * 1024 / 12] };
            return m;
        });

        private ModelDef? Ask(string name)
        {
            ModelDef? m = Acquire(name, out string? why);
            Say($"{name} = {(m == null ? $"none ({why})" : _files.Of(m))}");
            return m;
        }

        private void Ahead(params ReadOnlySpan<string> names) { foreach (string n in names) Prefetch(n); }

        private void Work(int most = int.MaxValue) { while (most-- > 0 && StepWorker()) { } }

        private void Free(params ReadOnlySpan<ModelDef?> models) { foreach (ModelDef? m in models) if (m != null) Release(m); }

        private static void Frames(int n) { for (int i = 0; i < n; i++) Pump(); }

        // ---- the scenes ----

        private void Names()
        {
            File("c_wolf");
            File("a_ba");
            File("c_badger");
            File("c_");
            Ask("NULL"); Ask("null"); Ask("nUlL"); Ask(""); Ask(null!);
            Step("no name");
            Free(Ask("c_wolf"), Ask("C_WOLF"), Ask("a_ba"), Ask("C_BADGER"), Ask("c_"));
            Say(FindModel("C_Wolf") is { } w ? _files.Of(w) : "none");
            Say(FindModel("c_wol") is null && FindModel("c_wolfe") is null && FindModel(null) is null && FindModel("null") is null ? "none" : "FOUND");
            Step("any case");
            Ask("nosuch"); Ask("nosuch");
            Step("no file");
            _files.Put("asked", () => Plain("stated", "", 1f, []));
            _files.Put("same", () => Plain("SAME", "", 1f, []));
            ModelDef? odd = Ask("asked");
            Say($"called {odd?.Name}");
            Free(odd, Ask("asked"), Ask("same"));
            Step("the file states another name");
            for (int i = 0; i < 6; i++) { string n = $"other{i}"; _files.Put(n, () => Plain("stated", "", 1f, [])); Free(Ask(n)); }
            Step("four lines of a cause");
            _files.Put("ünïcode", () => Plain("ünïcode", "", 1f, []));
            string longName = new('x', 200);
            File(longName);
            Free(Ask("ünïcode"), Ask(longName), Ask(longName));
            Step("odd names");
        }

        private void References()
        {
            File("a"); File("b");
            ModelDef? a = Ask("a"), a2 = Ask("a"), b = Ask("b");
            Step("held");
            Say(TryAddRef(a) ? "one more" : "refused");
            Say(TryAddRef(null) || TryAddRef(new ModelDef { Name = "stranger" }) ? "ADDED" : "refused");
            Step("held once more");
            Free(a, a2);
            Say($"{Idle(a!)} {Idle(b!)}");
            Step("one left");
            Free(a);
            Say($"{Idle(a!)} {Holds(a)}");
            Step("idle");
            Free(a, a);
            Step("let go too often");
            Say(TryAddRef(a) ? "one more" : "refused");
            Step("idle and taken by hand");
            Free(a, b, new ModelDef { Name = "stranger" });
            Step("a stranger let go");
            Release(null!);
            ModelDef? again = Ask("a");
            Say(ReferenceEquals(again, a) ? "the same" : "ANOTHER");
            Free(again);
            Step("back from idle");
        }

        private void ReadsAhead()
        {
            File("a"); File("b"); File("kid", "dad"); File("dad", "gran"); File("gran");
            Ahead("a", "A", "b", "nosuch", "null", "");
            Step("queued");
            Frames(1);
            Step("a frame with nothing done");
            Work(1);
            Step("one parsed, not filed");
            Frames(1);
            Step("filed");
            Ahead("a", "b");
            Work();
            Frames(1);
            Step("offered again");
            ModelDef? a = Ask("a");
            Step("asked for");
            Free(a, Ask("b"), Ask("b"));
            Step("let go");
            Ahead("kid");
            Work(); Frames(1);
            Step("the first of a chain");
            Work(); Frames(1);
            Step("the second");
            Work(); Frames(1);
            Step("the third");
            Free(Ask("kid"));
            Step("the chain asked for");
        }

        private void QueueOrder()
        {
            foreach (string n in new[] { "a", "b", "c", "d", "e", "f" }) File(n);
            File("up", "dad"); File("dad", "gran"); File("gran"); File("low", "slow"); File("slow");
            Ahead("a", "b", "c");
            Prefetch("d", urgent: true);
            Prefetch("e", urgent: true);
            Prefetch("c", urgent: true);
            Work(3);
            Step("urgent ones first");
            Prefetch("f");
            Prefetch("a", urgent: true);
            Prefetch("a", urgent: true);
            Work();
            Step("one moved up is parsed once");
            Frames(1);
            Step("filed");
            Ahead("low");
            Prefetch("up", urgent: true);
            Work();
            Frames(1);
            Ahead("nosuch");
            Work(1);
            Step("a supermodel is as urgent as its model");
            Work(); Frames(1); Work(); Frames(1);
            Step("all in");
        }

        private void Waits()
        {
            File("a"); File("b"); File("c"); File("kid", "dad"); File("dad");
            Free(Ask("a"));
            Step("a miss is waited for");
            Free(Ask("a"));
            Step("a hit is not");
            Ahead("b", "c");
            Free(Ask("c"));
            Step("one of the queue is asked for");
            Work(1);
            Free(Ask("b"));
            Step("one done and not filed");
            Free(Ask("kid"));
            Step("a chain is waited for twice");
            File("d");
            Prefetch("d", urgent: true);
            Free(Ask("d"));
            Step("an urgent one is asked for");
        }

        private void SlowParse()
        {
            File("slow"); File("b"); File("c");
            SetWaitForCheck(30);
            _files.Stuck = "slow";
            Ask("slow");
            while (!_files.Entered) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            Step("given up on");
            Ask("slow");
            Ask("SLOW");
            Prefetch("slow");
            Step("asked for while it runs");
            Frames(3);
            Step("frames go by");
            _files.Stuck = null;
            while (Finished == 0) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            Step("it ends");
            Frames(1);
            Step("filed late");
            Free(Ask("slow"), Ask("b"));
            Step("asked for");
            // the same with the module gone in between
            Invalidate("slow");
            _files.Entered = false;
            _files.Stuck = "slow";
            Ask("slow");
            while (!_files.Entered) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            ModuleEdge();
            _files.Stuck = null;
            while (Finished == 0) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            Step("a module later");
            Frames(1);
            Step("not filed");
            SetWaitForCheck(null);
            Free(Ask("slow"));
            Step("read for the new module");
        }

        private void Unasked()
        {
            Big("a", 4); Big("b", 4); Big("kid", 4, "dad"); Big("dad", 4);
            BudgetOverride = 0;
            Ahead("a"); Work(); Frames(1);
            Frames(300);
            Ahead("b"); Work(); Frames(1);
            Step("held by the store");
            Frames(298);
            Step("599 frames");
            Frames(1);
            Step("600 frames");
            Frames(1);
            Step("601 frames");
            Free(Ask("b"));
            Step("asked for in time");
            Ahead("kid"); Work(); Frames(1); Work(); Frames(1);
            Step("a chain ahead");
            ModelDef? kid = Ask("kid");
            Frames(700);
            Step("the supermodel is held by its model");
            Free(kid);
            Step("both go");
            BudgetOverride = long.MaxValue;
            Ahead("a"); Work(); Frames(700);
            Step("kept as idle with room");
        }

        private void Budget()
        {
            for (int i = 0; i < 6; i++) Big($"m{i}", 10);
            BudgetOverride = 35 * 1024;
            for (int i = 0; i < 4; i++) Free(Ask($"m{i}"));
            Step("the oldest goes");
            Free(Ask("m1"), Ask("m4"));
            Step("what was used stays");
            ModelDef? m4 = Ask("m4"), m1 = Ask("m1"), m3 = Ask("m3");
            Free(Ask("m5"), Ask("m0"), Ask("m2"));
            Step("held ones do not count");
            Free(m3, m4, m1);
            Step("let go");
            BudgetOverride = 0;
            Frames(1);
            Step("no budget");
            Free(Ask("m1"));
            Step("gone with its last reference");
            Say($"{Holds(m1)}");
            BudgetOverride = 10_000_000;
            Big("huge", 20_000);
            Free(Ask("m1"), Ask("huge"));
            Step("one larger than the budget");
        }

        private void BudgetAndChains()
        {
            Big("gran", 10); Big("dad", 10, "gran"); Big("kid", 10, "dad"); Big("sis", 10, "dad"); Big("x", 10);
            ModelDef? kid = Ask("kid"), sis = Ask("sis"), x = Ask("x");
            Step("two on one supermodel");
            BudgetOverride = 25 * 1024;
            Free(kid);
            Step("one idle");
            Free(x);
            Step("two idle");
            Free(sis);
            Step("the supermodels are let go by those that go");
            BudgetOverride = 0;
            Frames(1);
            Step("the whole chain goes");
        }

        private void RoomAskedFor()
        {
            Big("a", 1); Big("b", 1); Big("c", 1);
            Say(EvictLeastRecent() ? "ROOM" : "none idle");
            ModelDef? a = Ask("a"), b = Ask("b"), c = Ask("c");
            Say(EvictLeastRecent() ? "ROOM" : "none idle");
            Free(b, a);
            Say(EvictLeastRecent() ? "room" : "NONE");
            Step("the oldest idle one");
            Free(c);
        }

        private void Chains()
        {
            _files.Put("base", () => Plain("base", "", 2f, ["walk", "default"]));
            _files.Put("mid", () => Plain("mid", "BASE", 3f, ["run"]));
            _files.Put("top", () => Plain("top", "mid", 5f, ["walk"]));
            File("lone", "null");
            ModelDef? top = Ask("top");
            Step("resolved with the model");
            ModelDef? mid = Ask("mid"), again = Ask("top"), lone = Ask("lone");
            Step("resolved once");
            Free(top, again);
            Step("the child idle, its supermodel held");
            Free(mid, lone);
            Step("held by the child alone");
            Ahead("base2");
            File("other", "base");
            Free(Ask("other"));
            Step("a second child");
        }

        private void Cycles()
        {
            File("self", "self", "spin");
            File("a", "b"); File("b", "a");
            File("x", "y"); File("y", "z"); File("z", "x");
            Free(Ask("self"), Ask("self"));
            Step("its own supermodel");
            ModelDef? a = Ask("a");
            Step("two in a ring");
            ModelDef? b = Ask("b");
            Step("from the other end");
            Free(a, b);
            Step("both let go");
            Free(Ask("y"), Ask("x"), Ask("z"));
            Step("three in a ring");
            BudgetOverride = 0;
            Frames(1);
            Step("nothing holds itself");
        }

        private void MissingSuper()
        {
            File("kid", "dad", "c");
            for (int i = 1; i <= 5; i++) { Free(Ask("kid")); Step($"ask {i}"); }
            File("dad");
            Free(Ask("kid"));
            Step("too late");
            File("bro", "pa");
            Free(Ask("bro"), Ask("bro"));
            File("pa");
            Free(Ask("bro"));
            Step("in time");
            File("sis", "mum");
            File("mum").Broken = true;
            Free(Ask("sis"), Ask("sis"), Ask("sis"), Ask("sis"));
            Step("the supermodel is refused");
        }

        private void LongChain()
        {
            for (int i = 0; i < 70; i++) File($"n{i:00}", $"n{i + 1:00}");
            File("n70");
            ModelDef? m = Ask("n00");
            int up = 0;
            for (ModelDef? s = m?.Super; s != null; s = s.Super) up++;
            Say($"{up} above it");
            Step("cut");
            Free(Ask("n30"));
            Step("the middle of it");
            Free(m);
            BudgetOverride = 0;
            Frames(1);
            Step("all go");
        }

        private void Numbers()
        {
            _files.Put("gran", () => Plain("gran", "", 1f, [], ["root", "a", "b"], [-1, 0, 0]));
            _files.Put("dad", () => Plain("dad", "gran", 1f, [], ["root", "B", "a"], [-1, 0, 0]));
            _files.Put("kid", () => Plain("kid", "dad", 1f, [], ["root", "a", "new", "b", "far"], [-1, 0, 0, 2, 3]));
            _files.Put("compiled", () => { ModelDef m = Plain("compiled", "dad", 1f, [], ["root", "a"], [-1, 0]); m.FromAscii = false; return m; });
            ModelDef?[] all = [Ask("kid"), Ask("dad"), Ask("gran"), Ask("compiled")];
            foreach (ModelDef? m in all) Say($"{_files.Of(m!)} {string.Join(' ', m!.Nodes.Select(n => n.PartNumber))} next {m.NodeIdNext} {m.NodeIdsSynced}");
            Free(all);
            Step("taken from the supermodel");
        }

        private void Animations()
        {
            _files.Put("base", () => Plain("base", "", 2f, ["walk", "default"], ["root", "arm", "hand"], [-1, 0, 1]));
            _files.Put("top", () => Plain("top", "base", 5f, ["run"], ["root", "arm", "leg"], [-1, 0, 0]));
            Ahead("top"); Work(); Frames(1); Work(); Frames(1);
            ModelDef top = FindModel("top")!;
            string Of(string name) { AnimLookup l = Resolve(top, name); return $"{name} = {l.Anim?.Name ?? "none"} of {(l.Owner == null ? "none" : _files.Of(l.Owner))} x{l.Scale}"; }
            Say(Of("RUN")); Say(Of("walk")); Say(Of("sit")); Say(Of("Walk"));
            Step("looked up without an acquire");
            string On(AnimBinding b) => $"[{string.Join(' ', b.Node)}] {b.Bound} of {b.Bound + b.Unbound}";
            AnimDef walk = Resolve(top, "walk").Anim!;
            Say(On(Bind(top, walk))); Say(On(Bind(top, walk))); Say(On(BindUnder(top, walk, 1))); Say(On(BindUnder(top, walk, 0)));
            Say(On(Bind(FindModel("base")!, walk)));
            Say(On(Bind(top, Resolve(top, "run").Anim!)));
            Step("bound");
            BudgetOverride = 0;
            Frames(700);
            Step("forgotten with the model");
            ModelDef? add = LoadAddInAnimations("base");
            Say(add == null ? "none" : _files.Of(add));
            Free(add);
            Step("an added set");
            BudgetOverride = long.MaxValue;
            _files.Put("kid", () => Plain("kid", "late", 3f, ["run"]));
            ModelDef? kid = Ask("kid");
            string OfKid(string name) { AnimLookup l = Resolve(kid!, name); return $"{name} = {l.Anim?.Name ?? "none"} x{l.Scale}"; }
            Say(OfKid("walk"));
            _files.Put("late", () => Plain("late", "", 2f, ["walk"]));
            Say(OfKid("walk")); Say(OfKid("run"));
            Step("the supermodel comes later");
            Say(On(Bind(kid!, Resolve(kid!, "walk").Anim!)));
            Free(kid);
            Say($"{EvictLeastRecent()} {(kid!.Super == null ? "stands on nothing" : "STILL STANDS")}");
            Step("the model goes");
        }

        private void Refusals()
        {
            Held bad = File("bad");
            bad.Broken = true;
            Ask("bad");
            Step("refused");
            Ask("bad"); Ask("BAD"); Prefetch("bad"); Frames(1);
            Step("remembered");
            bad.Saved++;
            Ask("bad");
            Step("saved again, no better");
            Ask("bad");
            bad.Saved++; bad.Broken = false;
            Free(Ask("bad"));
            Step("saved again, and a model");
            File("bad2").Broken = true;
            Ask("bad2");
            Invalidate("BAD2");
            Ask("bad2");
            Step("forgotten by a reload");
            ModuleEdge();
            Ask("bad2");
            Step("forgotten by a module");
            Clear();
            Ask("bad2");
            Step("forgotten by a cleared store");
            _files.Drop("bad2");
            Ask("bad2");
            Step("the file is gone");
            File("bad2").Broken = true;
            Prefetch("bad2"); Work(); Frames(1);
            Step("refused ahead");
            Ask("bad2");
            Step("and asked for");
            Invalidate("bad2");
            for (int i = 0; i < 40; i++) { File($"q{i}").Broken = true; Ask($"q{i}"); }
            for (int i = 0; i < 40; i++) Ask($"q{i}");
            Step("many");
        }

        private void FailedReads()
        {
            Held a = File("a");
            a.Unread = "the store is locked";
            Ask("a"); Ask("a"); Prefetch("a"); Work(); Frames(1);
            Step("each request reads again");
            a.Unread = null;
            Free(Ask("a"));
            Step("back");
            File("b").LookupThrows = true;
            Ask("b"); Ask("b");
            Step("the lookup throws");
            _files["b"].LookupThrows = false;
            Free(Ask("b"));
            Step("no more");
            File("c").Throws = new InvalidOperationException("the read broke");
            Ask("c"); Ask("c");
            _files["c"].Throws = null;
            Free(Ask("c"));
            Step("the read throws, once");
        }

        private void NoMemory()
        {
            Held a = File("a");
            a.Throws = new OutOfMemoryException("no memory for the model");
            for (int i = 0; i < 3; i++) Ask("a");
            Step("not a refusal for good");
            a.Throws = null;
            Free(Ask("a"));
            Step("there is memory again");
        }

        private void SecondPath()
        {
            Held a = File("a");
            a.Unread = "the reader is down";
            a.SecondPath = true;
            ModelDef? m = Ask("a");
            Step("read by the game thread");
            Free(m, Ask("a"));
            Step("filed like any other");
            Ahead("b2"); File("b").Unread = "the reader is down";
            _files["b"].SecondPath = true;
            Ahead("b"); Work();
            Step("ahead, not yet");
            Frames(1);
            Step("ahead, at the frame");
            Held c = File("c");
            (c.Broken, c.SecondPath) = (true, true);
            Ask("c");
            Step("not for a file the parser had");
        }

        private void FileReplaced()
        {
            Big("a", 1);
            ModelDef? old = Ask("a");
            Big("a", 2);
            ModelDef? same = Ask("a");
            Step("the store does not look at files it has read");
            Invalidate("a");
            ModelDef? next = Ask("a");
            Step("after a reload both live");
            Say(ReferenceEquals(next, old) ? "THE OLD ONE" : "another");
            Say($"{Holds(old)} {TryAddRef(old)}");
            Free(old, old);
            Step("the old one is let go but once");
            Free(same);
            Step("the old one goes");
            Free(next);
            Step("the new one stays");
        }

        private void Moved()
        {
            Held a = File("a");
            a.Moved = true;
            Ask("a"); Ask("a");
            Step("dropped, not refused");
            a.Moved = false;
            Free(Ask("a"));
            Step("back");
        }

        private void Reload()
        {
            File("a"); File("b"); File("c");
            Say($"{Invalidate("a")} {Invalidate(null)} {Invalidate("NULL")}");
            Step("nothing there");
            ModelDef? a = Ask("a");
            Free(Ask("b"));
            Ahead("c"); Work(); Frames(1);
            Say($"{Invalidate("A")} {Invalidate("b")} {Invalidate("c")}");
            Step("held, idle, unasked");
            Say(FindModel("a") == null && FindModel("b") == null && FindModel("c") == null ? "none found" : "FOUND");
            Say($"{Invalidate("a")}");
            Free(a);
            Step("the held one goes at its last release");
            ModelDef? one = Ask("a"), two;
            Invalidate("a");
            two = Ask("a");
            Invalidate("a");
            ModelDef? three = Ask("a");
            Step("three of a name");
            Free(two, one, three);
            Step("let go");
        }

        private void ReloadOnItsWay()
        {
            File("a"); File("b"); File("c"); File("d");
            Ahead("a", "b");
            Prefetch("c", urgent: true);
            Work(1);                       // c is parsed and not filed
            Say($"{Invalidate("a")} {Invalidate("c")} {Invalidate("d")}");
            Step("queued, parsed, unknown");
            Work(); Frames(1);
            Step("only the other is filed");
            Free(Ask("a"), Ask("c"));
            Step("read anew");
            Invalidate("a");
            Ahead("a"); Invalidate("a"); Ahead("a");
            Work(); Frames(1);
            Step("asked for again right after");
            SetWaitForCheck(30);
            (_files.Entered, _files.Stuck) = (false, "d");
            Ask("d");
            while (!_files.Entered) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            Say($"{Invalidate("d")}");
            Ahead("d");
            _files.Stuck = null;
            while (Finished == 0) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            Frames(1);
            Step("in the middle of its parse");
            SetWaitForCheck(null);
            Work(); Frames(1);
            Step("the parse after it");
        }

        private void ReloadOfChain()
        {
            File("base"); File("mid", "base"); File("top", "mid"); File("other"); File("lost", "nosuch");
            Free(Ask("top"), Ask("other"), Ask("lost"));
            foreach (string of in new[] { "base", "nosuch", "top", "other" })
            {
                var keys = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { of };
                InvalidateSuperDependents(keys);
                Say($"{of}: {string.Join(' ', keys.Order(StringComparer.Ordinal))}");
            }
            InvalidateSuperDependents([]);
            Step("who stands on it");
            ModelDef? top = Ask("top");
            foreach (string n in new[] { "base", "mid", "top" }) Invalidate(n);
            Step("all of it reloaded");
            ModelDef? fresh = Ask("top");
            Step("both chains");
            Free(top);
            Step("the old chain goes");
            Free(fresh);
        }

        private void Module()
        {
            File("held"); File("idle"); File("ahead"); File("kid", "dad"); File("dad");
            ModelDef? held = Ask("held"), kid = Ask("kid");
            Free(Ask("idle"));
            Ahead("ahead"); Work(); Frames(1);
            Say($"{ModuleEdge()}");
            Step("the edge");
            ModelDef? again = Ask("held");
            Say(ReferenceEquals(again, held) ? "THE OLD ONE" : "another");
            Step("read for the next module");
            Say($"{ModuleEdge()}");
            Step("a second edge");
            Free(held, kid, again);
            Step("let go");
            Say($"{ModuleEdge()}");
            Step("an empty edge");
        }

        private void ModuleWithWork()
        {
            foreach (string n in new[] { "a", "b", "c" }) File(n);
            Ahead("a", "b", "c");
            Work(1);
            ModuleEdge();
            Step("all dropped");
            Work(); Frames(1);
            Step("nothing comes");
            Ahead("a"); Work(); Frames(1);
            Step("asked for anew");
        }

        private void NewSource()
        {
            File("a"); File("b"); File("c");
            ModelDef? a = Ask("a");
            Ahead("b", "c"); Work(1);
            Files first = _files, second = _files = new Files(Say);
            SetSource(first);
            Step("the same source");
            SetSource(second);
            Step("another");
            File("b");
            Work(); Frames(1);
            Free(a);
            Step("a model of the last source is let go");
            Free(Ask("b")); Ask("c");
            Step("the new source answers");
            SetWaitForCheck(30);
            Invalidate("b");
            (_files.Entered, _files.Stuck) = (false, "b");
            Ask("b");
            while (!_files.Entered) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            Clear();
            _files.Stuck = null;
            while (Finished == 0) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
            Frames(1);
            SetWaitForCheck(null);
            Step("cleared in the middle of a parse");
            SetSource(null);
            Ask("b"); Prefetch("b"); Frames(1);
            Step("no source");
        }

        private void Area()
        {
            Big("held", 1); Big("idle", 1); Big("ahead", 1); Big("late", 1);
            ModelDef? held = Ask("held");
            Free(Ask("idle"));
            Ahead("ahead"); Work(); Frames(1);
            Ahead("late");
            AreaEdge();
            Step("the edge with room");
            Work(); Frames(1);
            BudgetOverride = 0;
            AreaEdge();
            Step("the edge without");
            Free(held);
        }

        private void EvictionAsksBack()
        {
            Big("a", 1); Big("b", 1); Big("c", 1); Big("kid", 1, "dad"); Big("dad", 1);
            ModelDef? b = Ask("b");
            Free(Ask("a"), Ask("c"));
            Evicting = m =>
            {
                Say($"going {_files.Of(m)}");
                if (_files.Of(m) != "a#1") return;
                Say($"{Holds(m)} {FindModel("a") != null} {TryAddRef(m)}");
                Free(m);                        // it has left: the release is dropped
                Free(b);                        // another's last reference
                Say(EvictLeastRecent() ? "another went" : "none idle");
            };
            Say(EvictLeastRecent() ? "went" : "NONE");
            Step("another eviction inside one");
            Free(Ask("a"));
            Evicting = m =>
            {
                Say($"going {_files.Of(m)}");
                if (_files.Of(m) == "a#2") Free(Ask("a"));
            };
            BudgetOverride = 500;
            Frames(1);
            BudgetOverride = long.MaxValue;
            Step("asked for as it goes");
            Free(Ask("kid"));
            Evicting = m =>
            {
                Say($"going {_files.Of(m)} on {(m.Super == null ? "none" : _files.Of(m.Super))} which is {(FindModel("dad") == null ? "GONE" : "there")}");
            };
            while (EvictLeastRecent()) { }
            Step("the supermodel is there as its model goes");
        }

        private void EvictionThrows()
        {
            Big("a", 1); Big("b", 1);
            Free(Ask("a"), Ask("b"));
            Evicting = _ => throw new InvalidOperationException("first");
            EvictingAfter = m => { Say($"after {_files.Of(m)}"); throw new InvalidOperationException("second"); };
            while (EvictLeastRecent()) { }
            Step("both hooks throw");
            (Evicting, EvictingAfter) = (null, null);
        }

        private void StillInUse()
        {
            _files.Put("a", () =>
            {
                ModelDef made = Plain("a", "", 1f, []);
                made.Nodes[0].Mesh = new MeshDef { Positions = [new(1, 2, 3), new(4, 5, 6)], Indices = [0, 1, 0] };
                return made;
            });
            ModelDef m = Ask("a")!;
            MeshDef mesh = m.Nodes[0].Mesh!;
            Release(m);
            while (EvictLeastRecent()) { }
            GC.Collect();
            Frames(3);
            Say($"{mesh.Positions[0]} {mesh.Positions[1]} {mesh.Indices.Length}");
            Step("what a user still has is as it was");
            Free(Ask("a"));
        }

        private void Sizes()
        {
            HashSet<string> odd = ["ascii skin", "binary rich"];
            int n = 0;
            foreach (MdlOracle.Case c in MdlOracle.Cases())
            {
                if (n >= 60 && !odd.Contains(c.Name)) continue;
                if (c.File.Length > 20_000 || (n % 3 != 0 && c.Name.StartsWith("ascii field", StringComparison.Ordinal))) { n++; continue; }
                if (MdlParser.Parse(c.File, "x", out _) is not { } m) continue;
                n++;
                m.SuperName = "";
                string name = $"s{n:00}";
                _files.Put(name, () => m);
                Free(Ask(name));
                _answers.Clear();
                Say(BooksForCheck()[..BooksForCheck().IndexOf(',')]);
                Say(c.Name);
                Invalidate(name);
                _answers.RemoveRange(2, _answers.Count - 2);
                Step(name);
            }
        }

        private void Placements()
        {
            var one = new MeshDef();
            var two = new MeshDef();
            _files.Put("a", () => { ModelDef m = Plain("a", "", 1f, [], ["root", "x"], [-1, 0]); (m.Nodes[0].Mesh, m.Nodes[1].Mesh) = (one, one); return m; });
            _files.Put("b", () => { ModelDef m = Plain("b", "", 1f, []); m.Nodes[0].Mesh = two; return m; });
            Free(Ask("a"), Ask("b"));
            Step("meshes of the models");
            for (int i = 0; i < 4; i++) NotePlacement(one);
            NotePlacement(two);
            NotePlacement(null!);
            Step("placed");
            DropPlacement(two); DropPlacement(two); DropPlacement(null!); DropPlacement(one);
            Step("taken away, one too often");
            Invalidate("a");
            Step("the model goes, its placements stay");
        }

        /// <summary>Some twenty areas and three modules with a small budget: what a session does, from a fixed row of numbers.</summary>
        private void LongSession()
        {
            uint seed = 12345;
            int Next(int below) { seed = seed * 1664525 + 1013904223; return (int)((seed >> 8) % (uint)below); }
            for (int i = 0; i < 60; i++) Big($"m{i:00}", 1 + i % 7, i % 4 == 0 ? "" : $"m{(i * 7 + 3) % 60:00}");
            for (int i = 0; i < 8; i++) File($"bad{i}").Broken = true;
            BudgetOverride = 40 * 1024;
            var held = new List<ModelDef>();
            for (int area = 0; area < 24; area++)
            {
                for (int i = 0; i < 12; i++) Prefetch($"m{Next(60):00}", urgent: Next(4) == 0);
                for (int f = 0; f < 30; f++)
                {
                    Work(Next(4));
                    if (Next(3) == 0 && Acquire($"m{Next(60):00}") is { } m) held.Add(m);
                    if (Next(9) == 0) Acquire($"bad{Next(8)}");
                    if (held.Count > 0 && Next(4) == 0) { int at = Next(held.Count); Release(held[at]); held.RemoveAt(at); }
                    if (Next(40) == 0) Invalidate($"m{Next(60):00}");
                    Pump();
                }
                if (area % 8 == 7) ModuleEdge();
                AreaEdge();
                while (held.Count > 4) { Release(held[^1]); held.RemoveAt(held.Count - 1); }
                Step($"area {area}");
            }
            foreach (ModelDef m in held) Release(m);
            Work();
            Frames(700);
            Step("all let go");
        }
    }
}
