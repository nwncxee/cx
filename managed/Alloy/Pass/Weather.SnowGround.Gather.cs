using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What the map of the ground under the snow is made from, a piece at a time: the tileset, the area's tiles, their
/// walkmeshes, and the materials and flames of what never moves. Each player has the same of all of it: nothing here asks
/// what is in view, and objects that come and go are left out.</summary>
internal static unsafe partial class Weather
{
    /// <summary>Parts or objects looked at in one piece of the work.</summary>
    private const int SnowGroundLooks = 256, SnowGroundTilesAtOnce = 32;
    /// <summary>The least share of a face's normal that points up for snow to lie on it as on the ground.</summary>
    private const float SnowGroundLevel = 0.7f;

    private static bool SnowGroundFiles(SnowGroundState g)
    {
        if (TexRegistry.ReadResourceBytes("surfacemat", ResTypes.TwoDa, out _) is { } surfaces) RustHost.SnowGroundSurfaces(g.Map, surfaces);
        if (Tileset.Length > 0 && TexRegistry.ReadResourceBytes(Tileset, ResTypes.Set, out _) is { } set) RustHost.SnowGroundTileset(g.Map, set);
        return false;
    }

    /// <summary>Some of the area's tiles: their turns, and what the tileset calls their sides and corners.</summary>
    private static bool SnowGroundTiles(SnowGroundState g)
    {
        if (FrameInputs.AreaPtr == IntPtr.Zero) return false;
        var area = new CNWCArea(FrameInputs.AreaPtr);
        if (area.Tiles.IsNull || area.TileSet.IsNull) return false;
        int w = area.TileWidth, all = w * area.TileHeight, to = Math.Min(g.At + SnowGroundTilesAtOnce, all);
        for (; g.At < to; g.At++)
        {
            CNWTile at = area.Tiles[g.At];
            var tile = new CxSnowTile { Id = at.Id, Turns = at.Orientation };
            IntPtr data = area.TileSet.TileSetGetTileData(at.Id);
            if (data != IntPtr.Zero)
            {
                var named = new CNWTileData(data);
                for (int k = 0; k < 4; k++)
                {
                    tile.Sides[k] = RustHost.SnowGroundWord(in named.Edges[k]);
                    tile.Corners[k] = RustHost.SnowGroundWord(in named.Corners[k]);
                }
            }
            RustHost.SnowGroundTile(g.Map, g.At % w, g.At / w, in tile);
        }
        return g.At < all;
    }

    /// <summary>The flames the area's tiles were given.</summary>
    private static bool SnowGroundFlames(SnowGroundState g, DbId scene)
    {
        for (int t = 1, high = SceneDb.Tiles.High; t < high; t++)
        {
            if (!SceneDb.Tiles.LiveAt(t) || SceneDb.TileIsBorder[t] || SceneDb.TileScene[t] != scene) continue;
            if (SceneDb.Objects.Valid(SceneDb.TileFlame1[t])) SnowGroundFires(g, SceneDb.TileFlame1[t].Index);
            if (SceneDb.Objects.Valid(SceneDb.TileFlame2[t])) SnowGroundFires(g, SceneDb.TileFlame2[t].Index);
        }
        return false;
    }

