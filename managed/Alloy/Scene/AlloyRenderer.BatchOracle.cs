using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    internal sealed partial class OrderForCheck
    {
        /// <summary>The passes say what <see cref="BatchOracle"/> records, in the place of what <see cref="OrderOracle"/> does.</summary>
        internal bool Batching;

        // the cull's list as the GPU has it: what each pass says is new goes over what was there
        private readonly CullSrcRec[] _sent = new CullSrcRec[Window];
        private int _sentAt = -1;
        private readonly HashSet<int> _marked = [];
        private long[] _talliesWere = [];
        private int _offersLeft;
        private bool _pumped;

        /// <summary>What the world's pass does ahead of the batches of its frame, in its order.</summary>
        private void BeforeBatches()
        {
            if (_passes.Count == 1) { DbChartFrame(); MeshChart.Pump(); }
            _offersLeft = _dbOfferBudget;
            if (!_pumped) { _pumped = true; _talliesWere = Tallies(); }
        }

        private void BatchRows(List<(string, string)> rows, string path, int groups)
        {
            rows.Add(("path", $"{path}{(MeshChart.Armed ? ", charts" : "")}: {groups} batches of {_drawN}, over {Num(CullPass.SpreadX)} {Num(CullPass.SpreadY)} {Num(CullPass.SpreadZ)}, the largest {Num(CullPass.SpreadMaxR)}"));
            rows.Add(("batches", Fields(groups)));
            rows.Add(("draws", DrawList()));
            rows.Add(("movers", MoversSaid()));
            rows.Add(("sources", Sent()));
            rows.Add(("kept", string.Join(" || ", Enumerable.Range(0, BatchTable.Passes).Select(Kept))));
            rows.Add(("tallies", Tallied()));
            rows.Add(("marks", Marked()));
        }

        private string Fields(int groups)
        {
            var all = new List<string>();
            for (int g = 0; g < groups; g++)
            {
                var s = new StringBuilder();
                s.Append(CultureInfo.InvariantCulture, $"{Letter(_batch[g].Cls)} {_batch[g].Start}+{_batch[g].Len}{(_batch[g].Lit ? "" : " unlit")} v{_batch[g].Vao & ~DbArenaVaoBit}{((_batch[g].Vao & DbArenaVaoBit) != 0 ? "" : "!")} f{_batch[g].Feat} mode {_batch[g].Mode} {Name(_batch[g].Tex)}");
                if (!MergesTextures(_batch[g].Lit, _batch[g].Cls, UnlitSamplesByHandle)) s.Append(" [").AppendJoin(' ', Maps(g).Select(Name)).Append(']');
                s.Append(CultureInfo.InvariantCulture, $" {_batch[g].Src}/{_batch[g].Dst} wash {_batch[g].Wash}{(_batch[g].Dis ? " dis" : "")}{(_batch[g].NoCull ? " two" : "")}{(_batch[g].A2c ? " a2c" : "")}{(_batch[g].Decal ? " decal" : "")}{(_batch[g].Stained ? " stained" : "")}");
                all.Add(s.ToString());
            }
            return List(all, " | ");
        }

        /// <summary>Each draw: its seat and the record the cull reads, word by word.</summary>
        private string DrawList()
        {
            var all = new List<string>();
            for (int n = 0; n < _drawN; n++)
            {
                ref CullSrcRec r = ref _dSrc[n];
                _expect(r.Slot == (uint)_dSlot[n], $"draw {n} reads the record of {_dSlot[n]}, and its source is {r.Slot}'s");
                all.Add(Src(in r));
            }
            bool dangly = Enumerable.Range(0, _mvN).Any(k => SlotDangly(_dSlot[_mvDraw[k].Draw]));
            _expect(_mvDangly == dangly, $"a mover hangs loose: {dangly}, and the motion pass is told {_mvDangly}");
            return $"{_drawN}: {List(all)}";
        }

        private static string Src(in CullSrcRec r)
            => $"{r.Slot}:{r.IndexCount}@{r.FirstIndex}+{r.BaseVertex}/{r.Batch}/{r.OutBase}{(r.IndexCount1 == 0 && r.FirstIndex1 == 0 && r.IndexCount2 == 0 && r.FirstIndex2 == 0 ? "" : $"/{r.IndexCount1:x}@{r.FirstIndex1}/{r.IndexCount2:x}@{r.FirstIndex2}")}";

        /// <summary>The draws of the sweep for what moves, in its order, each with its depth test and the command it is drawn by when nothing culls.</summary>
        private string MoversSaid()
        {
            var all = new List<string>();
            for (int k = 0; k < _mvN; k++)
            {
                int d = _mvDraw[k].Draw;
                MoverDrawCommand c = MoverIndirectCommand((int)_dSrc[d].IndexCount, (int)_dSrc[d].FirstIndex, (int)_dSrc[d].BaseVertex);
                all.Add($"{d}={_mvDraw[k].Test}/{MoverBucket(DbVaoKey(_dSlot[d]), _mvDraw[k].Test)}:{c.IndexCount},{c.InstanceCount},{c.FirstIndex},{c.VertexOffset},{c.FirstInstance}");
            }
            return all.Count == 0 ? "none" : $"{all.Count}{(_mvSkinned ? " skinned" : "")}{(_mvDangly ? " dangly" : "")}: {List(all)}";
        }

        /// <summary>From where on the cull's list is sent again, and that it is whole when that is over what was sent before.</summary>
        private string Sent()
        {
            bool new_ = _sentAt != _dSrcVersion;
            int from = _sentAt < 0 ? 0 : _dSrcDirtyStart, n = Math.Min(_drawN, Window);
            _expect(_sentAt < 0 || _dSrcVersion - _sentAt is 0 or 1, $"the list has moved {_dSrcVersion - _sentAt} times in a pass");
            if (new_ && from < n) _dSrc.AsSpan(from, n - from).CopyTo(_sent.AsSpan(from));
            _sentAt = _dSrcVersion;
            for (int k = 0; k < n; k++)
                if (!SameCullSrcRec(in _sent[k], in _dSrc[k])) { _expect(false, $"draw {k} is {Src(in _dSrc[k])}, and was sent as {Src(in _sent[k])}"); break; }
            return new_ ? $"from {from}" : "stand";
        }

        private static IEnumerable<int> Bits(ReadOnlySpan<ulong> mask)
        {
            var all = new List<int>();
            for (int i = 0; i < mask.Length * 64; i++) if ((mask[i >> 6] & (1UL << (i & 63))) != 0) all.Add(i);
            return all;
        }

        private string Rows<T>(T* at, int n, Func<T, string> say) where T : unmanaged
        {
            var all = new List<string>();
            foreach (T one in new Lent<T>(at, n).AsSpan()) all.Add(say(one));
            return List(all);
        }

        /// <summary>What stands of one of the two kept passes for the next: its buckets, whom it watches and who waits outside.</summary>
        private string Kept(int of)
        {
            string Slots(IEnumerable<int> of) => List([.. of.Select(Int)]);
            static string Int(int i) => i.ToString(CultureInfo.InvariantCulture);
            BatchTable.Holds c = BatchTable.HeldBy(of);
            string mask = Slots(Bits(BatchTable.Mask(of)));
            foreach (int i in Bits(BatchTable.Mask(of))) _expect(BatchTable.Keeps(i), $"seat {i} is kept and not taken for one");
            if (!c.Valid) return $"nothing{(mask == "-" ? "" : $", its seats {mask}")}";
            var solid = new List<int>();
            for (int b = 0; b < BatchTable.Buckets - 1; b++)
            {
                BatchTable.BucketHolds k = BatchTable.BucketOf(of, b);
                solid.AddRange(new Lent<int>(k.Slot, k.Draws).AsSpan());
            }
            var owners = new List<int>();
            foreach (BatchTable.Owner o in new Lent<BatchTable.Owner>(c.Owner, c.Owners).AsSpan()) owners.Add(o.Object);
            owners.Sort();
            var s = new StringBuilder();
            s.Append(CultureInfo.InvariantCulture, $"{(c.Area ? "area" : "view")}{(c.Named ? " named" : "")}{(c.Blended ? " blended" : "")}{(c.NamedBlended ? " named" : "")}, {c.Routed} else; seats {mask}; dissolve {Slots(Bits(new Lent<ulong>(c.Dissolved, c.Words).AsSpan()))}; owners {Slots(owners)}; ");
            s.Append(CultureInfo.InvariantCulture, $"solid {Slots(solid)}; wait {Rows(c.Waiting, c.Waits, Int)} / {Rows(c.WaitingBlended, c.WaitsBlended, Int)}; ");
            s.Append("parts ").Append(Rows(c.Watch, c.Watched, static w => $"{w.Part}:{w.Slot}{(w.CanCut ? "c" : "")}{(w.Dissolves ? "d" : "")}"));
            s.Append("; objects ").Append(Rows(c.Owner, c.Owners, static w => $"{w.Object}/{w.Root}/{w.Id.Gen}/{w.Shown}"));
            for (int b = 0; b < BatchTable.Buckets; b++)
            {
                BatchTable.BucketHolds k = BatchTable.BucketOf(of, b);
                if (k.Batches == 0 || k.Draws == 0) continue;
                s.Append(CultureInfo.InvariantCulture, $" | {b}: {k.Batches} from {k.FirstBatch}, {k.Draws} from {k.FirstDraw}, tris {k.Triangles[0]} {k.Triangles[1]} {k.Triangles[2]} charts {k.ChartTriangles}");
                if (k.Spreads) s.Append($", box {Num(k.Lo[0])} {Num(k.Lo[1])} {Num(k.Lo[2])} {Num(k.Hi[0])} {Num(k.Hi[1])} {Num(k.Hi[2])} r {Num(k.Radius)}");
                s.Append(CultureInfo.InvariantCulture, $", culled {k.CullCuts} two {k.TwoSided} gobs {k.Gobs} fades {k.Fading} cuts {string.Join(' ', ((ReadOnlySpan<long>)k.By).ToArray())}");
                BakeCensus baked = _passState.Bakes[of * BatchTable.Buckets + b];
                if (k.Charts > 0) s.Append($", charted {Rows(k.Charted, k.Charts, static e => $"{e.Slot}:{MeshArena.OracleHost.Name(e.Range)}x{e.Count}")}, "
                                           + (baked.Gen == 0 || baked.Build != c.Build ? "not counted" : $"counted {baked.Baked} {baked.NoRect} {baked.Refused} {baked.Pending} {baked.LandedUnbaked}{(baked.AnyUnenrolled ? " some to do" : "")}"));
                var draws = new List<string>();
                for (int n = 0; n < k.Draws; n++)
                {
                    ref CullSrcRec d = ref k.Source[n];
                    draws.Add($"{k.Slot[n]}:{d.IndexCount}@{d.FirstIndex * 2}+{(int)d.BaseVertex}/{d.Batch}/{d.OutBase}/{k.Level[n]}");
                }
                s.Append(", at ").Append(List(draws));
            }
            return s.ToString();
        }

        private static readonly string[] TallyNames = ["level 0", "level 1", "level 2", "charted", "baked", "no rect", "refused", "pending", "landed", "offered", "done"];

        private static long[] Tallies()
        {
            LightmapBake.SnapshotCensus(out long baked, out long none, out long refused, out long pending, out long landed);
            return [MeshLod.DrawnForCheck(0), MeshLod.DrawnForCheck(1), MeshLod.DrawnForCheck(2), MeshChart.ByHandForCheck.Drawn, baked, none, refused, pending, landed, MeshChart.Offered, MeshChart.Done];
        }

        /// <summary>What the pass counted: the triangles of each level and of charts, the bake's census of who is charted, what it offered.</summary>
        private string Tallied()
        {
            int mistold = MeshChart.MistoldForCheck();
            _expect(mistold < 0, $"the batches have another chart of mesh {mistold} than the charter");
            long[] now = Tallies(), was = _talliesWere;
            _talliesWere = now;
            string s = string.Join(", ", Enumerable.Range(0, now.Length).Where(k => now[k] != was[k]).Select(k => $"{TallyNames[k]} {now[k] - was[k]}"));
            if (_offersLeft != _dbOfferBudget) s += $", {_dbOfferBudget} offers left";
            return s.Length == 0 ? "none" : s;
        }

        /// <summary>The mesh ranges that began, or ceased, to be watched for a better level.</summary>
        private string Marked()
        {
            var all = new List<string>();
            for (int i = 1; i < MeshArena.HighForCheck; i++)
            {
                int r = MeshArena.AtForCheck(i);
                bool now = r >= 0 && MeshArena.StaticForCheck(r);
                if (now == _marked.Contains(i)) continue;
                if (now) _marked.Add(i); else _marked.Remove(i);
                all.Add($"{(now ? '+' : '-')}{i}");
            }
            return all.Count == 0 ? "-" : List(all);
        }

        // ---- what a kept pass is of ----

        /// <summary>Each thing that a kept pass is made of and that no part says, with what changes it and what puts it back.</summary>
        internal static (string What, Action On, Action Off)[] Keys(float scale) =>
        [
            Turn("no depth prepass", Renderer.Prepass), Turn("another prepass", Renderer.PrepassFeat), Turn("no depth of what blends", Renderer.BlendDepth), Turn("another depth test", Renderer.DepthEqual),
            Dial("ghosts in more layers", Renderer.Ghost, Renderer.Ghost.V + 0.5f), Turn("no levels", Lod.G.Master!), Turn("no leaves", Lod.Leaves), Turn("no levels for characters", Lod.Chars), Turn("the player as others", Lod.PlayerFull),
            Dial("the first level sooner", Lod.Px1, Lod.Px1.V + 10f), Dial("the second sooner", Lod.Px2, Lod.Px2.V + 10f), Dial("a bias", Lod.Bias, Lod.Bias.V + 0.05f), Dial("characters sooner", Lod.CharPx1, Lod.CharPx1.V + 5f), Dial("and sooner", Lod.CharPx2, Lod.CharPx2.V + 5f),
            ("another lens", () => _lodScale = scale * 1.5f, () => _lodScale = scale),
            ("an environment", static () => _sceneEnv = !_sceneEnv, static () => _sceneEnv = !_sceneEnv),
            Once("every record anew", InvalidateRecords), Once("handles wiped", static () => HandlesZeroed++), Once("a still box moved", static () => StaticSetChanged()),
            Once("a texture forgotten", static () => TexRegistry.QueueReset("orc_o")), Once("all records to be sent", static () => _recDirtyAll = true), Once("the stage's pool left", StagePool.LeftForCheck),
        ];

        /// <summary>Whatever a kept pass is made of moves bits of what Rust is told that nothing else moves. Oracle: the bits themselves.</summary>
        internal static void KeysSaid(ExtenderLog log, Action<bool, string> expect)
        {
            bool lit = false;
            ulong[] Told()
            {
                var pass = new BatchTable.Pass();
                Describe(ref pass, lit, false, false);
                (pass.Keys.Area.Order, long still) = (0, pass.Keys.Area.Order);   // its own word: a still key is one of the order's too
                byte[] all = [.. MemoryMarshal.AsBytes(new ReadOnlySpan<BatchTable.Keys>(in pass.Keys)), .. MemoryMarshal.AsBytes(new ReadOnlySpan<BatchTable.Clocks>(in pass.Clocks)),
                              .. BitConverter.GetBytes((ulong)pass.Flags), .. BitConverter.GetBytes(still)];
                Array.Resize(ref all, (all.Length + 7) & ~7);
                return MemoryMarshal.Cast<byte, ulong>(all).ToArray();
            }
            (string What, Action Turn)[] both =
            [
                ("the lights", () => lit = !lit), ("a capture", static () => _capturing = !_capturing), ("a mirror", static () => _planar = !_planar),
                ("an environment", static () => _sceneEnv = !_sceneEnv), ("a scene", static () => _dbPassScene = _dbPassScene.Value == 0 ? new DbId(1) : default),
                ("no prepass", Flip(Renderer.Prepass)), ("another prepass", Flip(Renderer.PrepassFeat)), ("no depth of what blends", Flip(Renderer.BlendDepth)),
                ("another depth test", Flip(Renderer.DepthEqual)), ("no levels", Flip(Lod.G.Master!)), ("no leaves", Flip(Lod.Leaves)), ("characters", Flip(Lod.Chars)),
                ("the player", Flip(Lod.PlayerFull)), ("no baked light", Flip(Lightmap.G.Master!)),
            ];
            (string What, Action On, Action Off)[] numbers =
            [
                One("handles", static by => HandlesZeroed += by), One("the epoch", static by => _recEpoch += by), One("the still boxes", static by => _staticBox.BatchGen += by),
                One("the seats", static by => SeatTable.Clock.Set += by), One("the scenery's", static by => SeatTable.Clock.Scenery += by),
                One("the tenancy", static by => Unsafe.AsRef(in SeatTable.Now.Tenancy) += by), One("the order", static by => Unsafe.AsRef(in OrderTable.Now.Whole) += by),
                One("the still keys", static by => OrderTable.StillKeys += by), One("the lens", static by => _lodScale += by), One("the levels shown", static by => DbAnim.LodGen += by),
                One("the falls", static by => FluidWater.State.WaterfallClock += by), One("the fluid", static by => FluidWater.State.WaterOwnClock += by),
                One("who is wet", static by => FluidWater.State.WetClock += by), One("the charts", MeshChart.LandedForCheck),
                One("who bobs", static by => FluidWater.State.BuoyancyClock += by),
            ];
            ulong[] was = Told(), moved = new ulong[was.Length];
            void See(string what, Action on, Action off)
            {
                on();
                ulong[] now = Told();
                off();
                bool any = false;
                for (int k = 0; k < was.Length; k++)
                {
                    ulong bits = was[k] ^ now[k];
                    any |= (bits & ~moved[k]) != 0;
                    moved[k] |= bits;
                }
                expect(any, $"{what} is told of by a bit of its own");
                expect(Told().AsSpan().SequenceEqual(was), $"{what} is put back");
            }
            foreach ((string what, Action turn) in both) See(what, turn, turn);
            foreach ((string what, Action on, Action off) in numbers) See(what, on, off);
            // textures of the world are counted as they come and go, and nobody counts back
            const uint Texture = 2_000_000_000;
            VkBackend? seated = VkTextures.Seated;
            VkTextures.DeviceForCheck(VkBackend.Headless(log, 64));
            RustHost.P19TexVkIndexSynthetic(Texture, 5);
            was = Told();
            VkTextures.Forget(Texture);
            expect(!Told().AsSpan().SequenceEqual(was), "a texture of the world that goes is told of");
            VkTextures.DeviceForCheck(seated);
            was = Told();
            See("somebody half seen", static () => Unseen.CountForCheck(1), static () => Unseen.CountForCheck(-1));
            // a mirror's height counts while there is one
            _planar = !_planar;
            was = Told();
            float z = _mirrorZ;
            See("a mirror's height", () => _mirrorZ = z + 1f, () => _mirrorZ = z);
            _planar = !_planar;
        }

        private static Action Flip(Knob<bool> k) => () => k.SetTransient(!k.V);
        private static (string, Action, Action) One(string what, Action<int> move) => (what, () => move(1), () => move(-1));

        private static (string, Action, Action) Turn(string what, Knob<bool> k) => (what, () => k.SetTransient(!k.V), () => k.SetTransient(!k.V));
        private static (string, Action, Action) Dial(string what, Knob<float> k, float to) { float was = k.V; return (what, () => k.SetTransient(to), () => k.SetTransient(was)); }
        private static (string, Action, Action) Once(string what, Action act) => (what, act, static () => { });
    }
}
