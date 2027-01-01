using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy.Db
{
    public static unsafe partial class DbAnim
    {
        /// <summary>What a frame of <see cref="ClothOracle"/> says of what hangs and of what changes its form: where its points are and how fast,
        /// what it keeps clear of, the vertices it is drawn with, what was written into the arena, and what was marked.</summary>
        internal sealed class ClothSaid : IDisposable
        {
            private readonly Dictionary<string, string> _said = new(StringComparer.Ordinal);
            private readonly long[] _was = Counted();
            private readonly (bool, bool, int, bool, bool) _once = (_clothSaid.NoSkinRange, _clothSaid.NoBoneRange, _clothSaid.Refused, _clothSaid.RangeTaken, _clothSaid.Audited);
            private readonly long _base = MeshArena.Holders;
            private readonly int _slots;
            private long[] _had;

            internal ClothSaid(long at)
            {
                MeshBvh.HoldWorker();   // (a tree comes when its worker is done with it, and with it the faces in another order)
                CellsAnew();
                _slots = Slots();
                (_clothSaid.NoSkinRange, _clothSaid.NoBoneRange, _clothSaid.Refused, _clothSaid.RangeTaken, _clothSaid.Audited) = (false, false, 0, false, false);
                ClothView* v = _clothView;
                (v->WindowAt, v->WindowSpent, v->AirFrame) = (0, 0, -1);
                (_clothSaid.SkinRanges, _clothSaid.BoneRanges) = (v->NoSkinRange, v->NoBoneRange);
                (v->HeldAt, v->HeldEach, v->Produced) = (at, 0, 0);
                _had = Counted();
            }

            public void Dispose()
            {
                MeshBvh.ReleaseWorker();
                CellsAnew();
                ClothView* v = _clothView;
                (v->HeldAt, v->HeldEach, v->AirFrame) = (-1, 0, -1);
                (v->WindowAt, v->WindowSpent) = (0, 0);
                (_clothSaid.NoSkinRange, _clothSaid.NoBoneRange, _clothSaid.Refused, _clothSaid.RangeTaken, _clothSaid.Audited) = _once;
                Counts(_was);
            }

            /// <summary>Every bone range goes back, so where the next one lies does not hang on what ran before.</summary>
            private static void CellsAnew() { SayAir(); CellsLost(); }

            /// <summary>The wall clock goes on by <paramref name="ticks"/> ten-millionths of a second, and each look at it takes <paramref name="each"/>.</summary>
            internal static void Passes(long ticks) => _clothView->HeldAt += ticks;
            internal static void LookTakes(long each) => _clothView->HeldEach = each;

            private static readonly string[] Names =
            [
                "parts", "verts", "sway", "jiggle", "swing", "stock", "rest", "settled", "posed", "no skin", "no bones", "by walls", "gathers", "faces", "faces left", "cut short",
                "strands", "capsules", "capsules left", "bodies kept", "morphs", "morphs of uv", "made", "no range", "too many", "rigid", "walls far",
            ];

            internal static long[] Counted()
            {
                ClothView* v = _clothView;
                return
                [
                    v->Parts, v->Verts, v->Swaying, v->Jiggling, v->Swinging, v->Stocked, v->Resting, v->Settled, v->Posed, v->NoSkinRange, v->NoBoneRange, v->WallParts, v->Gathers, v->Gathered, v->WallDropped,
                    v->WallTruncated, v->Strands, v->Capsules, v->CapsulesDropped, v->BodiesKept, v->Morphs, v->UvMorphs, v->Produced, _clothSaid.Refused, 0, RateState.It.Rigid, RateState.It.Walls,
                ];
            }

            internal static void Counts(long[] to)
            {
                ClothView* v = _clothView;
                int k = 0;
                int Next() => (int)to[k++];
                (v->Parts, v->Verts, v->Swaying, v->Jiggling, v->Swinging, v->Stocked, v->Resting, v->Settled, v->Posed) = (Next(), Next(), Next(), Next(), Next(), Next(), Next(), Next(), Next());
                (v->NoSkinRange, v->NoBoneRange, v->WallParts, v->Gathers, v->Gathered, v->WallDropped, v->WallTruncated) = (Next(), Next(), Next(), Next(), Next(), Next(), Next());
                (v->Strands, v->Capsules, v->CapsulesDropped, v->BodiesKept) = (Next(), Next(), Next(), Next());
                (v->Morphs, v->UvMorphs, v->Produced) = (Next(), Next(), Next());
                (v->Ticks, v->GatherTicks) = (0, 0);
            }

            internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? into, string key)
            {
                Action<string>? all = into == null ? null : line => into.Append(key).Append('\t').Append(line).Append('\n');
                int[] live = [.. Enumerable.Range(1, Math.Max(0, SceneDb.Objects.High - 1)).Where(SceneDb.Objects.LiveAt)];
                long[] now = Counted(), had = _had;
                _had = now;
                yield return ("cloth", Moving(live, "c", static i => All(i, Hanging(i).Select(Cloth)), all));
                yield return ("held", Moving(live, "h", static i => All(i, Hanging(i).Select(Held)), all));
                yield return ("bones", Moving(live, "b", static i => All(i, Hanging(i).Where(static p => SeenOf(p).Cell.N != 0).Select(Bones)), all));
                yield return ("walls", Moving(live, "w", static i => All(i, Hanging(i).Where(static p => SeenOf(p).Wall != 0).Select(Walls)), all));
                yield return ("body", Moving(live, "y", static i => All(i, Hanging(i).Where(static p => SeenOf(p).Body != 0).Select(Body)), all));
                yield return ("drawn", Moving(live, "d", static i => All(i, Shown(i).Select(Drawn)), all));
                yield return ("seats", Moving(live, "s", static i => All(i, Hanging(i).Where(static p => SceneDb.PartSlot[p] >= 0).Select(Seat)), all));
                yield return ("marks", $"{Marks(SceneDb.Objects, 'o', all)}; {Marks(SceneDb.Parts, 'p', all)}");
                yield return ("store", Store());
                string[] told = [.. Names.Select((n, k) => (Name: n, N: now[k] - had[k])).Where(static c => c.N != 0).Select(static c => string.Create(CultureInfo.InvariantCulture, $"{c.Name} {c.N}"))];
                yield return ("counts", told.Length == 0 ? "-" : string.Join(", ", told));
            }

            private string Store()
            {
                ClothStore b = StoreNow();
                string free = string.Join('/', b.Free[..].ToArray()), buffers = string.Join(' ', b.Forms.Of<int>().ToArray().Select(Of));
                return $"{_clothView->Cells} bone ranges of {_clothView->CellsHigh}, {b.Pages.N} pages in {Slots() - _slots} slots, free {free}; {b.Forms.N} buffers: "
                     + $"{buffers}; {MeshArena.Holders - _base} meshes; to step {string.Join(' ', ActiveForCheck())}";
            }

            /// <summary>Those of <paramref name="live"/> of whom something else is to be said than the last time.</summary>
            private string Moving(int[] live, string kind, Func<int, string> say, Action<string>? all)
            {
                var moved = new List<string>();
                foreach (int i in live)
                {
                    string who = $"{kind}{i}.{SceneDb.Objects.IdAt(i).Gen}", now = say(i);
                    if (_said.GetValueOrDefault(who, "") == now) continue;
                    _said[who] = now;
                    moved.Add(now.Length == 0 ? $"o{i} no more" : now);
                }
                return ForCheck.List([.. moved], all, " | ");
            }

            /// <summary>Slots of the pose table that a part of the scene holds, or a page of ranges.</summary>
            private static int Slots() => Enumerable.Range(0, PoseTable.Top).Count(static s => PoseTable.OwnerOf(s) == -2);

            private static IEnumerable<int> Parts(int i) => Enumerable.Range(SceneDb.ObjPartFirst[i], Math.Max(0, SceneDb.ObjPartCount[i]));
            /// <summary>The parts of an object that hang, or hold anything a part that hangs does.</summary>
            private static IEnumerable<int> Hanging(int i) => Parts(i).Where(static p => IsDanglyPart(p) || Holds(SeenOf(p)));
            private static bool Holds(in ClothSeen s) => s.Cell.N != 0 || (s.Joints | s.Stock | s.Wall | s.Body) != 0;
            /// <summary>Those and the parts whose vertices are their own.</summary>
            private static IEnumerable<int> Shown(int i) => Parts(i).Where(static p => IsDanglyPart(p) || SeenOf(p).Form != 0);

            private static int In(int p) => p - SceneDb.ObjPartFirst[SceneDb.PartObj[p].Index];
            private static string Of(int p) => SceneDb.Objects.Valid(SceneDb.PartObj[p]) ? $"o{SceneDb.PartObj[p].Index}:{In(p)}" : "nobody's";
            private static string All(int i, IEnumerable<string> parts) { string[] of = [.. parts]; return of.Length == 0 ? "" : $"o{i} {string.Join(", ", of)}"; }
            private static string Bits<T>(ReadOnlySpan<T> a) where T : unmanaged => ForCheck.Bits<T, float>(a, default);
            private static string Words(ReadOnlySpan<int> a) => TexRegistry.OracleHost.Digest(string.Join(' ', a.ToArray()));
            private static Vector3 Last(ReadOnlySpan<Vector3> of) => of.Length == 0 ? default : of[^1];

            /// <summary>A part's points: of the rig it swings by, or its own vertices, each in the numbers of the last one and a digest of all.</summary>
            private static string Cloth(int p)
            {
                string off = (SceneDb.PartEnabled[p] ? "" : " off") + (SceneDb.PartMerged[p] ? " merged" : "");
                string said = "";
                ClothSeen n = SeenOf(p);
                if (n.Joints != 0)
                {
                    ReadOnlySpan<Vector3> x = n.JointsX.Of<Vector3>(), v = n.JointsV.Of<Vector3>();
                    said += $" rig of {x.Length} at {ForCheck.V(Last(x))} by {ForCheck.V(Last(v))} moved {ForCheck.F(n.JointsMoved)}{(n.JointsSeeded != 0 ? "" : " unseeded")} {Bits(x)} {Bits(v)} {Bits(n.JointsDrawn.Of<Vector3>())} from {Bits<Vector3>([n.JointsPos, new(n.JointsTurn.X, n.JointsTurn.Y, n.JointsTurn.Z), new(n.JointsTurn.W, n.JointsScale, 0f)])}";
                }
                if (n.Stock != 0)
                {
                    ReadOnlySpan<Vector3> x = n.StockNow.Of<Vector3>(), v = n.StockV.Of<Vector3>();
                    said += $" stock of {x.Length} at {ForCheck.V(Last(x))} by {ForCheck.V(Last(v))} past {ForCheck.F(n.StockAcc)}{(n.StockSeeded != 0 ? "" : " unseeded")} {Bits(x)} {Bits(n.StockWas.Of<Vector3>())} {Bits(v)} from {Bits<Vector3>([n.StockPos, new(n.StockTurn.X, n.StockTurn.Y, n.StockTurn.Z), new(n.StockTurn.W, 0f, 0f)])}";
                }
                return $"{In(p)}{(said.Length == 0 ? " at rest" : said)}{off}";
            }

            private static string Held(int p)
            {
                ClothSeen n = SeenOf(p);
                string fade = n.FadeLeft > 0f ? $" lets go {ForCheck.F(n.FadeLeft)} {Bits(n.FadePast.Of<Vector3>()[..Math.Min(n.FadePast.N, SceneDb.PartMeshDef[p]?.Positions.Length ?? 0)])}" : "";
                return $"{In(p)} {(n.Held != 0 ? $"posed, still for {ForCheck.F(n.RestFor)}" : "free")}{fade}";
            }

            /// <summary>A part's range of bones, counted from the first page that is cut up, and what the card is given of it, now and before.</summary>
            private static string Bones(int p)
            {
                ClothSeen n = SeenOf(p);
                int at = n.Cell.At, cell = n.Cell.N, page = StoreNow().Pages.Of<int>().IndexOf(at / BoneCount);
                Span<Matrix4x4> now = AlloyRenderer.DbBoneCell(at, cell);
                ReadOnlySpan<Matrix4x4> before = ((ReadOnlySpan<Matrix4x4>)PoseTable.BeforeAt[at / BoneCount]).Slice(at % BoneCount, cell);
                return $"{In(p)} {cell} of page {page}+{at % BoneCount} {(SceneDb.PartBoneBase[p] == at ? "" : "not drawn with ")}reach {ForCheck.F(n.Reach)} second at {ForCheck.V(new Vector3(now[1].M41, now[1].M42, now[1].M43))} {Bits<Matrix4x4>(now)} before {Bits(before)}";
            }

            private static string Walls(int p)
            {
                ClothSeen n = SeenOf(p);
                long due = (n.WallDue - _clothView->HeldAt * (System.Diagnostics.Stopwatch.Frequency / TimeSpan.TicksPerSecond)) / (System.Diagnostics.Stopwatch.Frequency / TimeSpan.TicksPerSecond);
                if (n.WallReady == 0) return string.Create(CultureInfo.InvariantCulture, $"{In(p)} not looked, due in {due}");
                ReadOnlySpan<Vector4> plane = n.Plane.Of<Vector4>();
                string faces = $"{Bits(plane)} {Bits<Vector4>([.. n.Edge0.Of<Vector4>(), .. n.Edge1.Of<Vector4>(), .. n.Edge2.Of<Vector4>()])}";
                string pairs = $"{Words([.. n.First.Of<int>(), .. n.Count.Of<int>(), .. n.PairFace.Of<int>()])} {Bits(n.PairClear.Of<float>())}";
                Vector4 first = plane.Length > 0 ? plane[0] : default;
                return string.Create(CultureInfo.InvariantCulture, $"{In(p)} {plane.Length} faces {n.PairFace.N} pairs, due in {due}, first {ForCheck.V(first.AsVector3())}/{ForCheck.F(first.W)} {faces} {pairs}");
            }

            private static string Body(int p)
            {
                ClothSeen n = SeenOf(p);
                ReadOnlySpan<Vector3> a = n.BodyA.Of<Vector3>(), b = n.BodyB.Of<Vector3>();
                ReadOnlySpan<float> r = n.BodyR.Of<float>();
                string last = r.Length == 0 ? "" : $" last {ForCheck.V(a[^1])}..{ForCheck.V(b[^1])} r{ForCheck.F(r[^1])}";
                return $"{In(p)} {r.Length} capsules{(n.BodyDropped == 0 ? "" : $" {n.BodyDropped} left")}{last} {Bits(a)} {Bits(b)} {Bits(r)}";
            }

            /// <summary>Where the vertices a part is drawn with stand in the world: of the arena's own numbers, moved by its bones as the card
            /// moves them; and, where they are the part's own, what of them lies in the arena.</summary>
            private static string Drawn(int p)
            {
                int r = SceneDb.PartRecipe[p];
                if (r < 0) return $"{In(p)} no mesh";
                int range = DrawRecipe.Range(r);
                float[] v = [];
                ushort[] index = [];
                if (!MeshArena.CopyRangeMirror(range, ref v, out int stride, out int n, ref index, out _)) return $"{In(p)} nothing in the arena";
                bool own = DrawRecipe.IsDynamic(r), skinned = MeshArena.SkinnedRange(range);
                int at = SceneDb.PartBoneBase[p];
                Matrix4x4 w = SceneDb.PartWorld[p];
                ReadOnlySpan<Matrix4x4> bones = skinned && at >= 0 ? AlloyRenderer.DbBoneStage(at / BoneCount)[(at % BoneCount)..] : default;
                var to = new Vector3[n];
                for (int k = 0; k < n; k++)
                {
                    ReadOnlySpan<float> f = v.AsSpan(k * stride, stride);
                    Vector3 rest = new(f[0], f[1], f[2]), there = bones.IsEmpty ? rest : default;
                    if (!bones.IsEmpty)
                    {
                        uint slots = BitConverter.SingleToUInt32Bits(f[10]);
                        for (int c = 0; c < 4; c++) there += Vector3.Transform(rest, bones[(int)((slots >> (8 * c)) & 63)]) * f[11 + c];
                    }
                    to[k] = Vector3.Transform(there, w);
                }
                string mine = "";
                if (own)
                {
                    MeshArena.OracleWords a = MeshArena.WordsForCheck(range);
                    mine = $", its own {a.Format} x{a.Refs} box {ForCheck.V(a.Min)}..{ForCheck.V(a.Max)} {Bits<float>(v.AsSpan(0, stride * n))}{(DynRange(p) == range ? "" : " of another")}";
                }
                return $"{In(p)} {n} {ForCheck.V(to.Length == 0 ? default : to[0])} .. {ForCheck.V(Last(to))} {Bits<Vector3>(to)}{(bones.IsEmpty ? "" : " by bones")}{(SceneDb.PartLitAnim[p] == 0 ? "" : " lit")}{mine}";
            }

            private static string Seat(int p) => $"{In(p)} {AlloyRenderer.ClothSeatForCheck(SceneDb.PartSlot[p])}";

            private static string Marks(DbTable t, char who, Action<string>? all)
                => ForCheck.List([.. Enumerable.Range(0, t.DirtyCount).Select(k => $"{who}{t.DirtyIndex(k)}={(int)t.DirtyAt(t.DirtyIndex(k))}")], all, " ");
        }
    }
}

