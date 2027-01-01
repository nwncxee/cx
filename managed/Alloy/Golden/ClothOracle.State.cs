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
            private readonly (bool, bool, int, int, bool, bool) _once = (_dangly.SaidNoSkinRange, _dangly.SaidNoBoneRange, _dynFull, _dynNoRange, _dynRangeTaken, _dynAudited);
            private readonly long _base = MeshArena.Holders;
            private readonly int _slots;
            private long[] _had;

            internal ClothSaid(long at)
            {
                MeshBvh.HoldWorker();   // (a tree comes when its worker is done with it, and with it the faces in another order)
                CellsAnew();
                _slots = Slots();
                (_dangly.SaidNoSkinRange, _dangly.SaidNoBoneRange, _dynFull, _dynNoRange, _dynRangeTaken, _dynAudited) = (false, false, 0, 0, false, false);
                (_dangly.WallWindowAt, _dangly.WallSpent, _dangly.WindFrame) = (0, 0, -1);
                (_dangly.HeldAt, _dangly.HeldEach, _dynProduced) = (at, 0, 0);
                _had = Counted();
            }

            public void Dispose()
            {
                MeshBvh.ReleaseWorker();
                CellsAnew();
                (_dangly.HeldAt, _dangly.HeldEach, _dangly.WindFrame) = (-1, 0, -1);
                (_dangly.WallWindowAt, _dangly.WallSpent) = (0, 0);
                (_dangly.SaidNoSkinRange, _dangly.SaidNoBoneRange, _dynFull, _dynNoRange, _dynRangeTaken, _dynAudited) = _once;
                Counts(_was);
            }

            /// <summary>Every bone range goes back, so where the next one lies does not hang on what ran before.</summary>
            private static void CellsAnew() { DanglyBonesContextLost(); DanglyBonesPoll(); }

            /// <summary>The wall clock goes on by <paramref name="ticks"/> ten-millionths of a second, and each look at it takes <paramref name="each"/>.</summary>
            internal static void Passes(long ticks) => _dangly.HeldAt += ticks;
            internal static void LookTakes(long each) => _dangly.HeldEach = each;

            private static readonly string[] Names =
            [
                "parts", "verts", "sway", "jiggle", "swing", "stock", "rest", "settled", "posed", "no skin", "no bones", "by walls", "gathers", "faces", "faces left", "cut short",
                "strands", "capsules", "capsules left", "bodies kept", "morphs", "morphs of uv", "made", "no range", "too many", "rigid", "walls far",
            ];

            internal static long[] Counted()
            {
                DanglyState d = _dangly;
                return
                [
                    d.Parts, d.Verts, d.Sway, d.Jiggle, d.Swing, d.Stocked, d.Resting, d.Settled, d.Posed, d.NoSkinRange, d.NoBoneRange, d.WallParts, d.Gathers, d.GatheredFaces, d.WallDropped, d.WallTruncated,
                    d.StrandParts, d.Capsules, d.CapsulesDropped, _bodyCache.Reused, _morphs, _uvMorphs, _dynProduced, _dynNoRange, _dynFull, RateState.It.Rigid, RateState.It.Walls,
                ];
            }

            internal static void Counts(long[] to)
            {
                DanglyState d = _dangly;
                int k = 0;
                int Next() => (int)to[k++];
                (d.Parts, d.Verts, d.Sway, d.Jiggle, d.Swing, d.Stocked, d.Resting, d.Settled, d.Posed) = (Next(), Next(), Next(), Next(), Next(), Next(), Next(), Next(), Next());
                (d.NoSkinRange, d.NoBoneRange, d.WallParts, d.Gathers, d.GatheredFaces, d.WallDropped, d.WallTruncated) = (Next(), Next(), Next(), Next(), Next(), Next(), Next());
                (d.StrandParts, d.Capsules, d.CapsulesDropped, _bodyCache.Reused) = (Next(), Next(), Next(), Next());
                (_morphs, _uvMorphs, _dynProduced) = (Next(), Next(), Next());
                (d.Ticks, d.GatherTicks) = (0, 0);
            }

            internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? into, string key)
            {
                Action<string>? all = into == null ? null : line => into.Append(key).Append('\t').Append(line).Append('\n');
                int[] live = [.. Enumerable.Range(1, Math.Max(0, SceneDb.Objects.High - 1)).Where(SceneDb.Objects.LiveAt)];
                long[] now = Counted(), had = _had;
                _had = now;
                yield return ("cloth", Moving(live, "c", static i => All(i, Hanging(i).Select(Cloth)), all));
                yield return ("held", Moving(live, "h", static i => All(i, Hanging(i).Select(Held)), all));
                yield return ("bones", Moving(live, "b", static i => All(i, Hanging(i).Where(static p => _danglyBones.Cell[p] != 0).Select(Bones)), all));
                yield return ("walls", Moving(live, "w", static i => All(i, Hanging(i).Where(static p => _dangly.Walls[p] != null).Select(Walls)), all));
                yield return ("body", Moving(live, "y", static i => All(i, Hanging(i).Where(static p => _dangly.Bodies[p] != null).Select(Body)), all));
                yield return ("drawn", Moving(live, "d", static i => All(i, Shown(i).Select(Drawn)), all));
                yield return ("seats", Moving(live, "s", static i => All(i, Hanging(i).Where(static p => SceneDb.PartSlot[p] >= 0).Select(Seat)), all));
                yield return ("marks", $"{Marks(SceneDb.Objects, 'o', all)}; {Marks(SceneDb.Parts, 'p', all)}");
                DanglyBoneState b = _danglyBones;
                yield return ("store", $"{b.Live} bone ranges of {b.High}, {b.Pages.Count} pages in {Slots() - _slots} slots, free {string.Join('/', b.Free.Select(static f => f.Count))}; {_dynList.Count} buffers: "
                    + $"{string.Join(' ', _dynList.Parts.Take(_dynList.Count).Select(static p => Of(p)))}; {MeshArena.Holders - _base} meshes; to step {string.Join(' ', ActiveForCheck())}");
                string[] told = [.. Names.Select((n, k) => (Name: n, N: now[k] - had[k])).Where(static c => c.N != 0).Select(static c => string.Create(CultureInfo.InvariantCulture, $"{c.Name} {c.N}"))];
                yield return ("counts", told.Length == 0 ? "-" : string.Join(", ", told));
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
            private static IEnumerable<int> Hanging(int i)
                => Parts(i).Where(static p => IsDanglyPart(p) || _danglyBones.Cell[p] != 0 || _dangly.Joints[p] != null || _dangly.Stock[p] != null || _dangly.Walls[p] != null || _dangly.Bodies[p] != null);
            /// <summary>Those and the parts whose vertices are their own.</summary>
            private static IEnumerable<int> Shown(int i) => Parts(i).Where(static p => IsDanglyPart(p) || _dyn[p].Length != 0);

            private static int In(int p) => p - SceneDb.ObjPartFirst[SceneDb.PartObj[p].Index];
            private static string Of(int p) => SceneDb.Objects.Valid(SceneDb.PartObj[p]) ? $"o{SceneDb.PartObj[p].Index}:{In(p)}" : "nobody's";
            private static string All(int i, IEnumerable<string> parts) { string[] of = [.. parts]; return of.Length == 0 ? "" : $"o{i} {string.Join(", ", of)}"; }
            private static string Bits<T>(ReadOnlySpan<T> a) where T : unmanaged => ForCheck.Bits<T, float>(a, default);
            private static string Words(ReadOnlySpan<int> a) => TexRegistry.OracleHost.Digest(string.Join(' ', a.ToArray()));
            private static Vector3 Last(Vector3[] of) => of.Length == 0 ? default : of[^1];

            /// <summary>A part's points: of the rig it swings by, or its own vertices, each in the numbers of the last one and a digest of all.</summary>
            private static string Cloth(int p)
            {
                string off = (SceneDb.PartEnabled[p] ? "" : " off") + (SceneDb.PartMerged[p] ? " merged" : "");
                string said = "";
                if (_dangly.Joints[p] is { } j)
                    said += $" rig of {j.X.Length} at {ForCheck.V(Last(j.X))} by {ForCheck.V(Last(j.V))} moved {ForCheck.F(j.Moved)}{(j.Seeded ? "" : " unseeded")} {Bits<Vector3>(j.X)} {Bits<Vector3>(j.V)} {Bits<Vector3>(j.Published)} from {Bits<Vector3>([j.PrevPos, new(j.PrevRot.X, j.PrevRot.Y, j.PrevRot.Z), new(j.PrevRot.W, j.PrevScale, 0f)])}";
                if (_dangly.Stock[p] is { } s)
                    said += $" stock of {s.Cur.Length} at {ForCheck.V(Last(s.Cur))} by {ForCheck.V(Last(s.Vel))} past {ForCheck.F(s.Acc)}{(s.Seeded ? "" : " unseeded")} {Bits<Vector3>(s.Cur)} {Bits<Vector3>(s.Prev)} {Bits<Vector3>(s.Vel)} from {Bits<Vector3>([s.PrevPos, new(s.PrevRot.X, s.PrevRot.Y, s.PrevRot.Z), new(s.PrevRot.W, 0f, 0f)])}";
                return $"{In(p)}{(said.Length == 0 ? " at rest" : said)}{off}";
            }

            private static string Held(int p)
            {
                string fade = _dangly.Fade[p] is { Left: > 0f } f ? $" lets go {ForCheck.F(f.Left)} {Bits<Vector3>(f.Excess.AsSpan(0, Math.Min(f.Excess.Length, SceneDb.PartMeshDef[p]?.Positions.Length ?? 0)))}" : "";
                return $"{In(p)} {(_dangly.Held[p] ? $"posed, still for {ForCheck.F(_dangly.RestFor[p])}" : "free")}{fade}";
            }

            /// <summary>A part's range of bones, counted from the first page that is cut up, and what the card is given of it, now and before.</summary>
            private static string Bones(int p)
            {
                DanglyBoneState b = _danglyBones;
                int at = b.At[p] - 1, cell = b.Cell[p], page = b.Pages.IndexOf(at / BoneCount);
                Span<Matrix4x4> now = AlloyRenderer.DbBoneCell(at, cell);
                ReadOnlySpan<Matrix4x4> before = ((ReadOnlySpan<Matrix4x4>)PoseTable.BeforeAt[at / BoneCount]).Slice(at % BoneCount, cell);
                return $"{In(p)} {cell} of page {page}+{at % BoneCount} {(SceneDb.PartBoneBase[p] == at ? "" : "not drawn with ")}reach {ForCheck.F(b.Reach[p])} second at {ForCheck.V(new Vector3(now[1].M41, now[1].M42, now[1].M43))} {Bits<Matrix4x4>(now)} before {Bits(before)}";
            }

            private static string Walls(int p)
            {
                DanglyWall w = _dangly.Walls[p]!;
                DanglyColliders f = w.Faces;
                long due = (w.Due - _dangly.HeldAt * (System.Diagnostics.Stopwatch.Frequency / TimeSpan.TicksPerSecond)) / (System.Diagnostics.Stopwatch.Frequency / TimeSpan.TicksPerSecond);
                if (!w.Ready) return string.Create(CultureInfo.InvariantCulture, $"{In(p)} not looked, due in {due}");
                string faces = $"{Bits<Vector4>(f.Plane.AsSpan(0, f.Faces))} {Bits<Vector4>([.. f.Edge0.AsSpan(0, f.Faces), .. f.Edge1.AsSpan(0, f.Faces), .. f.Edge2.AsSpan(0, f.Faces)])}";
                string pairs = $"{Words([.. f.First, .. f.Count, .. f.PairFace.AsSpan(0, f.Pairs)])} {Bits<float>(f.PairClear.AsSpan(0, f.Pairs))}";
                Vector4 first = f.Faces > 0 ? f.Plane[0] : default;
                return string.Create(CultureInfo.InvariantCulture, $"{In(p)} {f.Faces} faces {f.Pairs} pairs, due in {due}, first {ForCheck.V(first.AsVector3())}/{ForCheck.F(first.W)} {faces} {pairs}");
            }

            private static string Body(int p)
            {
                DanglyBody b = _dangly.Bodies[p]!;
                int n = b.Count;
                string last = n == 0 ? "" : $" last {ForCheck.V(b.A[n - 1])}..{ForCheck.V(b.B[n - 1])} r{ForCheck.F(b.R[n - 1])}";
                return $"{In(p)} {n} capsules{(b.Dropped == 0 ? "" : $" {b.Dropped} left")}{last} {Bits<Vector3>(b.A.AsSpan(0, n))} {Bits<Vector3>(b.B.AsSpan(0, n))} {Bits<float>(b.R.AsSpan(0, n))}";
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
                ? $", was {_oDpN[slot]} {DbAnim.ForCheck.Bits<float, float>(_dpStage.Span.Slice(_oDpBase[slot], _oDpN[slot] * 3), default)} at {_oDpBase[slot]}" : "";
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
