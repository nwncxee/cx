using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Healing the boundary between a creature's SKINNED parts. Two parts authored to meet (a head and
/// a neck) hold their own copy of the shared ring, and nothing makes those copies deform or shade alike: a
/// difference in weights opens a GAP when the creature moves, a difference in normals draws a LINE where the
/// surfaces meet. At assembly Rust finds the coincident vertices in the shared REST pose and makes them one
/// (<c>cx_core::alloy::db::skins::weave</c>); here the pieces that come of it get a mesh and a recipe.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>What Rust leaves a creature unstitched over, for the line that says so.</summary>
    private const int MaxStitchVerts = 1 << 16, MaxStitchParts = 32;

    /// <summary>What each stitched part is drawn with.</summary>
    private sealed class StitchState
    {
        public readonly Stitches Due = default;
        /// <summary>Per part, the skin it has instead of its model's -- the stitched table,
        /// whose bone names are the composition's and whose weights were unified.</summary>
        public readonly SkinDef?[] Skin = new SkinDef?[SceneDb.MaxParts];
        /// <summary>Per stitched part, the private recipe and its hand-out generation (the arena range is the
        /// recipe's own, released with it).</summary>
        public readonly Dictionary<int, RecipeId> Held = new();
    }

    private static readonly StitchState _stitch = new();

    /// <summary>The stitched skin of <paramref name="part"/>, or null: what its vertices hang on in place of the
    /// model's own table, because the stitch unified the weights and rebuilt the bone table by name.</summary>
    private static SkinDef? StitchSkin(int part)
        => (uint)part < (uint)SceneDb.MaxParts ? _stitch.Skin[part] : null;

    /// <summary>This composition's parts changed, so its boundaries are owed a new stitch. Marked on the TREE
    /// ROOT, because the boundary is between parts of the whole creature, not of one appended piece.</summary>
    private static void StitchDue(DbId obj) => cxrs_steps_sew_due(_stepper, obj);

    /// <summary>Give back everything the stitch gave <paramref name="obj"/>'s own part range: the private
    /// recipes, their arena ranges and the stitched skins. The part records are about to be re-tenanted.</summary>
    private static void StitchForget(DbId obj)
    {
        if (obj.IsNull || !SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        _stitch.Due[i] = false;
        int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
        for (int k = 0; k < n; k++) StitchDrop(first + k);
    }

    /// <summary>Release one part's stitched skin/dynamic recipe before its part record is re-tenanted.</summary>
    internal static void StitchDropPart(int part) => StitchDrop(part);

    private static void StitchDrop(int part)
    {
        if (StitchSkin(part) == null) return;
        cxrs_skins_unsew(_skins, part);
        StitchGive(part);
    }

    /// <summary>What <paramref name="part"/> was drawn with since it was stitched is given back.</summary>
    private static void StitchGive(int part)
    {
        _stitch.Skin[part] = null;
        if (!_stitch.Held.Remove(part, out RecipeId had)) return;
        if (DrawRecipe.Draws(part, had)) DrawRecipe.Assign(part, -1);
        DrawRecipe.RetireDynamic(had);
    }

    /// <summary>The part's own model's skin, never the stitched one.</summary>
    private static SkinDef? ModelSkin(int part)
    {
        ModelDef? m = SceneDb.PartModel[part];
        int node = SceneDb.PartNode[part];
        return m != null && (uint)node < (uint)m.Nodes.Length ? m.Nodes[node].Skin : null;
    }

    private static MeshDef? ModelMesh(int part)
    {
        ModelDef? m = SceneDb.PartModel[part];
        int node = SceneDb.PartNode[part];
        return m != null && (uint)node < (uint)m.Nodes.Length ? m.Nodes[node].Mesh : null;
    }

    /// <summary>Has each piece that was sewn just now drawn as it is.</summary>
    private static void PublishSewn()
    {
        for (int k = 0; k < _skinView->SewnN; k++)
        {
            ref SkinPiece s = ref _skinView->Sewn[k];
            s.Held = Publish(in s) ? 1 : 0;
        }
    }

    /// <summary>Publish one part's healed geometry: a copy of its mesh and skin, an arena range of its own
    /// (content-keyed, so two creatures assembled the same way share it) and a private draw recipe.</summary>
    private static bool Publish(in SkinPiece s)
    {
        int part = s.Part;
        if (ModelMesh(part)?.Copy() is not { } mesh || ModelSkin(part)?.Copy() is not { } skin) return false;
        if (s.Normals.N != 0) mesh.Normals = Kept.Of(s.Normals.Of<Vector3>());
        if (s.Tangents.N != 0) mesh.Tangents = Kept.Of(s.Tangents.Of<Vector4>());
        ReadOnlySpan<SkinName> names = s.Names.Of<SkinName>();
        ReadOnlySpan<SkinStated> binds = s.Binds.Of<SkinStated>();
        skin.BoneNames = new string[names.Length];
        for (int b = 0; b < names.Length; b++) skin.BoneNames[b] = _boneNames.Text[(int)names[b].Spelt];
        skin.BoneNodes = Kept.New(names.Length, out Span<int> nodes);
        nodes.Fill(-1);
        skin.BoneNodesAreMap = false;
        // The per-slot binds carry what the two per-NODE arrays stated, so a slot this part's other
        // vertices use keeps the matrix its file authored and only a stitch slot is derived.
        skin.SlotBind = new Matrix4x4?[binds.Length];
        for (int b = 0; b < binds.Length; b++) skin.SlotBind[b] = binds[b].There != 0 ? binds[b].Bind : null;
        skin.BindRotation = Array.Empty<Quaternion>();
        skin.BindTranslation = Array.Empty<Vector3>();
        if (s.Bones.N != 0) (skin.BoneIndices, skin.Weights) = (Kept.Of(s.Bones.Of<ushort>()), Kept.Of(s.Weights.Of<Vector4>()));
        // The byte-packed per-vertex slot word the skinned vertex format carries.
        skin.Bones = Kept.New(skin.BoneIndices.Length / 4, out Span<uint> packed);
        RustHost.P18DbAnimStitchPackBones(skin.BoneIndices, packed);
        int range = MeshArena.Acquire(mesh, skin);
        if (range < 0) { StitchRefuse($"the arena would not hold the stitched \"{PartTree.NameOf(part)}\""); return false; }
        int recipe = DrawRecipe.InternDynamic(SceneDb.PartModel[part]!, SceneDb.PartNode[part], range, SceneDb.PartMtrOverride[part], SceneDb.PartMtr[part]);
        if (recipe < 0)
        {
            MeshArena.Release(range);
            StitchRefuse($"the recipe table would not hold the stitched \"{PartTree.NameOf(part)}\"");
            return false;
        }
        _stitch.Skin[part] = skin;
        _stitch.Held[part] = DrawRecipe.IdOf(recipe);
        DrawRecipe.Assign(part, recipe);
        return true;
    }

    /// <summary>A stitch a part did not get for want of room here: said for the first few with its reason, counted always.</summary>
    private static void StitchRefuse(string why)
    {
        _skinView->Refused++;
        if (_skinView->SewnSaid >= MaxStitchSaid) return;
        _skinView->SewnSaid++;
        SayUnsewn(why);
    }

    private const int MaxStitchSaid = 8;

    /// <summary>The parts then draw exactly what their files say, which is the seam this feature exists to close.</summary>
    private static void SayUnsewn(string why)
        => _log?.Info($"SkinStitch: REFUSED -- {why}. Those part boundaries are drawn as authored. Counted on "
                    + "[dbanim] as stitch-refused.");

    /// <summary>The one line the diagnosis needs: how many boundary vertices a creature has, how many of them
    /// deform differently (a GAP when posed) and how many shade differently (a SHADING LINE). Said for the
    /// first few creatures of a session, which is what tells the two symptoms apart in a cx.log.</summary>
    private static void SaySewn(in SkinTold w)
        => _log?.Info($"SkinStitch: \"{SceneDb.ObjModel[w.Obj]?.Name ?? "-"}\" (o={w.Obj}): {w.Healed} "
                    + $"boundary vertices healed across {w.Pairs} part pair(s) -- {w.Gaps} had DIFFERENT skin "
                    + $"weights (a GAP when posed), {w.Lines} differed in normal by up to {w.Angle:F1} deg (a "
                    + $"SHADING LINE)"
                    + (w.Edges == 0 ? "" : $", {w.Edges} kept authored normal on a hard crease")
                    + ". Healed in the rest pose.");

    /// <summary>The stitch's clause on the skin period line.</summary>
    private static string StitchPeriod()
        => (_skinView->Creatures == 0 ? "" : $", stitched {_skinView->Creatures} creature(s)/{_skinView->Vertices} vertex(es)")
         + (_skinView->Refused == 0 ? "" : $", {_skinView->Refused} stitch-refused");
}
