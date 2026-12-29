using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    internal sealed partial class StageForCheck
    {
        /// <summary>Takes what a pass of the renderer's own staged, as the uploads after it do, and holds it to what the GPU has then.</summary>
        internal void Took(bool again, bool drew = true)
        {
            (_again, _begun) = (again, false);
            _routed = drew || !Baking ? _stageDispatch.Routed : 0;
            foreach (var _ in Rows(null, "")) { }
        }

        internal void AtEnd(Action put) => _back.Push(put);
    }

    /// <summary>What a colour pass routes, in which order and where it cuts the order into batches, as <see cref="OrderOracle"/> reads
    /// it: the renderer's own frame from the draw order to the last batch, for each camera of <see cref="Views"/>.</summary>
    internal sealed partial class OrderForCheck
    {
        /// <summary>One pass of a frame: whose scene it draws, from where to where, and what kind of pass it is.</summary>
        internal readonly record struct View(string Name, DbId Scene, Vector3 Eye, Vector3 At)
        {
            internal bool Flat { get; init; }
            internal bool Unlit { get; init; }
            internal bool Mirror { get; init; }
            internal bool Probe { get; init; }
            internal float Far { get; init; } = 200f;
        }

        private const int Window = 4096, Listed = 24;
        private readonly StageForCheck _stage;
        private readonly Action<bool, string> _expect;
        /// <summary>Every list is said in full, for the values behind a digest.</summary>
        private readonly bool _whole;
        private readonly Dictionary<string, string> _was = new(StringComparer.Ordinal);
        private readonly Dictionary<int, int> _names = [];
        private readonly byte[] _lay = new byte[Window];
        private readonly byte[] _castWas = new byte[Window], _fadeWas = new byte[Window];
        private long[] _from = Counts();
        private readonly List<(string View, List<(string Kind, string What)> Rows)> _passes = [];

        /// <summary>How the last pass was routed, as its row says it.</summary>
        internal string Path { get; private set; } = "";
        private int _groups;

        /// <summary>The batches of the last frame's first pass, as their row says them.</summary>
        internal string Said() => _passes[0].Rows.Find(static r => r.Kind == "batches").What;

        internal readonly List<View> Views = [];

        internal OrderForCheck(StageForCheck stage, bool whole, Action<bool, string> expect)
        {
            (_stage, _whole, _expect) = (stage, whole, expect);
            Keep(_dbPassScene, static v => _dbPassScene = v); Keep(_capturing, static v => _capturing = v); Keep(_planar, static v => _planar = v);
            Keep(_mirrorZ, static v => _mirrorZ = v); Keep(_sceneEnv, static v => _sceneEnv = v); Keep(_passFrustumOk, static v => _passFrustumOk = v);
            Keep(_recOwnCap, static v => _recOwnCap = v); Keep(_drawN, static v => _drawN = v);
            Keep((_gCutoutStart, _gOpaqueEnd, _gBlendEnd, _gWaterEnd, _gAddEnd, _gA2cStart), static v => (_gCutoutStart, _gOpaqueEnd, _gBlendEnd, _gWaterEnd, _gAddEnd, _gA2cStart) = v);
            Keep(_visLogged, static v => _visLogged = v);
            Keep((Set.Mean, Set.AuditAt, Set.Collapses, Set.Misses), static v => (Set.Mean, Set.AuditAt, Set.Collapses, Set.Misses) = v);
            Keep((CullPass.SpreadX, CullPass.SpreadY, CullPass.SpreadZ, CullPass.SpreadMaxR), static v => CullPass.SetSpread(v.SpreadX, v.SpreadY, v.SpreadZ, v.SpreadMaxR));
            Keep(Renderer.Oit.V, static v => Renderer.Oit.SetTransient(v)); Keep(Renderer.Cull.V, static v => Renderer.Cull.SetTransient(v));
            Keep(Renderer.Poll.V, static v => Renderer.Poll.V = v); Keep(Renderer.VisList.V, static v => Renderer.VisList.V = v);
            Keep(_passState.AuditAll, static v => _passState.AuditAll = v);
            _passState.AuditAll = true;
            Keep(_dbReclassSlots, static v => _dbReclassSlots = v);
            Keep(_vkc.Progs[(int)ProgId.Fullbright], static v => _vkc.Progs[(int)ProgId.Fullbright] = v);
            ByHandle = false;   // a driver has built one, and without a driver there is none
            Fresh();
            _stage.AtEnd(Fresh);
            (_recOwnCap, Set.Mean, Set.AuditAt, _visLogged) = (0, 0, 0, VisLogCap);
            for (int i = 0; i < Window; i++) (_castWas[i], _fadeWas[i]) = (_castOk[i] ? (byte)1 : (byte)0, _oFading[i] ? (byte)1 : (byte)0);
        }

        /// <summary>No pass is kept from before, neither the visible set nor a static bucket, and no seat is out of the cache.</summary>
        private static void Fresh()
        {
            RouteTable.Forget();
            BatchTable.Forget();
            (_passState.Frame, _passState.InFrame, _stageDispatch.LastRouted) = (-1, 0, 0);
            Array.Clear(_passState.Bakes);
        }

        /// <summary>The visible set's numbers.</summary>
        private static ref RouteTable.Books Set => ref RouteTable.Now;

        private void Keep<T>(T was, Action<T> put) => _stage.AtEnd(() => put(was));

        /// <summary>The unlit program samples by handle, as a built one does, or binds its picture.</summary>
        internal static bool ByHandle { set => _vkc.Progs[(int)ProgId.Fullbright] = value ? new VkProg { TexBound = false } : null; }

        /// <summary>The part dissolves before the camera, or no longer, as the keyhole's own step writes it.</summary>
        internal static void Dissolve(int part, float to) => DbKeyhole.DissolveForCheck(part, to);

        /// <summary>From now on the audit looks at a share a frame, as in the game, and what it finds is for the check to ask.</summary>
        internal static void AuditAsTheGame() => _passState.AuditAll = false;

        /// <summary>What a frame does between the draw order and its first pass: the shadow slot.</summary>
        internal Action? BehindOrder;

        /// <summary>From now on a worker that hung wakes in each pass between the cut and the batches (<see cref="Wakes"/>), or no longer does.</summary>
        internal bool Haunted;

        /// <summary>Every verdict becomes the other one, and over every row goes another part's, by a seat that nobody has: what a worker writes
        /// that goes on with a pass long gone. True puts back what was there.</summary>
        private void Wakes(bool back)
        {
            int n = _stageDispatch.Routed;
            if (!back) (_verdicts, _rows) = (_pkVerdict.AsSpan(0, n).ToArray(), _bRow.AsSpan(0, n).ToArray());
            for (int k = 0; k < n; k++)
            {
                _pkVerdict[k] = back ? _verdicts[k] : _verdicts[k] == Staged ? Skipped : Staged;
                _bRow[k] = back ? _rows[k] : _rows[n - 1 - k] with { Slot = MaxOwned - 1 - k };
            }
        }
        private byte[] _verdicts = [];
        private BatchRow[] _rows = [];

        /// <summary>The batches lie one behind the other and hold each part that was staged once, by its own seat, and nobody else that was routed.</summary>
        private void Whole(string view, int groups)
        {
            var times = new Dictionary<int, int>();
            int at = 0;
            for (int g = 0; g < groups; g++)
                for (int n = _batch[g].Start; n < _batch[g].Start + _batch[g].Len; n++, at++)
                {
                    _expect(n < MaxOwned && _dSrc[n].Batch == (uint)g && _dSrc[n].Slot == (uint)_dSlot[n], $"{view}: draw {n} is not batch {g}'s");
                    times[_dSlot[n]] = times.GetValueOrDefault(_dSlot[n]) + 1;
                }
            _expect(at == _drawN, $"{view}: {_drawN} draws, and {at} in batches");
            for (int k = 0; k < _stageDispatch.Routed; k++)
                _expect(times.GetValueOrDefault(_pass[k]) == (_pkVerdict[k] == Staged ? 1 : 0), $"{view}: seat {_pass[k]} is {(_pkVerdict[k] == Staged ? "staged" : "refused")} and drawn {times.GetValueOrDefault(_pass[k])} times");
        }

        // ---- a frame ----

        /// <summary>The passes of a frame, in the game's order: the draw order, the poses, the camera's planes, then the batches.</summary>
        internal void Pass()
        {
            _passes.Clear();
            for (int k = 0; k < Views.Count; k++) One(Views[k], again: k > 0);
        }

        private void One(in View v, bool again)
        {
            DbId scene = v.Scene;
            _dbPassScene = scene;
            int live = DbOrder();
            var rows = new List<(string, string)>();
            _passes.Add((v.Name, rows));
            rows.Add(("order", Order(live)));
            if (live == 0) { if (Batching) rows.Clear(); _stage.Took(again, drew: false); _from = Counts(); return; }   // as the world's pass, which ends here
            if (!again) BehindOrder?.Invoke();
            PoseSkinned();
            _eyePos = v.Eye;
            (_capturing, _planar, _mirrorZ) = (v.Mirror || v.Probe, v.Mirror, v.Mirror ? -v.Eye.Z : 0f);
            Matrix4x4 view = Matrix4x4.CreateLookAt(v.Eye, v.At, Vector3.UnitZ);
            SetPassFrustum(view * Lens(v.Far), !v.Flat);
            int src = _dSrcVersion, turn = _passState.Frame == _frameSeq ? _passState.InFrame + 1 : 0;
            BatchTable.Holds before = BatchTable.HeldBy(turn);
            long sets = Set.Builds;
            if (Batching) BeforeBatches();
            _stageDispatch.Woken = Haunted ? () => Wakes(back: false) : null;
            int groups;
            try { groups = _groups = BuildBatches(!v.Unlit); }
            finally { _stageDispatch.Woken = null; }
            if (Haunted) Wakes(back: true);
            BatchTable.Holds kept = BatchTable.HeldBy(turn);
            string path = Path = !kept.Valid || _fullPoll ? "whole" : !before.Valid || kept.Build != before.Build ? "kept anew" : "replayed";
            if (Haunted)
            {
                Whole(v.Name, groups);
                _stage.Took(again);
                _from = Counts();
                (_capturing, _planar, _mirrorZ) = (false, false, 0f);
                return;
            }
            if (!_passState.AuditAll)
            {
                _stage.Took(again);
                _from = Counts();
                (_capturing, _planar, _mirrorZ) = (false, false, 0f);
                return;
            }
            string wrong = BatchTable.Audited();
            _expect(wrong == "", $"{v.Name}: a pass, or what is kept of it, speaks of somebody who is gone:{wrong}");
            rows.Add(("visible", Visible(Set.Builds != sets)));
            rows.Add(("route", Route(path)));
            rows.Add(("left out", LeftOut(groups)));
            rows.Add(("batches", Batches(groups)));
            rows.Add(("ends", Ends(groups, src)));
            rows.Add(("counts", Counted()));
            rows.Add(("seats told", Told()));
            Sound(v.Name, groups);
            _stage.Took(again);
            _ = Counted();
            if (Batching) { rows.Clear(); BatchRows(rows, path, groups); }
            (_capturing, _planar, _mirrorZ) = (false, false, 0f);
        }

        /// <summary>Sixty degrees, square, from a tenth to <paramref name="far"/>, as the engine's projection lays its rows.</summary>
        private static Matrix4x4 Lens(float far)
        {
            const float Near = 0.1f;
            float f = 1f / MathF.Tan(MathF.PI / 6f);
            return new Matrix4x4(f, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + Near) / (Near - far), -1, 0, 0, 2 * far * Near / (Near - far), 0);
        }

        // ---- the rows of a pass ----

        /// <summary>What each pass of the last frame did, under its camera's name; a kind that says what it said the frame before is left out.</summary>
        internal IEnumerable<(string Kind, string At, string What)> Rows(StringBuilder? said, string step)
        {
            foreach ((string view, var rows) in _passes)
            {
                string at = Views.Count == 1 ? step : $"{step}, {view}";
                foreach ((string kind, string what) in rows)
                {
                    said?.Append(at).Append(" / ").Append(kind).Append('\n').Append(what).Append('\n');
                    if (what == "-" || _was.GetValueOrDefault($"{view}/{kind}") == what) continue;
                    _was[$"{view}/{kind}"] = what;
                    yield return (kind, at, what);
                }
            }
        }

        /// <summary>Things in their order: all of them, or, past two dozen, how many, a digest, the first two and the last.</summary>
        private string List(IReadOnlyList<string> of, string between = " ")
            => of.Count == 0 ? "-" : of.Count <= Listed || _whole ? string.Join(between, of) : $"({of.Count} {TexRegistry.OracleHost.Digest(string.Join(between, of))[..8]} {of[0]}{between}{of[1]} .. {of[^1]})";

        private string Ints(ReadOnlySpan<int> of) => List([.. of.ToArray().Select(static i => i.ToString(CultureInfo.InvariantCulture))]);

        private string Order(int n)
        {
            for (int k = 0; k < n; k++) _expect(_orderRank[_order[k]] == k, $"seat {_order[k]} is drawn {k}th and says {_orderRank[_order[k]]}");
            for (int k = 0; k < _dynN; k++) _expect(IsMover(_dynList[k]) && (k == 0 || _orderRank[_dynList[k - 1]] < _orderRank[_dynList[k]]), $"the movers are not in the draw order at {k}");
            return $"{n}: {Ints(_order.Slice(0, n))}, runs {string.Join(' ', Classes(static c => _clsStart[c] == _clsEnd[c]).Select(static c => $"{_clsStart[c]}-{_clsEnd[c]}"))}, movers {Ints(_dynList.Slice(0, _dynN))}, "
                 + $"skinned {Ints(_skinOrder.Slice(0, _skinCount))}, {_litCount} lit";
        }

        /// <summary>The classes a row speaks of: every one, but glass where a scene has none.</summary>
        internal static IEnumerable<int> Classes(Func<int, bool> none)
            => Enumerable.Range(0, AlloyClasses.Count).Where(c => c != (int)AlloyClass.Glass || !none(c));

        private string Visible(bool built)
        {
            if (Set.Whole) return "every seat";
            string why = !built ? "" : Set.Why == VisWhyIndexed ? "built from the grid: " : "built from the order: ";
            return why + string.Join(" | ", Classes(static c => Set.From[c] == Set.To[c]).Select(c => Ints(RouteTable.Slots.Slice(Set.From[c], Set.To[c] - Set.From[c]))));
        }

        private static char Letter(int cls) => (AlloyClass)cls switch { AlloyClass.Opaque => 'o', AlloyClass.Cutout => 'c', AlloyClass.Blended => 'b', AlloyClass.Water => 'w', AlloyClass.Glass => 'g', _ => 'a' };

        private static string Num(float f) => f.ToString("R", CultureInfo.InvariantCulture);

        /// <summary>The parts the pass routed to be staged, in their order: the seat, its class when it is not its own, its alpha when it is not
        /// whole, `d` when it dissolves, and `x` when the stage would not have it.</summary>
        private string Route(string path)
        {
            var all = new List<string>();
            for (int k = 0; k < _stageDispatch.Routed; k++)
            {
                int i = _pass[k];
                all.Add($"{Letter(_passCls[k])}{i}{(_passAlpha[k] == 1f ? "" : $"@{Num(_passAlpha[k])}")}{(_passCls[k] <= (int)AlloyClass.Blended && _passDis[k] ? "d" : "")}{(_pkVerdict[k] == Staged ? "" : "x")}");
            }
            return $"{path}: {List(all)}";
        }

        /// <summary>Why a seat is not to be drawn, asked of the tables alone; null when it is.</summary>
        private static string? Why(int i, HashSet<int> refused)
        {
            int part = _oDbPart[i];
            if (part < 0) return "nobody's";
            DbId obj = SceneDb.PartObj[part];
            if (!SceneDb.Objects.Valid(obj)) return "of an object that is gone";
            int o = obj.Index;
            if (SceneDb.ObjScene[o].Value != _dbPassScene.Value) return "in another scene";
            if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[o])) return "of another level";
            if (_oCls[i] <= (int)AlloyClass.Blended && !_capturing && FluidWater.Active && FluidWater.IsCapturedWaterfallSlot(i)) return "taken by the fluid";
            if (SceneDb.PartFade[part] <= 0f && _oCls[i] <= (int)AlloyClass.Cutout) return "not explored";
            float alpha = SceneDb.PartAlpha[part] * SceneDb.PartFade[part] * Unseen.Alpha(o, SceneDb.ObjTint[o].W, _oLit[i]);
            if (alpha <= 0f && (_oCls[i] <= (int)AlloyClass.Cutout || _oTile[i] != IntPtr.Zero)) return "seen through";
            if (refused.Contains(i)) return "refused by the stage";
            return !_passFrustumOk ? null : !SphereInPass(i) ? "out of view" : !Set.Whole && !IsMover(i) && HasBox(in _oBox[i]) && !AreaGrid.BoxInFrustum(_passPlanes, in _oBox[i], RouteSlackUnits) ? "in a box out of view" : null;
        }

        /// <summary>Is seat <paramref name="i"/> a mover of the last pass, and in a batch of it?</summary>
        internal bool Draws(int i) => _dynList.Slice(0, _dynN).IndexOf(i) >= 0 && Batched(i);

        /// <summary>Is seat <paramref name="i"/> in a batch of the last pass?</summary>
        internal bool Batched(int i) => Drawn(_groups).Contains(i);

        private static HashSet<int> Drawn(int groups)
        {
            var drawn = new HashSet<int>();
            for (int g = 0; g < groups; g++) for (int n = _batch[g].Start; n < _batch[g].Start + _batch[g].Len; n++) drawn.Add(_dSlot[n]);
            return drawn;
        }

        /// <summary>Every seat that is not drawn, by why not; those that ought to be; and those that are though they need not be: a cached
        /// bucket holds all of its area, and a record that was never built is built out of view.</summary>
        private string LeftOut(int groups)
        {
            HashSet<int> drawn = Drawn(groups), refused = [];
            for (int k = 0; k < _stageDispatch.Routed; k++) if (_pkVerdict[k] != Staged) refused.Add(_pass[k]);
            var by = new SortedDictionary<string, List<int>>(StringComparer.Ordinal);
            void Say(string why, int i) { if (!by.TryGetValue(why, out List<int>? of)) by[why] = of = []; of.Add(i); }
            for (int i = 0; i < Math.Min(_ownCount, Window); i++)
            {
                if (_oTri[i] == IntPtr.Zero) { _expect(!drawn.Contains(i), $"seat {i} is empty and drawn"); continue; }
                string? why = Why(i, refused);
                if (drawn.Contains(i)) { if (why != null) Say($"drawn though {why}", i); }
                else Say(why ?? "MISSED", i);
            }
            return by.Count == 0 ? "-" : string.Join("; ", by.Select(b => $"{b.Key} {Ints([.. b.Value])}"));
        }

        private string Name(int tid)
        {
            if (tid == 0) return "t0";
            tid = StageForCheck.StandInsAlike(tid);
            if (!_names.TryGetValue(tid, out int n)) _names[tid] = n = _names.Count + 1;
            return $"t{n}";
        }

        /// <summary>The textures of a batch that is drawn with its own: its first draw's, which are everyone's.</summary>
        private static IEnumerable<int> Maps(int g) => _recTidS.Skip(_dSlot[_batch[g].Start] * MapSlots).Take(MapSlots);

        /// <summary>The batches in the order they are drawn: what each was cut on, and its seats.</summary>
        private string Batches(int groups)
        {
            var all = new List<string>();
            for (int g = 0; g < groups; g++)
            {
                var s = new StringBuilder();
                int first = _dSlot[_batch[g].Start];
                s.Append(Letter(_batch[g].Cls)).Append(_batch[g].Lit ? "" : " unlit").Append(" v").Append(_batch[g].Vao & ~DbArenaVaoBit).Append(" f").Append(_batch[g].Feat);
                if (_batch[g].Mode != 4) s.Append(" mode ").Append(_batch[g].Mode);
                if (!MergesTextures(_batch[g].Lit, _batch[g].Cls, UnlitSamplesByHandle))
                    s.Append(' ').Append(Name(_batch[g].Tex)).Append(string.Concat(Maps(g).Select(t => t == 0 ? "" : $"+{Name(t)}")));
                s.Append(' ').Append(_batch[g].Src).Append('/').Append(_batch[g].Dst);
                if (_batch[g].Wash != 0) s.Append(" wash ").Append(_batch[g].Wash);
                s.Append(_batch[g].Dis ? " dis" : "").Append(_batch[g].NoCull ? " two" : "").Append(_batch[g].A2c ? " a2c" : "").Append(_batch[g].Decal ? " decal" : "").Append(_batch[g].Stained ? " stained" : "");
                if (_batch[g].Cls == (int)AlloyClass.Water && FluidWater.IsFluidOwnedSlot(first)) s.Append(" fluid");
                s.Append(": ").Append(Ints(_dSlot.AsSpan(_batch[g].Start, _batch[g].Len)));
                all.Add(s.ToString());
            }
            return List(all, " | ");
        }

        private static string Ends(int groups, int src)
            => $"{groups} batches of {_drawN}: cut-outs from {_gCutoutStart}, to coverage from {_gA2cStart}, blended from {_gOpaqueEnd}, decals to {DecalEnd()}, order-free {_oitRange.From}-{_oitRange.To}, water from {_gBlendEnd}, glows from {_gWaterEnd}{(_gAddEnd < groups ? $", glass from {_gAddEnd}" : "")}; "
             + $"spread {Num(CullPass.SpreadX)} {Num(CullPass.SpreadY)} {Num(CullPass.SpreadZ)} {Num(CullPass.SpreadMaxR)}; {(_dSrcVersion == src ? "the sources stand" : $"sources from {_dSrcDirtyStart}")}; {_mvN} moved";

        private static readonly string[] CountNames =
            ["in view", "out", "for a texture", "foreign", "level", "unexplored", "fade", "keyhole asked", "not cut", "not lit", "two-sided", "of gobs", "cut by culling",
             .. Enumerable.Range(0, Counters.CutTermCount).Select(static k => $"cut {CutTerms[k]}"), .. Enumerable.Range(0, Counters.CutTermCount).Select(static k => $"blended cut {CutTerms[k]}"),
             "trimmed", "enclosed", "indexed", "collapses", "misses", "box only"];

        private static long[] Counts() =>
            [_routeIn, _routeOut, _routeStale, Counters._skipForeignScene, Counters._skipLod, Counters._skipFogTile, Counters._ownFade, _disAsked, _disNoFeat, _disNoLit, Counters._twoSidedDraws, Counters._drawsGob, Counters._cullCuts,
             .. Counters._cutBy, .. Counters._cutByBlend, Set.Trimmed, Set.Enclosed, Set.Indexed, Set.Collapses, Set.Misses, Set.BoxOnly];

        private string Counted()
        {
            long[] now = Counts();
            string s = string.Join(", ", Enumerable.Range(0, now.Length).Where(k => now[k] != _from[k]).Select(k => $"{CountNames[k]} {now[k] - _from[k]}"));
            _from = now;
            return s.Length == 0 ? "-" : s;
        }

        /// <summary>What the pass left at the seats themselves: who casts and who fades now and did not, or the other way, and who is kept out of the
        /// cached buckets, for how many frames more or for the rest of the area.</summary>
        private string Told()
        {
            List<string> casts = [], fades = [], cools = [];
            for (int i = 0; i < Math.Min(Math.Max(_ownCount, _high), Window); i++)
            {
                if ((_castOk[i] ? 1 : 0) != _castWas[i]) { _castWas[i] ^= 1; casts.Add($"{(_castOk[i] ? '+' : '-')}{i}"); }
                if ((_oFading[i] ? 1 : 0) != _fadeWas[i]) { _fadeWas[i] ^= 1; fades.Add($"{(_oFading[i] ? '+' : '-')}{i}"); }
                ref readonly RouteGate k = ref _gate[i];
                if (k.OutUntil == 0 && k.OutStrikes == 0) continue;
                cools.Add($"{i}:{(k.OutUntil == 0 ? "in" : k.OutUntil == int.MaxValue ? "out" : k.OutUntil <= _frameSeq ? "due" : "waits")}/{k.OutStrikes}{(k.OutTenancy == k.EnrollGen ? "" : "?")}");
            }
            _high = _ownCount;
            string s = string.Join("; ", new[] { ("casts", casts), ("fades", fades), ("kept out", cools) }.Where(static k => k.Item2.Count > 0).Select(k => $"{k.Item1} {List(k.Item2)}"));
            return s.Length == 0 ? "-" : s;
        }
        private int _high;

        // ---- what is true of every pass ----

        /// <summary>Each part that was staged is drawn once, in the batch whose keys are its own; a part of a cached bucket is not routed too;
        /// every draw is in one batch and its source says so; the batches keep the order of the classes.</summary>
        private void Sound(string view, int groups)
        {
            Array.Clear(_lay);
            int draws = 0;
            for (int g = 0; g < groups; g++)
            {
                _expect(_batch[g].Len > 0, $"{view}: batch {g} is empty");
                for (int n = _batch[g].Start; n < _batch[g].Start + _batch[g].Len; n++, draws++)
                {
                    int i = _dSlot[n];
                    if ((uint)i >= Window) continue;
                    _expect(_lay[i]++ == 0, $"{view}: seat {i} is drawn twice");
                    ref CullSrcRec r = ref _dSrc[n];
                    _expect(r.Slot == (uint)i && r.Batch == (uint)g && r.OutBase == (uint)_batch[g].Start, $"{view}: draw {n} is seat {i}'s of batch {g} from {_batch[g].Start}, and its source says {r.Slot} of {r.Batch} from {r.OutBase}");
                    _expect(_batch[g].Cls == _oCls[i] || _batch[g].Cls == (int)AlloyClass.Blended || _pass.AsSpan(0, _stageDispatch.Routed).Contains(i), $"{view}: seat {i} is in a batch of class {(AlloyClass)_batch[g].Cls}");
                    _expect(_batch[g].Lit == _oLit[i] && _batch[g].NoCull == _oNoCull[i] && _batch[g].Src == _oSrc[i] && _batch[g].Dst == _oDst[i] && _batch[g].Wash == _oWash[i], $"{view}: seat {i} is in a batch of another key");
                    if (_batch[g].Cls == (int)AlloyClass.Water) _expect(FluidWater.IsFluidOwnedSlot(i) == FluidWater.IsFluidOwnedSlot(_dSlot[_batch[g].Start]), $"{view}: batch {g} holds the fluid's water and the stock's");
                }
            }
            _expect(draws == _drawN, $"{view}: {_drawN} draws, and {draws} in batches");
            _expect(groups == 0 || _batch[groups - 1].Start + _batch[groups - 1].Len == _drawN, $"{view}: the last batch does not end the draws");
            for (int k = 0; k < _stageDispatch.Routed; k++)
            {
                int i = _pass[k];
                if (i < Window) _expect(_lay[i] == (_pkVerdict[k] == Staged ? 1 : 0), $"{view}: seat {i} is routed, {(_pkVerdict[k] == Staged ? "staged" : "refused")} and drawn {_lay[i]} times");
            }
            for (int g = 1; g < groups; g++) _expect(_batch[g - 1].Cls <= _batch[g].Cls, $"{view}: batch {g} is of {(AlloyClass)_batch[g].Cls}, after {(AlloyClass)_batch[g - 1].Cls}");
        }
    }
}
