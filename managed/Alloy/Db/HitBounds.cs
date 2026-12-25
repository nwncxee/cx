using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The bounds columns the hit test reads, kept current from the dirty list -- part-space boxes from
/// each part's <see cref="MeshDef"/>, and per object the world box and world sphere. Change-driven, not per
/// frame: <see cref="Refresh"/> runs for one object whose transform, tree or visibility changed and re-files it
/// in <see cref="HitGrid"/>, and <c>HitFeed.Fold</c> runs it over the objects table's dirty list.</summary>
public static class HitBounds
{
    /// <summary>Objects refreshed -- what the self-check and the fold's own line read.</summary>
    public static long Refreshed;

    /// <summary>Recompute object <paramref name="o"/>'s bounds from its parts and re-file it in the grid.</summary>
    public static void Refresh(int o)
    {
        Refreshed++;
        if (SceneDb.HitObjStatic[o]) WalkCells.Offer(o);
        Vector3 lo = new(float.MaxValue), hi = new(float.MinValue);
        RustPartRangeClamped rng = RustHost.P18DbSceneClampPartRange(
            SceneDb.ObjPartFirst[o], SceneDb.ObjPartCount[o], SceneDb.MaxParts);
        for (int p = rng.First; p < rng.First + rng.Count; p++)
        {
            if (!SceneDb.PartEnabled[p] || SceneDb.PartMerged[p]) continue;
            Vector3 a = SceneDb.HitPartBMin[p], b = SceneDb.HitPartBMax[p];
            if (a.X > b.X) continue;
            Matrix4x4 w = SceneDb.PartWorld[p];
            for (int c = 0; c < 8; c++)
            {
                Vector3 v = Vector3.Transform(new Vector3((c & 1) == 0 ? a.X : b.X,
                                                          (c & 2) == 0 ? a.Y : b.Y,
                                                          (c & 4) == 0 ? a.Z : b.Z), w);
                lo = Vector3.Min(lo, v); hi = Vector3.Max(hi, v);
            }
        }
        // ...and the one object whose bound is not its parts': a text gob, whose box IS the quad its own
        // HitCheck tests. A GUI list row has no parts at all, so without this it never reached the grid.
        if (TextQuad(o, out Vector3 tlo, out Vector3 thi))
        {
            Matrix4x4 tw = SceneDb.ObjWorld[o];
            for (int c = 0; c < 4; c++)
            {
                Vector3 v = Vector3.Transform(new Vector3((c & 1) == 0 ? tlo.X : thi.X,
                                                          (c & 2) == 0 ? tlo.Y : thi.Y, 0f), tw);
                lo = Vector3.Min(lo, v); hi = Vector3.Max(hi, v);
            }
        }
        if (lo.X > hi.X)
        {
            SceneDb.HitObjBMin[o] = new Vector3(1f); SceneDb.HitObjBMax[o] = new Vector3(-1f);
            SceneDb.HitObjSphereR[o] = 0f;
            HitGrid.Remove(o);
            return;
        }
        SceneDb.HitObjBMin[o] = lo; SceneDb.HitObjBMax[o] = hi;
        // The sphere vanilla rejects against is the model's, placed and scaled; the box's own sphere is the
        // same answer without the model deref, and it can only ever be tighter.
        SceneDb.HitObjSphereC[o] = (lo + hi) * 0.5f;
        SceneDb.HitObjSphereR[o] = (hi - lo).Length() * 0.5f;
        HitGrid.File(o);
    }

    /// <summary>The quad <c>StringGob::HitCheck</c> @0x492920 tests, in the gob's own frame, or false for an object
    /// that is not a text gob with a box set: <c>[-HitMargin,MaxWidth+HitMargin] x [-MaxHeight,0]</c>, the box the
    /// game SET widened by <c>+0x54c</c>, not the measured text. A width of 0 or a height at or below
    /// <c>-5e-06</c> is the engine's "no box" sentinel and is refused rather than filed.</summary>
    internal static bool TextQuad(int o, out Vector3 lo, out Vector3 hi)
    {
        lo = default; hi = default;
        if (SceneDb.ObjKindOf[o] != ObjKind.Text) return false;
        TextDoc? d = TextObjects.Of(SceneDb.Objects.IdAt(o));
        if (d == null) return false;
        return RustHost.P18DbSceneHitTextQuadBounds(d.MaxWidth, d.MaxHeight, d.HitMargin, out lo, out hi);
    }

    /// <summary>The triangles part <paramref name="p"/> is hit-tested against: the mesh it draws when that has
    /// faces -- a tile merge bucket's head draws its merged MODEL-space mesh under a zeroed pose, so its node's
    /// own mesh would sit off by the node's pose -- else <paramref name="node"/>, its node's mesh.</summary>
    public static MeshDef Geometry(int p, MeshDef node) => SceneDb.PartMeshDef[p] is { Faces.Length: > 0 } d ? d : node;

    /// <summary>Derive part <paramref name="p"/>'s own-space box from its node: the mesh's model-space bounds
    /// for geometry, degenerate for a dummy, light, emitter or reference node (which the engine's
    /// <c>Part::HitCheckGeom</c> answers 0 for).</summary>
    public static void PartBox(int p)
    {
        SceneDb.HitPartBMin[p] = new Vector3(1f);
        SceneDb.HitPartBMax[p] = new Vector3(-1f);
        ModelDef? m = SceneDb.PartModel[p];
        if (m == null || (uint)SceneDb.PartNode[p] >= (uint)m.Nodes.Length) return;
        NodeDef nd = m.Nodes[SceneDb.PartNode[p]];
        if (nd.Mesh == null) return;
        if (nd.Kind is not (NodeKind.TriMesh or NodeKind.Skin or NodeKind.AnimMesh or NodeKind.Dangly
                            or NodeKind.Aabb or NodeKind.Trigger)) return;
        MeshDef g = Geometry(p, nd.Mesh);
        Vector3 lo = g.BMin, hi = g.BMax;
        if (lo.X > hi.X)
        {
            lo = new Vector3(float.MaxValue); hi = new Vector3(float.MinValue);
            foreach (Vector3 v in g.Positions) { lo = Vector3.Min(lo, v); hi = Vector3.Max(hi, v); }
            if (lo.X > hi.X) return;
        }
        if (nd.Kind == NodeKind.AnimMesh) MorphBox(m, nd.Name, ref lo, ref hi);
        SceneDb.HitPartBMin[p] = lo;
        SceneDb.HitPartBMax[p] = hi;
    }

    /// <summary>Grows an animmesh's box over every morph frame its model's animations carry for it, so the box is a
    /// superset of whatever pose <see cref="DbAnim.CastMorphed"/> casts against. Static: no re-file per morph.
    /// ponytail: the model's own animations only; a supermodel's morphs keep the rest box.</summary>
    internal static void MorphBox(ModelDef m, string node, ref Vector3 lo, ref Vector3 hi)
    {
        foreach (AnimDef a in m.Anims)
            foreach (AnimNode an in a.Nodes)
            {
                if (an.AnimMesh == null || an.Name != node) continue;
                foreach (Kept<Vector3> frame in an.AnimMesh.Positions)
                    foreach (Vector3 v in frame) { lo = Vector3.Min(lo, v); hi = Vector3.Max(hi, v); }
            }
    }
}
