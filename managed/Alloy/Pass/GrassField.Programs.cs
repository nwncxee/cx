using System.Collections.Generic;
using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The pass's shader side: the uniform locations each stage resolves, the CPU tables both halves of
/// the frame read, and the shader resrefs an override replaces.</summary>
internal static unsafe partial class GrassField
{
    internal struct Loc
    {
        public int Look, Segments, Width, Probe;
        public int WxMapXf, WxMapP;   // R2: the area wetness map's fit and look
        public int CoverVp, CoverLayer, WxEdge, WxCache, CoverEsm;   // R5: the cover map's shelter test and snow field, shared with the lit stage
        public int SkyVp, SkyTerm;   // the overhead sky view's fit and look terms, shared with the lit stage
        public int Frame, Vp, Eye, Fade, Tex, MatAmb, MatDif, Lit, WindGain, WindSpeed, Msaa, Edge, Lod, Shade, Viz, Tuft, VLit, Cast, CastWidth, RootAo, GroundTint, Ground, GroundOn, GroundViz, SoftEdge, Snow;
        public int PushTex, PushGain, PushWindow;
        public int PrevVp, PrevTime, Jitter, MSize;   // the velocity arm's last-frame camera and clock, and the field's convention
        public int AirGust, AirGustPrev;
        public int SunTex, SunDynTex, CubeTex, CubeCount, CubeDynTex;   // CX-43: the rest of the receiver rides CxPass
    }
    /// <summary>The scatter's uniforms.</summary>
    internal struct ScatterLoc { public int Planes, Eye, Lod, Fade, SnowThin, Clamp, PushTex, PushWindow, Near, Clump, CardKeep, BladeCap; }

    /// <summary>The CPU halves both backends draw from: the resident faces and the push field, allocated once.</summary>
    private static void EnsureCpu()
    {
        _faces ??= new GrassFace[MaxFaces];
        if (_push != null) return;
        _push = new byte[PushRes * PushRes * PushChannels];
        _pushClear = new byte[_push.Length];
        for (int i = 0; i < _pushClear.Length; i += PushChannels)
        { _pushClear[i] = 128; _pushClear[i + 1] = 128; }
        // Neutral from the start: the rebuild only undoes the rectangle the last list wrote, so anything
        // it never wrote has to already be neutral rather than zero (which is a full push toward -x, -y).
        Array.Copy(_pushClear, _push, _push.Length);
    }

    /// <summary>The composed embedded fragment stage -- what an override REPLACES. Named so
    /// <c>AlloyRenderer.SelfCheck</c> can assert the embedded text satisfies the guards it is checked
    /// against, which it must, or every session rebuilds from it.</summary>
    internal static string EmbeddedFs => ShaderStages.Source(ShdGrassFs);
    /// <summary>...and the procedural blade's, for the suites that assert both carry one wetness path.</summary>
    internal static string EmbeddedBladeFs => ShaderStages.Source(ShdBladeFs);

    /// <summary>The scatter's locations in program <paramref name="c"/>.</summary>
    internal static ScatterLoc ScatterLocs()
        => new ScatterLoc
        {
            Planes = LooseBlock.Loc("uPlanes"), Eye = LooseBlock.Loc("uEyePos"), Lod = LooseBlock.Loc("uLod"),
            Fade = LooseBlock.Loc("uFade"), SnowThin = LooseBlock.Loc("uSnowThin"), Clamp = LooseBlock.Loc("uClamp"),
            PushTex = LooseBlock.Loc("uPushTex"), PushWindow = LooseBlock.Loc("uPushWindow"),
            Near = LooseBlock.Loc("uNear"), Clump = LooseBlock.Loc("uClump"), CardKeep = LooseBlock.Loc("uCardKeep"),
            BladeCap = LooseBlock.Loc("uBladeCap"),
        };

    internal static string ScatterCs => ShaderSource.Get("cx_grass_c.glsl");

