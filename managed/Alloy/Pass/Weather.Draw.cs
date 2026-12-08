using System;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The precipitation field. One instanced attribute-less draw per frame: the instance id hashes to a
/// lattice point in a fall-aligned box, the copy of that point nearest the camera is the one drawn, and the
/// fall phase slides the lattice along the fall axis with <c>mod</c>, so the field wraps for ever and the CPU
/// stages nothing. Roof drips are the same draw with <c>uKind = 3</c>, kept only under a lip.</summary>
internal static unsafe partial class Weather
{
    internal const string ShdWeatherVs = "cx_weather_vs", ShdRainFs = "cx_rain_fs", ShdSnowFs = "cx_snow_fs", ShdWeatherCull = "cx_wx_cull_cs";
    /// <summary>Speed knobs are in m/s; the phase is kept in metres and wrapped at this many box lengths so
    /// the shader's <c>mod</c> never sees a large float, and the per-instance speed steps of 1/8 land on a
    /// box multiple at the wrap (1024/8 = 128 lengths).</summary>
    private const int PhaseWrapLengths = 1024;
    /// <summary>The wobble clock wraps where both wobble frequencies (1.0 and 1.5 rad/s) complete whole turns.</summary>
    private const float WobbleWrap = 400f * MathF.PI;

    internal static Knob<float> DensityScale = null!, FlakeSize = null!, Brightness = null!, Opacity = null!,
                                RainSpeed = null!, SnowSpeed = null!, WindLean = null!, Soft = null!, Drips = null!, Backscatter = null!, SnowAngle = null!,
                                Blur = null!;
    internal static Knob<int> MaxCount = null!, Viz = null!;

    private static bool _failed;

    /// <summary>The most lattice points one draw walks, and so the most records the Vulkan cull keeps for it.</summary>
    internal const int CountCap = 400000;

    /// <summary>The fall-aligned box the lattice wraps in, centred on the camera: room for the whole near tier, whose drops
    /// thin out to none 25 m away (<c>CxWxNearKeep</c>), so its edge never shows and the far veil takes over from there.</summary>
    internal const float Box = 52f;

    /// <summary>The density knob's ceiling, a multiple of the area's own weather.</summary>
    private const float DensityMax = 3f;

    /// <summary>The precipitation program's uniform locations, resolved once per program.</summary>
    internal struct Loc { public int View, Proj, Eye, Centre, Fall, Phase, Time, Box, Size, Kind, Drift, Depth, Tint, Alpha, Soft, Viz, Cover, CoverVp, CoverLayer, CoverSoft, Lit, Back, Count, Slot, FallStep, Screen, Speed, Blur, PxScale; }
    private static double _phase;
    private static float _wobble;
    private static long _ticks;
    private static int _drawn, _count, _drips;
    private static Vector3 _fall;


    private static void DeclareDrawUserKnobs()
    {
        G.Section("Precipitation & ground");
        DensityScale = G.Slider("density", "Rain & snow density", 0f, DensityMax, 0.1f, 1f,
                                help: "Multiplies how heavily rain or snow falls compared to the area's weather setting. Higher creates heavier downpours.")
                        .Ladder(Quality.Weather, 0.5f, 0.8f, 1f, 1.5f).AllowServer();
    }

    private static void DeclareBlurKnob()
    {
        G.Section("Rain & snow");
        Blur = G.Slider("blur", "Rain streak length", 0f, 2f, 0.05f, 1.5f, tier: Tier.Advanced,
                        help: "How much falling raindrops stretch into motion streaks. Higher looks more cinematic; 0 draws round drops.").AllowServer();
    }

