using System;
using System.Diagnostics;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The snow terms the lit stage reads past the cover itself (<c>cx_wx_snowmap.glsl</c>): the area's patterns, the
/// map of what the snow lies on, and how it breaks up. The map is worked out by Rust (<c>cx_core::alloy::pass::env::snow_ground</c>)
/// from what every player of the area has alike, a little each frame, and only once there is snow.</summary>
internal static unsafe partial class Weather
{
    private sealed class SnowGroundKnobsState { public Knob<float> Thick = null!, Roads = null!; }
    private static readonly SnowGroundKnobsState _groundKnobs = new();

    /// <summary>Metres of snow at full cover, and how clear of it roads are kept.</summary>
    internal static Knob<float> SnowThick => _groundKnobs.Thick;
    /// <inheritdoc cref="SnowThick"/>
    internal static Knob<float> SnowRoads => _groundKnobs.Roads;

    private static void DeclareSnowGroundKnobs()
    {
        _groundKnobs.Thick = G.Slider("snowthick", "Snow thickness", 0.02f, 0.25f, 0.01f, 0.14f, "m", Tier.ChatOnly,
                             help: "How deep the snow on open ground is once it has fully settled.").AllowServer();
        _groundKnobs.Roads = G.Slider("snowroads", "Clear roads", 0f, 1f, 0.05f, 1f, tier: Tier.ChatOnly,
                             help: "How little snow stays on roads, paths and doorsteps. 1 = the road always shows, 0 = it is as deep in snow as the field beside it.").AllowServer();
    }

    /// <summary>What a frame does of the map, in order.</summary>
    private enum SnowGroundStep : byte { Files, Tiles, Flames, Parts, Objects, Work, Whole, Refused }

    /// <summary>The map of one area while it is gathered, worked out and shown.</summary>
    private sealed class SnowGroundState
    {
        /// <summary>Rust's map; 0 = none.</summary>
        public nint Map;
        /// <summary>The scene it is of, and the scene's tiles and still objects as they were counted when it was begun.</summary>
        public uint Scene;
        public long Layout;
        public SnowGroundStep Step;
        /// <summary>The next tile, part or object to look at.</summary>
        public int At;
        /// <summary>The image holds a map of this scene, lying there; a whole one that it has not is owed to it.</summary>
        public bool Held, Owed;
        public Vector4 Lies;
        /// <summary>Counts the maps the image was given, in whatever area: what went by the last one is done again.</summary>
        public int Sent;
        /// <summary>Faces on their way to Rust, and how many.</summary>
        public readonly CxSnowFace[] Faces = new CxSnowFace[256];
        public int Taken;
        /// <summary>How often the device has refused this map, and the frames until it is asked again.</summary>
        public int Refusals, Wait;
    }

    private static SnowGroundState _ground = new();

    /// <summary>Milliseconds of a frame the map may take: for the first of an area, and for another one behind it.</summary>
    private const double SnowGroundFirstMs = 2.0, SnowGroundLaterMs = 0.5;
    private const int SnowGroundRows = 4;
    /// <summary>How often the device is asked for one map, and the frames between the first refusal and the next ask.</summary>
    private const int SnowGroundAsks = 4, SnowGroundWaitFrames = 30;

    /// <summary>The snow map's origin, its uv per metre and whether it is held.</summary>
    internal static Vector4 SnowMapXf => _ground.Held && _ground.Scene == AlloyRenderer.DbPassScene.Value ? _ground.Lies : default;

    /// <summary>Whether the near snow surface covers the deep snow all round the eye, and the grass standing in it there.</summary>
    internal static bool SnowSheetLive => AlloyRenderer.SnowSheetRoundEye;

    private static void SnowTerms(ref RustAlloyLitTerms t, bool on)
    {
        if (!on) return;
        t.SnowArea = new Vector4(SnowOffset, SnowCrust, SnowWindAngle);
        t.SnowMapXf = SnowMapXf;
        t.SnowForm = new Vector4(SnowClumps, SnowRoadClear, SnowCoverM, SnowSheetLive ? 1f : 0f);
    }

    /// <summary>How strongly disturbed snow breaks into lumps, 0..1; 0 until the lump tile is held.</summary>
    private static float SnowClumps => ClumpHeldVk ? SnowClump.V : 0f;
    /// <summary>Metres of snow at full cover.</summary>
    internal static float SnowCoverM => SnowThick.V;

    /// <summary>Metres of snow standing at <paramref name="x"/>, <paramref name="y"/> under open sky.</summary>
    internal static float SnowStandsM(float x, float y)
        => RustHost.SnowGroundStands(SnowMapXf == default ? 0 : _ground.Map, new Vector2(x, y), SnowShown, SnowCoverM, SnowRoadClear);

    /// <summary>Whether snow lies, or will once the player is placed: the map is under way before they see the ground.</summary>
    private static bool SnowGroundDue => SnowShown > 0f || (SnowTarget > 0f && !_off && Enabled.V && SnowStrength.V > 0f);

