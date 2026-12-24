using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>The off-device suite: a hand-built supermodel chain, a cycle, a missing supermodel, and the
/// refcount / resident-set / binding / census contracts. No engine, no GL, no files -- the whole point of the
/// <see cref="IModelSource"/> seam is that the cache can be driven from a dictionary.</summary>
public static partial class ModelCache
{
    /// <summary>A dictionary of hand-built models, standing in for the resource chain.</summary>
    private sealed class Fixture : IModelSource
    {
        internal readonly Dictionary<string, ModelDef> Models = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>Names <see cref="Locate"/> pretends not to have, so a TRANSIENT miss can be staged.</summary>
        internal readonly HashSet<string> Hidden = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>Names <see cref="StillValid"/> vetoes at the publish.</summary>
        internal readonly HashSet<string> Moved = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>Names <see cref="Parse"/> refuses, as a worker that cannot reach the bytes does.</summary>
        internal readonly HashSet<string> Unreadable = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>What <see cref="Recover"/> hands back for a refused name, standing in for the engine's own read.</summary>
        internal readonly Dictionary<string, ModelDef> Recoverable = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>Names whose file <see cref="Parse"/> reads and refuses, until it is saved again as a model.</summary>
        internal readonly HashSet<string> Broken = new(StringComparer.OrdinalIgnoreCase);
        /// <summary>Set, a parse waits as a very slow one does.</summary>
        internal volatile bool Hold;
        /// <summary>Set, only the parse of this name does.</summary>
        internal volatile string? HoldOne;
        internal int Parses, Recovers;

        public object? Locate(string resref, out string? why)
        {
            bool have = Models.ContainsKey(resref) && !Hidden.Contains(resref);
            why = have ? null : "not in the fixture";
            return have ? resref : null;
        }

        public ModelDef? Parse(object token, out string? why)
        {
            why = null;
            Parses++;
            while (Hold || HoldOne == (string)token) BlockingWait.Sleep(1, "self-check: a parse that takes long");
            if (Broken.Contains((string)token)) { why = "the fixture's file is no model"; return null; }
            if (Unreadable.Contains((string)token)) { why = "the fixture cannot reach the bytes"; return null; }
            return Models[(string)token];
        }

        public ModelDef? Recover(object token, out string? why)
        {
            Recovers++;
            bool have = Recoverable.TryGetValue((string)token, out ModelDef? m);
            why = have ? null : "the fixture has no second path";
            return m;
        }

        public bool StillRefused(object refused, object now) => (string)refused == (string)now && Broken.Contains((string)now);

        public bool StillValid(object token, out string? why)
        {
            if (!Moved.Contains((string)token)) { why = null; return true; }
            why = "the fixture moved it under the read";
            return false;
        }
    }

    /// <summary>A supermodel whose parse outlasts the wait for it is neither there nor missing: it is waited for once,
    /// uses up no try, and brings its animations to every model below it when it comes.</summary>
    private static void LateSupermodel(Checker check)
    {
        foreach (bool refused in new[] { false, true })
        {
            Clear(); ResetCounters();
            var fx = new Fixture();
            _source = fx;
            fx.Models["late_kid"] = Fix("late_kid", "late_mid", 2f, ["k"], ["root", "a"], [-1, 0]);
            fx.Models["late_mid"] = Fix("late_mid", "late_top", 3f, ["m"], ["root", "a"], [-1, 0]);
            fx.Models["late_top"] = Fix("late_top", "", 5f, ["t"], ["root", "b", "a"], [-1, 0, 0]);
            for (int i = 0; i < 3; i++) fx.Models["late_top"].Nodes[i].PartNumber = 10 + i;
            int waits = 0;
            Action? hadEnter = _syncWait.Enter, hadExit = _syncWait.Exit;
            fx.HoldOne = "late_top";
            _refusals.WaitMs = 20;
            try
            {
                // the other two are there before the wait counts, however slow the machine is
                Prefetch("late_kid");
                Prefetch("late_mid");
                for (int i = 0; i < 1000 && (FindModel("late_kid") == null || FindModel("late_mid") == null); i++)
                {
                    BlockingWait.Sleep(1, "self-check: wait for the loader thread");
                    Pump();
                }
                SetSyncWaitHooks(() => waits++, null);
                ModelDef? kid = Acquire("late_kid");
                for (int i = 0; i < 3 * MaxChainTries && kid != null; i++)
                {
                    Release(kid);
                    kid = Acquire("late_kid");
                    if (Acquire("late_mid") is ModelDef mid) Release(mid);
                    check.Expect(Resolve(kid!, "t").Anim == null, "an animation came before the supermodel that has it");
                }
                check.Expect(kid?.Super?.Name == "late_mid" && kid.Super.Super == null, "the chain below the late supermodel is not there");
                check.Expect(waits == 1 && MissingSupers == 0,
                             $"a late supermodel was waited for {waits} times and counted missing {MissingSupers} times");
                if (refused) fx.Broken.Add("late_top");
                fx.HoldOne = null;
                for (int i = 0; i < 5000 && Finished == 0; i++) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
                Pump();
                if (refused)
                {
                    for (int i = 0; i < 2 * MaxChainTries; i++)
                        if (Acquire("late_mid") is ModelDef mid) Release(mid);
                    check.Expect(MissingSupers == MaxChainTries && _lateChain.Waiting.Count == 1,
                                 $"a late supermodel that is refused was tried {MissingSupers} times");
                    continue;
                }
                AnimLookup got = Resolve(kid!, "t");
                check.Expect(got.Anim != null && got.Owner?.Name == "late_top" && got.Scale == 6f,
                             "the late supermodel's animations did not reach the model two below it");
                check.Expect(kid!.Nodes[1].PartNumber == 12 && kid.Super!.Nodes[1].PartNumber == 12 && DepthOf(kid) == 2,
                             $"the late supermodel's node numbers did not: {kid.Nodes[1].PartNumber}, depth {DepthOf(kid)}");
                check.Expect(waits == 1 && _lateChain.Waiting.Count == 0, "the models that waited are still waiting");
            }
            finally
            {
                _refusals.WaitMs = null;
                fx.HoldOne = null;
                SetSyncWaitHooks(hadEnter, hadExit);
            }
        }
    }

