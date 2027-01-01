using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18TrackTagUnpacked
{
    public int Tx, Ty;
    public byte Kind, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18TrackRowSpanOut
{
    public int Y0, H0, Y1, H1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18PushBounds
{
    public byte Valid, _p0, _p1, _p2;
    public int X0, Y0, X1, Y1;
}

/// <summary><c>GrassPatchSpan</c>: a visible grass patch's blades and material, and the eye's distances to its nearest
/// and farthest points.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GrassPatchSpan
{
    public int Blades, Mat;
    public float Near, Far;
}

/// <summary><c>GrassCells</c>: the odds of a material's four atlas cells, and the bits of those drawn as blades.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GrassCells
{
    public Vector4 Prob;
    public uint BladeBits;
}

/// <summary><c>GrassPlanTerms</c>: the ladder, the detailed-blade radius, the share gone under snow, and how many times the
/// ladder's keep a tuft stands by.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GrassPlanTerms
{
    public float Lod, LodMin, BladeLod, SnowThin, TuftKeep;
}

/// <summary><c>GrassTerrain</c>: where the map of the ground's colour lies, its side and how far up it reaches, the frame it was
/// drawn at and how often since the area came up; <c>Draws</c> 0 is none.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GrassTerrain
{
    public Vector3 At;
    public float Side, Deep;
    public int Frame, Draws;
}

/// <summary><c>GrassRegions</c>: the full-density radius the regions fit under, the two blade regions, the cards' sum, and
/// whether the radius was pulled in.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GrassRegions
{
    public float Lod;
    public int Near, Far, Cards;
    public uint Fitted;
}

/// <summary><c>GroundFoot</c>: the world XY box of the vertices an object stands on; <c>Count</c> 0 is empty.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GroundFoot
{
    public float MinX, MinY, MaxX, MaxY;
    public uint Count;
    internal static RustP18GroundFoot Empty => new() { MinX = float.MaxValue, MinY = float.MaxValue, MaxX = float.MinValue, MaxY = float.MinValue };
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18RecSpan
{
    public int At, Len;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18PartGroupDesc
{
    public int First, Count, Cls, FirstEmitter;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StormStrokeDef
{
    public float Start, Peak, FlashTau, BoltTau;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StormSegRec
{
    public Vector4 PosWidthA, PosWidthB, Meta;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StormEvalIn
{
    public float Strength, StormMood, StormFlash, StrikeAge, StrikeDuration, StrikeDistance;
    public Vector3 TintLinear;
    public byte StrikeActive, StrikeIsSheet, IsSnow, HasTint;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StormEvalOut
{
    public float SunDim, FlashIntensity, BoltIntensity, SkyFlashIntensity, AfterglowShare;
    public Vector3 AmbientTint, FogTint, FlashColor, FlashTailColor, FlashAmbient, FlashDiffuse, FlashFog;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StormPaletteOut
{
    public Vector3 Peak, Tail;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StormColorParsed
{
    public byte Valid, _p0, _p1, _p2;
    public Vector3 Linear;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18CoverDirState
{
    public Vector3 SnowDir, RainDir;
    public Vector2 SnowHoriz;
    public float SnowTilt;
    public byte HasSnow, HasRain, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18WeatherPhaseOut
{
    public double Phase;
    public float Wobble;
    public uint _pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18SurfaceIntegrators
{
    public float Wet, Snow, Puddle;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18MapFitOut
{
    public int Size;
    public float Tpm;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18SplashVelState
{
    public Vector2 Vel, WasC;
    public float WasT;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18PrintShape
{
    public float ToeAt, ToeLen, ToeWide, HeelAt, HeelLen, HeelWide;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18TrackTexel
{
    public float Depth, Stamp, Tag, FootZ;
}

/// <summary>The clocks prints fade by: seconds now and the share soft ground fills in a second, and lying snow's own
/// clock, which runs as fresh snow falls.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18TrackClock
{
    public float Now, Rate, SnowFill;
}

/// <summary>One foot coming down in lying weather snow.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18SnowFoot
{
    public Vector2 At, Heading, Focus;
    public float Reach, FootZ;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18FootPod
{
    public float Along, Across, Low, Len, Wide;
    public byte Down, RigSide, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18ClosestTriOut
{
    public float D2, Z;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18PartBasisOut
{
    public Vector3 Fwd;
    public Vector4 Q;
    public Vector3 AxisY, AxisX;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18PartFrameOut
{
    public int NextFrame;
    public float NextFrameTime, U0, U1, V0, V1;
    public byte Advanced, _p0, _p1, _p2;
}

/// <summary>A flipbook's next frame (<c>PartNextCell</c>): the share of it shown, and its cell's lower corner in two 16-bit
/// lanes.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP18PartNextCell
{
    public float Mix;
    public uint Uv;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18PartTintModeOut
{
    public byte CpuTinted, _p0, _p1, _p2;
    public float LitCentreW;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18GrassAtlasCell
{
    public byte Blade, _p0, _p1, _p2;
    public Vector3 Root, Mid, Tip;
    public float Height;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18TriHitOut
{
    public byte Hit, _p0, _p1, _p2;
    public float Z;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18BeamDirOut
{
    public byte Valid, _p0, _p1, _p2;
    public Vector3 Dir;
}

/// <summary>Phase 18 Slice 5 (<c>alloy_pass_env</c>) thin P/Invoke bridge for Weather, Particles, GrassField, Halos, and Beams.</summary>
public static unsafe partial class RustHost
{
    // =========================================================================
    // 1. Weather & Storm
    // =========================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_weather_kind_of(byte* kindsPtr, nuint kindsLen, byte row);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_weather_parse_row_list(
        byte* rawPtr, nuint rawLen, byte kind, byte* kindsPtr, nuint kindsLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_weather_draws_where(byte fsr, byte taa);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_weather_motion_wanted(byte fsr, byte taa, byte late);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_weather_edge_taps_clamp(int taps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_weather_clamp_density_pct(float rawPct);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_weather_veil_share(byte active, byte kind, float density, float densityScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_weather_compute_fall(Vector2* wind, float windLean, Vector3* outFall);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_weather_step_phase(
        double phase, float wobble, float dt, float speed, RustP18WeatherPhaseOut* outPhase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_weather_cover_dir_update(
        byte isSnow, Vector3* fall, float snowAngleDeg, RustP18CoverDirState* state, Vector3* outDir);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_weather_shelter_params(
        float coverRange, float coverSoft, float edgeBreak, Vector4* outParams);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_storm_effective_chance(int overrideChance, byte areaChance);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p18_pass_env_storm_next_u32(uint rng);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_storm_step_strength(
        float strength, byte active, float density, int chance, float dt, byte instantArrive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_storm_is_chromatic(Vector3* disp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_storm_derive_palette(
        byte hasTint, Vector3* tintLinear, byte snow, RustP18StormPaletteOut* outPal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_storm_try_parse_color(
        byte* rawPtr, nuint rawLen, RustP18StormColorParsed* outColor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_storm_evaluate_lighting(
        RustP18StormEvalIn* input, RustP18StormStrokeDef* strokesPtr, nuint strokesLen, RustP18StormEvalOut* outEval);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p18_pass_env_storm_build_forked_bolt(
        uint* rng, Vector3* top, Vector3* bottom, float dist, RustP18StormSegRec* segsPtr, nuint segsCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p18_pass_env_storm_build_cloud_crawler(
        uint* rng, Vector3* p0, Vector3* p1, float dist, RustP18StormSegRec* segsPtr, nuint segsCap);

    internal static byte P18EnvWeatherKindOf(ReadOnlySpan<byte> kinds, byte row)
    {
        fixed (byte* p = kinds)
            return cxrs_p18_pass_env_weather_kind_of(p, (nuint)kinds.Length, row);
    }

    internal static void P18EnvWeatherParseRowList(string? raw, byte kind, Span<byte> kinds)
    {
        if (string.IsNullOrWhiteSpace(raw) || kinds.Length < 32) return;
        Span<byte> stack = stackalloc byte[256];
        int bc = Encoding.UTF8.GetByteCount(raw);
        if (bc <= stack.Length)
        {
            int n = Encoding.UTF8.GetBytes(raw, stack);
            fixed (byte* rp = stack)
            fixed (byte* kp = kinds)
                cxrs_p18_pass_env_weather_parse_row_list(rp, (nuint)n, kind, kp, (nuint)kinds.Length);
            return;
        }
        byte[] heap = Encoding.UTF8.GetBytes(raw);
        fixed (byte* rp = heap)
        fixed (byte* kp = kinds)
            cxrs_p18_pass_env_weather_parse_row_list(rp, (nuint)heap.Length, kind, kp, (nuint)kinds.Length);
    }

    internal static byte P18EnvWeatherDrawsWhere(bool fsr, bool taa)
        => cxrs_p18_pass_env_weather_draws_where(fsr ? (byte)1 : (byte)0, taa ? (byte)1 : (byte)0);

    internal static bool P18EnvWeatherMotionWanted(bool fsr, bool taa, bool late)
        => cxrs_p18_pass_env_weather_motion_wanted(fsr ? (byte)1 : (byte)0, taa ? (byte)1 : (byte)0, late ? (byte)1 : (byte)0) != 0;

    internal static int P18EnvWeatherEdgeTapsClamp(int taps)
        => cxrs_p18_pass_env_weather_edge_taps_clamp(taps);

    internal static float P18EnvWeatherClampDensityPct(float rawPct)
        => cxrs_p18_pass_env_weather_clamp_density_pct(rawPct);

    internal static float P18EnvWeatherVeilShare(bool active, byte kind, float density, float densityScale)
        => cxrs_p18_pass_env_weather_veil_share(active ? (byte)1 : (byte)0, kind, density, densityScale);

    internal static Vector3 P18EnvWeatherComputeFall(Vector2 wind, float windLean)
    {
        Vector3 res = default;
        cxrs_p18_pass_env_weather_compute_fall(&wind, windLean, &res);
        return res;
    }

    internal static RustP18WeatherPhaseOut P18EnvWeatherStepPhase(double phase, float wobble, float dt, float speed)
    {
        RustP18WeatherPhaseOut res = default;
        cxrs_p18_pass_env_weather_step_phase(phase, wobble, dt, speed, &res);
        return res;
    }

    internal static Vector3 P18EnvWeatherCoverDirUpdate(bool isSnow, Vector3 fall, float snowAngleDeg, ref RustP18CoverDirState state)
    {
        Vector3 dir = default;
        fixed (RustP18CoverDirState* sp = &state)
            cxrs_p18_pass_env_weather_cover_dir_update(isSnow ? (byte)1 : (byte)0, &fall, snowAngleDeg, sp, &dir);
        return dir;
    }

    internal static Vector4 P18EnvWeatherShelterParams(float coverRange, float coverSoft, float edgeBreak)
    {
        Vector4 res = default;
        cxrs_p18_pass_env_weather_shelter_params(coverRange, coverSoft, edgeBreak, &res);
        return res;
    }

    internal static int P18EnvStormEffectiveChance(int overrideChance, byte areaChance)
        => cxrs_p18_pass_env_storm_effective_chance(overrideChance, areaChance);

    internal static uint P18EnvStormNextU32(uint rng)
        => cxrs_p18_pass_env_storm_next_u32(rng);

    internal static float P18EnvStormStepStrength(float strength, bool active, float density, int chance, float dt, bool instantArrive)
        => cxrs_p18_pass_env_storm_step_strength(strength, active ? (byte)1 : (byte)0, density, chance, dt, instantArrive ? (byte)1 : (byte)0);

    internal static bool P18EnvStormIsChromatic(Vector3 disp)
        => cxrs_p18_pass_env_storm_is_chromatic(&disp) != 0;

    internal static RustP18StormPaletteOut P18EnvStormDerivePalette(bool hasTint, Vector3 tintLinear, bool snow)
    {
        RustP18StormPaletteOut pal = default;
        cxrs_p18_pass_env_storm_derive_palette(hasTint ? (byte)1 : (byte)0, &tintLinear, snow ? (byte)1 : (byte)0, &pal);
        return pal;
    }

    internal static bool P18EnvStormTryParseColor(string? raw, out Vector3 linear)
    {
        linear = default;
        if (string.IsNullOrWhiteSpace(raw)) return false;
        RustP18StormColorParsed parsed = default;
        Span<byte> stack = stackalloc byte[128];
        int bc = Encoding.UTF8.GetByteCount(raw);
        if (bc <= stack.Length)
        {
            int n = Encoding.UTF8.GetBytes(raw, stack);
            fixed (byte* rp = stack)
                cxrs_p18_pass_env_storm_try_parse_color(rp, (nuint)n, &parsed);
        }
        else
        {
            byte[] heap = Encoding.UTF8.GetBytes(raw);
            fixed (byte* rp = heap)
                cxrs_p18_pass_env_storm_try_parse_color(rp, (nuint)heap.Length, &parsed);
        }
        if (parsed.Valid == 0) return false;
        linear = parsed.Linear;
        return true;
    }

    internal static RustP18StormEvalOut P18EnvStormEvaluateLighting(
        in RustP18StormEvalIn input, ReadOnlySpan<RustP18StormStrokeDef> strokes)
    {
        RustP18StormEvalIn copy = input;
        RustP18StormEvalOut res = default;
        fixed (RustP18StormStrokeDef* sp = strokes)
            cxrs_p18_pass_env_storm_evaluate_lighting(&copy, sp, (nuint)strokes.Length, &res);
        return res;
    }

    internal static int P18EnvStormBuildForkedBolt(
        ref uint rng, Vector3 top, Vector3 bottom, float dist, Span<RustP18StormSegRec> segs)
    {
        uint r = rng;
        nuint n;
        fixed (RustP18StormSegRec* sp = segs)
            n = cxrs_p18_pass_env_storm_build_forked_bolt(&r, &top, &bottom, dist, sp, (nuint)segs.Length);
        rng = r;
        return (int)n;
    }

    internal static int P18EnvStormBuildCloudCrawler(
        ref uint rng, Vector3 p0, Vector3 p1, float dist, Span<RustP18StormSegRec> segs)
    {
        uint r = rng;
        nuint n;
        fixed (RustP18StormSegRec* sp = segs)
            n = cxrs_p18_pass_env_storm_build_cloud_crawler(&r, &p0, &p1, dist, sp, (nuint)segs.Length);
        rng = r;
        return (int)n;
    }

    // =========================================================================
    // 2. Weather Surface, Map, Splash, WetStep, Tracks & Feet
    // =========================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_surface_tick_step(
        RustP18SurfaceIntegrators* cur, float dt, byte rain, float density,
        float accumSec, float drySec, float meltSec, float puddleThresh,
        float snowCover, byte snowLies, byte snowTold, RustP18SurfaceIntegrators* outNext);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_map_fit(Vector2* extent, float texelsPerMetre, RustP18MapFitOut* outFit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_map_soak_factor(float lum, float k);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_splash_wanted(
        float impacts, byte isRain, float density, int maxCount, float densityScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_splash_tick(float splashT, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_splash_velocity_step(
        RustP18SplashVelState* state, Vector2* centre, float splashT, Vector2* outVel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_track_floor_div(int g);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_track_pack_tag_f32(int tx, int ty, byte kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_track_unpack_tag_f32(float tagFloat, RustP18TrackTagUnpacked* outTag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_track_row_spans(int lo, int hi, byte all, int size, RustP18TrackRowSpanOut* outSpans);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_track_print_depth(
        Vector2* rel, Vector2* heading, RustP18PrintShape* shape);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_track_texel_shows(
        RustP18TrackTexel* texel, int tx, int ty, float worldZ, RustP18TrackClock* clock);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_track_stamp_texel(
        RustP18TrackTexel* texelsPtr, nuint texelsLen, int gx, int gy,
        float depth, RustP18TrackClock* clock, Vector2* focus, float footZ, byte kind, int* lo, int* hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_track_print_shape(
        RustP18TrackTexel* texelsPtr, nuint texelsLen, Vector2* at, Vector2* heading,
        RustP18TrackClock* clock, Vector2* focus, RustP18PrintShape* shape, float footZ, byte kind, int* lo, int* hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern double cxrs_p18_pass_env_track_snow_fill(
        double fill, float last, float cover, float falling, float dt, float fillSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p18_pass_env_track_press_snow_shape(
        RustP18TrackTexel* texelsPtr, nuint texelsLen, RustP18SnowFoot* foot, RustP18PrintShape* shape,
        RustP18TrackClock* clock, int* lo, int* hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p18_pass_env_track_press_snow_grid(
        RustP18TrackTexel* texelsPtr, nuint texelsLen, RustP18SnowFoot* foot, int gx0, int gy0, int w, int h,
        float* gridPtr, nuint gridLen, RustP18TrackClock* clock, int* lo, int* hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_env_track_foot_live(
        Vector4* ringPtr, nuint ringLen, float now, byte footSplashOn, Vector4* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_env_foot_ring_next(nuint cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_env_foot_side_bucket(uint id);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_wet_step_grounded(int ownType, int appType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_wet_step_row(int ownType, int appType, byte soft);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_wet_step_group(int size, byte isPlayer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_wet_step_choose(
        byte open, int surface, byte snowOn, byte snowAbove, byte wetOn, byte wetAbove);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_track_stock_surface_kind(int surface);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_track_classify_surface_text(
        byte* labelPtr, nuint labelLen, byte* namePtr, nuint nameLen, byte* soundPtr, nuint soundLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_track_resolve_print_kind(
        byte weatherSnow, byte surfKind, byte mtrOverride);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_feet_plant(
        RustP18FootPod* feetPtr, nuint feetLen, float centre, float ground);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_feet_closest_point_on_tri_2d(
        float px, float py, Vector3* a, Vector3* b, Vector3* c, RustP18ClosestTriOut* outTri);

    internal static RustP18SurfaceIntegrators P18EnvSurfaceTickStep(
        RustP18SurfaceIntegrators cur, float dt, bool rain, float density,
        float accumSec, float drySec, float puddleThresh, in RustSnowAreaNow snow)
    {
        RustP18SurfaceIntegrators next = default;
        cxrs_p18_pass_env_surface_tick_step(
            &cur, dt, rain ? (byte)1 : (byte)0, density, accumSec, drySec, snow.MeltSec, puddleThresh,
            snow.Cover, snow.Lies, snow.Told, &next);
        return next;
    }

    internal static RustP18MapFitOut P18EnvMapFit(Vector2 extent, float texelsPerMetre)
    {
        RustP18MapFitOut fit = default;
        cxrs_p18_pass_env_map_fit(&extent, texelsPerMetre, &fit);
        return fit;
    }

    internal static float P18EnvMapSoakFactor(float lum, float k)
        => cxrs_p18_pass_env_map_soak_factor(lum, k);

    internal static int P18EnvSplashWanted(float impacts, bool isRain, float density, int maxCount, float densityScale)
        => cxrs_p18_pass_env_splash_wanted(impacts, isRain ? (byte)1 : (byte)0, density, maxCount, densityScale);

    internal static float P18EnvSplashTick(float splashT, float dt)
        => cxrs_p18_pass_env_splash_tick(splashT, dt);

    internal static Vector2 P18EnvSplashVelocityStep(ref RustP18SplashVelState state, Vector2 centre, float splashT)
    {
        Vector2 vel = default;
        fixed (RustP18SplashVelState* sp = &state)
            cxrs_p18_pass_env_splash_velocity_step(sp, &centre, splashT, &vel);
        return vel;
    }

    internal static int P18EnvTrackFloorDiv(int g)
        => cxrs_p18_pass_env_track_floor_div(g);

    internal static float P18EnvTrackPackTagF32(int tx, int ty, byte kind)
        => cxrs_p18_pass_env_track_pack_tag_f32(tx, ty, kind);

    internal static RustP18TrackTagUnpacked P18EnvTrackUnpackTagF32(float tagFloat)
    {
        RustP18TrackTagUnpacked res = default;
        cxrs_p18_pass_env_track_unpack_tag_f32(tagFloat, &res);
        return res;
    }

    internal static RustP18TrackRowSpanOut P18EnvTrackRowSpans(int lo, int hi, bool all, int size)
    {
        RustP18TrackRowSpanOut res = default;
        cxrs_p18_pass_env_track_row_spans(lo, hi, all ? (byte)1 : (byte)0, size, &res);
        return res;
    }

    internal static float P18EnvTrackPrintDepth(Vector2 rel, Vector2 heading, in RustP18PrintShape shape)
    {
        RustP18PrintShape s = shape;
        return cxrs_p18_pass_env_track_print_depth(&rel, &heading, &s);
    }

    internal static float P18EnvTrackTexelShows(in RustP18TrackTexel texel, int tx, int ty, float worldZ, RustP18TrackClock clock)
    {
        RustP18TrackTexel copy = texel;
        return cxrs_p18_pass_env_track_texel_shows(&copy, tx, ty, worldZ, &clock);
    }

    /// <summary>Lying snow's fill clock a frame on: <paramref name="last"/> is its latest print, <paramref name="cover"/> the
    /// snow lying and <paramref name="falling"/> the density of the snow coming down.</summary>
    internal static double P18EnvTrackSnowFill(double fill, float last, float cover, float falling, float dt, float fillSec)
        => cxrs_p18_pass_env_track_snow_fill(fill, last, cover, falling, dt, fillSec);

    /// <summary>Presses a foot of outline <paramref name="shape"/> into lying snow: its print, the trough trodden round it
    /// and the loose snow beside them. Returns the metres round it anything changed in, 0 for nothing.</summary>
    internal static float P18EnvTrackPressSnow(
        Span<RustP18TrackTexel> texels, RustP18SnowFoot foot, in RustP18PrintShape shape, RustP18TrackClock clock, ref int lo, ref int hi)
    {
        RustP18PrintShape s = shape;
        int l = lo, h = hi;
        float reach;
        fixed (RustP18TrackTexel* tp = texels)
            reach = cxrs_p18_pass_env_track_press_snow_shape(tp, (nuint)texels.Length, &foot, &s, &clock, &l, &h);
        lo = l;
        hi = h;
        return reach;
    }

    /// <summary>As the other, for a foot drawn as a grid of depths whose corner is texel (<paramref name="gx0"/>, <paramref name="gy0"/>).</summary>
    internal static float P18EnvTrackPressSnow(
        Span<RustP18TrackTexel> texels, RustP18SnowFoot foot, int gx0, int gy0, int w, int h, ReadOnlySpan<float> grid,
        RustP18TrackClock clock, ref int lo, ref int hi)
    {
        int l = lo, u = hi;
        float reach;
        fixed (RustP18TrackTexel* tp = texels)
        fixed (float* gp = grid)
            reach = cxrs_p18_pass_env_track_press_snow_grid(tp, (nuint)texels.Length, &foot, gx0, gy0, w, h, gp, (nuint)grid.Length, &clock, &l, &u);
        lo = l;
        hi = u;
        return reach;
    }

    internal static bool P18EnvTrackStampTexel(
        Span<RustP18TrackTexel> texels, int gx, int gy, float depth, RustP18TrackClock clock,
        Vector2 focus, float footZ, byte kind, ref int lo, ref int hi)
    {
        int l = lo, h = hi;
        byte ok;
        fixed (RustP18TrackTexel* tp = texels)
            ok = cxrs_p18_pass_env_track_stamp_texel(tp, (nuint)texels.Length, gx, gy, depth, &clock, &focus, footZ, kind, &l, &h);
        lo = l;
        hi = h;
        return ok != 0;
    }

    internal static void P18EnvTrackPrintShape(
        Span<RustP18TrackTexel> texels, Vector2 at, Vector2 heading, RustP18TrackClock clock,
        Vector2 focus, in RustP18PrintShape shape, float footZ, byte kind, ref int lo, ref int hi)
    {
        RustP18PrintShape s = shape;
        int l = lo, h = hi;
        fixed (RustP18TrackTexel* tp = texels)
            cxrs_p18_pass_env_track_print_shape(tp, (nuint)texels.Length, &at, &heading, &clock, &focus, &s, footZ, kind, &l, &h);
        lo = l;
        hi = h;
    }

    internal static int P18EnvTrackFootLive(ReadOnlySpan<Vector4> ring, float now, bool footSplashOn, Span<Vector4> outLive)
    {
        fixed (Vector4* rp = ring)
        fixed (Vector4* op = outLive)
            return (int)cxrs_p18_pass_env_track_foot_live(
                rp, (nuint)ring.Length, now, footSplashOn ? (byte)1 : (byte)0, op, (nuint)outLive.Length);
    }

    internal static int P18EnvFootRingNext(int cur)
        => (int)cxrs_p18_pass_env_foot_ring_next(cur >= 0 ? (nuint)cur : 0);

    internal static int P18EnvFootSideBucket(uint id)
        => (int)cxrs_p18_pass_env_foot_side_bucket(id);

    internal static bool P18EnvWetStepGrounded(int ownType, int appType)
        => cxrs_p18_pass_env_wet_step_grounded(ownType, appType) != 0;

    internal static int P18EnvWetStepRow(int ownType, int appType, bool soft)
        => cxrs_p18_pass_env_wet_step_row(ownType, appType, soft ? (byte)1 : (byte)0);

    internal static byte P18EnvWetStepGroup(int size, bool isPlayer)
        => cxrs_p18_pass_env_wet_step_group(size, isPlayer ? (byte)1 : (byte)0);

    internal static byte P18EnvWetStepChoose(bool open, int surface, bool snowOn, bool snowAbove, bool wetOn, bool wetAbove)
        => cxrs_p18_pass_env_wet_step_choose(
            open ? (byte)1 : (byte)0, surface,
            snowOn ? (byte)1 : (byte)0, snowAbove ? (byte)1 : (byte)0,
            wetOn ? (byte)1 : (byte)0, wetAbove ? (byte)1 : (byte)0);

    internal static byte P18EnvTrackStockSurfaceKind(int surface)
        => cxrs_p18_pass_env_track_stock_surface_kind(surface);

    internal static byte P18EnvTrackClassifySurfaceText(ReadOnlySpan<char> label, ReadOnlySpan<char> name, ReadOnlySpan<char> sound)
    {
        Span<byte> lb = stackalloc byte[128];
        Span<byte> nb = stackalloc byte[128];
        Span<byte> sb = stackalloc byte[32];
        byte[]? lbHeap = null, nbHeap = null, sbHeap = null;
        int nl = EncodeUtf8(label, lb, out lbHeap);
        int nn = EncodeUtf8(name, nb, out nbHeap);
        int ns = EncodeUtf8(sound, sb, out sbHeap);
        ReadOnlySpan<byte> lSpan = lbHeap != null ? lbHeap : lb[..nl];
        ReadOnlySpan<byte> nSpan = nbHeap != null ? nbHeap : nb[..nn];
        ReadOnlySpan<byte> sSpan = sbHeap != null ? sbHeap : sb[..ns];
        fixed (byte* lp = lSpan)
        fixed (byte* np = nSpan)
        fixed (byte* sp = sSpan)
            return cxrs_p18_pass_env_track_classify_surface_text(
                lp, (nuint)lSpan.Length, np, (nuint)nSpan.Length, sp, (nuint)sSpan.Length);

        static int EncodeUtf8(ReadOnlySpan<char> src, Span<byte> dst, out byte[]? heap)
        {
            heap = null;
            if (src.IsEmpty) return 0;
            int bc = Encoding.UTF8.GetByteCount(src);
            if (bc <= dst.Length) return Encoding.UTF8.GetBytes(src, dst);
            heap = new byte[bc];
            Encoding.UTF8.GetBytes(src, heap);
            return bc;
        }
    }

    internal static byte P18EnvTrackResolvePrintKind(bool weatherSnow, byte surfKind, byte mtrOverride)
        => cxrs_p18_pass_env_track_resolve_print_kind(weatherSnow ? (byte)1 : (byte)0, surfKind, mtrOverride);

    internal static bool P18EnvFeetPlant(Span<RustP18FootPod> feet, float centre, float ground)
    {
        fixed (RustP18FootPod* fp = feet)
            return cxrs_p18_pass_env_feet_plant(fp, (nuint)feet.Length, centre, ground) != 0;
    }

    internal static RustP18ClosestTriOut P18EnvFeetClosestPointOnTri2D(float px, float py, Vector3 a, Vector3 b, Vector3 c)
    {
        RustP18ClosestTriOut res = default;
        cxrs_p18_pass_env_feet_closest_point_on_tri_2d(px, py, &a, &b, &c, &res);
        return res;
    }

    // =========================================================================
    // 3. Particles
    // =========================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_part_blend_class(int blend);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_will_sort(int cls, int parts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_part_softness_for(byte splat, int renderType, float sMax);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_part_emissive_clamp(float raw);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_part_effective_count(int partCount, int renderType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_part_next_buf_cap(int current, long need);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_resolve_tint_mode(
        byte drawsLit, byte isTinted, RustP18PartTintModeOut* outMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_prev_centre(
        byte fresh, Vector3* held, Vector3* centre, Vector3* outCentre);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_part_rsqrt(float x);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_norm3(Vector3* v, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_axis_x(float w, float x, float y, float z, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_axis_z(float w, float x, float y, float z, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_qmul(Vector4* a, Vector4* b, Vector4* outQ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_basis(Vector4* camXyzw, RustP18PartBasisOut* outBasis);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_uv_frame(
        int curFrame, float curFrameTime, float age, float period, float frameStart, float frameEnd,
        int gx, int gy, byte guard, RustP18PartFrameOut* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern RustP18PartNextCell cxrs_p18_pass_env_part_next_cell(
        int curFrame, float frameTime, float age, float life, float period, float frameStart, float frameEnd,
        int gx, int gy, byte guard);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_tint_as_stored(Vector3* linear, Vector3* outDisp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_tint_accumulate_light(
        Vector3* origin, Vector4* pr, Vector3* col, Vector3* acc);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_part_tint_clamp_cell(float v, float min, float invCell);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_part_take_rec_span(
        RustP18RecSpan* freePtr, nuint freeCap, nuint* freeN, int recTop, int want);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_part_return_rec_span(
        RustP18RecSpan* freePtr, nuint freeCap, nuint* freeN, int* recTop, int at, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_part_group_emitters(
        int* sClsPtr, ulong* sTexPtr, int* sCullPtr, uint* sEmisBitsPtr, byte* sDbPtr,
        nuint n, byte batch, nuint maxGroups,
        byte* takenPtr, int* drawOrderPtr, RustP18PartGroupDesc* groupsPtr,
        nuint* outGroupCount, nuint* outDrawCount);

    internal static int P18EnvPartBlendClass(int blend) => cxrs_p18_pass_env_part_blend_class(blend);

    internal static bool P18EnvPartWillSort(int cls, int parts) => cxrs_p18_pass_env_part_will_sort(cls, parts) != 0;

    internal static float P18EnvPartSoftnessFor(bool splat, int renderType, float sMax)
        => cxrs_p18_pass_env_part_softness_for(splat ? (byte)1 : (byte)0, renderType, sMax);

    internal static float P18EnvPartEmissiveClamp(float raw)
        => cxrs_p18_pass_env_part_emissive_clamp(raw);

    internal static int P18EnvPartEffectiveCount(int partCount, int renderType)
        => cxrs_p18_pass_env_part_effective_count(partCount, renderType);

    internal static int P18EnvPartNextBufCap(int current, long need)
        => cxrs_p18_pass_env_part_next_buf_cap(current, need);

    internal static RustP18PartTintModeOut P18EnvPartResolveTintMode(bool drawsLit, bool isTinted)
    {
        RustP18PartTintModeOut res = default;
        cxrs_p18_pass_env_part_resolve_tint_mode(drawsLit ? (byte)1 : (byte)0, isTinted ? (byte)1 : (byte)0, &res);
        return res;
    }

    internal static Vector3 P18EnvPartPrevCentre(bool fresh, Vector3 held, Vector3 centre)
    {
        Vector3 res = default;
        cxrs_p18_pass_env_part_prev_centre(fresh ? (byte)1 : (byte)0, &held, &centre, &res);
        return res;
    }

    internal static float P18EnvPartRsqrt(float x) => cxrs_p18_pass_env_part_rsqrt(x);

    internal static Vector3 P18EnvPartNorm3(Vector3 v)
    {
        Vector3 res = default;
        cxrs_p18_pass_env_part_norm3(&v, &res);
        return res;
    }

    internal static Vector3 P18EnvPartAxisX(float w, float x, float y, float z)
    {
        Vector3 res = default;
        cxrs_p18_pass_env_part_axis_x(w, x, y, z, &res);
        return res;
    }

    internal static Vector3 P18EnvPartAxisZ(float w, float x, float y, float z)
    {
        Vector3 res = default;
        cxrs_p18_pass_env_part_axis_z(w, x, y, z, &res);
        return res;
    }

    internal static Vector4 P18EnvPartQMul(Vector4 a, Vector4 b)
    {
        Vector4 res = default;
        cxrs_p18_pass_env_part_qmul(&a, &b, &res);
        return res;
    }

    internal static RustP18PartBasisOut P18EnvPartBasis(Quaternion cam)
    {
        Vector4 xyzw = new(cam.X, cam.Y, cam.Z, cam.W);
        RustP18PartBasisOut res = default;
        cxrs_p18_pass_env_part_basis(&xyzw, &res);
        return res;
    }

    internal static RustP18PartFrameOut P18EnvPartUvFrame(
        int curFrame, float curFrameTime, float age, float period, float frameStart, float frameEnd,
        int gx, int gy, bool guard)
    {
        RustP18PartFrameOut res = default;
        cxrs_p18_pass_env_part_uv_frame(
            curFrame, curFrameTime, age, period, frameStart, frameEnd, gx, gy, guard ? (byte)1 : (byte)0, &res);
        return res;
    }

    /// <summary>The frame a flipbook goes to from <paramref name="curFrame"/>, reached at <paramref name="frameTime"/>, and how far
    /// it is there. Hot: allocates nothing.</summary>
    internal static RustP18PartNextCell P18EnvPartNextCell(
        int curFrame, float frameTime, float age, float life, float period, float frameStart, float frameEnd,
        int gx, int gy, bool guard)
        => cxrs_p18_pass_env_part_next_cell(curFrame, frameTime, age, life, period, frameStart, frameEnd, gx, gy, guard ? (byte)1 : (byte)0);

    internal static Vector3 P18EnvPartTintAsStored(Vector3 linear)
    {
        Vector3 res = default;
        cxrs_p18_pass_env_part_tint_as_stored(&linear, &res);
        return res;
    }

    internal static void P18EnvPartTintAccumulateLight(Vector3 origin, Vector4 pr, Vector3 col, ref Vector3 acc)
    {
        Vector3 a = acc;
        cxrs_p18_pass_env_part_tint_accumulate_light(&origin, &pr, &col, &a);
        acc = a;
    }

    internal static int P18EnvPartTintClampCell(float v, float min, float invCell)
        => cxrs_p18_pass_env_part_tint_clamp_cell(v, min, invCell);

    internal static int P18EnvPartTakeRecSpan(Span<RustP18RecSpan> free, ref int freeN, int recTop, int want)
    {
        nuint fn = freeN > 0 ? (nuint)freeN : 0;
        int at;
        fixed (RustP18RecSpan* fp = free)
            at = cxrs_p18_pass_env_part_take_rec_span(fp, (nuint)free.Length, &fn, recTop, want);
        freeN = (int)fn;
        return at;
    }

    internal static bool P18EnvPartReturnRecSpan(Span<RustP18RecSpan> free, ref int freeN, ref int recTop, int at, int len)
    {
        nuint fn = freeN > 0 ? (nuint)freeN : 0;
        int top = recTop;
        byte ok;
        fixed (RustP18RecSpan* fp = free)
            ok = cxrs_p18_pass_env_part_return_rec_span(fp, (nuint)free.Length, &fn, &top, at, len);
        freeN = (int)fn;
        recTop = top;
        return ok != 0;
    }

    internal static bool P18EnvPartGroupEmitters(
        ReadOnlySpan<int> sCls, ReadOnlySpan<ulong> sTex, ReadOnlySpan<int> sCull,
        ReadOnlySpan<uint> sEmisBits, ReadOnlySpan<byte> sDb,
        int n, bool batch,
        Span<byte> taken, Span<int> drawOrder, Span<RustP18PartGroupDesc> groups,
        out int groupCount, out int drawCount)
    {
        nuint gc = 0, dc = 0;
        byte ok;
        fixed (int* clsp = sCls)
        fixed (ulong* texp = sTex)
        fixed (int* cullp = sCull)
        fixed (uint* emp = sEmisBits)
        fixed (byte* dbp = sDb)
        fixed (byte* tkp = taken)
        fixed (int* dop = drawOrder)
        fixed (RustP18PartGroupDesc* gp = groups)
            ok = cxrs_p18_pass_env_part_group_emitters(
                clsp, texp, cullp, emp, dbp,
                n > 0 ? (nuint)n : 0, batch ? (byte)1 : (byte)0, (nuint)groups.Length,
                tkp, dop, gp, &gc, &dc);
        groupCount = (int)gc;
        drawCount = (int)dc;
        return ok != 0;
    }

    // =========================================================================
    // 4. GrassField & GrassAtlas
    // =========================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p18_pass_env_grass_hash(uint x);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_grass_rnd(uint* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_env_grass_blades_for_face(int authored, float per);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_grass_snow_thin_share(
        float cover, float falling, float snowThinKnob, float snowFallKnob);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_grass_keep(float d, float lod, float lodMin);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_grass_horizon_far_dist(
        float farDist, float lod, int budget, int totalVisible, int nearCount, int* histPtr, nuint histLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_grass_plan_regions(
        RustP18GrassPatchSpan* patches, nuint patchesLen, RustP18GrassCells* cells, RustP18GrassPlanTerms* terms,
        int* outCards, nuint mats, RustP18GrassRegions* outRegions);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_terrain_next(RustP18GrassTerrain* map, Vector3* eye, int frame, int texels);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_frustum_planes(Matrix4x4* vp, Vector4* outPlanes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_box_visible(Vector3* min, Vector3* max, Vector4* planes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_grass_box_distance(Vector3* min, Vector3* max, Vector3* p);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_sphere_visible(Vector3* centre, float radius, Vector4* planes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_border_point_in_tri_2d(
        float px, float py, Vector3* a, Vector3* b, Vector3* c, RustP18TriHitOut* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_splat_bounds(float gx, float gy, float rTex, RustP18PushBounds* outBounds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_cull_bounds(
        float gx, float gy, float hx, float hy, RustP18PushBounds* outBounds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_grass_ground_foot(
        Vector3* posPtr, nuint posLen, Matrix4x4* world, float zTop, RustP18GroundFoot* foot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_grass_splat_field(
        byte* fieldPtr, nuint fieldLen, float gx, float gy, float rTex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_grass_cull_rect_field(
        byte* fieldPtr, nuint fieldLen, float gx, float gy, float hx, float hy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_grass_on_grass(
        byte* maskPtr, nuint maskLen, int x0, int y0, int x1, int y1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_env_grass_atlas_classify(
        byte* rgbaPtr, nuint rgbaLen, int w, int h, RustP18GrassAtlasCell* outCells);

    internal static uint P18EnvGrassHash(uint x) => cxrs_p18_pass_env_grass_hash(x);

    internal static float P18EnvGrassRnd(ref uint state)
    {
        uint s = state;
        float v = cxrs_p18_pass_env_grass_rnd(&s);
        state = s;
        return v;
    }

    internal static int P18EnvGrassBladesForFace(int authored, float per)
        => cxrs_p18_pass_env_grass_blades_for_face(authored, per);

    internal static float P18EnvGrassSnowThinShare(float cover, float falling, float snowThinKnob, float snowFallKnob)
        => cxrs_p18_pass_env_grass_snow_thin_share(cover, falling, snowThinKnob, snowFallKnob);

    internal static float P18EnvGrassKeep(float d, float lod, float lodMin)
        => cxrs_p18_pass_env_grass_keep(d, lod, lodMin);

    internal static float P18EnvGrassHorizonFarDist(
        float farDist, float lod, int budget, int totalVisible, int nearCount, ReadOnlySpan<int> hist)
    {
        fixed (int* hp = hist)
            return cxrs_p18_pass_env_grass_horizon_far_dist(
                farDist, lod, budget, totalVisible, nearCount, hp, (nuint)hist.Length);
    }

    /// <summary>Size the frame's record regions for the visible <paramref name="patches"/>; <paramref name="cards"/> takes
    /// one card region a material of <paramref name="cells"/>.</summary>
    internal static RustP18GrassRegions P18EnvGrassPlanRegions(ReadOnlySpan<RustP18GrassPatchSpan> patches, ReadOnlySpan<RustP18GrassCells> cells,
                                                              in RustP18GrassPlanTerms terms, Span<int> cards)
    {
        RustP18GrassRegions r = default;
        cards.Clear();
        fixed (RustP18GrassPatchSpan* pp = patches)
        fixed (RustP18GrassCells* cp = cells)
        fixed (RustP18GrassPlanTerms* tp = &terms)
        fixed (int* op = cards)
            cxrs_p18_pass_env_grass_plan_regions(pp, (nuint)patches.Length, cp, tp, op, (nuint)Math.Min(cells.Length, cards.Length), &r);
        return r;
    }

    /// <summary>Is the map of the ground's colour, <paramref name="texels"/> a side, to be drawn for an eye at
    /// <paramref name="eye"/>? <paramref name="map"/>, the one there is, is then where.</summary>
    internal static bool P18EnvGrassTerrainNext(ref RustP18GrassTerrain map, Vector3 eye, int frame, int texels)
    {
        fixed (RustP18GrassTerrain* mp = &map)
            return cxrs_p18_pass_env_grass_terrain_next(mp, &eye, frame, texels) != 0;
    }

    internal static void P18EnvGrassFrustumPlanes(in Matrix4x4 vp, Span<Vector4> outPlanes)
    {
        if (outPlanes.Length < 6) return;
        Matrix4x4 m = vp;
        fixed (Vector4* pp = outPlanes)
            cxrs_p18_pass_env_grass_frustum_planes(&m, pp);
    }

    internal static bool P18EnvGrassBoxVisible(Vector3 min, Vector3 max, ReadOnlySpan<Vector4> planes)
    {
        if (planes.Length < 6) return false;
        fixed (Vector4* pp = planes)
            return cxrs_p18_pass_env_grass_box_visible(&min, &max, pp) != 0;
    }

    internal static float P18EnvGrassBoxDistance(Vector3 min, Vector3 max, Vector3 p)
        => cxrs_p18_pass_env_grass_box_distance(&min, &max, &p);

    internal static bool P18EnvGrassSphereVisible(Vector3 centre, float radius, ReadOnlySpan<Vector4> planes)
    {
        if (planes.Length < 6) return false;
        fixed (Vector4* pp = planes)
            return cxrs_p18_pass_env_grass_sphere_visible(&centre, radius, pp) != 0;
    }

    internal static bool P18EnvGrassBorderPointInTri2D(float px, float py, Vector3 a, Vector3 b, Vector3 c, out float z)
    {
        RustP18TriHitOut hit = default;
        cxrs_p18_pass_env_grass_border_point_in_tri_2d(px, py, &a, &b, &c, &hit);
        z = hit.Z;
        return hit.Hit != 0;
    }

    internal static RustP18PushBounds P18EnvGrassSplatBounds(float gx, float gy, float rTex)
    {
        RustP18PushBounds b = default;
        cxrs_p18_pass_env_grass_splat_bounds(gx, gy, rTex, &b);
        return b;
    }

    internal static RustP18PushBounds P18EnvGrassCullBounds(float gx, float gy, float hx, float hy)
    {
        RustP18PushBounds b = default;
        cxrs_p18_pass_env_grass_cull_bounds(gx, gy, hx, hy, &b);
        return b;
    }

    /// <summary>Grows <paramref name="foot"/> over the world XY of the vertices at or below <paramref name="zTop"/>.</summary>
    internal static void P18EnvGrassGroundFoot(ReadOnlySpan<Vector3> pos, Matrix4x4 world, float zTop, ref RustP18GroundFoot foot)
    {
        fixed (Vector3* pp = pos)
        fixed (RustP18GroundFoot* fp = &foot)
            cxrs_p18_pass_env_grass_ground_foot(pp, (nuint)pos.Length, &world, zTop, fp);
    }

    internal static void P18EnvGrassSplatField(Span<byte> field, float gx, float gy, float rTex)
    {
        fixed (byte* fp = field)
            cxrs_p18_pass_env_grass_splat_field(fp, (nuint)field.Length, gx, gy, rTex);
    }

    internal static void P18EnvGrassCullRectField(Span<byte> field, float gx, float gy, float hx, float hy)
    {
        fixed (byte* fp = field)
            cxrs_p18_pass_env_grass_cull_rect_field(fp, (nuint)field.Length, gx, gy, hx, hy);
    }

    internal static bool P18EnvGrassOnGrass(ReadOnlySpan<byte> mask, int x0, int y0, int x1, int y1)
    {
        fixed (byte* mp = mask)
            return cxrs_p18_pass_env_grass_on_grass(mp, (nuint)mask.Length, x0, y0, x1, y1) != 0;
    }

    internal static bool P18EnvGrassAtlasClassify(byte* rgba, int rgbaLen, int w, int h, Span<RustP18GrassAtlasCell> outCells)
    {
        if (outCells.Length < 4 || rgbaLen < 0) return false;
        fixed (RustP18GrassAtlasCell* cp = outCells)
            return cxrs_p18_pass_env_grass_atlas_classify(rgba, (nuint)rgbaLen, w, h, cp) != 0;
    }

    // =========================================================================
    // 5. Halos & Beams
    // =========================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_env_halo_elements_count(
        nuint texLen, nuint sizeLen, nuint posLen, nuint colLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_env_halo_reserve_cap(nuint current, nuint want);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_env_halo_fade_step(float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_halo_tint(Vector3* colour, Vector3* shift, Vector3* outTint);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_halo_reaches(
        byte hasCamera, Vector3* pos, Vector3* camPos, float flareRadius);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_halo_flares(
        byte hasColors, byte hasTextures, byte dynamic, byte affectDynamic,
        Vector3* pos, Vector3* colour, float radius, float multiplier, float adjRadius,
        Vector3* focus, float fogEnd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_beam_can_enroll(nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_beam_direction_from_sun(
        byte hasSun, Vector3* sunDir, RustP18BeamDirOut* outDir);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_env_beam_direction_of_light(
        byte validLight, float range, int castShadows, int kind, Vector3* pos, RustP18BeamDirOut* outDir);

    internal static int P18EnvHaloElementsCount(int texLen, int sizeLen, int posLen, int colLen)
        => (int)cxrs_p18_pass_env_halo_elements_count(
            texLen > 0 ? (nuint)texLen : 0, sizeLen > 0 ? (nuint)sizeLen : 0,
            posLen > 0 ? (nuint)posLen : 0, colLen > 0 ? (nuint)colLen : 0);

    internal static int P18EnvHaloReserveCap(int current, int want)
        => (int)cxrs_p18_pass_env_halo_reserve_cap(current > 0 ? (nuint)current : 0, want > 0 ? (nuint)want : 0);

    internal static float P18EnvHaloFadeStep(float dt)
        => cxrs_p18_pass_env_halo_fade_step(dt);

    internal static Vector3 P18EnvHaloTint(Vector3 colour, Vector3 shift)
    {
        Vector3 res = default;
        cxrs_p18_pass_env_halo_tint(&colour, &shift, &res);
        return res;
    }

    internal static bool P18EnvHaloReaches(bool hasCamera, Vector3 pos, Vector3 camPos, float flareRadius)
        => cxrs_p18_pass_env_halo_reaches(hasCamera ? (byte)1 : (byte)0, &pos, &camPos, flareRadius) != 0;

    internal static bool P18EnvHaloFlares(
        bool hasColors, bool hasTextures, bool dynamic, bool affectDynamic,
        Vector3 pos, Vector3 colour, float radius, float multiplier, float adjRadius,
        Vector3 focus, float fogEnd)
        => cxrs_p18_pass_env_halo_flares(
            hasColors ? (byte)1 : (byte)0, hasTextures ? (byte)1 : (byte)0,
            dynamic ? (byte)1 : (byte)0, affectDynamic ? (byte)1 : (byte)0,
            &pos, &colour, radius, multiplier, adjRadius, &focus, fogEnd) != 0;

    internal static bool P18EnvBeamCanEnroll(int count)
        => cxrs_p18_pass_env_beam_can_enroll(count >= 0 ? (nuint)count : 0) != 0;

    internal static bool P18EnvBeamDirectionFromSun(bool hasSun, Vector3 sunDir, out Vector3 dir)
    {
        RustP18BeamDirOut res = default;
        cxrs_p18_pass_env_beam_direction_from_sun(hasSun ? (byte)1 : (byte)0, &sunDir, &res);
        dir = res.Dir;
        return res.Valid != 0;
    }

    internal static bool P18EnvBeamDirectionOfLight(bool validLight, float range, int castShadows, int kind, Vector3 pos, out Vector3 dir)
    {
        RustP18BeamDirOut res = default;
        cxrs_p18_pass_env_beam_direction_of_light(validLight ? (byte)1 : (byte)0, range, castShadows, kind, &pos, &res);
        dir = res.Dir;
        return res.Valid != 0;
    }
}
