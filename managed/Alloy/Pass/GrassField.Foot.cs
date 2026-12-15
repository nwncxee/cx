using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

/// <summary>An object's ground footprint for the cull stamp: the XY box of what it stands on (a trunk, table
/// legs) rather than of everything it overhangs (a canopy), measured once and kept until its box moves.</summary>
internal static unsafe partial class GrassField
{
    /// <summary>Per object: the box, id and height the footprint in <see cref="Box"/> was measured for.</summary>
    private sealed class FootState
    {
        public readonly uint[] Id = new uint[SceneDb.MaxObjects];
        public readonly Vector3[] Lo = new Vector3[SceneDb.MaxObjects], Hi = new Vector3[SceneDb.MaxObjects];
        public readonly float[] Height = new float[SceneDb.MaxObjects];
        /// <summary>Centre XY then half extents; a NaN centre means "no measurable geometry, use the whole box".</summary>
        public readonly Vector4[] Box = new Vector4[SceneDb.MaxObjects];
        public long Measured;
    }
    private static readonly FootState _foot = new();

    /// <summary>Object <paramref name="i"/>'s footprint (centre XY, half extents) over the lowest
    /// <paramref name="height"/> of it, from its origin up. False keeps the whole box: the dial is 0, the object
    /// is no taller than the band, or it has no boxed part. A zero extent is an object that touches no ground.</summary>
    private static bool GroundFoot(int i, Vector3 lo, Vector3 hi, float height, out Vector4 box)
    {
        box = default;
        if (!(height > 0f) || !(hi.Z - lo.Z > height)) return false;
        FootState f = _foot;
        uint id = SceneDb.Objects.IdAt(i).Value;
        if (f.Id[i] != id || f.Lo[i] != lo || f.Hi[i] != hi || f.Height[i] != height)
        {
            f.Id[i] = id; f.Lo[i] = lo; f.Hi[i] = hi; f.Height[i] = height;
            f.Box[i] = MeasureFoot(i, lo, hi, height);
            f.Measured++;
        }
        box = f.Box[i];
        return !float.IsNaN(box.X);
    }

    /// <summary>Walk the object's boxed parts: one wholly inside the band gives its box, one straddling it gives
    /// only its vertices inside. ponytail: an object whose box changes every frame (a swinging door on grass)
    /// re-walks its straddling meshes each frame; cache per mesh if that ever shows in a profile.</summary>
    private static Vector4 MeasureFoot(int i, Vector3 lo, Vector3 hi, float height)
    {
        float zTop = Math.Clamp(SceneDb.ObjWorld[i].Translation.Z, lo.Z, hi.Z) + height;
        RustP18GroundFoot foot = RustP18GroundFoot.Empty;
        bool boxed = false;
        RustPartRangeClamped rng = RustHost.P18DbSceneClampPartRange(
            SceneDb.ObjPartFirst[i], SceneDb.ObjPartCount[i], SceneDb.MaxParts);
        for (int p = rng.First; p < rng.First + rng.Count; p++)
        {
            if (!SceneDb.PartEnabled[p] || SceneDb.PartMerged[p]) continue;
            Vector3 a = SceneDb.HitPartBMin[p], b = SceneDb.HitPartBMax[p];
            if (a.X > b.X) continue;
            boxed = true;
            Matrix4x4 w = SceneDb.PartWorld[p];
            Vector3 wlo = new(float.MaxValue), whi = new(float.MinValue);
            for (int c = 0; c < 8; c++)
            {
                Vector3 v = Vector3.Transform(new Vector3((c & 1) == 0 ? a.X : b.X,
                                                          (c & 2) == 0 ? a.Y : b.Y,
                                                          (c & 4) == 0 ? a.Z : b.Z), w);
                wlo = Vector3.Min(wlo, v); whi = Vector3.Max(whi, v);
            }
            if (wlo.Z > zTop) continue;
            ModelDef? m = SceneDb.PartModel[p];
            MeshDef? mesh = m != null && (uint)SceneDb.PartNode[p] < (uint)m.Nodes.Length ? m.Nodes[SceneDb.PartNode[p]].Mesh : null;
            if (whi.Z <= zTop || mesh == null)
            {
                foot.MinX = MathF.Min(foot.MinX, wlo.X); foot.MinY = MathF.Min(foot.MinY, wlo.Y);
                foot.MaxX = MathF.Max(foot.MaxX, whi.X); foot.MaxY = MathF.Max(foot.MaxY, whi.Y);
                foot.Count++;
                continue;
            }
            RustHost.P18EnvGrassGroundFoot(HitBounds.Geometry(p, mesh).Positions, w, zTop, ref foot);
        }
        if (!boxed) return new Vector4(float.NaN);
        if (foot.Count == 0) return new Vector4((lo.X + hi.X) * 0.5f, (lo.Y + hi.Y) * 0.5f, 0f, 0f);
        return new Vector4((foot.MinX + foot.MaxX) * 0.5f, (foot.MinY + foot.MaxY) * 0.5f,
                           (foot.MaxX - foot.MinX) * 0.5f, (foot.MaxY - foot.MinY) * 0.5f);
    }
}