    /// <summary>A node with a name, a parent and the children the caller wires afterwards.</summary>
    private static ModelDef Fix(string name, string super, float scale, string[] anims,
                                string[]? nodes = null, int[]? parents = null)
    {
        // CX-112: a fixture stands in for an ASCII-sourced model, which is the only kind the engine re-keys
        // (`beginmodelgeom` + `SynchronizeTree` are the ASCII interpreter's; the binary loader calls
        // neither). FileIndex and NodeIdNext are what the parse would have counted.
        var m = new ModelDef { Name = name, SuperName = super, AnimScale = scale, FromAscii = true };
        nodes ??= ["root"];
        parents ??= [-1];
        m.Nodes = new NodeDef[nodes.Length];
        var kids = new List<int>[nodes.Length];
        for (int i = 0; i < nodes.Length; i++)
        {
            m.Nodes[i] = new NodeDef { Name = nodes[i], Index = i, Parent = parents[i], FileIndex = i };
            m.NodeByName[nodes[i]] = i;
            kids[i] = new List<int>();
        }
        for (int i = 0; i < nodes.Length; i++) if (parents[i] >= 0) kids[parents[i]].Add(i);
        for (int i = 0; i < nodes.Length; i++) m.Nodes[i].Children = kids[i].ToArray();
        m.NodeIdNext = nodes.Length;
        m.Anims = new AnimDef[anims.Length];
        for (int i = 0; i < anims.Length; i++) m.Anims[i] = new AnimDef { Name = anims[i], Length = 1f };
        return m;
    }

    private static AnimDef FixAnim(string name, string[] nodes, int[] parents)
    {
        var a = new AnimDef { Name = name, Length = 1f };
        a.Nodes = new AnimNode[nodes.Length];
        for (int i = 0; i < nodes.Length; i++) a.Nodes[i] = new AnimNode { Name = nodes[i], Parent = parents[i] };
        return a;
    }

