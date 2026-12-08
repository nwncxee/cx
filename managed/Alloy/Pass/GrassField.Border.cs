using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Border-tile grass generation: <c>_Edge.2da</c> border models in NWN typically carry no walkmesh
/// (<c>node aabb</c> or <c>.wok</c>), so walkmesh-only enrolment stops grass dead at the playable boundary.
/// This learns which tile diffuse textures sit under grass walkmesh faces on the area's playable tiles, then
/// scatters matching grass onto upward-facing drawn meshes of border tiles that lack a walkmesh.</summary>
internal static unsafe partial class GrassField
{
    /// <summary>Minimum upward normal Z for a border visual triangle to receive grass (~57 deg slope cap).</summary>
    private const float BorderUpNormalMin = 0.55f;
    /// <summary>Maximum vertical gap (m) between a playable visual triangle centroid and its grass walkmesh.</summary>
    private const float BorderWalkHeightTolM = 0.45f;
    /// <summary>Minimum fraction of a texture's upward playable area that must lie on grass walkmesh faces before
    /// that texture is accepted as a border grass surface (rejects roads, cliffs, roofs, and mixed cobble).</summary>
    private const float BorderGrassShareMin = 0.55f;
    /// <summary>Minimum total grass-covered playable area (m^2) required to accept a texture.</summary>
    private const float BorderGrassAreaMin = 0.25f;

    private readonly record struct GrassAabbTri(Vector3 A, Vector3 B, Vector3 C, int Mat);

    private sealed class BorderGrassState
    {
        public uint Scene;
        public int TilesHigh = -1;
        public readonly Dictionary<string, int> TexMat = new(StringComparer.OrdinalIgnoreCase);
    }

    private static readonly BorderGrassState _bg = new();

    private static void ForgetBorderGrass()
    {
        _bg.Scene = 0;
        _bg.TilesHigh = -1;
        _bg.TexMat.Clear();
    }

    /// <summary>True when object <paramref name="o"/> already carries at least one live <see cref="PartKind.Aabb"/>
    /// walkmesh part, so its grass comes from the walkmesh and visual meshes should not double-bake it.</summary>
    private static bool BorderObjHasAabb(int o)
    {
        int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
        for (int p = first; p < first + count; p++)
            if (SceneDb.Parts.LiveAt(p) && SceneDb.PartKindOf[p] == PartKind.Aabb) return true;
        return false;
    }

    /// <summary>True when part <paramref name="p"/> is a rendered visual mesh on a border tile without its own
    /// walkmesh, eligible for border grass baking.</summary>
    private static bool BorderMeshEligible(int p, int o, DbId scene, MeshDef? m)
    {
        if (SceneDb.PartKindOf[p] != PartKind.Mesh || SceneDb.PartMerged[p]) return false;
        if (!SceneDb.PartMtl[p].Render || SceneDb.PartMtl[p].Beaming || SceneDb.PartMtl[p].TileFade != 0) return false;
        if (!SceneDb.ObjVisible[o] || SceneDb.ObjScene[o].Value != scene.Value) return false;
        if ((SceneDb.ObjFlags[o] & (ObjFlag.Tile | ObjFlag.Border)) != (ObjFlag.Tile | ObjFlag.Border)) return false;
        if (m == null || m.Positions.Length == 0 || (m.Faces.Length == 0 && m.Indices.Length < 3)) return false;
        return !BorderObjHasAabb(o);
    }

    private static bool AnyGrassMaterialInUse()
    {
        int live = _grassInfo.IsNull ? 0 : Math.Min(_grassInfo.Count, MaxGrassMaterials);
        for (int i = 0; i < live; i++)
            if (MaterialInUse(i)) return true;
        return false;
    }

