using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>UNIFORM UPLOAD. The per-pass scene terms every Alloy stage shares: the feature and fog terms
/// pushed to whichever program's locations the caller names, and the area light, sun cascades, local cubes,
/// probe and light curve staged once into the <c>CxPass</c> block.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The engine's world clock as the shaders see it, for the census. Everything time-varying in
    /// an owned stage derives from this int, so a frozen value is a frozen world.</summary>
    internal static int TimeOfDay => _runtime == null ? 0 : Rt.TimeOfDay;

    internal static Vector2 AreaWind()
        => _runtime == null ? default : new Vector2(Rt.AreaWind.X, Rt.AreaWind.Y);

    /// <summary>The scene's fog colour, linearised. The block stores it display-space -- the stock shaders
    /// lerp toward it AFTER RevertColorSpace -- and the Alloy frame is linear end to end, so the curve comes
    /// off here rather than in every stage that fogs.</summary>
    private static Vector4 FogColour()
        => RustHost.P19BatchesLinearizeFogColor(FrameInputs.FogColor, _capturing, Weather.StormFogTint, Weather.StormFlashFog, AlloyLights.SrgbGamma);

    /// <summary>This frame's fog, packed the way every Alloy stage reads it -- enable, start, end and
    /// intensity/(end-start). Read out of <see cref="FrameInputs"/> (straight off <c>Scene+0x140</c>) rather than
    /// <c>GLRender::m_fog</c>, so a frame where the engine drew nothing still fogs correctly.</summary>
    private static Vector4 PackFog(bool radial)
    {
        float intensity = SceneFog.Intensity(FrameInputs.Interior);
        float end = FrameInputs.FogEnd;
        float start = SceneFog.EffectiveStart(FrameInputs.FogStart, end, radial);
        return RustHost.P19BatchesPackFog(FrameInputs.FogOn, intensity, start, end);
    }

    /// <summary>Just the scene fog -- the ramp's terms, an eye position and the volume's two (<see cref="FogVolume"/>) --
    /// for a program that wants it and none of the rest of <see cref="UploadFeatureTerms"/>. Every stage that fogs
    /// takes all of them from here, or two stages fog the same fragment differently.</summary>
    internal static void UploadFog(in FeatLoc loc)
    {
        RustAlloyFeatTerms t = default;
        FogTerms(ref t);
        WriteFog(in loc, in t);
    }

    /// <summary>The fog half of <see cref="FeatureTerms"/>.</summary>
    private static void FogTerms(ref RustAlloyFeatTerms t)
    {
        Vector3 origin = SceneFog.Origin(out bool radial);
        t.Fog = PackFog(radial);
        t.FogColor = FogColour();
        t.Eye = _eyePos;
        t.FogOrigin = new Vector4(origin, radial ? 1f : 0f);
        // The height layer is anchored to the player's feet: an area carries no ground plane to read, and
        // the runtime block is where the engine keeps the one position that tracks them.
        float playerZ = _runtime == null ? 0f : Rt.PlayerPos.Z;
        SceneFog.Terms(playerZ, _capturing, ref t);
        t.VFog = FogVolume.Terms(_capturing, out t.VFogVp);
    }

    private static void WriteFog(in FeatLoc loc, in RustAlloyFeatTerms t)
    {
        LooseBlock.Set(loc.Fog, t.Fog);
        LooseBlock.Set(loc.FogColor, t.FogColor);
        LooseBlock.Set(loc.Eye, t.Eye);
        LooseBlock.Set(loc.FogOrigin, t.FogOrigin);
        LooseBlock.Set(loc.FogSky, t.FogSky.X, t.FogSky.Y, t.FogSky.Z);
        LooseBlock.Set(loc.FogSkyColor, t.FogSkyColor);
        LooseBlock.Set(loc.FogSun, t.FogSun);
        LooseBlock.Set(loc.FogSunColor, t.FogSunColor);
        LooseBlock.Set(loc.VFog, t.VFog);
        if (t.VFog.X != 0f) LooseBlock.Set(loc.VFogVp, t.VFogVp);
    }

    /// <summary>Feed one program the engine's own live world state -- the same five values its own shaders
    /// read under these names. Once per program per pass; nothing here is per part.</summary>
    internal static void UploadFeatureTerms(in FeatLoc loc, int* viewport)
    {
        FeatureTerms(viewport[2], viewport[3], out RustAlloyFeatTerms t);
        WriteFeatureTerms(in loc, in t);
    }

    /// <summary>The engine's own live world state as values, for a stage of a pass drawn by <paramref name="w"/> x
    /// <paramref name="h"/>: what <see cref="UploadFeatureTerms"/> writes, and what the hosted chain's stage hands Rust
    /// (<c>cx_alloy::stack::FeatTerms</c>). Binds the engine block for the frame as it reads. Hot: allocates nothing.</summary>
    internal static void FeatureTerms(int w, int h, out RustAlloyFeatTerms t)
    {
        t = default;
        // pixelParams is the ONE term not read out of an engine global -- SetUniforms builds it from the
        // window size, and this pass may be rendering into the probe cube instead, so it comes from the
        // viewport actually bound. Everything else below is the engine's own live value.
        t.Pixel = RustHost.P19BatchesPackPixelParams(w, h);
        t.ShaderQuality = AlloyLights.ShaderQuality;
        t.LodBias = PostChain.LodBias;
        t.Now = TexStream.Clock;
        FogTerms(ref t);
        if (_shaderConstF != null)
        {
            float a = _shaderConstF[KeyholeDiaA], b = _shaderConstF[KeyholeDiaB];
            t.KeyholeDia = new Vector3(MathF.Min(a, b), MathF.Max(a, b), _shaderConstF[KeyholeMinZ]);
            t.Has |= RustHost.FeatHasKeyhole;
        }
        // The spell-targeting shape, straight out of the engine's global-constant tables, under the ENGINE's own
        // uniform names, so a content inc_target.shd reads the contract it reads under vanilla. The whole set goes
        // up, though Alloy's own shape reads only part of it. Nothing is converted: the colour is the engine's
        // display-space vec4, mixed inside the same encode bracket the fog uses.
        if (_shaderConstI != null && _shaderConstV != null && _shaderConstV4 != null && _shaderConstF != null)
        {
            for (int i = 0; i < TgtInts; i++) t.TargetInt[i] = _shaderConstI[TgtShape + i];
            t.TargetSize = new Vector3(_shaderConstF[TgtSizeX], _shaderConstF[TgtSizeY], _shaderConstF[TgtRange]);
            t.TargetColour = _shaderConstV4[TgtColour];
            t.TargetWorld = new Vector3(_shaderConstV[0], _shaderConstV[1], _shaderConstV[2]);
            t.Has |= RustHost.FeatHasTarget;
        }
        // The rest of the shared vanilla environment: the CxEngine block (the projection, the calendar, the weather,
        // the wind) and the scriptable entries the spliced stock files gate on. The noir and vision gates are
        // script-set integers, and zero is "off", which an unresolved constant table leaves them at.
        BindEngineBlock();
        if (_shaderConstI != null && _shaderConstF != null && _shaderConstV4 != null)
        {
            // The whole block, not a selection: a content shader that begins reading a slot nobody thought to
            // wire would otherwise compile, link, and read zero -- working under the engine and silently doing
            // nothing under Alloy.
            for (int i = 0; i < ScriptableSlots; i++)
            {
                t.ScriptInt[i] = _shaderConstI[SIntBase + i];
                t.ScriptFloat[i] = _shaderConstF[SFloatBase + i];
                t.SetScriptVec(i, _shaderConstV4[SVecBase + i]);
            }
            t.Has |= RustHost.FeatHasScript;
        }
        if (_runtime == null) return;
        ShaderExposedRuntimeData rt = Rt;
        t.Time = rt.TimeOfDay;
        t.Wind = rt.AreaWind;
        t.Flags = rt.AreaFlags;
        t.Cam = rt.CamPos;
        t.CamFocus = rt.CamFocus;
        t.Player = rt.PlayerPos;
        t.KeyholeCam = new Vector2(rt.CamDist, rt.CamPitch);
        t.Has |= RustHost.FeatHasRuntime;
    }

    /// <summary><paramref name="t"/> by name into the open loose block, each with the lanes its uniform takes; a term
    /// <see cref="RustAlloyFeatTerms.Has"/> lacks is left as it was, but for the target shape's "nothing to draw".</summary>
    private static void WriteFeatureTerms(in FeatLoc loc, in RustAlloyFeatTerms t)
    {
        LooseBlock.Set(loc.Pixel, t.Pixel.X, t.Pixel.Y, t.Pixel.Z);
        LooseBlock.Set(loc.ShaderQuality, t.ShaderQuality);
        LooseBlock.Set(loc.LodBias, t.LodBias);   // -1 where the stage declares none; the block drops it
        LooseBlock.Set(loc.Now, t.Now);
        WriteFog(in loc, in t);
        if ((t.Has & RustHost.FeatHasKeyhole) != 0) LooseBlock.Set(loc.KhDia, t.KeyholeDia.X, t.KeyholeDia.Y, t.KeyholeDia.Z);
        fixed (FeatLoc* l = &loc)
        fixed (RustAlloyFeatTerms* v = &t)
        {
            if ((t.Has & RustHost.FeatHasTarget) != 0)
            {
                for (int i = 0; i < TgtInts; i++) LooseBlock.Set(l->TgtInt[i], v->TargetInt[i]);
                LooseBlock.Set(loc.TgtSizeXL, t.TargetSize.X);
                LooseBlock.Set(loc.TgtSizeYL, t.TargetSize.Y);
                LooseBlock.Set(loc.TgtRangeL, t.TargetSize.Z);
                LooseBlock.Set(loc.TgtColL, t.TargetColour);
                LooseBlock.Set(loc.TgtWorldL, t.TargetWorld.X, t.TargetWorld.Y, t.TargetWorld.Z);
            }
            else
            {
                // The shape's own "nothing to draw" answer is targetShape 0 AND range 0; the object type is the
                // other half of it, and 0 there is what the engine writes when the cursor is over nothing.
                LooseBlock.Set(l->TgtInt[TgtObjType - TgtShape], 0);
                LooseBlock.Set(l->TgtInt[0], 0);
            }
            // Only the live slots, so a program that declares none makes no calls at all.
            if ((t.Has & RustHost.FeatHasScript) != 0)
            {
                for (int m = l->SIntLive; m != 0; m &= m - 1)
                { int i = BitOperations.TrailingZeroCount(m); LooseBlock.Set(l->SInt[i], v->ScriptInt[i]); }
                for (int m = l->SFloatLive; m != 0; m &= m - 1)
                { int i = BitOperations.TrailingZeroCount(m); LooseBlock.Set(l->SFloat[i], v->ScriptFloat[i]); }
                for (int m = l->SVecLive; m != 0; m &= m - 1)
                {
                    int i = BitOperations.TrailingZeroCount(m);
                    LooseBlock.Set(l->SVec[i], v->ScriptVecAt(i));
                }
            }
        }
        if ((t.Has & RustHost.FeatHasRuntime) == 0) return;
        LooseBlock.Set(loc.Time, t.Time);
        LooseBlock.Set(loc.Wind, t.Wind);
        LooseBlock.Set(loc.Flags, t.Flags);
        LooseBlock.Set(loc.Cam, t.Cam);
        LooseBlock.Set(loc.CamFocus, t.CamFocus);
        LooseBlock.Set(loc.Player, t.Player);
        LooseBlock.Set(loc.KhCam, t.KeyholeCam.X, t.KeyholeCam.Y);
    }

    /// <summary>ADR 0026: the lit stage's <c>uMaterial</c> -- (modern model, directional ambient, specular AA, no
    /// grazing rise on legacy materials). The two refinements ride on the model; the grazing switch does not.</summary>
    private static Vector4 MaterialModel
    {
        get
        {
            bool modern = Lighting.Brdf.V;
            return new Vector4(modern ? 1f : 0f, modern ? Lighting.AmbientDir.V : 0f, modern && Lighting.SpecAa.V ? 1f : 0f, Lighting.Grazing.V ? 0f : 1f);
        }
    }

    /// <summary><see cref="MaterialModel"/> into the open loose block, for a stage still filled here.</summary>
    internal static void UploadMaterialModel(int loc) => LooseBlock.Set(loc, MaterialModel);

    /// <summary>The <c>CxPass</c> block's binding point, pinned by <see cref="UboSlots.Pass"/> against
    /// <c>cx_pass.glsl</c>'s own <c>layout(std140, binding = 0)</c>.</summary>
    internal const uint PassBinding = UboSlots.Pass;
    /// <summary>The block's std140 size, 5744 by glslang reflection, rounded to a vec4.</summary>
    internal const int PassBytes = 5744;
    /// <summary>Member byte offsets in <c>CxPass</c>, read off glslang's std140 reflection of
    /// <c>cx_pass.glsl</c>. The declaration is pinned by <see cref="RendererContract.SelfCheck"/>; reorder a
    /// member and these move with it. The two float arrays are std140's 16-byte stride.</summary>
    internal const int PbLight = 0, PbDynPage = 1024, PbFade = 2048, PbSunVp = 3072, PbSunTexel = 3328,
                       PbSunBias = 3344, PbSunDyn = 3360, PbSunRadius = 3376, PbLocalSoft = 3392, PbLocalPcss = 3408,
                       PbSunFocus = 3424, PbSunCascades = 3436, PbAmbient = 3440, PbLocalFloor = 3452, PbDiffuse = 3456,
                       PbProbeMips = 3468, PbDir = 3472, PbProbeGain = 3484, PbLocalPlane = 3488, PbSceneEnv = 3496,
                       PbTile = 3504, PbGrid = 3520, PbReach = 3532, PbFalloff = 3536, PbWrap = 3548, PbZ = 3552,
                       PbAtten = 3560, PbHot = 3568, PbSss = 3576, PbWrapN = 3584, PbDayDim = 3588, PbRelevance = 3592,
                       PbBounds = 3600, PbShBudget = 3604, PbLightFloor = 3608, PbFullModel = 3612,
                       PbSunPenum = 3616, PbSearchTaps = 3620, PbBorderBox = 3632, PbBorderColor = 3648,
                       PbShadeMap = 3664, PbShadeSlope = 3680, PbShade = 3696;
    /// <summary>The sun terms the last staged pass block carried -- the cascade count, the fourth column of
    /// <c>uSunVp[0]</c> and the live focus. The receiver's own witness, for the <c>[sunrx]</c> clause on
    /// <c>CasterPass</c>'s period line.</summary>
    private static int _rxSunN;
    private static Vector4 _rxSunVp3;
    private static Vector3 _rxSunFocus, _rxAreaDif, _rxAreaDir;

    /// <summary>The sun half of the last pass block, for the period line. Cold.</summary>
    internal static string SunRxNote()
        => $"rx: uSunCascades={_rxSunN} uSunVp[0].col3=({_rxSunVp3.X:F3},{_rxSunVp3.Y:F3},{_rxSunVp3.Z:F3},{_rxSunVp3.W:F3}) " +
           $"uSunFocus=({_rxSunFocus.X:F1},{_rxSunFocus.Y:F1},{_rxSunFocus.Z:F1}) " +
           $"uAreaDiffuse=({_rxAreaDif.X:F3},{_rxAreaDif.Y:F3},{_rxAreaDif.Z:F3}) " +
           $"uAreaDir=({_rxAreaDir.X:F2},{_rxAreaDir.Y:F2},{_rxAreaDir.Z:F2}) binds={PassBinds}";

    /// <summary>The block as staged. Native, taken once, so a refill allocates nothing.</summary>
    private static NativeBuffer<byte> _passStage;
    /// <summary>This period's <see cref="BindPass"/> calls -- every program switch that took the pass terms.</summary>
    internal static int PassBinds;
    /// <summary>This period's binds that drew through another view's cluster table, walking it whole (the planar
    /// mirror). The screen's own passes must not be among them.</summary>
    internal static int PassBindsBorrowed;

    /// <summary>Zero the pass block clause's period counts.</summary>
    private static void ResetPassPeriod() { PassBinds = 0; PassBindsBorrowed = 0; _ps.Built = 0; _ps.Misses = 0; _ps.Valid = false; }

    /// <summary>The [alloy] line's pass block clause.</summary>
    private static string PassNote()
        => $"pass block {(float)PassBinds / Counters._frames:F1} binds/frame, {(float)_ps.Built / Counters._frames:F0} built/frame, {_ps.Misses} misses "
         + $"({(float)PassBindsBorrowed / Counters._frames:F1} through another view's cluster table)";

    /// <summary>Everything a pass block's bytes follow that can change inside a frame. A new frame always builds: the
    /// temporal phase moves with it, and it is when a retuned knob lands.</summary>
    private readonly record struct PassKey(int Frame, int X, int Y, int W, int H, float Near, float Far, float LodScale,
                                           bool Capturing, bool Planar, bool ProbeReady, bool SceneEnv,
                                           bool Cascades, bool Cubes, int CascadeCount, int CubeCount,
                                           bool HasAmbient, Vector3 Ambient, bool HasDiffuse, Vector3 Diffuse, Vector3 Dir,
                                           bool HasBorder, bool BorderFade, Vector2 AreaExtent, bool BorderIndoors,
                                           AlloyLights.TableKey Table, int Shade);

    /// <summary>One frame in this many, a bind that would reuse the block refills it anyway and compares. Power of two.</summary>
    private const int PassAuditEvery = 64;
    private const int PassMissLines = 8;

    /// <summary>The staged block's key, its stamp for the arena's copy, and the period's counts.</summary>
    private sealed class PassStageState
    {
        public PassKey Key;
        public bool Valid, Borrowed;
        public long Stamp, Built, Misses;
    }
    private static readonly PassStageState _ps = new();

    /// <summary>This pass's shared scene terms into the <c>CxPass</c> staging block, then the program's own
    /// <c>uLocalCubes</c>. Called at each program switch; a bind of the view already staged reuses the block, which
    /// reaches the GPU when a pass copies it into the frame arena.</summary>
    internal static void BindPass(int locCubes, int* viewport, float near, float far)
    {
        StagePass(viewport, near, far);
        // a Vulkan pass reads the staged block and binds its own shadow maps
        LooseBlock.Set(locCubes, PassCubes);
    }

    /// <summary><c>uLocalCubes</c>: the cube maps a lit stage may read, none while the bake's are stale.</summary>
    private static int PassCubes => CasterPass.CubesFresh ? CasterPass.CubeCount : 0;

    /// <summary>The pass block for this view alone, staged or reused. No loose member is written, so a bind that
    /// reuses its own loose block can keep the pass block current for the view without opening a capture.</summary>
    internal static void StagePass(int* viewport, float near, float far)
    {
        PassBinds++;
        PassStageState ps = _ps;
        bool hasBorder = Db.TileBuild.HasBorder;
        bool borderIndoors = FrameInputs.Interior || !SceneFog.TrySky(out _) || FrameInputs.Blind;
        var key = new PassKey(_frameSeq, viewport[0], viewport[1], viewport[2], viewport[3], near, far, _lodScale,
                              _capturing, _planar, EnvProbe.Ready, _sceneEnv,
                              CasterPass.CascadesFresh, CasterPass.CubesFresh, CasterPass.CascadeCount, CasterPass.CubeCount,
                              FrameInputs.HasAreaAmbient, FrameInputs.AreaAmbient, FrameInputs.HasAreaDiffuse,
                              FrameInputs.AreaDiffuse, FrameInputs.AreaDiffuseDir,
                              hasBorder, Renderer.BorderFade.V, FrameInputs.AreaExtent, borderIndoors, AlloyLights.Table, StageResources.ShadeGen);
        if (!ps.Valid || key != ps.Key)
        {
            ps.Borrowed = !FillPass(viewport, near, far);
            ps.Key = key; ps.Valid = true;
            ps.Built++;
        }
        else if ((_frameSeq & (PassAuditEvery - 1)) == 0) AuditPass(viewport, near, far);
        if (ps.Borrowed) PassBindsBorrowed++;
    }

    /// <summary>The whole block, from this pass's state. False when it draws through another view's cluster table.</summary>
    private static bool FillPass(int* viewport, float near, float far)
    {
        byte* b = PassBegin();
        FillPassBlock((PassBlock*)b);
        return AlloyLights.FillDraw(b, viewport, near, far);
    }

    /// <summary>Refill a block the key called current and compare: a difference is an input the key does not hold, named
    /// because the reuse would have drawn the old bytes until the next frame. The refill stands.</summary>
    private static void AuditPass(int* viewport, float near, float far)
    {
        Span<byte> was = stackalloc byte[PassBytes];
        PassStaged.CopyTo(was);
        long stamp = _ps.Stamp;
        _ps.Borrowed = !FillPass(viewport, near, far);
        _ps.Valid = true;
        if (PassStaged.SequenceEqual(was)) { _ps.Stamp = stamp; return; }
        if (++_ps.Misses <= PassMissLines) _log?.Always("AlloyRenderer: pass block MISS: an input changed inside the frame that the reuse key does not hold");
    }

    /// <summary>The staging block, zeroed, for a caller that fills it itself (the lightmap bake's one light).</summary>
    internal static byte* PassBegin()
    {
        _ps.Valid = false;
        _ps.Stamp++;
        _passStage.Take(PassBytes);
        return _passStage.Pointer;
    }

    /// <summary>The staged block's bytes, as long as the allocation; empty before the first <see cref="PassBegin"/>.</summary>
    internal static ReadOnlySpan<byte> PassStaged => _passStage.Span;

    /// <summary>Every <c>CxPass</c> member from this pass's state: the engine's area terms, the cascade and
    /// cube receivers as <see cref="CasterPass"/> published them, and the probe. A stale cascade or cube set
    /// leaves its half zero, which the receivers read as nothing to sample.</summary>
    private static void FillPassBlock(PassBlock* blk)
    {
        if (!FrameInputs.HasAreaAmbient && !Diag._ambientFallbackLogged)
        {
            Diag._ambientFallbackLogged = true;
            _log?.Info("AlloyRenderer: no area ambient captured yet -- Alloy lit parts on the grey stand-in " +
                       "(if this persists, SetLightGL's index -1 path never fired)");
        }
        bool cascadesFresh = CasterPass.CascadesFresh;
        bool cubesFresh = CasterPass.CubesFresh;
        bool hasBorder = Db.TileBuild.HasBorder;
        bool borderIndoors = FrameInputs.Interior || !SceneFog.TrySky(out _) || FrameInputs.Blind;
        var inp = new RustPassBlockFillIn
        {
            AreaAmbient = FrameInputs.AreaAmbient,
            AmbientScale = AlloyLights.AmbientScale,
            AreaDiffuse = FrameInputs.AreaDiffuse,
            SunScale = AlloyLights.SunScale,
            AreaDiffuseDir = FrameInputs.AreaDiffuseDir,
            DefaultAmbient = DefaultAmbient,
            StormAmbientTint = Weather.StormAmbientTint,
            StormSunDim = Weather.StormSunDim,
            StormFlashAmbient = Weather.StormFlashAmbient,
            SunWorldBias = _sunWorldBias,
            StormFlashDiffuse = Weather.StormFlashDiffuse,
            LocalFloor = AlloyLights.ShadowFloor,
            SunFocus = cascadesFresh ? CasterPass.SunFocusLive : default,
            ShadowSource = AlloyLights.ShadowSource,
            ShadowTaps = Shadows.Taps.V,
            ShadowDist = AlloyLights.ShadowDist,
            SunPenumScale = CasterPass.SunPenumbraScale,
            SearchTaps = Shadows.Search.V,
            LodScale = _lodScale,
            ShadowDiscPx = AlloyLights.ShadowDiscPx,
            ShadowSoft = AlloyLights.ShadowSoft,
            ShadowNearWorld = AlloyLights.ShadowNearWorld,
            ShadowCap = AlloyLights.ShadowCap,
            ShBudget = AlloyLights.ShadowPerPixel,
            LightFloor = AlloyLights.LightFloor,
            FullModel = AlloyLights.FullModel,
            CubeNearPlane = cubesFresh ? CasterPass.CubeNearPlane : 0f,
            CubeFaceSize = cubesFresh ? CasterPass.CubeFaceSize : 0f,
            ProbeMips = EnvProbe.Mips,
            ProbeGain = EnvProbe.Gain,
            AreaExtentX = FrameInputs.AreaExtent.X,
            AreaExtentY = FrameInputs.AreaExtent.Y,
            FarDist = Lighting.FarDist.V,
            SrgbGamma = AlloyLights.SrgbGamma,
            FrameSeq = _frameSeq,
            CascadeCount = cascadesFresh ? CasterPass.CascadeCount : 0,
            CubeCount = cubesFresh ? CasterPass.CubeCount : 0,
            HasAreaAmbient = FrameInputs.HasAreaAmbient ? (byte)1 : (byte)0,
            HasAreaDiffuse = FrameInputs.HasAreaDiffuse ? (byte)1 : (byte)0,
            Capturing = _capturing ? (byte)1 : (byte)0,
            CascadesFresh = cascadesFresh ? (byte)1 : (byte)0,
            CubesFresh = cubesFresh ? (byte)1 : (byte)0,
            RawSearch = RawSearch ? (byte)1 : (byte)0,
            TaaLive = PostStack.TaaLive ? (byte)1 : (byte)0,
            ProbeLive = ProbeLive ? (byte)1 : (byte)0,
            SceneEnv = _sceneEnv ? (byte)1 : (byte)0,
            HasBorder = hasBorder ? (byte)1 : (byte)0,
            BorderFade = Renderer.BorderFade.V ? (byte)1 : (byte)0,
            BorderIndoors = borderIndoors ? (byte)1 : (byte)0,
        };
        PassBlock.Fill(
            blk, in inp,
            cascadesFresh ? CasterPass.CascadeVp.AsSpan() : ReadOnlySpan<float>.Empty,
            cascadesFresh ? CasterPass.CascadeTexel.AsSpan() : ReadOnlySpan<float>.Empty,
            cascadesFresh ? CasterPass.CascadeRange.AsSpan() : ReadOnlySpan<float>.Empty,
            cascadesFresh ? CasterPass.SunDynMask.AsSpan() : ReadOnlySpan<float>.Empty,
            cascadesFresh ? CasterPass.CascadeFitRadius.AsSpan() : ReadOnlySpan<float>.Empty,
            cubesFresh ? MemoryMarshal.Cast<CubeCaster, float>(CasterPass.CubeLight.AsSpan()) : ReadOnlySpan<float>.Empty,
            cubesFresh ? CasterPass.CubeDynPage.AsSpan() : ReadOnlySpan<float>.Empty,
            cubesFresh ? CasterPass.CubeFade.AsSpan() : ReadOnlySpan<float>.Empty,
            FrameInputs.Interior ? ReadOnlySpan<float>.Empty : StageResources.Shade());

        // Cold (read once per period by CasterPass's [sunrx] clause): what this pass block ACTUALLY carries
        // for the sun, taken off the staged bytes rather than off the publisher, so the witness cannot
        // disagree with what the receiver samples.
        _rxSunN = blk->SunCascades;
        _rxSunVp3 = new Vector4(blk->SunVp[0].M41, blk->SunVp[0].M42, blk->SunVp[0].M43, blk->SunVp[0].M44);
        _rxSunFocus = blk->SunFocus;
        _rxAreaDif = blk->Diffuse;
        _rxAreaDir = blk->Dir;
    }

    /// <summary>Vanilla's <c>AurGetTileColor()</c> multiplier: half the display-space area directional diffuse
    /// (<c>CNWCArea::SetGlobalLightDiffuse</c> @0x802510), or white before an area diffuse has been read.</summary>
    internal static Vector3 VanillaBorderColor(bool hasDiffuse, Vector3 linearDiffuse)
        => RustHost.P19BatchesVanillaBorderColor(hasDiffuse, linearDiffuse, AlloyLights.SrgbGamma);

    /// <summary>May this pass sample the IBL probe? Never during a capture: sampling an image that is an
    /// attachment of the target being written is undefined, and the capture draws through the lit stage.</summary>
    private static bool ProbeLive => (!_capturing || _planar) && EnvProbe.Ready;

    /// <summary>The blocker search has its raw views: Vulkan's bake binds its own.</summary>
    private static bool RawSearch => true;
}