    /// <summary>The suite. Leaves the cache empty and sourceless, so a session's own
    /// <see cref="SetSource"/> is unaffected.</summary>
    public static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ModelCache.SelfCheck");
        IModelSource? had = _source;
        long? hadBudget = BudgetOverride;
        Action<ModelDef>? hadEvict = Evicting;
        Action<ModelDef>? hadEvictAfter = EvictingAfter;
        try { Run(check, log, hadEvict, hadEvictAfter); }
        catch (Exception e) { check.Expect(false, $"threw -- {e}"); }
        finally
        {
            Clear();
            ResetCensus();
            ResetCounters();
            Evicting = hadEvict;
            EvictingAfter = hadEvictAfter;
            BudgetOverride = hadBudget;
            _source = had;
        }
        if (check.Ok) log.Info("ModelCache.SelfCheck: passed");
        return check.Ok;
    }

    private static void Run(Checker check, ExtenderLog log, Action<ModelDef>? hadEvict, Action<ModelDef>? hadEvictAfter)
    {
        // ---- the name gate FindModel @0x44c2a0 applies before it looks anything up ----
        Clear(); ResetCensus(); ResetCounters();
        BudgetOverride = long.MaxValue;
        _source = null;
        check.Expect(FindModel(null) == null && FindModel("") == null && FindModel("NULL") == null
                     && FindModel("null") == null && FindModel("nUlL") == null,
                     "the FindModel name gate let a null name through");
        check.Expect(Acquire("NULL") == null && Acquire("") == null, "Acquire took a null name");
        check.Expect(Misses == 0 && Parsed == 0, "a refused name still counted as a miss");

        // ---- strcasecmp, not OrdinalIgnoreCase ----
        check.Expect(Strcasecmp("A_b", "a_B") == 0, "strcasecmp is case sensitive");
        check.Expect(Strcasecmp("ab", "abc") < 0 && Strcasecmp("abc", "ab") > 0, "strcasecmp mis-orders a prefix");
        check.Expect(Strcasecmp("a_b", "ab") < 0,
                     "strcasecmp must LOWER-case: '_' (0x5f) sorts below the lower-case letters");
        check.Expect(string.Compare("a_b", "ab", StringComparison.OrdinalIgnoreCase) > 0,
                     ".NET's OrdinalIgnoreCase no longer disagrees, so this check proves nothing");

        // ---- the sorted table: BinarySearchModel / InsertModel ----
        var fx = new Fixture();
        _source = fx;
        string[] names = ["c_wolf", "a_ba", "zzz", "c_badger", "a_fa", "m_mid"];
        foreach (string n in names) fx.Models[n] = Fix(n, "", 1f, []);
        foreach (string n in names) check.Expect(Acquire(n) != null, $"{n} did not load");
        bool sorted = true;
        for (int i = 1; i < Resident; i++) if (Strcasecmp(SortedDef(i - 1).Name, SortedDef(i).Name) >= 0) sorted = false;
        check.Expect(sorted, "the model table is not sorted by the engine's key");
        check.Expect(Resident == names.Length, $"the table holds {Resident} of {names.Length} models");
        foreach (string n in names)
            check.Expect(BinarySearchModel(n.ToUpperInvariant(), 0, Resident - 1) >= 0,
                         $"{n} is not findable case-insensitively");
        check.Expect(BinarySearchModel("no_such", 0, Resident - 1) < 0, "the search found a model that is not there");
        check.Expect(Parsed == names.Length && Misses == names.Length, "the cold loads were not all misses");
        long parsedCold = Parsed;
        foreach (string n in names) Release(Acquire(n)!);
        check.Expect(Parsed == parsedCold, "a resident model was parsed again");
        check.Expect(Hits == names.Length, $"the warm loads counted {Hits} hits, not {names.Length}");

        // ---- the module edge: nothing read for the previous module answers a lookup ----
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        fx.Models["held"] = Fix("held", "", 1f, []);
        fx.Models["idle"] = Fix("idle", "", 1f, []);
        ModelDef held = Acquire("held")!;
        Release(Acquire("idle")!);
        var (edgeEvicted, edgeHeld) = ModuleEdge();
        check.Expect(edgeEvicted == 1 && edgeHeld == 1 && FindModel("held") == null && FindModel("idle") == null,
                     "a model from the previous module still answered a lookup after the module edge");
        ModelDef serverHeld = Fix("held", "", 1f, []);
        fx.Models["held"] = serverHeld;   // the next module's own file of the same name
        ModelDef? again = Acquire("held");
        check.Expect(ReferenceEquals(again, serverHeld), "the next module's acquire did not read its own file");
        Release(held);
        check.Expect(!_bySlot.ContainsKey(held), "a model held across the edge was not evicted at its last release");
        if (again != null) Release(again);

        // ---- the supermodel chain ----
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        fx.Models["base"] = Fix("base", "", 2f, ["walk", "default"]);
        fx.Models["mid"] = Fix("mid", "base", 3f, ["run"]);
        fx.Models["top"] = Fix("top", "mid", 5f, ["walk"]);
        fx.Models["selfy"] = Fix("selfy", "selfy", 1f, ["spin"]);
        fx.Models["cyca"] = Fix("cyca", "cycb", 1f, ["a"]);
        fx.Models["cycb"] = Fix("cycb", "cyca", 1f, ["b"]);
        fx.Models["orphan"] = Fix("orphan", "nosuch", 1f, ["o"]);

        ModelDef top = Acquire("top")!;
        ModelDef mid = FindModel("mid")!, bas = FindModel("base")!;
        check.Expect(ReferenceEquals(top.Super, mid) && ReferenceEquals(mid.Super, bas) && bas.Super == null,
                     "the supermodel chain did not resolve");
        check.Expect(DepthOf(top) == 2 && DepthOf(mid) == 1 && DepthOf(bas) == 0,
                     $"chain depths are {DepthOf(top)}/{DepthOf(mid)}/{DepthOf(bas)}, not 2/1/0");
        check.Expect(RefsOf(mid) == 1 && RefsOf(bas) == 1,
                     "a model does not hold the reference on its supermodel that setsupermodel takes");

        // ---- FindAnimation: first owner up the chain, then "default" at the TERMINAL model only ----
        AnimDef? a = FindAnimation(top, "WALK", out ModelDef? owner);
        check.Expect(a != null && ReferenceEquals(owner, top), "the model's own animation did not win");
        check.Expect(FindAnimScale(top, a) == 1f, "an animation a model owns itself must not be scaled");
        a = FindAnimation(top, "run", out owner);
        check.Expect(a != null && ReferenceEquals(owner, mid), "the supermodel's animation was not found");
        check.Expect(FindAnimScale(top, a) == 5f, $"the scale through one level is {FindAnimScale(top, a)}, not 5");
        a = FindAnimation(mid, "walk", out owner);
        check.Expect(a != null && ReferenceEquals(owner, bas), "the chain walk stopped short");
        check.Expect(FindAnimScale(mid, a) == 3f, "the scale through one level from mid is wrong");
        a = FindAnimation(top, "sit", out owner);
        check.Expect(a != null && a.Name == "default" && ReferenceEquals(owner, bas),
                     "an unknown animation did not fall back to 'default' at the end of the chain");
        check.Expect(MathF.Abs(FindAnimScale(top, a) - 15f) < 1e-5f,
                     $"the fallback's scale is {FindAnimScale(top, a)}, not 5*3");
        // The engine guards only a null pointer, so an EMPTY name walks the chain to the terminal "default".
        check.Expect(FindAnimation(top, "", out ModelDef? emptyOwner)?.Name == "default"
                     && ReferenceEquals(emptyOwner, bas),
                     "an empty animation name must behave like any other unknown one, as the engine's does");

        // An animation that belongs to no model in the chain: the engine answers the whole product, not a
        // refusal (FindAnimScale @0x499b10 falls out of its loop with the accumulated scale).
        check.Expect(MathF.Abs(FindAnimScale(top, new AnimDef { Name = "stranger" }) - 30f) < 1e-4f,
                     "an animation outside the chain did not get the whole product");

        // ---- the memo, against the chain written out by hand: top owns walk unscaled, mid owns run one
        // level up (x5), and every other name lands on base's terminal "default" (x5 x3).
        long rh = ResolveHits, rm = ResolveMisses;
        (string Ask, string Anim, ModelDef Owner, float Scale)[] want =
        [
            ("walk", "walk", top, 1f),
            ("run", "run", mid, 5f),
            ("sit", "default", bas, 15f),
            ("default", "default", bas, 15f),
            ("nothing_like_it", "default", bas, 15f),
        ];
        foreach (var w in want)
        {
            AnimLookup got = Resolve(top, w.Ask);
            check.Expect(got.Anim?.Name == w.Anim && ReferenceEquals(got.Owner, w.Owner)
                         && MathF.Abs(got.Scale - w.Scale) < 1e-5f,
                         $"the memo answers '{w.Ask}' with {got.Anim?.Name ?? "nothing"} at x{got.Scale}, not {w.Anim} at x{w.Scale}");
            check.Expect(ReferenceEquals(Resolve(top, w.Ask.ToUpperInvariant()).Anim, got.Anim),
                         $"the memo is case sensitive for '{w.Ask}'");
        }
        check.Expect(ResolveMisses == rm + 5 && ResolveHits == rh + 5,
                     $"the memo resolved {ResolveMisses - rm} times and hit {ResolveHits - rh}, not 5 and 5");

        // ---- cycles and a missing supermodel ----
        long cycles = Cycles;
        ModelDef selfy = Acquire("selfy")!;
        check.Expect(selfy.Super == null && Cycles == cycles + 1, "a self-supermodel was not cut and counted");
        check.Expect(FindAnimation(selfy, "nope", out _) == null, "the cut self-cycle still has a chain");
        cycles = Cycles;
        ModelDef cyca = Acquire("cyca")!;
        check.Expect(Cycles == cycles + 1, "a two-model supermodel cycle was not counted");
        int hops = 0;
        for (ModelDef? m = cyca; m != null && hops < 100; m = m.Super) hops++;
        check.Expect(hops < 100, "the cut cycle is still walkable forever");
        check.Expect(FindAnimation(cyca, "b", out _) != null || FindAnimation(cyca, "a", out _) != null,
                     "the cut cycle lost both animations");
        long missing = MissingSupers;
        ModelDef orphan = Acquire("orphan")!;
        check.Expect(orphan.Super == null && MissingSupers == missing + 1,
                     "a missing supermodel was not counted");
        check.Expect(FindAnimation(orphan, "o", out _) != null, "a model with no supermodel lost its own animations");

        // ---- filed under the resref it was ASKED for, not the file's internal name ----
        Clear(); ResetCounters(); ResetCensus();
        fx = new Fixture();
        _source = fx;
        BudgetOverride = long.MaxValue;
        fx.Models["asked_as"] = Fix("something_else", "", 1f, ["wag"]);
        ModelDef odd = Acquire("asked_as")!;
        check.Expect(odd.Name == "asked_as", $"the model was filed as {odd.Name}, not under the requested resref");
        check.Expect(Renamed == 1, "a model file whose internal name differs was not counted");
        long parses = fx.Parses;
        check.Expect(ReferenceEquals(Acquire("asked_as"), odd) && fx.Parses == parses,
                     "the second acquire of a renamed model re-parsed it, which is the bug the filing avoids");

        // ---- the publish re-proves the source's token, and drops the model if it moved ----
        fx.Models["moved"] = Fix("moved", "", 1f, []);
        fx.Moved.Add("moved");
        check.Expect(Acquire("moved") == null && StaleResources == 1,
                     "a resource that moved under the read was filed anyway");
        fx.Moved.Clear();
        check.Expect(Acquire("moved") != null, "the model stayed refused after the move was over");

        // ---- a worker's refusal gets one game-thread recovery before it counts as absent ----
        fx.Models["unread"] = Fix("unread", "", 1f, []);
        fx.Unreadable.Add("unread");
        long absentBefore = _absent;
        check.Expect(Acquire("unread") == null && _absent == absentBefore + 1 && Recovered == 0,
                     "a refusal with no second path was filed, or not counted absent");
        ModelDef viaEngine = Fix("unread", "", 1f, []);
        fx.Recoverable["unread"] = viaEngine;
        ModelDef? recovered = Acquire("unread");
        check.Expect(ReferenceEquals(recovered, viaEngine) && Recovered == 1 && _absent == absentBefore + 1,
                     "the recovered model was not filed, or the recovery was not counted");
        if (recovered != null) Release(recovered);

        // ---- a refused file is parsed once, until it changes or is reloaded ----
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        fx.Models["broken"] = Fix("broken", "", 1f, []);
        fx.Broken.Add("broken");
        string? second = null;
        check.Expect(Acquire("broken", out string? first) == null && first != null, "a file that is no model was filed");
        for (int i = 0; i < 5; i++) { check.Expect(Acquire("broken", out second) == null, "a refused file was filed"); Prefetch("broken"); Pump(); }
        check.Expect(fx.Parses == 1 && fx.Recovers == 1 && _refusals.Repeats == 10,
                     $"a refused file was parsed {fx.Parses} times and read {fx.Recovers} times on this thread, and {_refusals.Repeats} of 10 requests found it remembered");
        check.Expect(second == first, $"the remembered refusal gave another reason: {second}");
        Invalidate("BROKEN");
        check.Expect(Acquire("broken") == null && fx.Parses == 2, "a reload of a refused model did not read it again");
        ModuleEdge();
        check.Expect(Acquire("broken") == null && fx.Parses == 3, "a refusal outlived its module");
        Clear();
        check.Expect(Acquire("broken") == null && fx.Parses == 4, "a refusal outlived the source it came from");
        fx.Broken.Clear();
        ModelDef? mended = Acquire("broken");
        check.Expect(mended != null && fx.Parses == 5, "a refused model did not come back when its file changed");

        // ---- a parse that takes long is waited for once ----
        Clear(); ResetCounters();
        fx.Models["slow"] = Fix("slow", "", 1f, []);
        fx.Hold = true;
        _refusals.WaitMs = 20;
        int before = fx.Parses;
        try
        {
            check.Expect(Acquire("slow") == null && _timeouts == 1, "the wait for a slow parse has no end");
            check.Expect(Acquire("slow", out string? late) == null && late != null && _timeouts == 1, "the game thread waited for the same slow parse twice");
        }
        finally { _refusals.WaitMs = null; fx.Hold = false; }
        for (int i = 0; i < 1000 && Finished == 0; i++) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
        check.Expect(Acquire("slow") != null && fx.Parses == before + 1, "a slow parse was lost when it came");

        LateSupermodel(check);

        // ---- a parse in flight across a source change is dropped, not filed ----
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        fx.Models["crossing"] = Fix("crossing", "", 1f, []);
        Prefetch("crossing");
        for (int i = 0; i < 1000 && Finished == 0; i++) BlockingWait.Sleep(1, "self-check: wait for the loader thread");
        _sourceGen++;                                 // stand in for a SetSource between the parse and the pump
        Pump();
        check.Expect(FindModel("crossing") == null && StaleSources == 1,
                     "a parse from a replaced source was filed instead of dropped");

        // ---- a transient supermodel miss does not latch the chain ----
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        fx.Models["childy"] = Fix("childy", "parenty", 1f, ["c"]);
        fx.Models["parenty"] = Fix("parenty", "", 2f, ["p"]);
        fx.Hidden.Add("parenty");
        ModelDef childy = Acquire("childy")!;
        check.Expect(childy.Super == null && MissingSupers == 1, "the hidden supermodel was not reported");
        Release(childy);
        fx.Hidden.Clear();
        childy = Acquire("childy")!;
        check.Expect(childy.Super != null && childy.Super.Name == "parenty",
                     "a chain latched on a TRANSIENT miss: the model is animation-less for the session");
        check.Expect(FindAnimation(childy, "p", out _) != null, "the retried chain did not bring its animations");
        // ...but not forever: past MaxChainTries it settles rather than probing on every acquire.
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        fx.Models["lonely"] = Fix("lonely", "never_there", 1f, ["l"]);
        ModelDef lonely = Acquire("lonely")!;
        for (int i = 0; i < MaxChainTries + 3; i++) { Release(lonely); lonely = Acquire("lonely")!; }
        check.Expect(MissingSupers == MaxChainTries,
                     $"the chain retried {MissingSupers} times, not {MaxChainTries}");

        // ---- one log budget PER CAUSE ----
        Clear(); ResetCounters();
        _source = null;
        ExtenderLog? quiet = _log;
        _log = null;        // the counting is what is under test; the lines are not cx.log's business
        try
        {
            for (int i = 0; i < LogCapPerCause + 5; i++) Say("cause-a", "cause A");
            for (int i = 0; i < LogCapPerCause + 5; i++) Say("cause-b", "cause B");
        }
        finally { _log = quiet; }
        check.Expect(_said["cause-a"] == LogCapPerCause && _said["cause-b"] == LogCapPerCause,
                     "one cause spent another cause's log budget");

        // ---- the chain resolve re-keys node numbers off the supermodel (MdlNodes.Resync) ----
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        // Every model has the same three node names; only the numbering differs, so a resync is visible.
        ModelDef gran = Fix("gran", "", 1f, [], ["root", "a", "b"], [-1, 0, 0]);
        ModelDef par = Fix("par", "gran", 1f, [], ["root", "b", "a"], [-1, 0, 0]);
        ModelDef kid2 = Fix("kid2", "par", 1f, [], ["root", "a", "zz"], [-1, 0, 0]);
        for (int i = 0; i < 3; i++) { gran.Nodes[i].PartNumber = i; par.Nodes[i].PartNumber = 100 + i; kid2.Nodes[i].PartNumber = 200 + i; }
        fx.Models["gran"] = gran; fx.Models["par"] = par; fx.Models["kid2"] = kid2;
        ModelDef k2 = Acquire("kid2")!;
        check.Expect(gran.NodeIdsSynced == false, "the chain ROOT was resynced; it has nothing to resync against");
        check.Expect(par.NodeIdsSynced && k2.NodeIdsSynced, "the chain resolve did not resync the node numbers");
        check.Expect(Resynced == 2, $"{Resynced} models were resynced, not 2");
        // par's "a" (index 2) takes gran's "a" (number 1); par's "b" (index 1) takes gran's "b" (number 2).
        check.Expect(par.Nodes[2].PartNumber == 1 && par.Nodes[1].PartNumber == 2,
                     $"par resynced to [{par.Nodes[0].PartNumber},{par.Nodes[1].PartNumber},{par.Nodes[2].PartNumber}]");
        // ...and kid2 takes PAR's already-resynced numbers, which is what makes the order bottom-up: its "a"
        // ends up with the chain ROOT's 1, not par's original 102.
        check.Expect(k2.Nodes[1].PartNumber == 1, $"kid2's 'a' is {k2.Nodes[1].PartNumber}, not the chain root's 1");
        check.Expect(k2.Nodes[2].PartNumber == -1, "a node the supermodel does not have must take -1");
        long resynced = Resynced;
        Release(k2);
        check.Expect(ReferenceEquals(Acquire("kid2"), k2) && Resynced == resynced,
                     "a model already synced was resynced again");

        NameMatches(check);

        // ---- the node binding: hierarchical, parent-scoped, by name ----
        Clear(); ResetCounters(); ResetCensus();
        fx = new Fixture();
        _source = fx;
        // root -> a -> c, root -> b
        fx.Models["rig"] = Fix("rig", "", 1f, [], ["root", "a", "c", "b"], [-1, 0, 1, 0]);
        ModelDef rig = Acquire("rig")!;
        AnimDef shaped = FixAnim("shaped", ["root", "a", "c", "zzz"], [-1, 0, 1, 0]);
        AnimBinding b1 = Bind(rig, shaped);
        check.Expect(b1.Node[0] == 0 && b1.Node[1] == 1 && b1.Node[2] == 2 && b1.Node[3] == -1,
                     $"the binding is [{string.Join(",", b1.Node)}], not [0,1,2,-1]");
        check.Expect(b1.Bound == 3 && b1.Unbound == 1, $"the binding counted {b1.Bound}/{b1.Unbound}");
        check.Expect(ReferenceEquals(Bind(rig, shaped), b1), "the binding is rebuilt instead of cached");
        // "c" exists in the model, but under "a" -- a parent-scoped match must refuse it under "root".
        AnimDef misplaced = FixAnim("misplaced", ["root", "c"], [-1, 0]);
        AnimBinding b2 = Bind(rig, misplaced);
        check.Expect(b2.Node[1] == -1,
                     "a node matched by name under the WRONG parent: the match is not scoped to the hierarchy");
        check.Expect(rig.Find("c") == 2, "the model's own flat name index disagrees, so the test proves nothing");
        long flat = FlatBinds;
        AnimDef hierless = FixAnim("hierless", ["root", "c"], [-1, -1]);
        check.Expect(Bind(rig, hierless).Node[1] == 2 && FlatBinds == flat + 1,
                     "an animation with no hierarchy did not fall back to a flat match, loudly");
        check.Expect(Bindings == 3, $"the binding cache holds {Bindings} entries, not 3");
        // Finding 13: a rig whose animation names the model does not have animates in vanilla (the engine's
        // circular scan lands on a sibling) and stands still here, so the count has to be visible.
        check.Expect(PartialBinds == 2, $"{PartialBinds} partial bindings counted, not 2");
        check.Expect(CensusClause().Contains("partialbind=2"), $"the partial bindings are not on the line: {CensusClause()}");

        // ---- refcounts, the resident set and eviction ----
        Clear(); ResetCounters(); ResetCensus();
        fx = new Fixture();
        _source = fx;
        fx.Models["base"] = Fix("base", "", 1f, ["default"]);
        fx.Models["kid"] = Fix("kid", "base", 1f, ["walk"]);
        BudgetOverride = long.MaxValue;
        ModelDef kid = Acquire("kid")!;
        check.Expect(ReferenceEquals(Acquire("kid"), kid), "a second acquire handed back a different model");
        check.Expect(RefsOf(kid) == 2, $"two acquires left {RefsOf(kid)} references");
        check.Expect(fx.Parses == 2, $"{fx.Parses} parses for 2 models with a shared supermodel");
        Release(kid);
        Release(kid);
        check.Expect(RefsOf(kid) == 0 && Resident == 2, "zero references evicted the model at an infinite budget");
        check.Expect(ReferenceEquals(Acquire("kid"), kid) && fx.Parses == 2, "an idle model was parsed again");
        check.Expect(Hits >= 2, "the warm acquires were not counted as hits");

        long overs = OverReleases;
        Release(kid);
        Release(kid);
        check.Expect(OverReleases == overs + 1, "releasing a model with no reference held was not counted");

        var evicted = new List<string>();
        Evicting = m => evicted.Add(m.Name);
        EvictingAfter = null;
        BudgetOverride = 0;
        Trim();
        check.Expect(Resident == 0, $"{Resident} models survived a zero budget");
        check.Expect(evicted.Contains("kid") && evicted.Contains("base"),
                     $"eviction fired for [{string.Join(",", evicted)}], not both models");
        check.Expect(Bindings == 0, "the bindings of an evicted model were kept");
        check.Expect(Evictions >= 2, "the evictions were not counted");
        // Restore, never null: other streams subscribe at their own Attach (CX-114 points EvictingAfter at
        // MeshArena.Forget), and nulling either here dropped their subscription for the session.
        Evicting = hadEvict;
        EvictingAfter = hadEvictAfter;

        // The supermodel's reference is dropped by the EVICTION, not by the child reaching zero: the child's
        // own bindings and arena ranges are still valid while it is idle.
        BudgetOverride = long.MaxValue;
        kid = Acquire("kid")!;
        ModelDef bse = FindModel("base")!;
        check.Expect(RefsOf(bse) == 1, "the re-acquired model did not take the supermodel reference again");
        Release(kid);
        check.Expect(RefsOf(bse) == 1, "the supermodel's reference went with the child's last reference");

        // ---- the read-ahead: a prefetch makes the later acquire a hit with no wait, and CANNOT be evicted
        //      before whatever asked for it arrives (it carries the loader's own reference) ----
        Clear(); ResetCounters(); ResetCensus();
        fx = new Fixture();
        _source = fx;
        BudgetOverride = 0;                       // the harshest budget there is
        fx.Models["pre"] = Fix("pre", "", 1f, []);
        Prefetch("pre");
        for (int i = 0; i < 1000 && FindModel("pre") == null; i++) { Drain(); BlockingWait.Sleep(1, "self-check: wait for the loader thread"); }
        check.Expect(FindModel("pre") != null, "a prefetched model never reached the table");
        Trim();
        check.Expect(FindModel("pre") != null,
                     "a read-ahead was evicted at a zero budget before anything could acquire it");
        long hits = Hits;
        ModelDef pre = Acquire("pre")!;
        check.Expect(pre != null && Hits == hits + 1 && fx.Parses == 1, "an acquire after a prefetch was not a hit");
        check.Expect(RefsOf(pre!) == 1, $"the loader's reference was not taken over: {RefsOf(pre!)} held");
        Release(pre!);
        check.Expect(FindModel("pre") == null && Evictions == 1,
                     "the model survived its last release at a zero budget");

        // ...and a read-ahead nothing ever asks for does NOT pin memory for the session.
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        BudgetOverride = 0;
        fx.Models["unasked"] = Fix("unasked", "", 1f, []);
        Prefetch("unasked");
        for (int i = 0; i < 1000 && FindModel("unasked") == null; i++) { Drain(); BlockingWait.Sleep(1, "self-check: wait for the loader thread"); }
        check.Expect(FindModel("unasked") != null, "the read-ahead never landed");
        for (int i = 0; i <= LoaderGraceDrips; i++) Pump();
        check.Expect(FindModel("unasked") == null && LoaderDropped == 1,
                     "a read-ahead nothing asked for held its reference past the grace");
        BudgetOverride = long.MaxValue;

        // ---- the census: distinct meshes against placements ----
        ResetCensus();
        var m1 = new MeshDef();
        var m2 = new MeshDef();
        for (int i = 0; i < 5; i++) NotePlacement(m1);
        for (int i = 0; i < 2; i++) NotePlacement(m2);
        check.Expect(PlacedMeshes == 2 && Placements == 7, $"the census says {PlacedMeshes} meshes / {Placements} placements");
        check.Expect(CensusClause().Contains("share=3.50x"), $"the share clause is wrong: {CensusClause()}");
        DropPlacement(m2);
        DropPlacement(m2);
        check.Expect(PlacedMeshes == 1 && Placements == 5, "dropping every placement did not retire the mesh");
        long stray = StrayDrops;
        DropPlacement(m2);
        check.Expect(StrayDrops == stray + 1, "an unmatched placement drop was not counted");
        ResetCensus();

        // ---- the resident distinct-mesh count is maintained at the table's edges, not recomputed ----
        Clear(); ResetCounters(); ResetCensus();
        fx = new Fixture();
        _source = fx;
        BudgetOverride = long.MaxValue;
        var shared = new MeshDef();
        ModelDef twoNodes = Fix("twomesh", "", 1f, [], ["root", "a"], [-1, 0]);
        twoNodes.Nodes[0].Mesh = shared;
        twoNodes.Nodes[1].Mesh = shared;          // one mesh, two nodes: the count is of MESHES
        ModelDef oneNode = Fix("onemesh", "", 1f, []);
        oneNode.Nodes[0].Mesh = new MeshDef();
        fx.Models["twomesh"] = twoNodes;
        fx.Models["onemesh"] = oneNode;
        ModelDef t2 = Acquire("twomesh")!, o1 = Acquire("onemesh")!;
        check.Expect(ResidentMeshes == 2, $"the resident mesh count is {ResidentMeshes}, not 2");
        Release(o1);
        BudgetOverride = 0;
        Trim();
        check.Expect(ResidentMeshes == 1, $"evicting a model left its mesh in the count ({ResidentMeshes})");
        BudgetOverride = long.MaxValue;
        Release(t2);

        // ---- foreground wait hooks and urgent acquire promotion (without double-parse) ----
        Clear(); ResetCounters();
        fx = new Fixture();
        _source = fx;
        BudgetOverride = long.MaxValue;
        fx.Models["u_sync"] = Fix("u_sync", "", 1f, []);
        fx.Models["u_urgent"] = Fix("u_urgent", "", 1f, []);
        int enters = 0, exits = 0;
        Action? hadEnter = _syncWait.Enter, hadExit = _syncWait.Exit;
        SetSyncWaitHooks(() => enters++, () => exits++);
        try
        {
            ModelDef? sy = Acquire("u_sync");
            check.Expect(sy != null && enters == 1 && exits == 1 && fx.Parses == 1,
                         $"cold acquire balanced wait hooks ({enters}/{exits}) and parsed once ({fx.Parses})");
            if (sy != null) Release(sy);

            Prefetch("u_urgent");
            ModelDef? ug = Acquire("u_urgent");
            check.Expect(ug != null && enters == exits && fx.Parses == 2,
                         $"prefetch+acquire kept balanced wait hooks ({enters}/{exits}) and never double-parsed ({fx.Parses})");
            if (ug != null) Release(ug);
        }
        finally { SetSyncWaitHooks(hadEnter, hadExit); }

        // ---- the source seam: no source is a counted refusal, never a main-thread parse ----
        Clear(); ResetCounters();
        _source = null;
        check.Expect(Acquire("anything") == null, "a sourceless cache answered an acquire");
        check.Expect(Stats(1).Contains("nosource"), $"the refusal is not on the period line: {Stats(1)}");
    }
}