    /// <summary>A frame of the map of <paramref name="scene"/>: some of its work while snow is due, and the whole map,
    /// <paramref name="side"/> texels either way, on each frame that the image owes it. <paramref name="holds"/> is false once
    /// the image has lost what it was given.</summary>
    internal static ReadOnlySpan<byte> SnowGroundFrameVk(DbId scene, bool holds, out int side)
    {
        side = 0;
        SnowGroundState g = _ground;
        if (g.Held && !holds) (g.Held, g.Owed) = (false, true);
        if (g.Scene != 0 && g.Scene != scene.Value) { SnowGroundDrop(); g = _ground; }
        if (!SnowGroundDue || !SurfacesVk || scene.IsNull || FrameInputs.AreaExtent.X <= 0f) return default;
        if (g.Scene == 0 || g.Layout != TileBuild.Layout) SnowGroundBegin(g, scene);
        if (g.Step == SnowGroundStep.Refused) return default;
        if (g.Wait > 0) { g.Wait--; return default; }
        // the day turns, or the wind: the same ground under other drifts
        if (g.Step >= SnowGroundStep.Work && SnowGroundLook(g)) (g.Step, g.Owed) = (SnowGroundStep.Work, true);
        long until = Stopwatch.GetTimestamp() + (long)((g.Held ? SnowGroundLaterMs : SnowGroundFirstMs) * 1e-3 * Stopwatch.Frequency);
        while (g.Step < SnowGroundStep.Whole && Stopwatch.GetTimestamp() < until) SnowGroundGoOn(g, scene);
        if (g.Step != SnowGroundStep.Whole || !g.Owed) return default;
        ReadOnlySpan<byte> map = RustHost.SnowGroundPixels(g.Map, out CxSnowShown shown);
        side = (int)shown.Side;
        g.Lies = shown.Lies;
        return map;
    }

    /// <summary>The image has the map it was owed.</summary>
    internal static void SnowGroundHeldVk()
        => (_ground.Held, _ground.Owed, _ground.Sent, _ground.Refusals) = (true, false, _ground.Sent + 1, 0);

    /// <summary>The device refused the map's image: it is asked again a little later, and after the last ask the area's snow
    /// lies evenly.</summary>
    internal static void SnowGroundRefusedVk()
    {
        SnowGroundState g = _ground;
        if (++g.Refusals < SnowGroundAsks)
        {
            (g.Held, g.Owed, g.Wait) = (false, true, SnowGroundWaitFrames * g.Refusals);
            return;
        }
        RustHost.SnowGroundFree(g.Map);
        (g.Map, g.Step, g.Held) = (0, SnowGroundStep.Refused, false);
        _log?.Always("Weather: the map of the ground under the snow was REFUSED -- no roads, drifts or melted rings in this area's snow");
    }

    /// <summary>Lets go of the map, as no area has it.</summary>
    private static void SnowGroundDrop()
    {
        RustHost.SnowGroundFree(_ground.Map);
        _ground = new SnowGroundState { Sent = _ground.Sent };
    }

    private static bool SnowGroundLook(SnowGroundState g)
        => RustHost.SnowGroundLook(g.Map, (SnowSeedA, SnowWindA), (SnowSeedB, SnowWindB), SnowSeedMix, SnowOffset);

    /// <summary>A new map of <paramref name="scene"/> from the first tile on. The image keeps what it holds until it is whole.</summary>
    private static void SnowGroundBegin(SnowGroundState g, DbId scene)
    {
        RustHost.SnowGroundFree(g.Map);
        Vector2 tiles = FrameInputs.AreaExtent / TileBuild.TileSize;
        g.Map = RustHost.SnowGroundNew((int)MathF.Round(tiles.X), (int)MathF.Round(tiles.Y));
        (g.Scene, g.Layout, g.At, g.Owed) = (scene.Value, TileBuild.Layout, 0, true);
        g.Step = g.Map != 0 ? SnowGroundStep.Files : SnowGroundStep.Refused;
    }

    /// <summary>A small piece of what is next.</summary>
    private static void SnowGroundGoOn(SnowGroundState g, DbId scene)
    {
        bool more = g.Step switch
        {
            SnowGroundStep.Files => SnowGroundFiles(g),
            SnowGroundStep.Tiles => SnowGroundTiles(g),
            SnowGroundStep.Flames => SnowGroundFlames(g, scene),
            SnowGroundStep.Parts => SnowGroundParts(g, scene),
            SnowGroundStep.Objects => SnowGroundObjects(g, scene),
            _ => !RustHost.SnowGroundStep(g.Map, SnowGroundRows),
        };
        if (more) return;
        g.At = 0;
        if (++g.Step != SnowGroundStep.Work) return;
        RustHost.SnowGroundClose(g.Map);
        SnowGroundLook(g);
    }
}
