using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Spots on a body as this frame draws it: where water drips from.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Parts of one body a spot is picked from, and spots tried before the body gives none this frame.</summary>
    private const int SurfaceParts = 64, SurfaceTries = 8;

    /// <summary>A vertex of <paramref name="body"/> or of a piece grafted onto it, posed as it is drawn, between heights
    /// <paramref name="lo"/> and <paramref name="hi"/>. False when no try met one; <paramref name="parts"/> is 0 when it draws
    /// nothing that can be posed here.</summary>
    internal static bool SurfaceSpot(DbId body, float lo, float hi, uint frame, out Vector3 at, out int parts)
    {
        Span<int> list = stackalloc int[SurfaceParts];
        Span<float> sizes = stackalloc float[SurfaceParts];
        at = default;
        parts = 0;
        SurfaceOf(body, list, sizes, ref parts, 0);
        for (uint k = 0; k < SurfaceTries; k++)
        {
            int i = RustHost.FluidWaterDripSpot(sizes[..parts], body.Value, frame, k, out float along);
            if (i < 0) return false;
            int n = SceneDb.PartMeshDef[list[i]]!.Positions.Length;
            at = Posed(list[i], Math.Min((int)(along * n), n - 1));
            if (at.Z >= lo && at.Z <= hi && float.IsFinite(at.X + at.Y)) return true;
        }
        return false;
    }

    /// <summary>How deep pieces on pieces are gone into.</summary>
    private const int SurfaceDepth = 3;

    /// <summary>The drawn meshes of <paramref name="obj"/> and of its pieces, each with its box's diagonal squared for a size.</summary>
    private static void SurfaceOf(DbId obj, Span<int> list, Span<float> sizes, ref int n, int depth)
    {
        if (depth > SurfaceDepth || !SceneDb.Objects.Valid(obj)) return;
        int o = obj.Index, first = SceneDb.ObjPartFirst[o], end = first + SceneDb.ObjPartCount[o];
        for (int p = first; SceneDb.ObjVisible[o] && p < end && n < list.Length; p++)
        {
            if (SceneDb.PartKindOf[p] is not (PartKind.Mesh or PartKind.Skin) || !SceneDb.PartEnabled[p] || SceneDb.PartMerged[p]) continue;
            if (SceneDb.PartMeshDef[p] is not { Render: true, Positions.Length: > 0 } mesh) continue;
            if (SceneDb.LodHidden(SceneDb.PartLodTree[p], SceneDb.ObjLodShown[o])) continue;
            list[n] = p;
            sizes[n++] = (mesh.BMax - mesh.BMin).LengthSquared();
        }
        foreach (DbId c in SceneDb.Pieces(obj)) SurfaceOf(c, list, sizes, ref n, depth + 1);
    }

    /// <summary>Where vertex <paramref name="v"/> of <paramref name="part"/> is in the world: by its bones, or with the part when
    /// it holds none. Off the columns as they stand, so that the part and its bones are of one pose.</summary>
    private static Vector3 Posed(int part, int v)
    {
        Vector3 p = SceneDb.PartMeshDef[part]!.Positions[v];
        if (SceneDb.PartKindOf[part] == PartKind.Skin && PartSkin(part) is { } skin && v < Math.Min(skin.Weights.Length, skin.Bones.Length))
        {
            Span<Matrix4x4> bones = AlloyRenderer.DbBoneCell(SceneDb.PartBoneBase[part], BoneCount);
            if (!bones.IsEmpty) p = skin.Skin(v, p, bones);
        }
        return Vector3.Transform(p, SceneDb.PartWorld[part]);
    }
}