    private static void DeclareDripAndDrawChatKnobs()
    {
        G.Section("Rain & snow");
        Drips = G.Slider("drips", "Roof drips", 0f, 1f, 0.05f, 0.25f, tier: Tier.Advanced,
                         help: "Water dripping from roof edges and eaves during rain and while roofs dry out. 0 turns drips off.").AllowServer();
        G.Section("");
        FlakeSize = G.Slider("flake", "Snowflake size", 0.01f, 0.2f, 0.01f, 0.05f, "m", Tier.ChatOnly, help: "Diameter of one flake.").AllowServer();
        Brightness = G.Slider("bright", "Brightness", 0f, 3f, 0.1f, 0.6f, tier: Tier.ChatOnly, help: "Drops and flakes take the light where they fall (sun, shadow, lamps); this scales it.").AllowServer();
        Opacity = G.Slider("opacity", "Rain opacity", 0.02f, 1f, 0.02f, 0.7f, tier: Tier.ChatOnly,
                           help: "How strongly one drop shows: the share of the scene it hides, the sky seen through it and the light it throws.").AllowServer();
        RainSpeed = G.Slider("rainspeed", "Rain speed", 2f, 30f, 0.5f, 12f, "m/s", Tier.ChatOnly).AllowServer();
        SnowSpeed = G.Slider("snowspeed", "Snow speed", 0.2f, 6f, 0.1f, 1.2f, "m/s", Tier.ChatOnly).AllowServer();
        WindLean = G.Slider("windlean", "Wind lean", 0f, 3f, 0.05f, 0.6f, tier: Tier.ChatOnly,
                            help: "How far the area wind tilts the fall. 0 falls straight down.").AllowServer();
        SnowAngle = G.Slider("snowangle", "Snow settle angle", 0f, 45f, 1f, 3f, "°", Tier.ChatOnly,
                             help: "Tilt of the settle direction from vertical, into the wind: how far snow reaches under an eave. Rain settles along its own fall.").AllowServer();
        Backscatter = G.Slider("backscatter", "Flake glow", 0f, 2f, 0.1f, 0.5f, tier: Tier.ChatOnly,
                               help: "A flake between you and a light glows, lit from behind. 0 = off.").AllowServer();
        Soft = G.Slider("soft", "Contact fade", 0f, 20f, 0.5f, 6f, tier: Tier.ChatOnly,
                        help: "How sharply a drop or flake fades where it meets geometry (1/m).").AllowServer();
        MaxCount = G.Slider("count", "count", 500, CountCap, 500, 200000, tier: Tier.ChatOnly)
                    .Ladder(Quality.Weather, 60000, 120000, 200000, 280000).AllowServer();
        Viz = G.Slider("viz", "viz", 0, VizMax, 1, 0, tier: Tier.ChatOnly, help: "1 drop contact fade, 2 exposure on the world, 3 record class (red creature, green object, blue tileset), 4 the wetness map (red wet, green fill, blue standing water; black = not latched), 5 rain impacts by the water they land in (green bare ground, blue standing water), 6 every rain crown by what became of it (green drawn, blue no surface in the cover map, yellow not on a plane, orange too steep, red the frame shows the scene past it)");
    }

    private static void InstallDraw(ExtenderLog log) => InstallCover(log);

    /// <summary>Hysteresis latch for <see cref="CoverDir"/> so minor wind-gust fluctuations do not thrash
    /// cover + shelter + snow-field rebakes every few frames while still reacting to real wind shifts or
    /// <see cref="SnowAngle"/> changes.</summary>
    private sealed class CoverDirState
    {
        public Vector3 SnowDir, RainDir;
        public Vector2 SnowHoriz;
        public float SnowTilt;
        public bool HasSnow, HasRain;
    }
    private static CoverDirState _coverDir = new();
    private const float SnowDirCosTol = 0.9659258f;   // cos 15° horizontal azimuth deadband
    private const float RainDirCosTol = 0.9996573f;   // cos 1.5° fall vector deadband

    private static void ResetCoverDir() { _coverDir.HasSnow = false; _coverDir.HasRain = false; }

    /// <summary>The cover map's bake direction: rain's wind-leaning fall vector, but a fixed small tilt into
    /// the wind while snow falls or lies -- the leaning vector snowed the lee side of every wall and left the
    /// windward roof edge bare. Settled snow sits near where the sky is overhead; the tilt is the reach under
    /// an eave.</summary>
    internal static Vector3 CoverDir
    {
        get
        {
            CoverDirState c = _coverDir;
            if (!(CurrentKind == Kind.Snow || (CurrentKind == Kind.None && _snow > 0f)))
            {
                if (!c.HasRain || Vector3.Dot(_fall, c.RainDir) < RainDirCosTol) { c.RainDir = _fall; c.HasRain = true; }
                return c.RainDir;
            }
            Vector2 h = new(_fall.X, _fall.Y);
            h = h.LengthSquared() < 1e-6f ? Vector2.UnitX : Vector2.Normalize(h);
            float tilt = SnowAngle.V;
            if (!c.HasSnow || MathF.Abs(tilt - c.SnowTilt) > 0.01f || Vector2.Dot(h, c.SnowHoriz) < SnowDirCosTol)
            {
                float a = tilt * MathF.PI / 180f;
                c.SnowHoriz = h; c.SnowTilt = tilt; c.HasSnow = true;
                c.SnowDir = new Vector3(h.X * MathF.Sin(a), h.Y * MathF.Sin(a), -MathF.Cos(a));
            }
            return c.SnowDir;
        }
    }

