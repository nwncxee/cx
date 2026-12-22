using System;
using CX.Graphics.Rhi;

using static CX.Alloy.AlloyRenderer;

namespace CX.Alloy;

/// <summary>PROGRAM BUILD: link the Alloy stages -- fullbright, depth, lit and water -- from the embedded
/// text or a content override, and rebuild from the embedded text whenever an override fails a
/// <see cref="ShaderContract"/> predicate. Cold: once per program per context. An ADR 0014 module, not a
/// partial: it owns the program handles and uniform locations, reaching renderer state through static use.</summary>
internal static unsafe class Programs
{
    /// <summary>What the program build holds for the resource chain now loaded. The module edge replaces it, so
    /// no name or latch from the chain that is gone survives as a field nobody remembered to clear.</summary>
    internal sealed class ProgramsState
    {
        /// <summary>The spliced programs were built against a resource chain that is gone. Every program carrying
        /// a <c>// $VANILLA</c> region compiles ONCE from whatever the chain held then, so without this a session
        /// keeps the first server's display hooks (or main-menu stock stand-ins) running on the next one. Set on
        /// module unload/entry and NWSync content edges, acted on by <see cref="DropSpliced"/> inside the bracket.</summary>
        public bool SpliceStale;

        /// <summary>When <see cref="SpliceStale"/> fires on a content edge or <c>alloy.native</c> toggle while
        /// recipes are still live (not a module unload), keep <c>Wanted</c>/<c>WaterWanted</c>/<c>BlendWanted</c>
        /// so already-interned content materials rebuild immediately.</summary>
        public bool SpliceKeepWanted;

        /// <summary>Override regions keep their stub: a content copy spliced into one made a program fail to compile,
        /// so every program built for the rest of this module draws Alloy's own in its place.</summary>
        public bool OverrideStub;

        /// <summary>Dev hot-reload modified a <c>.shd</c> file: rebuild Vulkan scene/content/post programs inside the next
        /// frame's record bracket.</summary>
        public volatile bool ShaderReloadWanted;
    }

    /// <summary>The program build's one lifetime owner.</summary>
    internal static ProgramsState State = new();

    /// <summary>Flag spliced programs stale for the next bracket. A module unload (<paramref name="keepWanted"/> =
    /// false) dominates an earlier content-edge flag so retired recipes do not stay marked wanted.</summary>
    internal static void MarkSpliceStale(bool keepWanted)
    {
        if (!keepWanted)
        {
            State.SpliceStale = true;
            State.SpliceKeepWanted = false;
        }
        else if (!State.SpliceStale)
        {
            State.SpliceStale = true;
            State.SpliceKeepWanted = true;
        }
    }

    /// <summary>Delete every program that splices content and clear its failure latch, so each rebuilds
    /// on its next use from the module now loaded. Inside the bracket, which is why the edge only sets the
    /// flag. The fullbright and depth programs splice nothing and stay.</summary>
    internal static void DropSpliced(bool keepWanted = false, bool dropVk = true)
    {
        bool reload = State.ShaderReloadWanted;
        State = new ProgramsState { ShaderReloadWanted = reload };
        Unseen.Undress();
        ResLocate.ClearPaths();
        // grass splices content too; its stages rebuild from the module now loaded
        // the native stages' images and passes first: the hosts below re-attach their programs to them as they rebuild
        StageResources.DropAll();
        PostStack.DropSpliced();
        SkyStage.DropPrograms();
        ContentPrograms.DropSpliced(keepWanted);
        VkContentCompile.Clear();
        VanillaShader.ClearCache();
        ShaderResource.ClearCache();
        VkPrograms.ClearCache();
        GuiPassVk.RequestReload();
        if (dropVk) AlloyRenderer.VkDropSpliced();
        _log?.Info("AlloyRenderer: module/content chain changed (or alloy.native was edited) -- the spliced programs "
                 + "(lit, content pairs, water, grass, post, sky) and the native stages' images and passes are dropped "
                 + "and rebuild from this module's resource chain");
    }

    /// <summary>What the owned stages ask of the driver beyond its guaranteed floor: three vertex-stage SSBO
    /// blocks (draw, draw index, bones; floor 0) and the fragment sampler budget the lit stage declares. The
    /// bind sites spend units 0..15; past them the lit stage claims by <c>layout(binding)</c> up to the
    /// fluid ground-wetness clipmap, so the honest need is that plus one.</summary>
    internal static readonly int LitUnitsNeed = (int)TextureSlots.FluidGroundWet + 1;
    /// <summary>...and what the SOFT SUN filter asks on top: two more, for the raw cascade views, the highest
    /// units Alloy binds. A driver short of these keeps the lit program -- <see cref="WithoutSunSoft"/> takes
    /// the define out so the two samplers are never declared -- and the sun falls back to its fixed cross.</summary>
    internal static readonly int SunSoftUnitsNeed = (int)TextureSlots.SunShadowDynRaw + 1;

    /// <summary>The define that compiles the sun's blocker search and disc into a stage. It lives in
    /// <c>cx_ownlit_head.glsl</c>, so a dumped stage and any override built from one carry it.</summary>
    internal const string SunSoftDefine = "#define CX_SUN_SOFT 1";