    /// <summary>Lazily learn which tile diffuse textures lie on grass walkmesh faces across this area's playable
    /// tiles. Cold: runs at most once per area (or if new tiles spawn).</summary>
    private static void EnsureBorderTexMap(DbId scene)
    {
        int tilesHigh = SceneDb.Tiles.High;
        if (_bg.Scene == scene.Value && _bg.TilesHigh == tilesHigh) return;
        _bg.Scene = scene.Value;
        _bg.TilesHigh = tilesHigh;
        _bg.TexMat.Clear();
        if (scene.IsNull || !AnyGrassMaterialInUse()) return;

        var aabbByCell = new Dictionary<(int X, int Y), List<GrassAabbTri>>();
        int partHigh = SceneDb.Parts.High;
        for (int p = 1; p < partHigh; p++)
        {
            if (!SceneDb.Parts.LiveAt(p) || !SceneDb.PartEnabled[p] || SceneDb.PartKindOf[p] != PartKind.Aabb) continue;
            DbId obj = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            if (SceneDb.ObjScene[o].Value != scene.Value || (SceneDb.ObjFlags[o] & (ObjFlag.Tile | ObjFlag.Static)) == 0) continue;
            if ((SceneDb.ObjFlags[o] & ObjFlag.Border) != 0) continue;
            MeshDef? m = SceneDb.PartMeshDef[p];
            if (m == null || m.Faces.Length == 0 || m.Positions.Length == 0) continue;
            Matrix4x4 world = SceneDb.PartWorld[p];
            TileBuild.Cell(world.Translation, out int gx, out int gy);
            List<GrassAabbTri>? list = null;
            for (int f = 0; f < m.Faces.Length; f++)
            {
                ref FaceDef fd = ref m.Faces[f];
                if (!MaterialInUse(fd.Surface)) continue;
                if ((uint)fd.V0 >= (uint)m.Positions.Length || (uint)fd.V1 >= (uint)m.Positions.Length
                    || (uint)fd.V2 >= (uint)m.Positions.Length) continue;
                list ??= GetOrAdd(aabbByCell, (gx, gy));
                list.Add(new GrassAabbTri(Vector3.Transform(m.Positions[fd.V0], world),
                                          Vector3.Transform(m.Positions[fd.V1], world),
                                          Vector3.Transform(m.Positions[fd.V2], world), fd.Surface));
            }
        }
        if (aabbByCell.Count == 0) return;

        var totalArea = new Dictionary<string, float>(StringComparer.OrdinalIgnoreCase);
        var grassArea = new Dictionary<string, float>(StringComparer.OrdinalIgnoreCase);
        var matVotes = new Dictionary<(string Tex, int Mat), float>();

        for (int t = 1; t < tilesHigh; t++)
        {
            if (!SceneDb.Tiles.LiveAt(t) || SceneDb.TileScene[t].Value != scene.Value || SceneDb.TileIsBorder[t]) continue;
            if (!aabbByCell.TryGetValue((SceneDb.TileGridX[t], SceneDb.TileGridY[t]), out List<GrassAabbTri>? tris)) continue;
            DbId obj = SceneDb.TileObj[t];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
            for (int p = first; p < first + count; p++)
            {
                if (!SceneDb.Parts.LiveAt(p) || SceneDb.PartKindOf[p] != PartKind.Mesh || SceneDb.PartMerged[p]) continue;
                if (!SceneDb.PartMtl[p].Render || SceneDb.PartMtl[p].Beaming) continue;
                MeshDef? m = SceneDb.PartMeshDef[p];
                if (m == null || m.Positions.Length == 0) continue;
                string tex0 = m.Textures.Length > 0 ? m.Textures[0] : "";
                if (string.IsNullOrEmpty(tex0) || tex0.Equals("null", StringComparison.OrdinalIgnoreCase)) continue;
                AccumulatePlayableMesh(m, SceneDb.PartWorld[p], tex0, tris, totalArea, grassArea, matVotes);
            }
        }

        foreach (KeyValuePair<string, float> kv in grassArea)
        {
            string tex = kv.Key;
            float ga = kv.Value;
            float ta = totalArea.GetValueOrDefault(tex);
            if (ga < BorderGrassAreaMin || !(ta > 0f) || ga < BorderGrassShareMin * ta) continue;
            int bestMat = -1;
            float bestVote = 0f;
            foreach (KeyValuePair<(string Tex, int Mat), float> mv in matVotes)
                if (string.Equals(mv.Key.Tex, tex, StringComparison.OrdinalIgnoreCase) && mv.Value > bestVote)
                { bestVote = mv.Value; bestMat = mv.Key.Mat; }
            if (bestMat >= 0) _bg.TexMat[tex] = bestMat;
        }

        if (_bg.TexMat.Count > 0)
            _log?.Info($"GrassField: border grass learned {_bg.TexMat.Count} texture(s): {string.Join(", ", _bg.TexMat.Keys)}");
    }

    private static List<GrassAabbTri> GetOrAdd(Dictionary<(int X, int Y), List<GrassAabbTri>> map, (int X, int Y) key)
    {
        if (!map.TryGetValue(key, out List<GrassAabbTri>? list)) map[key] = list = new List<GrassAabbTri>(16);
        return list;
    }