    private static void Tick(Vector2 wind)
    {
        long now = Stopwatch.GetTimestamp();
        float dt = _ticks == 0 ? 0f : MathF.Min((float)(now - _ticks) / Stopwatch.Frequency, 0.1f);
        _ticks = now;
        Vector3 f = new(wind.X * WindLean.V, wind.Y * WindLean.V, -1f);
        _fall = Vector3.Normalize(f);
        float speed = CurrentKind == Kind.Snow ? SnowSpeed.V : RainSpeed.V;
        double wrap = PhaseWrap;
        _phase = (_phase + dt * speed) % wrap;
        _wobble = (_wobble + dt) % WobbleWrap;
        SplashTick(dt);
    }

    /// <summary>Metres the field has fallen at speed 1, wrapped at <see cref="PhaseWrap"/>.</summary>
    internal static double Phase => _phase;

    /// <summary>Where <see cref="Phase"/> wraps.</summary>
    internal static double PhaseWrap => Box * PhaseWrapLengths;

    /// <summary>How the field reaches the rasteriser: a compute cull feeding an indirect draw, or task and mesh stages
    /// that cull and emit in one draw.</summary>
    internal enum WxPath : byte { Compute, Mesh }

    /// <summary>Where the precipitation draws: the scene, or out of the history a temporal resolve keeps.</summary>
    internal enum Site : byte { Scene, AfterUpscale, AfterTaa }

    /// <summary>Where the fall, the drips and the crowns draw under <paramref name="fsr"/> or <paramref name="taa"/>: after
    /// the resolve that would otherwise smear them over the ground, or in the scene when neither runs.</summary>
    internal static Site DrawsWhere(bool fsr, bool taa) => fsr ? Site.AfterUpscale : taa ? Site.AfterTaa : Site.Scene;

    /// <summary>Whether the frame records rain's own motion: only when TAA resolves a frame the rain was drawn into, which
    /// is the session its after-the-resolve pipeline was refused (<paramref name="late"/> false).</summary>
    internal static bool MotionWanted(bool fsr, bool taa, bool late) => taa && !fsr && !late;

    internal static void ContextLost() => MapLost();
    internal static void ResetPeriod() => _drawn = 0;
    internal static string Stats() => _off ? "weather unavailable" : !Enabled.V ? "weather off"
        : $"weather {CurrentKind} {Density * 100f:F0}% {_count} lattice points{AlloyRenderer.VkWxKept()}, {_drips} drips{SplashStats()}{CoverStats()}{SurfaceStats()}{MapStats()}{ShelterStats()}{StormStats()}, record writes since arming {AlloyRenderer.RecCreature} creature / {AlloyRenderer.RecObject} object / {AlloyRenderer.RecTile} tile";
    private static string DescribeDraw() => $" fall ({_fall.X:F2} {_fall.Y:F2} {_fall.Z:F2}) count {_count} drips {_drips}{SplashStats()}{CoverStats()}";

    /// <summary>One instanced quad per drop or flake the cull kept, read from its record by instance: the vertex
    /// stage only turns the quad to the camera. <c>uLit = 0</c> falls back to the flat area terms.</summary>
    internal static string WeatherVs => ShaderSource.Get("cx_wx_v.glsl");
    /// <summary>The cull stage: every position a function of the lattice id, the camera and the fall phase, so a hak
    /// override can reshape the field but never grow a buffer; each drop tested against the cover map and lit once.</summary>
    internal static string WeatherCull => ShaderSource.Get(ShdWeatherCull + ".glsl");

    /// <summary>A rain drop: a water bead (cx_wx_drop), faded where it meets geometry.
    /// Linear, alpha over. <c>/weather viz 1</c> paints the contact fade alone. The colour is the vertex stage's light times the brightness scalar.</summary>
    internal static string RainFs => ShaderSource.Get("cx_rain_f.glsl");

    /// <summary>The velocity stage: a drop's or flake's own fall, written in its core and nowhere on its edge.</summary>
    internal static string MotionFs => ShaderSource.Get("cx_wx_mot_f.glsl");

    /// <summary>A snowflake: a soft white disc, faded where it meets geometry. Linear, alpha over.</summary>
    internal static string SnowFs => ShaderSource.Get("cx_snow_f.glsl");
}
