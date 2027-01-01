using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;

namespace CX.Framework;

/// <summary>One effect's terms, each the uniform of its name: a mirror of the struct of <c>cx_alloy::frame::effect</c> that has
/// this number. Checked by <c>SkyStage.SelfCheck</c>.</summary>
internal interface IRustEffect
{
    static abstract uint Kind { get; }
}

/// <summary>A sky dome (<c>SkyTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySkyTerms : IRustEffect
{
    public static uint Kind => 0;
    public Matrix4x4 Vp, ViewInv;
    public Vector4 Global;
    public Vector3 Tint;
    public float SkyFog;
    public int Viz, Capture, TexMask, NoiseBound;
    /// <summary>A bit a lane the pair's parameters fill, and one a lane the material sets.</summary>
    public Bits LanesUsed, LanesOn;
    public LaneArray Lanes;

    [InlineArray(2)]
    internal struct Bits
    {
        private uint _word;
        public void Set(int lane) => this[lane / 32] |= 1u << (lane % 32);
    }

    [InlineArray(CX.Alloy.ContentStage.SkyMaxLanes)]
    internal struct LaneArray { private Vector4 _lane; }
}

/// <summary>The storm's clouds and its flash over the scene (<c>StormSkyTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyStormSkyTerms : IRustEffect
{
    public static uint Kind => 1;
    public Matrix4x4 InvVp, Proj;
    public Vector4 Params, FlashDir, SkyGrade;
    public Vector3 Eye, FlashColor, FlashTail;
    public Vector2 WindDrift;
    public int SkyTone, Mode;
}

/// <summary>The storm's bolts (<c>StormBoltTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyStormBoltTerms : IRustEffect
{
    public static uint Kind => 2;
    public Matrix4x4 View, Proj;
    public Vector4 Params, SkyGrade;
    public Vector3 Eye, FlashColor, FlashTail;
    public Vector2 Screen;
    public int SkyTone, Far;
}

/// <summary>One light shaft's volume (<c>BeamTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyBeamTerms : IRustEffect
{
    public static uint Kind => 3;
    public Matrix4x4 Model, View, Proj;
    public Vector4 Src, Color;
    public float ZClip;
}

/// <summary>The light halos (<c>HaloTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyHaloTerms : IRustEffect
{
    public static uint Kind => 4;
    public Matrix4x4 View, Proj;
    public float Gain;
    public int Viz, Textured;
}

/// <summary>The highlight's glow quads (<c>GlowTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGlowTerms : IRustEffect
{
    public static uint Kind => 5;
    public Matrix4x4 View, Proj;
    public Vector4 ViewRect;
    public Vector2 Unjitter;
    public float MaskOn;
}

/// <summary>A highlighted group's mask (<c>MaskTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyMaskTerms : IRustEffect
{
    public static uint Kind => 6;
    public Matrix4x4 Vp;
    public Vector3 Color;
}

/// <summary>The movers' velocity (<c>MoverTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyMoverTerms : IRustEffect
{
    public static uint Kind => 7;
    public Matrix4x4 Vp, PrevVp;
    public Vector2 Jitter, Size;
    public int DanglyBase, DanglyCount;
}

/// <summary>A particle layer's groups (<c>ParticleTerms</c>). A group's <c>uEmissive</c> goes beside them
/// (<see cref="RustHost.cxrs_alloy_effect_each"/>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyParticleTerms : IRustEffect
{
    public static uint Kind => 8;
    public Matrix4x4 View, Proj;
    public Vector3 Eye;
    public float Emissive;
    public int Additive, React, Lit, Viz, Soft;
    /// <summary>Written for a lit group alone (<see cref="Has"/> 1).</summary>
    public int Cubes;
    public float SunMedia, LocalMedia;
    public uint Has;
}

/// <summary>The groups of particles whose material gives them a look (<c>ParticleEffectTerms</c>). A group's six lanes go beside
/// them, as <see cref="Db.EffectLook"/> has them.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyParticleEffectTerms : IRustEffect
{
    public static uint Kind => 28;
    public Matrix4x4 View, Proj;
    public Vector3 Eye;
    public int Haze, Lit, Viz, Soft;
    /// <summary>Written for a lit pass alone (<see cref="Has"/> 1).</summary>
    public int Cubes;
    public float SunMedia, LocalMedia;
    public uint Has;
}