    private static void AccumulatePlayableMesh(MeshDef m, in Matrix4x4 world, string tex0, List<GrassAabbTri> aabbTris,
                                               Dictionary<string, float> totalArea, Dictionary<string, float> grassArea,
                                               Dictionary<(string Tex, int Mat), float> matVotes)
    {
        int triCount = m.Faces.Length > 0 ? m.Faces.Length : m.Indices.Length / 3;
        bool useFaces = m.Faces.Length > 0;
        for (int f = 0; f < triCount; f++)
        {
            if (!TryTri(m, useFaces, f, out int i0, out int i1, out int i2, out _)) continue;
            Vector3 a = Vector3.Transform(m.Positions[i0], world);
            Vector3 b = Vector3.Transform(m.Positions[i1], world);
            Vector3 c = Vector3.Transform(m.Positions[i2], world);
            Vector3 cr = Vector3.Cross(b - a, c - a);
            float len = cr.Length();
            if (len < 2e-4f || cr.Z / len < BorderUpNormalMin) continue;
            float area = len * 0.5f;
            totalArea[tex0] = totalArea.GetValueOrDefault(tex0) + area;
            Vector3 ctr = (a + b + c) * (1f / 3f);
            int hitMat = MatchGrassAabb(ctr, aabbTris);
            if (hitMat < 0) continue;
            grassArea[tex0] = grassArea.GetValueOrDefault(tex0) + area;
            var vk = (tex0.ToLowerInvariant(), hitMat);
            matVotes[vk] = matVotes.GetValueOrDefault(vk) + area;
        }
    }

    private static bool TryTri(MeshDef m, bool useFaces, int index, out int i0, out int i1, out int i2, out int surface)
    {
        if (useFaces)
        {
            ref FaceDef fd = ref m.Faces[index];
            i0 = fd.V0; i1 = fd.V1; i2 = fd.V2; surface = fd.Surface;
        }
        else
        {
            int b = index * 3;
            i0 = (int)m.Indices[b]; i1 = (int)m.Indices[b + 1]; i2 = (int)m.Indices[b + 2]; surface = -1;
        }
        return (uint)i0 < (uint)m.Positions.Length && (uint)i1 < (uint)m.Positions.Length && (uint)i2 < (uint)m.Positions.Length;
    }

    /// <summary>Return the grass material of the first AABB triangle containing <paramref name="p"/> in XY within
    /// <see cref="BorderWalkHeightTolM"/> vertically, or -1.</summary>
    private static int MatchGrassAabb(Vector3 p, List<GrassAabbTri> tris)
    {
        for (int i = 0; i < tris.Count; i++)
        {
            GrassAabbTri t = tris[i];
            if (PointInTri2D(p.X, p.Y, t.A, t.B, t.C, out float z) && MathF.Abs(p.Z - z) <= BorderWalkHeightTolM)
                return t.Mat;
        }
        return -1;
    }

    /// <summary>2D barycentric containment test in XY (with slight edge slack) returning interpolated Z.</summary>
    internal static bool PointInTri2D(float px, float py, Vector3 a, Vector3 b, Vector3 c, out float z)
    {
        z = 0f;
        float v0x = c.X - a.X, v0y = c.Y - a.Y;
        float v1x = b.X - a.X, v1y = b.Y - a.Y;
        float v2x = px - a.X, v2y = py - a.Y;
        float d00 = v0x * v0x + v0y * v0y;
        float d01 = v0x * v1x + v0y * v1y;
        float d11 = v1x * v1x + v1y * v1y;
        float denom = d00 * d11 - d01 * d01;
        if (MathF.Abs(denom) < 1e-8f) return false;
        float inv = 1f / denom;
        float d20 = v2x * v0x + v2y * v0y;
        float d21 = v2x * v1x + v2y * v1y;
        float u = (d11 * d20 - d01 * d21) * inv;
        float v = (d00 * d21 - d01 * d20) * inv;
        if (u < -0.02f || v < -0.02f || u + v > 1.02f) return false;
        z = a.Z + u * (c.Z - a.Z) + v * (b.Z - a.Z);
        return true;
    }

    private static int TryTexGrassMat(string? tex0)
        => !string.IsNullOrEmpty(tex0) && _bg.TexMat.TryGetValue(tex0, out int mat) && MaterialInUse(mat) ? mat : -1;

