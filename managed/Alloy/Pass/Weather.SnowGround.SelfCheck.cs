using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class Weather
{
    /// <summary>Rows of <c>surfacemat.2da</c> in the game's own table.</summary>
    private const int SnowDirt = 1, SnowGrass = 3;
    /// <summary>Texels either way of a map over two tiles by two: their 20 m and 20 m more on each side, three to the metre.</summary>
    private const int SnowGroundSide = 180;

    /// <summary>The map of the ground under the snow: what it is made from and when, over two tiles by two of grass with a dirt
    /// road along x = 5 and a fire at (15, 15). Oracle: that ground, written by hand.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SnowGroundSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Weather.SnowGround");
        SnowGroundBridge(check);
        WithSnowGround((a, b) =>
        {
            SnowGroundTexel[] map = SnowGroundWaits(a, false);
            check.Expect(map.Length == SnowGroundSide * SnowGroundSide, $"the map came out {map.Length} texels large");
            if (map.Length == 0) return;
            (byte road, byte field, byte ashes) = (SnowGroundAt(map, 5f, 10f).Holds, SnowGroundAt(map, 13f, 4f).Holds, SnowGroundAt(map, 15f, 15f).Heat);
            check.Expect(road is > 60 and < 190 && field == 255 && ashes > 200,
                         $"the road holds {road}, the field {field} and the fire melts {ashes} (want less, 255 and nearly all)");
            check.Expect(map[0] == new SnowGroundTexel(255, 128, 0, 0), $"the map's own corner is {map[0]}, not even ground");

            check.Expect(SnowMapXf == default, "the lit stage is told of a map its image does not have yet");
            SnowGroundHeldVk();
            check.Expect(SnowMapXf == new Vector4(-20f, -20f, 1f / 60f, 1f), $"the map lies at {SnowMapXf}");
            check.Expect(SnowGroundWaits(a, true, 50).Length == 0, "the image is sent again what it has");
            check.Expect(SnowGroundWaits(a, false, 1).AsSpan().SequenceEqual(map), "an image that lost the map is not sent the same one at once");
            SnowGroundHeldVk();
            SnowGroundRefusedVk();
            check.Expect(SnowMapXf == default && SnowGroundWaits(a, false, 1).Length == 0 && SnowGroundWaits(a, false, SnowGroundWaitFrames).AsSpan().SequenceEqual(map),
                         "a map the device refused once is asked for at once, or never again");
            SnowGroundHeldVk();

            _ground.Layout--;
            GrassSnow stood = GrassSnowNow();
            SnowGroundTexel[] again = SnowGroundWaits(a, true);
            check.Expect(SnowMapXf != default, "a tile that came or went takes the map away before the image has another");
            check.Expect(again.AsSpan().SequenceEqual(map), "the same ground worked out again is another map, or none");
            check.Expect(GrassSnowNow() == stood, "the grass is placed again before the image has the map");
            SnowGroundHeldVk();
            check.Expect(GrassSnowNow() != stood, "the grass stands in the snow of the map before");

            float snow = _snow;
            _snow = 0f;
            _ground.Layout--;
            check.Expect(SnowGroundWaits(a, true, 50).Length == 0 && _ground.Step == SnowGroundStep.Whole, "a map is worked out with no snow on the ground");
            _snow = snow;

            AlloyRenderer.DbPassScene = b;
            check.Expect(SnowMapXf == default, "the next area's snow lies as the last one's ground has it");
            check.Expect(SnowGroundWaits(b, true).AsSpan().SequenceEqual(map), "the same ground whose parts loaded in another order is another map");
        });
        log.Info(check.Ok ? "Weather.SnowGround: passed" : "Weather.SnowGround: FAILED");
    }

    /// <summary>What goes to Rust arrives in its own fields: one tile whose sides are all roads, with no walkmesh that tells of them.</summary>
    private static void SnowGroundBridge(Checker check)
    {
        nint map = RustHost.SnowGroundNew(1, 1);
        try
        {
            uint road = RustHost.SnowGroundWord("Road"u8);
            var tile = new CxSnowTile { Id = 7, Turns = 1 };
            for (int k = 0; k < 4; k++) tile.Sides[k] = road;
            check.Expect(road != 0 && RustHost.SnowGroundWord("Wall"u8) == 0, "a side called Road says nothing, or one called Wall does");
            check.Expect(RustHost.SnowGroundTileset(map, "[TILE7DOOR0]\nX=3\nY=-3\n"u8) == 1, "a tileset's door was not read");
            RustHost.SnowGroundTile(map, 0, 0, in tile);
            var ground = new CxSnowFace { B = new Vector3(20f, 0f, 0f), C = new Vector3(0f, 20f, 0f), Surface = SnowGrass };
            RustHost.SnowGroundFaces(map, new ReadOnlySpan<CxSnowFace>(in ground));
            check.Expect(RustHost.SnowGroundPixels(map, out CxSnowShown shown).IsEmpty && shown.Side == 0, "a map that is still fed is shown");
            RustHost.SnowGroundClose(map);
            check.Expect(RustHost.SnowGroundLook(map, (1, 1f), (2, 2f), 0.5f, new Vector2(3f, 4f)) && !RustHost.SnowGroundLook(map, (1, 1f), (2, 2f), 0.5f, new Vector2(3f, 4f)),
                         "another pattern is none, or the same one is another");
            check.Expect(!RustHost.SnowGroundStep(map, 1) && RustHost.SnowGroundStep(map, 1 << 20), "the map is whole too soon, or never");
            ReadOnlySpan<SnowGroundTexel> px = MemoryMarshal.Cast<byte, SnowGroundTexel>(RustHost.SnowGroundPixels(map, out shown));
            check.Expect(px.Length == 150 * 150 && shown.Side == 150 && shown.Lies == new Vector4(-20f, -20f, 0.02f, 1f), $"a map of {shown.Side} texels lies at {shown.Lies}");
            // the tile is turned once against the clock, and its door with it: (3, -3) from the middle comes to (3, 3)
            check.Expect(SnowGroundAt(px, 5f, 5f).Holds < 160 && SnowGroundAt(px, 8f, 8f).Heat > 40 && SnowGroundAt(px, 8f, 2f).Heat == 0,
                         "the crossing or the door is not where its tile has it");
        }
        finally { RustHost.SnowGroundFree(map); }
        check.Expect(RustHost.SnowGroundNew(0, 5) == 0 && RustHost.SnowGroundPixels(0, out _).IsEmpty && !RustHost.SnowGroundStep(0, 9), "a map of no area is not none");
    }

    /// <summary>A texel of the map, as <c>cx_wx_snowmap.glsl</c> reads it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct SnowGroundTexel(byte Holds, byte Drift, byte Broken, byte Heat);

    /// <summary>The texel over that place of an area of fewer than 30 tiles, whose maps have three to the metre.</summary>
    private static SnowGroundTexel SnowGroundAt(ReadOnlySpan<SnowGroundTexel> map, float x, float y)
    {
        int side = (int)MathF.Round(MathF.Sqrt(map.Length)), row = (int)((y + 20f) * 3f) * side;
        return map[row + (int)((x + 20f) * 3f)];
    }

    /// <summary>The next map the image is owed within <paramref name="frames"/>, or none.</summary>
    private static SnowGroundTexel[] SnowGroundWaits(DbId scene, bool holds, int frames = 20000)
    {
        for (int k = 0; k < frames; k++)
            if (SnowGroundFrameVk(scene, holds, out int side) is { IsEmpty: false } map)
                return side == SnowGroundSide ? MemoryMarshal.Cast<byte, SnowGroundTexel>(map).ToArray() : [];
        return [];
    }

    /// <summary>Runs <paramref name="run"/> under lying snow with that ground in two scenes, whose parts came in opposite orders;
    /// the weather, the frame and the scene tables come back as they were.</summary>
    internal static void WithSnowGround(Action<DbId, DbId> run)
    {
        (SnowGroundState ground, SnowAreaState drifts) = (_ground, _snowArea);
        (bool off, bool on, float snow, float strength) = (_off, Enabled.V, _snow, SnowStrength.V);
        (IntPtr area, Vector2 extent, DbId pass) = (FrameInputs.AreaPtr, FrameInputs.AreaExtent, AlloyRenderer.DbPassScene);
        TexRegistry.StandInRead? files = TexRegistry.ResourceStandIn;
        var made = new Stack<DbId>();
        try
        {
            TexRegistry.ResourceStandIn = (string _, ushort _, out string? why) => { why = null; return null; };
            (_ground, _snowArea) = (new SnowGroundState(), new SnowAreaState());
            (_off, Enabled.V, _snow, SnowStrength.V) = (false, true, 1f, 1f);
            (FrameInputs.AreaPtr, FrameInputs.AreaExtent) = (IntPtr.Zero, new Vector2(20f, 20f));
            DbId a = HitTestCheck.Fixture.NewScene(), b = HitTestCheck.Fixture.NewScene();
            Func<DbId, DbId>[] parts =
            [
                s => SnowGroundSeat(s, SnowGrass, 0f, 20f),
                s => SnowGroundSeat(s, SnowDirt, 3.5f, 6.5f),
                SnowGroundKindle,
            ];
            foreach (Func<DbId, DbId> part in parts) made.Push(part(a));
            Array.Reverse(parts);
            foreach (Func<DbId, DbId> part in parts) made.Push(part(b));
            AlloyRenderer.DbPassScene = a;
            run(a, b);
        }
        finally
        {
            SnowGroundDrop();
            (_ground, _snowArea) = (ground, drifts);
            // rows given back last first and as the run they came in: the next suite gets the ones it would have without this
            while (made.TryPop(out DbId o)) SnowGroundGone(o);
            HitTestCheck.Fixture.Tear();
            SceneDb.Parts.TrimRanges();
            TexRegistry.ResourceStandIn = files;
            (FrameInputs.AreaPtr, FrameInputs.AreaExtent, AlloyRenderer.DbPassScene) = (area, extent, pass);
            (_off, Enabled.V, _snow, SnowStrength.V) = (off, on, snow, strength);
        }
    }

    private static void SnowGroundGone(DbId o)
    {
        int first = SceneDb.ObjPartFirst[o.Index];
        HitGrid.Remove(o.Index);
        (SceneDb.PartKindOf[first], SceneDb.PartMeshDef[first]) = (default, null);
        (SceneDb.HitPartBMin[first], SceneDb.HitPartBMax[first], SceneDb.HitPartTrigger[first]) = (new Vector3(1f), new Vector3(-1f), 0);
        SceneDb.Parts.FreeRange(first);
        SceneDb.Objects.Free(o);
    }

    /// <summary>Walkable ground of <paramref name="surface"/> over the area's whole depth, from one x to another.</summary>
    private static DbId SnowGroundSeat(DbId scene, int surface, float x0, float x1)
    {
        MeshDef ground = SnowGroundQuad(surface, x0, x1, 0f, 20f);
        DbId o = HitTestCheck.Fixture.Obj(scene, "snowwalk", 0, true, ObjFlag.Tile | ObjFlag.Static, ground);
        int p = SceneDb.ObjPartFirst[o.Index];
        (SceneDb.PartKindOf[p], SceneDb.PartMeshDef[p], SceneDb.PartWorld[p]) = (PartKind.Aabb, ground, Matrix4x4.Identity);
        return o;
    }

    /// <summary>A fire at (15, 15), a hand over the ground.</summary>
    private static DbId SnowGroundKindle(DbId scene)
    {
        DbId o = HitTestCheck.Fixture.Obj(scene, "snowfire", 0, true, ObjFlag.Placeable | ObjFlag.Static, SnowGroundQuad(0, 14f, 16f, 14f, 16f));
        NodeDef flame = SceneDb.ObjModel[o.Index]!.Nodes[0];
        flame.Position = new Vector3(15f, 15f, 0.1f);
        flame.Emitter = new EmitterDef { Texture = "FXPA_Flame01" };
        return o;
    }

    private static MeshDef SnowGroundQuad(int surface, float x0, float x1, float y0, float y1) => new()
    {
        Positions = new[] { new Vector3(x0, y0, 0f), new Vector3(x1, y0, 0f), new Vector3(x1, y1, 0f), new Vector3(x0, y1, 0f) },
        Faces = new[] { new FaceDef { V0 = 0, V1 = 1, V2 = 2, Surface = surface }, new FaceDef { V0 = 0, V1 = 2, V2 = 3, Surface = surface } },
        BMin = new Vector3(x0, y0, 0f), BMax = new Vector3(x1, y1, 0f),
    };
}