    internal static Loc Locate()
        => new Loc
        {
            Vp = LooseBlock.Loc("uVP"), Eye = LooseBlock.Loc("uEyePos"), Frame = LooseBlock.Loc("uFrame"),
            Fade = LooseBlock.Loc("uFade"), Tex = LooseBlock.Loc("uTex"),
            Lod = LooseBlock.Loc("uLod"), Shade = LooseBlock.Loc("uShade"), Viz = LooseBlock.Loc("uViz"),
            Look = LooseBlock.Loc("uLook"), Probe = LooseBlock.Loc("uProbe"), Segments = LooseBlock.Loc("uSegments"), Width = LooseBlock.Loc("uWidth"),
            Tuft = LooseBlock.Loc("uTuft"), VLit = LooseBlock.Loc("uVLit"), Cast = LooseBlock.Loc("uCast"), CastWidth = LooseBlock.Loc("uCastWidth"), Snow = LooseBlock.Loc("uSnow"),
            RootAo = LooseBlock.Loc("uRootAo"), GroundTint = LooseBlock.Loc("uGroundTint"), Ground = LooseBlock.Loc("uGround"), GroundOn = LooseBlock.Loc("uGroundOn"), GroundViz = LooseBlock.Loc("uGroundViz"), SoftEdge = LooseBlock.Loc("uSoftEdge"),
            MatAmb = LooseBlock.Loc("uMatAmbient"), MatDif = LooseBlock.Loc("uMatDiffuse"),
            Lit = LooseBlock.Loc("uLit"), WindGain = LooseBlock.Loc("uWindGain"),
            WindSpeed = LooseBlock.Loc("uWindSpeed"),
            Msaa = LooseBlock.Loc("uMsaa"), Edge = LooseBlock.Loc("uEdge"),
            PushTex = LooseBlock.Loc("uPushTex"), PushGain = LooseBlock.Loc("uPushGain"),
            PushWindow = LooseBlock.Loc("uPushWindow"),
            SunTex = LooseBlock.Loc("uSunShadow"), SunDynTex = LooseBlock.Loc("uSunDynShadow"),
            CubeTex = LooseBlock.Loc("uLocalShadow"), CubeDynTex = LooseBlock.Loc("uLocalDynShadow"),
            CubeCount = LooseBlock.Loc("uLocalCubes"),
            WxMapXf = LooseBlock.Loc("uWxMapXf"), WxMapP = LooseBlock.Loc("uWxMapP"),
            CoverVp = LooseBlock.Loc("uCoverVp"), CoverLayer = LooseBlock.Loc("uCoverLayer"), WxEdge = LooseBlock.Loc("uWxEdge"), WxCache = LooseBlock.Loc("uWxCache"), CoverEsm = LooseBlock.Loc("uCoverEsmP"),
            SkyVp = LooseBlock.Loc("uSkyVp"), SkyTerm = LooseBlock.Loc("uSkyTerm"),
            PrevVp = LooseBlock.Loc("uPrevVP"), PrevTime = LooseBlock.Loc("uPrevTimeOfDay"),
            Jitter = LooseBlock.Loc("uJitter"), MSize = LooseBlock.Loc("uSize"),
            AirGust = LooseBlock.Loc("uAirGust"), AirGustPrev = LooseBlock.Loc("uAirGustPrev"),
        };

    // ---- shaders -----------------------------------------------------------------------------

    internal const string ShdGrassVs = "cx_grass_vs", ShdGrassFs = "cx_grass_fs";
    internal const string ShdBladeVs = "cx_gblade_vs", ShdBladeFs = "cx_gblade_fs";

    /// <summary>The vertex stage: one crossed-quad blade per instance, rotated, scaled, and swayed. The sway
    /// is root-anchored (<c>z^2</c>, so the base never leaves the ground) and driven by the engine's own
    /// <c>areaGlobalWind</c> plus the per-blade bend jitter, which is what stops a field moving as one sheet.
    /// It DISPLACES, which is why grass is out of the world depth prepass and carries no invariant clip.</summary>
    internal static string GrassVs => ShaderSource.Get("cx_grass_v.glsl");

    internal static string GrassFsHead => ShaderSource.Get("cx_grass_fhead.glsl");

    internal static string BladeFsHead => ShaderSource.Get("cx_gblade_fhead.glsl");

    /// <summary>The cards' alpha-tested depth stage: the colour stage's coverage decision with no colour, for the
    /// prepass and the sun cascades; under <see cref="MotionOn"/> it writes the card's velocity instead.</summary>
    internal static string GrassDepthFs => ShaderSource.Get("cx_grassdepth_f.glsl");

    /// <summary>The blades' depth stage: opaque, so nothing to decide; under <see cref="MotionOn"/> their velocity.</summary>
    internal static string BladeDepthFs => ShaderSource.Get("cx_gblade_df.glsl");

    /// <summary>The define that compiles a grass path's velocity arm into both of its stages.</summary>
    internal const string MotionOn = "CX_MOTION 1";

    /// <summary>The define that compiles the per-vertex light rig out of a depth or velocity variant's vertex stage,
    /// whose fragment half never reads it: NVIDIA's pipeline compiler crashes eliminating the rig as dead.</summary>
    internal const string UnlitOn = "CX_GRASS_UNLIT 1";

    /// <summary>The fragment stage. Two discards and no blending at all, which is the whole replacement:
    /// vanilla's fade rides in the alpha channel its cutout reads, so a blade in the fade band is
    /// semi-transparent and depth-writing and deletes whatever stands behind it. Here the fade is a
    /// SCREEN-DOOR dither reaching zero exactly at the engine's own far radius, so there is no pop either.</summary>
    internal static string GrassFsMain => ShaderSource.Get("cx_grass_fmain.glsl");

    /// <summary>The sway library both vertex paths include -- one text for this frame's blade and last
    /// frame's -- and the two vertex mains, for the suite that asserts both carry it.</summary>
    internal static string SwayGlsl => ShaderSource.Get("cx_gsway.glsl");
    /// <inheritdoc cref="SwayGlsl"/>
    internal static string GrassVmain => ShaderSource.Get("cx_grass_vmain.glsl");
    /// <inheritdoc cref="SwayGlsl"/>
    internal static string BladeVmain => ShaderSource.Get("cx_gblade_vmain.glsl");
}