/// <summary>The particles' velocity (<c>ParticleMotionTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyParticleMotionTerms : IRustEffect
{
    public static uint Kind => 9;
    public Matrix4x4 View, Proj, PrevVp;
    public Vector3 Eye;
    public Vector2 Jitter, Size;
    public int Additive;
}

/// <summary>A field of rain, snow or drips (<c>WeatherTerms</c>): its draw, the cull's walk of it, and its velocity.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWeatherTerms : IRustEffect
{
    public static uint Kind => 10;
    /// <summary><see cref="Has"/>: a draw's screen, the cull's walk, the velocity's two cameras, the light it falls through.</summary>
    public const uint Draws = 1, Walks = 2, Moves = 4, Lights = 8;
    public Matrix4x4 View, Proj, CoverVp, Vp, PrevVp;
    public Vector3 Eye, Centre, Fall, Tint;
    /// <summary><c>uBox</c> and <c>uQuad</c>: the field's extent and a flake's size.</summary>
    public Vector2 Extent, Quad, Jitter, Size, Screen;
    public float Phase, Time, Drift, Alpha, Soft, Back, CoverLayer, CoverSoft, Speed, Blur, PxScale;
    /// <summary>The metres the field fell since the last frame at speed 1.</summary>
    public float FallStep;
    /// <summary><c>uKind</c>: 1 rain, 2 snow, 3 drips.</summary>
    public int Falls, Viz, Lit;
    /// <summary>The lattice points the cull walks, and the draw command its survivors count into.</summary>
    public int Count, Slot;
    public int Cubes;
    public uint Has;
}

/// <summary>The rain's and the footfalls' crowns (<c>SplashTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySplashTerms : IRustEffect
{
    public static uint Kind => 11;
    /// <summary><see cref="Has"/>: a stage that finds where they land, the draw, the compute stage ahead of it.</summary>
    public const uint Lands = 1, Draws = 2, Ahead = 4;
    public Matrix4x4 View, Proj, CoverVp, CoverVpInv;
    public Vector4 Clock, MapXf, MapP;
    public Feet Foot;
    public Vector3 Eye, Centre, Tint;
    public Vector2 Velocity, FootWet, Screen;
    public float Alpha;
    public int Rain, Lit, Cubes, Late, StandOn, Pre, Viz, Crowns, PreViz;
    public uint Has;

    [InlineArray(CX.Alloy.Weather.FootMax)]
    internal struct Feet { private Vector4 _foot; }
}

/// <summary>The snow field's downsample (<c>SnowDownTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySnowDownTerms : IRustEffect
{
    public static uint Kind => 12;
    public Int2 Size;
    public float Gap;
}

/// <summary>One axis of the snow field's blur (<c>SnowBlurTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySnowBlurTerms : IRustEffect
{
    public static uint Kind => 13;
    public Int2 Size, Axis;
    public Vector4 Params;
}

/// <summary>The wetness map's step over time (<c>WetStepTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWetStepTerms : IRustEffect
{
    public static uint Kind => 14;
    public Int2 MapSize;
    public Vector4 Step, Fill;
}

/// <summary>The cover bake scattered into the wetness map (<c>WetScatterTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWetScatterTerms : IRustEffect
{
    public static uint Kind => 15;
    public Matrix4x4 CoverVp, CoverVpInv;
    public Vector4 MapXf;
    public Int2 MapSize, RectMin;
    public Vector2 Basin;
}

/// <summary>The shelter cache's bake (<c>ShelterTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyShelterTerms : IRustEffect
{
    public static uint Kind => 16;
    public Matrix4x4 CoverVp, CoverVpInv;
    public Vector4 Edge;
    public Int2 Size;
    public float Hollow;
}

/// <summary>The weather's noise tile (<c>WeatherNoiseTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWeatherNoiseTerms : IRustEffect
{
    public static uint Kind => 17;
    public int Size;
}

/// <summary>The puddles' ripple tile (<c>RippleTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyRippleTerms : IRustEffect
{
    public static uint Kind => 18;
    public int TimeOfDay, Size;
    public float Rate;
}