    /// <summary>Bake grass onto a border tile's rendered visual mesh using explicit face surface IDs or the grass
    /// texture mapping learned from this area's playable tiles.</summary>
    private static void BakeBorderMeshPart(int k, int part)
    {
        _dbFirst[k] = _patchCount; _dbCount[k] = 0;
        MeshDef? m = SceneDb.PartMeshDef[part];
        if (m == null) return;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return;
        DbId scene = SceneDb.ObjScene[obj.Index];
        EnsureBorderTexMap(scene);

        int texMat = TryTexGrassMat(m.Textures.Length > 0 ? m.Textures[0] : null);
        bool useFaces = m.Faces.Length > 0;
        int triCount = useFaces ? m.Faces.Length : m.Indices.Length / 3;
        if (triCount == 0 || (!useFaces && texMat < 0)) return;

        int* mats = stackalloc int[MaxPartMats];
        int matN = 0;
        if (useFaces)
        {
            for (int f = 0; f < triCount; f++)
            {
                int s = m.Faces[f].Surface;
                int mat = MaterialInUse(s) ? s : texMat;
                if (mat < 0) continue;
                int at = 0;
                while (at < matN && mats[at] != mat) at++;
                if (at == matN && matN < MaxPartMats) mats[matN++] = mat;
            }
        }
        else if (texMat >= 0)
        {
            mats[matN++] = texMat;
        }
        if (matN == 0) return;

        if (_dbVerts.Length < triCount) { _dbVerts = new GrassTriRec[triCount]; _dbBlades = new int[triCount]; }
        Matrix4x4 world = SceneDb.PartWorld[part];
        int firstPatch = _patchCount;
        for (int i = 0; i < matN; i++)
        {
            int mat = mats[i];
            float density = GrassInfo(mat).Density;
            int n = 0;
            fixed (GrassTriRec* verts = _dbVerts)
            fixed (int* blades = _dbBlades)
            {
                for (int f = 0; f < triCount; f++)
                {
                    if (!TryTri(m, useFaces, f, out int i0, out int i1, out int i2, out int s)) continue;
                    int faceMat = useFaces && MaterialInUse(s) ? s : texMat;
                    if (faceMat != mat) continue;
                    Vector3 a = Vector3.Transform(m.Positions[i0], world);
                    Vector3 b = Vector3.Transform(m.Positions[i1], world);
                    Vector3 c = Vector3.Transform(m.Positions[i2], world);
                    Vector3 cr = Vector3.Cross(b - a, c - a);
                    float len = cr.Length();
                    if (len < 2e-4f || cr.Z / len < BorderUpNormalMin) continue;
                    int count = (int)(len * 0.5f * density);
                    if (count <= 0) continue;
                    verts[n] = new GrassTriRec { A = a, B = b, C = c };
                    blades[n] = count;
                    n++;
                }
                if (n == 0) continue;
                if (BakeFaces(verts, blades, n, mat) < 0) break;
            }
            _dbGrassFaces += n;
        }
        _dbCount[k] = _patchCount - firstPatch;
        if (_dbCount[k] > 0) _dbBakedParts++;
    }

    private static void BorderGrassSelfCheck(Checker check)
    {
        var a = new Vector3(0f, 0f, 1f);
        var b = new Vector3(10f, 0f, 1f);
        var c = new Vector3(0f, 10f, 3f);
        check.Expect(PointInTri2D(2f, 2f, a, b, c, out float zHit) && MathF.Abs(zHit - 1.4f) < 1e-4f,
            "PointInTri2D hits an interior point and interpolates Z");
        check.Expect(!PointInTri2D(8f, 8f, a, b, c, out _),
            "PointInTri2D rejects a point outside the triangle");

        // Verify texture-share accumulation accepts pure grass textures and rejects non-grass road textures.
        var aabb = new List<GrassAabbTri> { new(new(0f, 0f, 0f), new(5f, 0f, 0f), new(0f, 5f, 0f), 3) };
        var grassMesh = new MeshDef
        {
            Positions = [new(0f, 0f, 0f), new(5f, 0f, 0f), new(0f, 5f, 0f)],
            Indices = [0, 1, 2],
            Textures = ["tno01_grass01", "", "", ""],
        };
        var roadMesh = new MeshDef
        {
            Positions = [new(5f, 5f, 0f), new(10f, 5f, 0f), new(5f, 10f, 0f)],
            Indices = [0, 1, 2],
            Textures = ["tno01_road01", "", "", ""],
        };
        var total = new Dictionary<string, float>(StringComparer.OrdinalIgnoreCase);
        var grass = new Dictionary<string, float>(StringComparer.OrdinalIgnoreCase);
        var votes = new Dictionary<(string Tex, int Mat), float>();
        AccumulatePlayableMesh(grassMesh, Matrix4x4.Identity, "tno01_grass01", aabb, total, grass, votes);
        AccumulatePlayableMesh(roadMesh, Matrix4x4.Identity, "tno01_road01", aabb, total, grass, votes);
        check.Expect(grass.GetValueOrDefault("tno01_grass01") >= BorderGrassShareMin * total.GetValueOrDefault("tno01_grass01")
                     && grass.GetValueOrDefault("tno01_road01") == 0f,
            "border grass inference accepts textures over grass walkmesh and rejects road textures");
    }
}