namespace CX.Alloy
{
    public sealed unsafe partial class AlloyRenderer
    {
        /// <summary>The renderer's frame count runs and the motion notes are taken, as in a session.</summary>
        internal static void ClothPins(UniformPins p)
        {
            p.Hold(_armed, static v => _armed = v, true);
            p.Hold(_skinning, static v => _skinning = v, true);
            p.Hold(_frameSeq, static v => _frameSeq = v, 1000);
            p.Hold((_dpSeq, _dpUsed), static v => (_dpSeq, _dpUsed) = v, (-1, 0));
        }

        /// <summary>No slot has anything left of cloth that moved in it, as when a session begins.</summary>
        internal static void ClothBegins() { Array.Clear(_oDanglyAcc); Array.Clear(_oDanglyMovedAt); }

        internal static void ClothFrame() => _frameSeq++;

        /// <summary>What the renderer was told of the cloth in <paramref name="slot"/>: how far it moved since it last counted as moving, when that
        /// was, and the vertices it was drawn with before.</summary>
        internal static string ClothSeatForCheck(int slot)
        {
            string before = DanglyPrevNow(slot)
                ? $", was {_oDpN[slot]} {DbAnim.ForCheck.Bits<float, float>(DpStage.Slice(_oDpBase[slot], _oDpN[slot] * 3), default)} at {_oDpBase[slot]}" : "";
            return $"{(_oDangly[slot] ? "cloth" : "no cloth")} moved {(_frameSeq - _oDanglyMovedAt[slot]) switch { 0 => "now", 1 => "1 ago", 2 => "2 ago", _ => "long ago" }} and {DbAnim.ForCheck.F(_oDanglyAcc[slot])}{before}";
        }
    }

    internal static unsafe partial class AlloyWind
    {
        /// <summary>A wind of the script's own: no gust yet, two fields drawn from a number, and the area's <paramref name="wind"/>.</summary>
        internal static void ClothPins(UniformPins p, Vector3 wind)
        {
            PinsForCheck(p);
            p.Hold((Air->Field0, Air->Field1, Air->First, _rng), static v => (Air->Field0, Air->Field1, Air->First, _rng) = v, (default, default, 0, 20260101ul));
            p.Hold((_accum, _t, _period), static v => (_accum, _t, _period) = v, (0f, 0f, DefaultPeriod));
            p.Hold((_base, _maxYaw, _maxPitch), static v => (_base, _maxYaw, _maxPitch) = v, (wind, DefaultMaxYaw, 20f));
            p.Hold((_tickedSeq, _dropped), static v => (_tickedSeq, _dropped) = v, (_tickedSeq, _dropped));
            Fill(_fieldA);
            Fill(_fieldB);
        }

        internal static void BlowsForCheck(Vector3 wind) => _base = wind;
    }
}
