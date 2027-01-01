using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class DbAnim
{
    /// <summary>What a frame of <see cref="SkinOracle"/> says of the skins: the bones each part is drawn with and where they were found, the
    /// vertices they give, what was sewn, who was left as is, and what was marked.</summary>
    internal sealed class SkinSaid : IDisposable
    {
        private readonly Dictionary<string, string> _said = new(StringComparer.Ordinal);
        private readonly Counts _was = Counted();
        private readonly (int Skins, int Seams, int NoSlot, long Budget) _once = (_skinView->LostSaid, _skinView->SewnSaid, _skinView->NoSlotSaid, _skinView->BudgetNs);
        private readonly long _base = MeshArena.Holders;
        private readonly int _slots = Slots();
        private Counts _had;

        internal SkinSaid()
        {
            SessionBegins();
            MaySew(Everybody);
            _had = Counted();
        }

        /// <summary>The time a frame may sew for: as long as it takes, or no more than one body. Anything between would hang on the clock.</summary>
        internal const double Everybody = 1e9, OneBody = 0;
        internal static void MaySew(double ms) => _skinView->BudgetNs = (long)(ms * 1e6);
        /// <summary>The log says the first few of a kind again.</summary>
        internal static void SaysAnew() => (_skinView->LostSaid, _skinView->SewnSaid) = (0, 0);

        public void Dispose()
        {
            (_skinView->LostSaid, _skinView->SewnSaid, _skinView->NoSlotSaid, _skinView->BudgetNs) = _once;
            (_skinned, _skinNoBind, _skinNoSlot) = (_was.Skinned, _was.NoBind, _was.NoSlot);
            (_skinView->Named, _skinView->Lost) = (_was.Named, _was.Lost);
            (_skinView->Creatures, _skinView->Vertices, _skinView->Refused, _skinView->Deferred) = (_was.Sewn, _was.Vertices, _was.Refused, _was.Later);
        }

        private struct Counts { public int Skinned, NoBind, NoSlot; public long Named, Lost, Sewn, Vertices, Refused, Later, SkinOnly; }

        private static Counts Counted() => new()
        {
            Skinned = _skinned, NoBind = _skinNoBind, NoSlot = _skinNoSlot, Named = _skinView->Named, Lost = _skinView->Lost,
            Sewn = _skinView->Creatures, Vertices = _skinView->Vertices, Refused = _skinView->Refused, Later = _skinView->Deferred, SkinOnly = _skinOnly,
        };

        /// <summary>Slots of the pose table that a part of the scene holds.</summary>
        private static int Slots() => Enumerable.Range(0, PoseTable.Top).Count(static s => PoseTable.OwnerOf(s) == -2);

        /// <summary>The rows of what happened since the last call; a kind that says what it said before is left out by the caller.</summary>
        internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? into, string key)
        {
            Action<string>? all = into == null ? null : line => into.Append(key).Append('\t').Append(line).Append('\n');
            int[] live = [.. Enumerable.Range(1, Math.Max(0, SceneDb.Objects.High - 1)).Where(SceneDb.Objects.LiveAt)];
            Counts now = Counted(), had = _had;
            _had = now;
            // who holds which slot, counted from the lowest: where the table has them is the suites' before this one
            int[] held = [.. live.SelectMany(SkinParts).Where(static p => SceneDb.PartBoneBase[p] >= 0).Select(static p => SceneDb.PartBoneBase[p])];
            int[] order = [.. held.Distinct().Order()];
            yield return ("skins", Moving(live, "s", i => Skins(i, order), all));
            yield return ("bones", Moving(live, "b", Bones, all));
            yield return ("sewn", Moving(live, "w", Sewn, all));
            yield return ("vertices", Moving(live, "v", Vertices, all));
            yield return ("boxes", Moving(live, "x", Boxes, all));
            yield return ("marks", $"{Marks(SceneDb.Objects, 'o', all)}; {Marks(SceneDb.Parts, 'p', all)}");
            yield return ("held", $"{held.Length} by {order.Length} slots of {Slots() - _slots}, {MeshArena.Holders - _base} meshes, {_stitch.Held.Count} sewn; "
                + $"to sew {Who(live.Where(static i => _stitch.Due[i]))}; to step {string.Join(' ', ActiveForCheck())}; skins owed {cxrs_steps_skins_owed(_stepper)}");
            yield return ("counts", Told([("palettes", now.Skinned - had.Skinned), ("by name", now.Named - had.Named), ("skin only", now.SkinOnly - had.SkinOnly), ("refused", now.NoBind - had.NoBind), ("no slot", now.NoSlot - had.NoSlot),
                ("lost", now.Lost - had.Lost), ("sewn", now.Sewn - had.Sewn), ("vertices", now.Vertices - had.Vertices), ("not sewn", now.Refused - had.Refused), ("later", now.Later - had.Later)]));
        }

        private static string Who(IEnumerable<int> of) { int[] all = [.. of]; return all.Length == 0 ? "nobody" : string.Join(' ', all.Select(static i => $"o{i}")); }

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

        /// <summary>The parts of an object that are of a skin's node or hold anything a skin does.</summary>
        private static IEnumerable<int> SkinParts(int i)
            => Enumerable.Range(SceneDb.ObjPartFirst[i], Math.Max(0, SceneDb.ObjPartCount[i])).Where(static p => ModelSkin(p) != null || StitchSkin(p) != null);

        private static string Of(int p) => $"o{SceneDb.PartObj[p].Index}:{p - SceneDb.ObjPartFirst[SceneDb.PartObj[p].Index]}";
        private static string All(int i, IEnumerable<string> parts) { string[] of = [.. parts]; return of.Length == 0 ? "" : $"o{i} {string.Join(", ", of)}"; }

        /// <summary>The palettes an object's parts are drawn with, or why one has none.</summary>
        private static string Skins(int i, int[] order) => All(i, SkinParts(i).Select(p =>
        {
            int at = SceneDb.PartBoneBase[p];
            string off = (SceneDb.PartEnabled[p] ? "" : " off") + (SceneDb.PartMerged[p] ? " merged" : "");
            if (at < 0) return $"{p - SceneDb.ObjPartFirst[i]} none{off}";
            ReadOnlySpan<Matrix4x4> bones = AlloyRenderer.DbBoneStage(at / BoneCount);
            return $"{p - SceneDb.ObjPartFirst[i]} slot {Array.IndexOf(order, at)}{(at % BoneCount == 0 ? "" : $"+{at % BoneCount}")} {ForCheck.V(bones[1].Translation)} {ForCheck.Bits<Matrix4x4, float>(bones, default)}{off}";
        }));

        /// <summary>The part each bone of a palette was found at, by what name, and the pose it is bound in.</summary>
        private static string Bones(int i) => All(i, SkinParts(i).Where(static p => BoundForCheck(p).Bone.Length != 0).Select(p =>
        {
            (int[] bone, Matrix4x4[] bind) = BoundForCheck(p);
            SkinDef? skin = PartSkin(p);
            string[] named = [.. bone.Select((b, k) => $"{(skin != null && k < skin.BoneNames.Length ? skin.BoneNames[k] : $"#{k}")}={(b < 0 ? "-" : SceneDb.Parts.LiveAt(b) ? Of(b) : "gone")}")];
            string shown = named.Length <= 8 ? string.Join(' ', named) : $"{string.Join(' ', named[..8])} .. {named.Length} {TexRegistry.OracleHost.Digest(string.Join(' ', named))}";
            return $"{p - SceneDb.ObjPartFirst[i]} [{shown}] bound {ForCheck.Bits<Matrix4x4, float>(bind, default)}";
        }));

        /// <summary>What of an object's parts is its own since it was sewn to its neighbours: the bones, the weights, and the vertices in the arena.</summary>
        private static string Sewn(int i) => All(i, SkinParts(i).Where(static p => StitchSkin(p) != null).Select(p =>
        {
            SkinDef s = StitchSkin(p)!;
            int r = SceneDb.PartRecipe[p];
            string binds = TexRegistry.OracleHost.Digest(string.Join(' ', s.SlotBind.Select(static b => b is { } m ? ForCheck.Bits<Matrix4x4, float>([m], default) : "-")));
            string mine = r >= 0 && DrawRecipe.IsDynamic(r) ? $"{DrawRecipe.Cls(r)} {DrawRecipe.Flags(r)}{(DrawRecipe.OverrideNameOf(r) is { Length: > 0 } m ? $" as {m}" : "")} {Arena(DrawRecipe.Range(r))}" : "no mesh of its own";
            return $"{p - SceneDb.ObjPartFirst[i]} {s.BoneNames.Length} bones {TexRegistry.OracleHost.Digest(string.Join(' ', s.BoneNames))} bound {s.SlotBind.Count(static b => b != null)} {binds}"
                 + $" weights {ForCheck.Bits<Vector4, float>(s.Weights, default)} slots {TexRegistry.OracleHost.Digest(string.Join(' ', s.BoneIndices.Span.ToArray()) + "/" + string.Join(' ', s.Bones.Span.ToArray()))}; {mine}";
        }));

        private static string Arena(int range)
        {
            MeshArena.OracleWords w = MeshArena.WordsForCheck(range);
            return $"{w.Format} {w.Verts} x{w.Refs} box {ForCheck.V(w.Min)}..{ForCheck.V(w.Max)} {(Mirror(range, out float[] v, out int stride, out int n) ? ForCheck.Bits<float, float>(v.AsSpan(0, stride * n), default) : "none")}";
        }

        private static bool Mirror(int range, out float[] v, out int stride, out int n)
        {
            (v, ushort[] i) = ([], []);
            return MeshArena.CopyRangeMirror(range, ref v, out stride, out n, ref i, out _);
        }

        /// <summary>Where the vertices an object's skins are drawn with stand in the world, with their normals and tangents: of the arena's own
        /// numbers, moved by the palette as the card moves them.</summary>
        private static string Vertices(int i) => All(i, SkinParts(i).Where(static p => SceneDb.PartBoneBase[p] >= 0 && SceneDb.PartRecipe[p] >= 0).Select(p =>
        {
            int range = DrawRecipe.Range(SceneDb.PartRecipe[p]);
            if (!MeshArena.SkinnedRange(range) || !Mirror(range, out float[] v, out int stride, out int n)) return $"{p - SceneDb.ObjPartFirst[i]} not skinned";
            ReadOnlySpan<Matrix4x4> bones = AlloyRenderer.DbBoneStage(SceneDb.PartBoneBase[p] / BoneCount);
            Matrix4x4 w = SceneDb.PartWorld[p];
            MeshDef? mesh = ModelMesh(p);
            var to = new (Vector3 At, Vector3 Normal, Vector3 Along)[n];
            for (int k = 0; k < n; k++)
            {
                ReadOnlySpan<float> f = v.AsSpan(k * stride, stride);
                uint slots = BitConverter.SingleToUInt32Bits(f[10]);
                Vector3 at = default, normal = default, along = default, t = mesh != null && k < mesh.Tangents.Length ? mesh.Tangents[k].AsVector3() : default;
                for (int c = 0; c < 4; c++)
                {
                    Matrix4x4 b = bones[(int)((slots >> (8 * c)) & 63)];
                    at += Vector3.Transform(new Vector3(f[0], f[1], f[2]), b) * f[11 + c];
                    normal += Vector3.TransformNormal(new Vector3(f[3], f[4], f[5]), b) * f[11 + c];
                    along += Vector3.TransformNormal(t, b) * f[11 + c];
                }
                to[k] = (Vector3.Transform(at, w), Vector3.TransformNormal(normal, w), Vector3.TransformNormal(along, w));
            }
            return $"{p - SceneDb.ObjPartFirst[i]} {n} {ForCheck.V(to.Length == 0 ? default : to[0].At)} .. {ForCheck.V(to.Length == 0 ? default : to[^1].At)} {ForCheck.Bits<(Vector3, Vector3, Vector3), float>(to, default)}";
        }));

        private static string Boxes(int i)
            => !_hasSkin[i] ? "" : $"o{i} {ForCheck.V(SceneDb.HitObjBMin[i])}..{ForCheck.V(SceneDb.HitObjBMax[i])} r{ForCheck.F(SceneDb.HitObjSphereR[i])} r{ForCheck.F(SceneDb.ObjSphere[i].W)}";

        private static string Marks(DbTable t, char who, Action<string>? all)
            => $"{ForCheck.List([.. Enumerable.Range(0, t.DirtyCount).Select(k => $"{who}{t.DirtyIndex(k)}={(int)t.DirtyAt(t.DirtyIndex(k))}")], all, " ")}";

        private static string Told((string Name, long N)[] of) => of.All(static c => c.N == 0) ? "-" : string.Join(' ', of.Where(static c => c.N != 0).Select(static c => string.Create(CultureInfo.InvariantCulture, $"{c.Name} {c.N}")));

        /// <summary>One part's palette as a caller outside the step asks for it, by its bits.</summary>
        internal static string Asked(int p)
        {
            BonePalette* to = (BonePalette*)NativeMemory.AllocZeroed((nuint)sizeof(BonePalette));
            try { return SkinPalette(p, to) ? ForCheck.Bits<Matrix4x4, float>((ReadOnlySpan<Matrix4x4>)(*to), default) : "none"; }
            finally { NativeMemory.Free(to); }
        }

        /// <summary>How often the tree of <paramref name="of"/> was built.</summary>
        internal static int GenOf(DbId of) => TreeGenOf(of);
    }

    /// <summary>The table part <paramref name="p"/>'s palette was last solved by: the part of each bone, and the pose it is bound in.</summary>
    private static (int[] Bone, Matrix4x4[] Bind) BoundForCheck(int p)
    {
        var bones = new List<int>();
        var binds = new List<Matrix4x4>();
        Matrix4x4 bind;
        for (int b; (b = cxrs_skins_bone_at(_skins, p, bones.Count, &bind)) > -2;) { bones.Add(b); binds.Add(bind); }
        return ([.. bones], [.. binds]);
    }
}