    /// <summary><paramref name="fs"/> with <see cref="SunSoftDefine"/> commented out: the soft sun path
    /// compiles to <c>CxSunTaps</c> alone and the two raw cascade samplers are not declared, which is what a
    /// driver short of <see cref="SunSoftUnitsNeed"/> units needs in order to link the lit program at all.</summary>
    internal static string WithoutSunSoft(string fs)
        => fs.Replace(SunSoftDefine, "// CX-49: the soft sun filter is OFF -- too few fragment texture units for its raw cascade views");

    /// <summary>...and what the SKY-VISIBILITY term asks: one more, the highest unit Alloy binds. A driver
    /// short of it keeps the lit program -- <see cref="WithoutSkyView"/> takes the define out so the map is
    /// never declared -- and the area ambient fills an alley as vanilla does.</summary>
    internal static readonly int SkyViewUnitsNeed = (int)TextureSlots.SkyMap + 1;

    /// <summary>The define that compiles the sky-visibility term into a stage. It lives in
    /// <c>cx_ownlit_head.glsl</c>, so a dumped stage and any override built from one carry it.</summary>
    internal const string SkyViewDefine = "#define CX_SKY_VIEW 1";

    /// <summary><paramref name="fs"/> with <see cref="SkyViewDefine"/> commented out: <c>CxSkyView</c>
    /// compiles to a constant 1 and <c>uSkyMap</c> is not declared, which is what a driver short of
    /// <see cref="SkyViewUnitsNeed"/> units needs in order to link the lit program at all.</summary>
    internal static string WithoutSkyView(string fs)
        => fs.Replace(SkyViewDefine, "// the sky-visibility term is OFF -- too few fragment texture units for its map");

    /// <summary>The defines that compile a lit fragment stage into the deferred twin, spliced after its
    /// <c>#version</c> line: the walk's call sites out (<c>CX_DEFERRED</c>), the G-buffer outputs in
    /// (<c>CX_GBUF_OUT</c>). <c>check-shaders.py</c> splices the identical pair.</summary>
    internal static string WithDeferred(string fs)
    {
        int v = fs.IndexOf("#version", StringComparison.Ordinal);
        if (v < 0) return fs;
        return fs.Insert(fs.IndexOf('\n', v) + 1, "#define CX_DEFERRED 1\n#define CX_GBUF_OUT 1\n");
    }

    /// <summary><see cref="WithDeferred"/> without the sun: <c>cx_defsun_cs</c> adds it once per visible pixel, or the
    /// area has none. Shared by the stock G-buffer program and every content pair's.</summary>
    internal static string WithDeferredNoSun(string fs)
        => ShaderStages.WithDefine(WithDeferred(WithoutSunSoft(fs)), "CX_DEFERRED_SUN 1");

    /// <summary>Resolve one lit program's loose-block members. Called once per program at build, once per
    /// program and twin.</summary>
    internal static LitLoc LitLocs()
    {
        var L = new LitLoc();
        L.Vp = LooseBlock.Loc("uVP"); L.Base = LooseBlock.Loc("uDrawBase");
        L.Tex = LooseBlock.Loc("uTex");
        L.Cut = LooseBlock.Loc("uAlphaCut");
        L.Viz = LooseBlock.Loc("uViz"); L.Oit = LooseBlock.Loc("uOit"); L.OitDim = LooseBlock.Loc("uOitDim"); L.OitGob = LooseBlock.Loc("uOitGob"); L.LightRecOn = LooseBlock.Loc("uLightRecOn");
        L.LightVolMap = LooseBlock.Loc("uLightVolMap"); L.LightVolLive = LooseBlock.Loc("uLightVolLive"); L.DisplayBlend = LooseBlock.Loc("uDisplayBlend"); L.FbBound = LooseBlock.Loc("uFbBound");
        L.Decal = LooseBlock.Loc("uDecal"); L.DecalZ = LooseBlock.Loc("uDecalZ"); L.Solid = LooseBlock.Loc("uSolid");
        L.SunTex = LooseBlock.Loc("uSunShadow"); L.SunDynTex = LooseBlock.Loc("uSunDynShadow");
        L.CubeTex = LooseBlock.Loc("uLocalShadow"); L.CubeDynTex = LooseBlock.Loc("uLocalDynShadow");
        L.CubeCount = LooseBlock.Loc("uLocalCubes");
        L.Probe = LooseBlock.Loc("uProbe");
        L.Capture = LooseBlock.Loc("uCapture"); L.MirrorZ = LooseBlock.Loc("uMirrorZ");
        L.LmPages = LooseBlock.Loc("uLmPages"); L.LmMovers = LooseBlock.Loc("uLmMovers");
        L.Ssao = LooseBlock.Loc("uSsao"); L.SsaoOn = LooseBlock.Loc("uSsaoOn");
        L.SsaoHalf = LooseBlock.Loc("uSsaoHalf");
        L.LightOcc = LooseBlock.Loc("uLightOcc");
        L.Material = LooseBlock.Loc("uMaterial");
        L.AoDirect = LooseBlock.Loc("uAoDirect"); L.AoCutout = LooseBlock.Loc("uAoCutout"); L.AoMapOff = LooseBlock.Loc("uAoMapOff");
        L.SkyVp = LooseBlock.Loc("uSkyVp"); L.SkyTerm = LooseBlock.Loc("uSkyTerm");
        L.Weather = LooseBlock.Loc("uWeather"); L.WeatherLook = LooseBlock.Loc("uWeatherLook");
        L.CoverVp = LooseBlock.Loc("uCoverVp"); L.CoverLayer = LooseBlock.Loc("uCoverLayer");
        L.SnowLook = LooseBlock.Loc("uSnowLook"); L.SnowLight = LooseBlock.Loc("uSnowLight"); L.CoverEsm = LooseBlock.Loc("uCoverEsmP"); L.SnowPom = LooseBlock.Loc("uSnowPom");
        L.WxMapXf = LooseBlock.Loc("uWxMapXf"); L.WxMapP = LooseBlock.Loc("uWxMapP");
        L.WxEdge = LooseBlock.Loc("uWxEdge"); L.WxRun = LooseBlock.Loc("uWxRun"); L.WxCache = LooseBlock.Loc("uWxCache"); L.WxTrackBounds = LooseBlock.Loc("uTrackBounds");
        L.Feat = FeatLocs();
        return L;
    }