/// <summary>The water's surface (<c>WaterTerms</c>). A fluid draw's flow, tuning and matter go beside them
/// (<see cref="RustHost.cxrs_alloy_effect_each"/>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWaterTerms : IRustEffect
{
    public static uint Kind => 19;
    /// <summary><see cref="Has"/>: the fluid's stage, not the stock one.</summary>
    public const uint Fluid = 1;
    public Matrix4x4 Vp, View, Proj;
    public Vector4 Flow, Tune, Matter;
    public Vector2 NearFar;
    public float Splash;
    public int Viz, EnvOk, Cubes, Capture;
    public uint Has;
}

/// <summary>The fluid's splashes and drips (<c>FluidSplashTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFluidSplashTerms : IRustEffect
{
    public static uint Kind => 20;
    /// <summary>A bit of <see cref="Has"/>: the velocity's terms, last frame's camera, the target's size and the time since.</summary>
    public const uint Moves = 1;
    public Matrix4x4 Vp, View, PrevVp;
    public Vector3 CamRight, CamUp;
    public Vector2 NearFar, Size;
    public float Since;
    public int Cubes;
    public float SunMedia;
    public uint Has;
}

/// <summary>The lens under water, and wet above it (<c>LensTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLensTerms : IRustEffect
{
    public static uint Kind => 21;
    public Matrix4x4 InvVp;
    /// <summary>The water's height there, how wet the lens is, whether the camera is over water, how much of it is under.</summary>
    public Vector4 Params;
    public Vector3 Eye, Tint, CamRight, CamUp;
    public Vector2 NearFar;
}

/// <summary>The grass's draws (<c>GrassTerms</c>). A card slot's two material colours go beside them
/// (<see cref="RustHost.cxrs_alloy_effect_each"/>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGrassTerms : IRustEffect
{
    public static uint Kind => 22;
    /// <summary><see cref="Has"/>: a colour draw's look and light, the velocity's last frame.</summary>
    public const uint Coloured = 1, Moves = 2;
    public Matrix4x4 Vp, CoverVp, SkyVp, PrevVp;
    public Vector4 Lod, Gust, GustPrev, Look, WxMapXf, WxMapP, CoverLayer, WxEdge, CoverEsm, SkyTerm, TerrainAt;
    public Vector3 PushWindow;
    public Vector2 Fade, Snow, TerrainZ, Jitter, Size;
    public float Tuft, TuftKeep, Width, CastWidth, WindGain, WindSpeed, Edge, PushGain, Shade, RootAo, GroundTint, WxCache;
    public int VertexLit, Cast, Frame, Segments, Blades, GroundOn, SoftEdge, GroundViz, Viz, Lit, Cubes, PrevTime;
    public uint Has;
}

/// <summary>One of the grass's two scatter dispatches (<c>GrassScatterTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGrassScatterTerms : IRustEffect
{
    public static uint Kind => 23;
    public Matrix4x4 CoverVp;
    public FrustumPlanes Planes;
    public Vector4 Lod, CoverEsm, SnowArea, SnowMapXf, SnowForm;
    public Vector3 Eye, PushWindow;
    public Vector2 Fade, Clump, SnowLies;
    public Int2 BladeCap;
    public float SnowThin, Near, TuftKeep;
    /// <summary><c>uClamp</c>: 0 scatters, past it clamps the counts of that many materials.</summary>
    public int Clamp;

    [InlineArray(6)]
    internal struct FrustumPlanes { private Vector4 _plane; }
}

/// <summary>The air's ribbons and its particles (<c>AirTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyAirTerms : IRustEffect
{
    public static uint Kind => 24;
    public Matrix4x4 View, Proj;
    public Vector4 Material;
    public Vector3 RibbonTint;
    public Vector2 LightOcc;
    public float LocalMedia, SunMedia;
    public int LmMovers, Cubes, Indoors, Soft;
}

/// <summary>The air's dust, marched (<c>AirDustTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyAirDustTerms : IRustEffect
{
    public static uint Kind => 25;
    public Rows Hidden;
    public Vector4 Material, WindDir, PlaceTint, BoundsXY;
    public Int3 Tiles;
    public Vector2 LightOcc;
    public float LocalMedia, SunMedia;
    public int LmMovers, Cubes;

    /// <summary>A bit for each dark tile, a word a row.</summary>
    [InlineArray(CX.Alloy.FogVolume.MaskEdge)]
    internal struct Rows { private int _row; }
}

