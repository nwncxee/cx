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
            rows.Add(("kept", string.Join(" || ", _batchCache.Slots.Select(Kept))));
            rows.Add(("tallies", Tallied()));
            rows.Add(("marks", Marked()));
        }

        private string Fields(int groups)
        {
            var all = new List<string>();
            for (int g = 0; g < groups; g++)
            {
                var s = new StringBuilder();
                s.Append(CultureInfo.InvariantCulture, $"{Letter(_gCls[g])} {_gStart[g]}+{_gLen[g]}{(_gLit[g] ? "" : " unlit")} v{_gVao[g] & ~DbArenaVaoBit}{((_gVao[g] & DbArenaVaoBit) != 0 ? "" : "!")} f{_gFeat[g]} mode {_gMode[g]} {Name(_gTex[g])}");
                if (!MergesTextures(_gLit[g], _gCls[g], UnlitSamplesByHandle)) s.Append(" [").AppendJoin(' ', Enumerable.Range(g * MapSlots, MapSlots).Select(m => Name(_gTexN[m]))).Append(']');
                s.Append(CultureInfo.InvariantCulture, $" {_gSrc[g]}/{_gDst[g]} wash {_gWash[g]}{(_gDis[g] ? " dis" : "")}{(_gNoCull[g] ? " two" : "")}{(_gA2c[g] ? " a2c" : "")}{(_gDecal[g] ? " decal" : "")}{(_gGob[g] == IntPtr.Zero ? "" : $" gob {_gGob[g]}")}");
                all.Add(s.ToString());
            }
            return List(all, " | ");
        }

        /// <summary>Each draw: its seat and the record the cull reads, word by word, which the columns for a draw that is not culled agree with.</summary>
        private string DrawList()
        {
            var all = new List<string>();
            for (int n = 0; n < _drawN; n++)
            {
                ref CullSrcRec r = ref _dSrc[n];
                _expect(r.IndexCount == (uint)_dCount[n] && r.FirstIndex == (uint)(_dOff[n] / 2) && r.BaseVertex == _dBase[n] && r.Slot == (uint)_dSlot[n],
                        $"draw {n} is {_dSlot[n]}'s {_dCount[n]}@{_dOff[n]}+{_dBase[n]}, and its source {r.Slot}'s {r.IndexCount}@{r.FirstIndex}+{r.BaseVertex}");
                all.Add(Src(in r));
            }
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
                MoverDrawCommand c = MoverIndirectCommand(_dCount[d], (int)(_dOff[d] / 2), _dBase[d]);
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

        private static string Bits(ulong[] mask, Func<IEnumerable<int>, string> say)
            => say(Enumerable.Range(0, mask.Length * 64).Where(i => (mask[i >> 6] & (1UL << (i & 63))) != 0));

        /// <summary>What stands in one of the two caches of a pass for the next: its buckets, whom it watches and who waits outside.</summary>
        private string Kept(BatchCacheSlot c)
        {
            string Slots(IEnumerable<int> of) => List([.. of.Select(static i => i.ToString(CultureInfo.InvariantCulture))]);
            string mask = Bits(c.StaticMask, Slots);
            if (!c.Valid) return $"nothing{(mask == "-" ? "" : $", its seats {mask}")}";
            var s = new StringBuilder();
            s.Append(CultureInfo.InvariantCulture, $"{(c.FullAreaStatic ? "area" : "view")}{(c.UseDynFastRoute ? " named" : "")}{(c.HasStaticBlend ? " blended" : "")}{(c.UseBlendFastRoute ? " named" : "")}, {c.LastDynRouted} else; seats {mask}; dissolve {Bits(c.StaticDisMask, Slots)}; owners {Bits(c.StaticObjMask, Slots)}; ");
            s.Append(CultureInfo.InvariantCulture, $"solid {Slots(c.StaticOcSlots.Take(c.StaticOcCount))}; wait {Slots(c.UncachedStaticOc.Take(c.UncachedStaticOcCount))} / {Slots(c.UncachedStaticBlend.Take(c.UncachedStaticBlendCount))}; ");
            s.Append("parts ").Append(List([.. c.Watch.Take(c.WatchCount).Select(static w => $"{w.Part}:{w.Slot}{(w.CanCut ? "c" : "")}{(w.DissolveLt1 != 0 ? "d" : "")}")]));
            s.Append("; objects ").Append(List([.. c.ObjWatch.Take(c.ObjWatchCount).Select(static w => $"{w.Obj}/{w.WetRoot}/{w.ObjId.Gen}/{w.LodShown}")]));
            for (int b = 0; b < StaticCacheBuckets; b++)
            {
                StaticBucketCache k = c.Buckets[b];
                if (k.BatchCount == 0 || k.DrawCount == 0) continue;
                s.Append(CultureInfo.InvariantCulture, $" | {b}: {k.BatchCount} from {c.BucketG0[b]}, {k.DrawCount} from {c.BucketD0[b]}, tris {k.LodTris0} {k.LodTris1} {k.LodTris2} charts {k.ChartTris}");
                if (k.HasBounds) s.Append($", box {Num(k.Lox)} {Num(k.Loy)} {Num(k.Loz)} {Num(k.Hix)} {Num(k.Hiy)} {Num(k.Hiz)} r {Num(k.MaxR)}");
                s.Append(CultureInfo.InvariantCulture, $", culled {k.CullCuts} two {k.TwoSidedDraws} gobs {k.DrawsGob} fades {k.OwnFade} cuts {string.Join(' ', k.CutBy)}");
                if (k.EnrolCount > 0) s.Append($", charted {List([.. k.Enrols.Take(k.EnrolCount).Select(static e => $"{e.Slot}:{MeshArena.OracleHost.Name(e.Range)}x{e.IdxCount}")])}, "
                                             + (k.EnrolGen == 0 ? "not counted" : $"counted {k.CensusBaked} {k.CensusNoRect} {k.CensusRefused} {k.CensusPending} {k.CensusLandedUnbaked}{(k.EnrolAnyUnenrolled ? " some to do" : "")}"));
                s.Append(", at ").Append(List([.. Enumerable.Range(0, k.DrawCount).Select(n => $"{k.DSlot[n]}:{k.DCount[n]}@{k.DOff[n]}+{k.DBase[n]}/{k.DSrc[n].Batch}/{k.DSrc[n].OutBase}/{k.DLvl[n]}")]));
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

        private static (string, Action, Action) Turn(string what, Knob<bool> k) => (what, () => k.SetTransient(!k.V), () => k.SetTransient(!k.V));
        private static (string, Action, Action) Dial(string what, Knob<float> k, float to) { float was = k.V; return (what, () => k.SetTransient(to), () => k.SetTransient(was)); }
        private static (string, Action, Action) Once(string what, Action act) => (what, act, static () => { });
    }
}