    /// <summary>The <see cref="FeatDecl"/> uniform locations of one program, in the order
    /// <see cref="UploadFeatureTerms"/> writes them.</summary>
    internal static FeatLoc FeatLocs() => WithScriptables(new FeatLoc
    {
        Time = LooseBlock.Loc("uTimeOfDay"),
        Wind = LooseBlock.Loc("uAreaWind"),
        Flags = LooseBlock.Loc("uAreaFlags"),
        Cam = LooseBlock.Loc("uCamPos"),
        CamFocus = LooseBlock.Loc("uCamFocus"),
        Player = LooseBlock.Loc("uPlayerPos"),
        Fog = LooseBlock.Loc("uFogParams"),
        FogColor = LooseBlock.Loc("uFogColor"),
        KhDia = LooseBlock.Loc("uKeyholeDia"),
        KhCam = LooseBlock.Loc("uKeyholeCam"),
        Pixel = LooseBlock.Loc("uPixel"),
        LodBias = LooseBlock.Loc("uLodBias"),
        ShaderQuality = LooseBlock.Loc("uShaderQuality"),
        Now = LooseBlock.Loc("uNow"),
        Eye = LooseBlock.Loc("uEyePos"),
        FogSky = LooseBlock.Loc("uFogSky"),
        FogSkyColor = LooseBlock.Loc("uFogSkyColor"),
        FogSun = LooseBlock.Loc("uFogSun"),
        FogSunColor = LooseBlock.Loc("uFogSunColor"),
        FogOrigin = LooseBlock.Loc("uFogOrigin"),
        VFog = LooseBlock.Loc("uVFog"),
        VFogVp = LooseBlock.Loc("uVFogVp"),
        // #346: the ENGINE's own uniform names, because the stage compiles the engine's own file. Renaming
        // any of these means editing spliced content.
        TgtSizeXL = LooseBlock.Loc("targetShapeSizeX"),
        TgtSizeYL = LooseBlock.Loc("targetShapeSizeY"),
        TgtRangeL = LooseBlock.Loc("targetShapeSpellRange"),
        TgtColL = LooseBlock.Loc("targetShapeColour"),
        TgtWorldL = LooseBlock.Loc("targetWorldCoords"),
    });

    /// <summary>The engine's names for its target ints, slot 27 on (<c>SpellTargeting::UpdateSpellTargetingStaticData</c>).</summary>
    private static readonly string[] TgtIntNames = { "targetShape", "targetShapeHarmsEnemies", "targetShapeHarmsAllies",
        "targetShapeHelpsAllies", "targetShapeIgnoresSelf", "targetShapeOriginOnSelf", "targetShapeSpellId",
        "targetShapeFeatId", "targetObjectType" };

    /// <summary>The scriptable block's locations, filled after the struct so the fixed buffers can be
    /// written. Cold -- once per program, at build.</summary>
    private static FeatLoc WithScriptables(FeatLoc loc)
    {
        for (int i = 0; i < TgtInts; i++) loc.TgtInt[i] = LooseBlock.Loc(TgtIntNames[i]);
        for (int i = 0; i < ScriptableSlots; i++)
        {
            loc.SInt[i] = LooseBlock.Loc($"scriptableInt{i + 1}");
            loc.SFloat[i] = LooseBlock.Loc($"scriptableFloat{i + 1}");
            loc.SVec[i] = LooseBlock.Loc($"scriptableVec{i + 1}");
            if (loc.SInt[i] >= 0) loc.SIntLive |= 1 << i;
            if (loc.SFloat[i] >= 0) loc.SFloatLive |= 1 << i;
            if (loc.SVec[i] >= 0) loc.SVecLive |= 1 << i;
        }
        return loc;
    }
}