/// <summary>A step of the lightmap's bake (<c>BakeTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyBakeTerms : IRustEffect
{
    public static uint Kind => 26;
    public Vector4 Light;
    public Vector3 Color;
    public int Mode, Cube, Cubes;
}

/// <summary>A band of a baked page into its blocks (<c>BakeEncodeTerms</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyBakeEncodeTerms : IRustEffect
{
    public static uint Kind => 27;
    public Int4 Region;
    public int Layer, BandX;
}

/// <summary>The near snow surface's vertices (<c>SnowSheetTerms</c>): where the surface lies, then the weather as the lit stage
/// takes it (<see cref="RustAlloyLitTerms"/>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySnowSheetTerms : IRustEffect
{
    public static uint Kind => 29;
    public RustAlloySheetPlan Plan;
    public Matrix4x4 CoverVp, CoverInv;
    public Vector4 Weather, SnowLook, SnowLight, SnowPom, CoverLayer, WxEdge, WxRun, TrackBounds, CoverEsm;
    public Vector4 SnowArea, SnowMapXf, SnowForm;
    public Vector3 Eye;
    public float WxCache;
}

/// <summary>One fill of an effect's block, matching <c>cx_ffi::alloy::frame_fill::EffectCall</c> (32 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyEffectCall
{
    public void* Terms;
    /// <summary>The engine's live state, for an effect that takes any of it.</summary>
    public RustAlloyFeatTerms* Feat;
    /// <summary>A native stage's frame terms, null for a program without one.</summary>
    public RustAlloyNativeTerms* Native;
    public uint TermsLen, Kind;
}

/// <summary>The effects' loose blocks (<c>rust/cx_ffi/src/alloy/frame_fill.rs</c>). Game thread only; <c>key</c> is the device's
/// handle, 0 for a check's.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_effect_stage(nint key, ulong h, RustAlloyEffectCall* call, int reuse);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_effect_fill(nint key, ulong h, RustAlloyEffectCall* call, byte* into, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_effect_each(nint key, ulong h, RustAlloyEffectCall* call, float* own, nuint words, nuint n, int* at);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_alloy_effect_abi_size(uint kind);

    /// <summary>Is every effect's struct the size of Rust's? For the self-check.</summary>
    internal static bool EffectSizesMatch()
    {
        return cxrs_alloy_effect_abi_size(uint.MaxValue) == (nuint)sizeof(RustAlloyEffectCall)
            && Is<RustAlloySkyTerms>() && Is<RustAlloyStormSkyTerms>() && Is<RustAlloyStormBoltTerms>() && Is<RustAlloyBeamTerms>()
            && Is<RustAlloyHaloTerms>() && Is<RustAlloyGlowTerms>() && Is<RustAlloyMaskTerms>() && Is<RustAlloyMoverTerms>()
            && Is<RustAlloyParticleTerms>() && Is<RustAlloyParticleEffectTerms>() && Is<RustAlloyParticleMotionTerms>()
            && Is<RustAlloyWeatherTerms>() && Is<RustAlloySplashTerms>() && Is<RustAlloySnowDownTerms>() && Is<RustAlloySnowBlurTerms>()
            && Is<RustAlloyWetStepTerms>() && Is<RustAlloyWetScatterTerms>() && Is<RustAlloyShelterTerms>()
            && Is<RustAlloyWeatherNoiseTerms>() && Is<RustAlloyRippleTerms>()
            && Is<RustAlloyWaterTerms>() && Is<RustAlloyFluidSplashTerms>() && Is<RustAlloyLensTerms>()
            && Is<RustAlloyGrassTerms>() && Is<RustAlloyGrassScatterTerms>() && Is<RustAlloyAirTerms>() && Is<RustAlloyAirDustTerms>()
            && Is<RustAlloyBakeTerms>() && Is<RustAlloyBakeEncodeTerms>()
            && Is<RustAlloySnowSheetTerms>() && Is<RustAlloyNativeTerms>();

        static bool Is<T>() where T : unmanaged, IRustEffect => cxrs_alloy_effect_abi_size(T.Kind) == (nuint)sizeof(T);
    }
}
