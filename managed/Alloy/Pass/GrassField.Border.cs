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
        public int TilesLive = -1;
        public int AabbEnrolled;
        public int BuiltAabbEnrolled = -1;
        public int BuildCount;
        public readonly Dictionary<string, int> TexMat = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<(int X, int Y)> BorderAabbCells = new();
    }

    private static readonly BorderGrassState _bg = new();

    private static void ForgetBorderGrass()
    {
        _bg.Scene = 0;
        _bg.TilesHigh = -1;
        _bg.TilesLive = -1;
        _bg.AabbEnrolled = 0;
        _bg.BuiltAabbEnrolled = -1;
        _bg.BuildCount = 0;
        _bg.TexMat.Clear();
        _bg.BorderAabbCells.Clear();
    }

    private static bool IsBlackVoid(int p)
        => SceneDb.PartMtl[p].Diffuse == Vector3.Zero && SceneDb.PartMtl[p].Ambient == Vector3.Zero;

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
        if (!SceneDb.PartMtl[p].Render || SceneDb.PartMtl[p].Beaming || SceneDb.PartMtl[p].TileFade != 0 || IsBlackVoid(p)) return false;
        if (!SceneDb.ObjVisible[o] || SceneDb.ObjScene[o].Value != scene.Value) return false;
        if ((SceneDb.ObjFlags[o] & (ObjFlag.Tile | ObjFlag.Border)) != (ObjFlag.Tile | ObjFlag.Border)) return false;
        if (m == null || m.Positions.Length == 0 || (m.Faces.Length == 0 && m.Indices.Length < 3)) return false;
        string tex0 = m.Textures.Length > 0 ? m.Textures[0] : "";
        if (string.IsNullOrEmpty(tex0) || tex0.Equals("null", StringComparison.OrdinalIgnoreCase)) return false;
        return !BorderObjHasAabb(o);
    }

    private static bool AnyGrassMaterialInUse()
    {
        int live = _grassInfo.IsNull ? 0 : Math.Min(_grassInfo.Count, MaxGrassMaterials);
        for (int i = 0; i < live; i++)
            if (MaterialInUse(i)) return true;
        return false;
    }

    private static readonly Func<int, bool> LiveMatInUse = MaterialInUse;

    /// <summary>Lazily learn which tile diffuse textures lie on grass walkmesh faces across this area's playable
    /// tiles. Cold: runs at most once per area (or if new tiles / static walkmesh AABB parts spawn, never on dynamic
    /// creature/VFX part spawns).</summary>
    private static void EnsureBorderTexMap(DbId scene)
    {
        if (scene.IsNull || !AnyGrassMaterialInUse())
        {
            if (_bg.Scene != scene.Value)
            {
                _bg.Scene = scene.Value;
                _bg.TilesHigh = -1;
                _bg.TilesLive = -1;
                _bg.BuiltAabbEnrolled = -1;
                _bg.TexMat.Clear();
                _bg.BorderAabbCells.Clear();
            }
            return;
        }
        EnsureBorderTexMap(scene, LiveMatInUse);
    }

    private static void EnsureBorderTexMap(DbId scene, Func<int, bool> matInUse)
    {
        int tilesHigh = SceneDb.Tiles.High;
        int tilesLive = SceneDb.Tiles.Live;
        int aabbEnrolled = _bg.AabbEnrolled;
        if (_bg.Scene == scene.Value && _bg.TilesHigh == tilesHigh && _bg.TilesLive == tilesLive
            && _bg.BuiltAabbEnrolled == aabbEnrolled) return;
        _bg.Scene = scene.Value;
        _bg.TilesHigh = tilesHigh;
        _bg.TilesLive = tilesLive;
        _bg.BuiltAabbEnrolled = aabbEnrolled;
        _bg.TexMat.Clear();
        _bg.BorderAabbCells.Clear();
        if (scene.IsNull) return;
        BuildBorderTexMap(scene, matInUse);
    }

    private static void BuildBorderTexMap(DbId scene, Func<int, bool> matInUse)
    {
        _bg.BuildCount++;
        int tilesHigh = SceneDb.Tiles.High;
        int partHigh = SceneDb.Parts.High;
        var aabbByCell = new Dictionary<(int X, int Y), List<GrassAabbTri>>();
        for (int p = 1; p < partHigh; p++)
        {
            if (!SceneDb.Parts.LiveAt(p) || !SceneDb.PartEnabled[p] || SceneDb.PartKindOf[p] != PartKind.Aabb) continue;
            DbId obj = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            if (SceneDb.ObjScene[o].Value != scene.Value || (SceneDb.ObjFlags[o] & (ObjFlag.Tile | ObjFlag.Static)) == 0) continue;
            MeshDef? m = SceneDb.PartMeshDef[p];
            if (m == null || m.Faces.Length == 0 || m.Positions.Length == 0) continue;
            Matrix4x4 world = SceneDb.PartWorld[p];
            TileBuild.Cell(SceneDb.ObjPos[o], out int gx, out int gy);
            bool isBorder = (SceneDb.ObjFlags[o] & ObjFlag.Border) != 0
                || (TileBuild.At(scene, gx, gy) is int bt && bt >= 0 && SceneDb.TileIsBorder[bt]);
            if (isBorder)
            {
                _bg.BorderAabbCells.Add((gx, gy));
                continue;
            }
            List<GrassAabbTri>? list = null;
            for (int f = 0; f < m.Faces.Length; f++)
            {
                ref FaceDef fd = ref m.Faces[f];
                if (!matInUse(fd.Surface)) continue;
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
            // Walk every playable tile (even those with no grass AABB) so totalArea reflects the texture's full
            // playable footprint and does not inflate grass share for mostly non-grass surfaces.
            aabbByCell.TryGetValue((SceneDb.TileGridX[t], SceneDb.TileGridY[t]), out List<GrassAabbTri>? tris);
            DbId obj = SceneDb.TileObj[t];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
            for (int p = first; p < first + count; p++)
            {
                if (!SceneDb.Parts.LiveAt(p) || SceneDb.PartKindOf[p] != PartKind.Mesh || SceneDb.PartMerged[p]) continue;
                if (!SceneDb.PartMtl[p].Render || SceneDb.PartMtl[p].Beaming || IsBlackVoid(p)) continue;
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

    private static void AccumulatePlayableMesh(MeshDef m, in Matrix4x4 world, string tex0, List<GrassAabbTri>? aabbTris,
                                               Dictionary<string, float> totalArea, Dictionary<string, float> grassArea,
                                               Dictionary<(string Tex, int Mat), float> matVotes)
    {
        int triCount = m.Faces.Length > 0 ? m.Faces.Length : m.Indices.Length / 3;
        bool useFaces = m.Faces.Length > 0;
        string? lowerTex = null;
        for (int f = 0; f < triCount; f++)
        {
            if (!TryTri(m, useFaces, f, out int i0, out int i1, out int i2)) continue;
            Vector3 a = Vector3.Transform(m.Positions[i0], world);
            Vector3 b = Vector3.Transform(m.Positions[i1], world);
            Vector3 c = Vector3.Transform(m.Positions[i2], world);
            Vector3 cr = Vector3.Cross(b - a, c - a);
            float len = cr.Length();
            if (len < 2e-4f || cr.Z / len < BorderUpNormalMin) continue;
            float area = len * 0.5f;
            totalArea[tex0] = totalArea.GetValueOrDefault(tex0) + area;
            if (aabbTris == null) continue;
            Vector3 ctr = (a + b + c) * (1f / 3f);
            int hitMat = MatchGrassAabb(ctr, aabbTris);
            if (hitMat < 0) continue;
            grassArea[tex0] = grassArea.GetValueOrDefault(tex0) + area;
            lowerTex ??= tex0.ToLowerInvariant();
            var vk = (lowerTex, hitMat);
            matVotes[vk] = matVotes.GetValueOrDefault(vk) + area;
        }
    }

    private static bool TryTri(MeshDef m, bool useFaces, int index, out int i0, out int i1, out int i2)
    {
        if (useFaces)
        {
            ref FaceDef fd = ref m.Faces[index];
            i0 = fd.V0; i1 = fd.V1; i2 = fd.V2;
        }
        else
        {
            int b = index * 3;
            i0 = (int)m.Indices[b]; i1 = (int)m.Indices[b + 1]; i2 = (int)m.Indices[b + 2];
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

    /// <summary>Return the learned grass material for border visual mesh <paramref name="m"/> on object
    /// <paramref name="o"/>, or -1 when the cell already has a walkmesh or the texture is not a learned grass
    /// surface. Visual trimesh <see cref="FaceDef.Surface"/> values are 3ds Max sub-material IDs (not
    /// <c>surfacemat.2da</c> walkmesh IDs) and are ignored.</summary>
    private static int BorderMeshGrassMat(int o, MeshDef m)
    {
        string? tex0 = m.Textures.Length > 0 ? m.Textures[0] : null;
        if (string.IsNullOrEmpty(tex0) || !_bg.TexMat.TryGetValue(tex0, out int mat)) return -1;
        TileBuild.Cell(SceneDb.ObjPos[o], out int gx, out int gy);
        return _bg.BorderAabbCells.Contains((gx, gy)) ? -1 : mat;
    }

    /// <summary>Bake grass onto a border tile's rendered visual mesh using only the grass texture mapping learned
    /// from this area's playable walkmeshes.</summary>
    private static void BakeBorderMeshPart(int k, int part)
    {
        _dbFirst[k] = _patchCount; _dbCount[k] = 0;
        MeshDef? m = SceneDb.PartMeshDef[part];
        if (m == null) return;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return;
        int o = obj.Index;
        DbId scene = SceneDb.ObjScene[o];
        EnsureBorderTexMap(scene);

        int mat = BorderMeshGrassMat(o, m);
        if (mat < 0 || !MaterialInUse(mat)) return;

        bool useFaces = m.Faces.Length > 0;
        int triCount = useFaces ? m.Faces.Length : m.Indices.Length / 3;
        if (triCount == 0) return;

        if (_dbVerts.Length < triCount) { _dbVerts = new GrassTriRec[triCount]; _dbBlades = new int[triCount]; }
        Matrix4x4 world = SceneDb.PartWorld[part];
        float density = GrassInfo(mat).Density;
        int firstPatch = _patchCount;
        int n = 0;
        fixed (GrassTriRec* verts = _dbVerts)
        fixed (int* blades = _dbBlades)
        {
            for (int f = 0; f < triCount; f++)
            {
                if (!TryTri(m, useFaces, f, out int i0, out int i1, out int i2)) continue;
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
            if (n > 0 && BakeFaces(verts, blades, n, mat) >= 0) _dbGrassFaces += n;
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

        // End-to-end SceneDb test:
        // - Playable tile (0,0) has grass walkmesh (surface 3) under ttr01_grass02 and ttd01_splotch04.
        // - Playable tiles (1,0) and (2,0) have NO grass walkmesh and carry large ttd01_splotch04 meshes,
        //   pulling ttd01_splotch04's area-wide grass share down to 1/3 (< BorderGrassShareMin).
        // - Border tile (-1,0) has no walkmesh: ttr01_grass02 (3ds Max FaceDef.Surface=1) gets mat 3,
        //   while ttd01_cliff02 (FaceDef.Surface=3) and Black void (Diffuse=Ambient=0, FaceDef.Surface=3) get none.
        // - Border tile (-2,0) has a separate .wok AABB object (ObjFlag.Static | ObjFlag.Border), so visual-mesh
        //   grass inference is suppressed for that cell even for ttr01_grass02.
        const int GrassMat = 3;
        DbId sc = SceneDb.Scenes.Alloc();
        var tiles = new List<DbId>();
        var objs = new List<DbId>();
        var partRanges = new List<(int First, int Count)>();
        try
        {
            static MeshDef Quad(string tex, int surface) => new()
            {
                Positions = [new(-5f, -5f, 0f), new(5f, -5f, 0f), new(5f, 5f, 0f), new(-5f, 5f, 0f)],
                Faces =
                [
                    new FaceDef { V0 = 0, V1 = 1, V2 = 2, Surface = surface },
                    new FaceDef { V0 = 0, V1 = 2, V2 = 3, Surface = surface },
                ],
                Textures = [tex, "", "", ""],
            };

            DbId AddPartObj(Vector3 pos, ObjFlag flags, bool visible, (PartKind Kind, MeshDef Mesh, Vector3 Diff, Vector3 Amb)[] specs)
            {
                DbId o = SceneDb.Objects.Alloc();
                objs.Add(o);
                int oi = o.Index;
                SceneDb.ObjScene[oi] = sc;
                SceneDb.ObjKindOf[oi] = ObjKind.Model;
                SceneDb.ObjVisible[oi] = visible;
                SceneDb.ObjFlags[oi] = flags;
                SceneDb.ObjPos[oi] = pos;
                Matrix4x4 world = Matrix4x4.CreateTranslation(pos);
                SceneDb.ObjWorld[oi] = world;
                if (!SceneDb.Parts.AllocRange(specs.Length, out int first))
                    throw new InvalidOperationException("SceneDb.Parts.AllocRange failed in BorderGrassSelfCheck");
                partRanges.Add((first, specs.Length));
                for (int i = 0; i < specs.Length; i++)
                {
                    int pi = first + i;
                    SceneDb.PartObj[pi] = o;
                    SceneDb.PartEnabled[pi] = true;
                    SceneDb.PartKindOf[pi] = specs[i].Kind;
                    SceneDb.PartMerged[pi] = false;
                    SceneDb.PartMeshDef[pi] = specs[i].Mesh;
                    SceneDb.PartWorld[pi] = world;
                    SceneDb.PartMtl[pi] = new PartMaterial
                    {
                        Render = specs[i].Kind == PartKind.Mesh,
                        Diffuse = specs[i].Diff,
                        Ambient = specs[i].Amb,
                    };
                }
                SceneDb.ObjPartFirst[oi] = first;
                SceneDb.ObjPartCount[oi] = specs.Length;
                return o;
            }

            void AddTile(int gx, int gy, bool border, DbId obj)
            {
                DbId t = SceneDb.Tiles.Alloc();
                tiles.Add(t);
                int ti = t.Index;
                SceneDb.TileScene[ti] = sc;
                SceneDb.TileGridX[ti] = gx;
                SceneDb.TileGridY[ti] = gy;
                SceneDb.TileIsBorder[ti] = border;
                SceneDb.TileObj[ti] = obj;
            }

            Vector3 lit = Vector3.One;
            // Playable (0,0): grass walkmesh + ttr01_grass02 + ttd01_splotch04
            AddTile(0, 0, false, AddPartObj(TileBuild.CellPos(0, 0, 0), ObjFlag.Tile | ObjFlag.Static, true,
            [
                (PartKind.Aabb, Quad("null", GrassMat), lit, lit),
                (PartKind.Mesh, Quad("ttr01_grass02", 1), lit, lit),
                (PartKind.Mesh, Quad("ttd01_splotch04", 1), lit, lit),
            ]));
            // Playable (1,0) and (2,0): stone walkmesh (surface 1, no grass) + ttd01_splotch04
            for (int gx = 1; gx <= 2; gx++)
                AddTile(gx, 0, false, AddPartObj(TileBuild.CellPos(gx, 0, 0), ObjFlag.Tile | ObjFlag.Static, true,
                [
                    (PartKind.Aabb, Quad("null", 1), lit, lit),
                    (PartKind.Mesh, Quad("ttd01_splotch04", 1), lit, lit),
                ]));

            // Border (-1,0): walkmesh-less tile with grass mesh (FaceDef.Surface=1), cliff (Surface=3), and black void (Surface=3)
            MeshDef borderGrass = Quad("ttr01_grass02", 1);
            MeshDef borderCliff = Quad("ttd01_cliff02", GrassMat);
            MeshDef borderBlack = Quad("black", GrassMat);
            DbId borderOpenObj = AddPartObj(TileBuild.CellPos(-1, 0, 0), ObjFlag.Tile | ObjFlag.Static | ObjFlag.Border, true,
            [
                (PartKind.Mesh, borderGrass, lit, lit),
                (PartKind.Mesh, borderCliff, lit, lit),
                (PartKind.Mesh, borderBlack, Vector3.Zero, Vector3.Zero),
            ]);
            AddTile(-1, 0, true, borderOpenObj);
            int pGrass = SceneDb.ObjPartFirst[borderOpenObj.Index];
            int pCliff = pGrass + 1;
            int pBlack = pGrass + 2;

            // Border (-2,0): visual tile + separate .wok walkmesh (ObjFlag.Static | ObjFlag.Border) with stone surface 1
            DbId borderWokTileObj = AddPartObj(TileBuild.CellPos(-2, 0, 0), ObjFlag.Tile | ObjFlag.Static | ObjFlag.Border, true,
            [
                (PartKind.Mesh, borderGrass, lit, lit),
            ]);
            AddTile(-2, 0, true, borderWokTileObj);
            AddPartObj(TileBuild.CellPos(-2, 0, 0), ObjFlag.Static | ObjFlag.Border, false,
            [
                (PartKind.Aabb, Quad("null", 1), lit, lit),
            ]);

            ForgetDb();
            EnrolDb(sc);
            EnsureBorderTexMap(sc, static m => m == GrassMat);

            check.Expect(_bg.BuildCount == 1,
                "first EnsureBorderTexMap builds the border grass map once");
            check.Expect(_bg.TexMat.TryGetValue("ttr01_grass02", out int learned) && learned == GrassMat,
                "border grass inference learns textures predominantly over grass walkmesh");
            check.Expect(!_bg.TexMat.ContainsKey("ttd01_splotch04"),
                "playable tiles without grass still count in totalArea, rejecting mostly non-grass textures");
            check.Expect(BorderMeshEligible(pGrass, borderOpenObj.Index, sc, borderGrass)
                         && BorderMeshGrassMat(borderOpenObj.Index, borderGrass) == GrassMat,
                "walkmesh-less border grass mesh resolves to the learned grass material even when FaceDef.Surface != 3");
            check.Expect(BorderMeshGrassMat(borderOpenObj.Index, borderCliff) < 0,
                "visual trimesh FaceDef.Surface matching an active grass material never triggers grass on non-grass border meshes");
            check.Expect(!BorderMeshEligible(pBlack, borderOpenObj.Index, sc, borderBlack)
                         && BorderMeshGrassMat(borderOpenObj.Index, borderBlack) < 0,
                "pure-black void border meshes are rejected even when FaceDef.Surface matches a grass material");
            check.Expect(BorderMeshGrassMat(borderWokTileObj.Index, borderGrass) < 0,
                "a border tile with a separate .wok AABB walkmesh suppresses visual-mesh border grass inference");

            // Spawning a dynamic creature/placeable mesh bumps SceneDb.Parts.High but must NOT invalidate the border map.
            AddPartObj(TileBuild.CellPos(0, 0, 0), ObjFlag.None, true,
            [
                (PartKind.Mesh, Quad("pmh0_chest001", 1), lit, lit),
            ]);
            EnrolDb(sc);
            EnsureBorderTexMap(sc, static m => m == GrassMat);
            check.Expect(_bg.BuildCount == 1,
                "dynamic non-tile part spawns bumping SceneDb.Parts.High do not rebuild the border grass map");

            // Spawning a new separate border .wok AABB part MUST invalidate and suppress visual-mesh inference on (-1,0).
            AddPartObj(TileBuild.CellPos(-1, 0, 0), ObjFlag.Static | ObjFlag.Border, false,
            [
                (PartKind.Aabb, Quad("null", 1), lit, lit),
            ]);
            EnrolDb(sc);
            EnsureBorderTexMap(sc, static m => m == GrassMat);
            check.Expect(_bg.BuildCount == 2 && BorderMeshGrassMat(borderOpenObj.Index, borderGrass) < 0,
                "a newly enrolled border AABB walkmesh invalidates and updates the border grass map");
        }
        finally
        {
            ForgetDb();
            foreach ((int first, int count) in partRanges)
            {
                for (int pi = first; pi < first + count; pi++)
                {
                    SceneDb.PartObj[pi] = default;
                    SceneDb.PartEnabled[pi] = false;
                    SceneDb.PartKindOf[pi] = default;
                    SceneDb.PartMeshDef[pi] = null;
                }
                SceneDb.Parts.FreeRange(first, count);
            }
            foreach (DbId o in objs)
            {
                SceneDb.ObjPartFirst[o.Index] = 0;
                SceneDb.ObjPartCount[o.Index] = 0;
                SceneDb.Objects.Free(o);
            }
            foreach (DbId t in tiles)
            {
                SceneDb.TileIsBorder[t.Index] = false;
                SceneDb.Tiles.Free(t);
            }
            if (!sc.IsNull) SceneDb.Scenes.Free(sc);
        }
    }
}