    /// <summary>Walkmeshes, and the faces of materials that hold less snow.</summary>
    private static bool SnowGroundParts(SnowGroundState g, DbId scene)
    {
        int high = SceneDb.Parts.High, to = Math.Min(g.At + SnowGroundLooks, high);
        for (; g.At < to; g.At++)
        {
            int p = g.At;
            if (!SceneDb.Parts.LiveAt(p) || SceneDb.PartMeshDef[p] is not { } mesh) continue;
            DbId obj = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(obj) || !SnowGroundStill(obj.Index, scene)) continue;
            PartKind kind = SceneDb.PartKindOf[p];
            int recipe = SceneDb.PartRecipe[p];
            if (kind == PartKind.Aabb)
            {
                // a placeable's own walkmesh is what one walks round
                if ((SceneDb.ObjFlags[obj.Index] & ObjFlag.Placeable) == 0) SnowGroundTake(g, mesh, SceneDb.PartWorld[p], null);
                else continue;
            }
            else if (kind == PartKind.Mesh && !SceneDb.PartMerged[p] && recipe >= 0 && SceneDb.PartMtl[p].Render
                     && ((DrawRecipe.Params(recipe).SlotFlags >> AlloyRenderer.SnowLessShift) & AlloyRenderer.SnowLessMax) is > 0 and int less)
                SnowGroundTake(g, mesh, SceneDb.PartWorld[p], 1f - less / (AlloyRenderer.SnowLessMax + 1f));
            else continue;
            g.At++;
            return true;
        }
        return g.At < high;
    }

    /// <summary>A mesh's faces: the ground's own, or near-level ones that hold <paramref name="holds"/> of the snow. A mesh that is
    /// drawn may have its corners in a list alone.</summary>
    private static void SnowGroundTake(SnowGroundState g, MeshDef mesh, in Matrix4x4 world, float? holds)
    {
        ReadOnlySpan<Vector3> at = mesh.Positions;
        ReadOnlySpan<uint> corners = mesh.Indices;
        if (holds != null && corners.Length >= 3)
            for (int i = 0; i + 2 < corners.Length; i += 3) SnowGroundFace(g, at, corners[i], corners[i + 1], corners[i + 2], 0, in world, holds);
        else
            foreach (FaceDef f in mesh.Faces) SnowGroundFace(g, at, (uint)f.V0, (uint)f.V1, (uint)f.V2, (uint)f.Surface, in world, holds);
        SnowGroundGive(g, holds);
    }

    private static void SnowGroundFace(SnowGroundState g, ReadOnlySpan<Vector3> at, uint a, uint b, uint c, uint surface, in Matrix4x4 world, float? holds)
    {
        if (a >= (uint)at.Length || b >= (uint)at.Length || c >= (uint)at.Length) return;
        var face = new CxSnowFace
        {
            A = Vector3.Transform(at[(int)a], world), B = Vector3.Transform(at[(int)b], world), C = Vector3.Transform(at[(int)c], world), Surface = surface,
        };
        Vector3 up = Vector3.Cross(face.B - face.A, face.C - face.A);
        if (holds != null && MathF.Abs(up.Z) < SnowGroundLevel * up.Length()) return;
        g.Faces[g.Taken++] = face;
        if (g.Taken == g.Faces.Length) SnowGroundGive(g, holds);
    }

    private static void SnowGroundGive(SnowGroundState g, float? holds)
    {
        if (holds is { } share) RustHost.SnowGroundMarks(g.Map, g.Faces.AsSpan(0, g.Taken), share);
        else RustHost.SnowGroundFaces(g.Map, g.Faces.AsSpan(0, g.Taken));
        g.Taken = 0;
    }

    /// <summary>The flames of the tiles' own models and of still placeables.</summary>
    private static bool SnowGroundObjects(SnowGroundState g, DbId scene)
    {
        int high = SceneDb.Objects.High, to = Math.Min(g.At + SnowGroundLooks, high);
        for (; g.At < to; g.At++)
            if (SceneDb.Objects.LiveAt(g.At) && SnowGroundStill(g.At, scene)) SnowGroundFires(g, g.At);
        return g.At < high;
    }

    /// <summary>Whether object <paramref name="o"/> is a tile or a placeable of the area itself that never moves.</summary>
    private static bool SnowGroundStill(int o, DbId scene)
        => (SceneDb.ObjFlags[o] & (ObjFlag.Static | ObjFlag.Border | ObjFlag.Sky)) == ObjFlag.Static && SceneDb.ObjScene[o] == scene;

    /// <summary>Each flame of object <paramref name="o"/>, where its model has it at rest.</summary>
    private static void SnowGroundFires(SnowGroundState g, int o)
    {
        if (SceneDb.ObjModel[o] is not { } model) return;
        foreach (NodeDef node in model.Nodes)
        {
            if (node.Emitter is not { } emitter || !SnowGroundBurns(emitter.Texture)) continue;
            RustHost.SnowGroundFire(g.Map, Vector3.Transform(ModelCompile.RestWorldOfNode(model, node.Index).Translation, SceneDb.ObjWorld[o]));
        }
    }

    /// <summary>Whether an emitter of <paramref name="texture"/> is a fire: the game's own are <c>fxpa_flame*</c>.</summary>
    private static bool SnowGroundBurns(string texture)
        => texture.Contains("flame", StringComparison.OrdinalIgnoreCase) || texture.Contains("fire", StringComparison.OrdinalIgnoreCase);
}
