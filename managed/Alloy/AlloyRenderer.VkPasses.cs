using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The program and diffuse a gathered pass last listed a bind for: a change lists a new one.</summary>
    private struct VkBound
    {
        public VkProg? Prog;
        public int Tex;
    }

    /// <summary>How one range of batches draws: the depth rule it inherits, whether it is the wash interiors' pass, the
    /// split washes' interiors having run, the attachment set, and what its lit draws do with the decal layer
    /// (<see cref="DecalLayer.ModeFold"/> for a surface pass, <see cref="DecalLayer.ModeSkip"/> for the blended one).</summary>
    private readonly record struct VkRange(bool MatchDepth, bool DepthMask, bool Interior, bool SplitRan, VkTargets Targets,
                                           bool Gbuf, int Decal = DecalLayer.ModeNone, VkOitPart Oit = VkOitPart.All);

/// <summary>The frame's tail after the scene, as every frame and the still-frame golden run it: the post chain and
    /// stack from <paramref name="hdr"/> into <paramref name="screen"/>, then the outline, the vanilla glow and the trigger
    /// highlight over it. False (logged) when the frame has no way to the screen.</summary>
    internal static bool VkPostTail(VkBackend vk, CommandList cl, ImageId hdr, ImageId depth, ImageId screen, Matrix4x4* vp,
                                    Matrix4x4* vpClean, in Matrix4x4 view, in Matrix4x4 proj, int* viewport, int* display,
                                    float near, float far, ExtenderLog log)
    {
        cl.BeginLabel("post"u8);
        if (!PostStack.RecordVk(vk, cl, hdr, depth, vp, vpClean, viewport, display, near, far, proj.M34 != 0f ? 2f * MathF.Atan(1f / proj.M22) : 0f, log)) return false;
        VkWarmGlow(vk, screen, log);
        VkHighlightComposite(vk, cl, screen, depth, *vpClean, display, log);
        if (!VkGlowPass(vk, cl, _vkc, screen, view, proj, display, log)) return false;
        TriggerHighlight.DrawVk(vk, cl, screen, depth, *vpClean, display, log);
        cl.EndLabel();
        return true;
    }

    /// <summary>Which blended batches a range draws under OIT: all of them, the accumulation's (counting the rest), or
    /// only the ones that sat it out (<see cref="Issue.SitsOitOut"/>).</summary>
    private enum VkOitPart : byte { All, Accum, Hosted }

    /// <summary>The colour bracket into <paramref name="cl"/> after the cull: uploads, the depth prepass, the opaque,
    /// cutout and wash-interior pass into the scene colour and G-buffer, the blended and additive pass, then the post chain
    /// and stack into <paramref name="screen"/>. False (logged) when the device refused something.</summary>
    internal static bool VkRecordFrame(VkBackend vk, CommandList cl, ImageId screen, in Matrix4x4 vp, in Matrix4x4 vpClean,
                                       in Matrix4x4 view, in Matrix4x4 proj, int* viewport, int* display, float near,
                                       float far, bool lightingOn, bool perspective, int groups, ExtenderLog log,
                                       ref VulkanFrame.RecordPhaseTicks rec)
    {
        long tUp0 = System.Diagnostics.Stopwatch.GetTimestamp();
        int w = viewport[2], h = viewport[3];
        if (!VkEnsure(vk, w, h, log)) return false;
        VkPrewarm(vk, log);
        VkColourState s = _vkc;
        s.FrameNow = TexStream.Clock;
        VkArenaRewind();
        s.Drawn = s.Skipped = 0;
        s.Snapshot.BeginFrame();
        cl.BeginLabel("uploads"u8);
        if (!VkUploads(vk, cl)) return false;
        cl.EndLabel();
        cl.BeginLabel("content stages"u8);
        StageResources.VkRun(vk, cl, viewport, _capturing, log);
        cl.EndLabel();
        long tShd0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Uploads = tShd0 - tUp0;
        if (!VkRecordShadow(cl)) return false;
        VkSkyFollow(vk);
        if (CasterPass.VkSkyTake(out ImageId sky, out var skyFit))
        {
            cl.BeginLabel("sky bake"u8);
            VkSkyBake(vk, cl, sky, in skyFit, log);
            cl.EndLabel();
        }
        // the weather's surface maps off the cover layer the bake just landed, ahead of every stage that reads them
        cl.BeginLabel("weather surface"u8);
        VkWeatherSurface(vk, cl, log);
        cl.EndLabel();
        long tLm0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Shadow = tLm0 - tShd0;
        // the lightmap's slot: its static cubes were queued by the shadow bracket and baked by the flush just above
        cl.BeginLabel("lightmap bake"u8);
        if (lightingOn) LightmapBake.VkRun(vk, cl, _capturing, _frameSeq);
        cl.EndLabel();
        long tScene0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Lightmap = tScene0 - tLm0;
        // the froxel table every lit stage walks: ahead of the opaque class, whose forward-only parts light themselves
        cl.BeginLabel("light clusters"u8);
        VkClusterBuild(vk, cl, log);
        cl.EndLabel();
        // the submit the async fog waits on: the bake, the froxel table and the uploads it reads are in it, and the
        // prepass through the sky run beside it. On the default synchronous path the volume builds right here, ahead of
        // the G-buffer and the sky, so every pass of this frame reads this frame's sum instead of splitting across two.
        VkHandOverStandIns(cl);
        bool fogRuns = FogVolume.Runs(Weather.VeilShare > 0f, VolumetricFog.Enabled.V);
        bool asyncFog = vk.HasAsync && VolumetricFog.Async.V && fogRuns && perspective && lightingOn && !_capturing;
        if (asyncFog)
        {
            if (!vk.Submit(cl)) return false;
        }
        else if (fogRuns && perspective && lightingOn && !_capturing)
        {
            cl.BeginLabel("fog volume"u8);
            VkFogPass(vk, cl, view, vpClean, viewport, near, far, perspective, lightingOn, log);
            cl.EndLabel();
        }
        else
        {
            // Keep retired-resource cleanup and the not-built view updated without emitting empty async/graphics submits.
            VkFogPass(vk, cl, view, vpClean, viewport, near, far, perspective, lightingOn, log);
        }
        bool indirect = CullPassVk.Ran;
        int viz = _capturing ? 0 : _lightViz;
        bool gbuf = lightingOn && perspective && Lighting.Deferred.V && (viz == 0 || viz == VizLightFrom);
        bool wantG3 = gbuf && Weather.WantG3;
        bool refl = VkSsrArm(vk, w, h, gbuf, viz, log);
        VkTargets colour = !gbuf ? VkTargets.Forward
                         : wantG3 ? (refl ? VkTargets.ColourRefl : VkTargets.Colour)
                                  : (refl ? VkTargets.ColourReflDry : VkTargets.ColourDry);
        s.GbufWritten = gbuf;
        s.G3Written = wantG3;
        s.MoverDebt = gbuf && VkMoverDebtActive();
        // Dedicated deferred sun pass on dry/rain outdoor frames with active cascades and non-zero sun diffuse;
        // zero-sun nights (dry, rain, or snow) bind LitDeferredNoSun directly with no cx_defsun_cs dispatch while
        // cx_wx_litprobe keeps ambient powder rim and point-light sparkle active; any remaining CascadeCount == 0
        // frame (non-zero sun without cascades, e.g. Tavern or interiors) binds LitDeferredNoSoft to strip CX_SUN_SOFT.
        bool hasCascades = CasterPass.CascadesFresh && CasterPass.CascadeCount > 0;
        bool hasSunDiffuse = (FrameInputs.HasAreaDiffuse && FrameInputs.AreaDiffuse != Vector3.Zero)
                          || Weather.StormFlashDiffuse != Vector3.Zero;
        bool hasSnow = Weather.SnowShown > 0f
                    || (Weather.Enabled.V && Weather.CurrentKind == Weather.Kind.Snow && Weather.Density > 0f);
        bool sunDeferred = gbuf && !_capturing && viz == 0 && hasCascades && hasSunDiffuse
                        && !hasSnow && Weather.Viz.V == 0
                        && VkDefSunReady(vk, s, log);
        bool noSunGbuf = !sunDeferred && gbuf && !_capturing && viz == 0 && !hasSunDiffuse
                      && Weather.Viz.V == 0
                      && VkDefNoSunGbufReady(vk, s, log);
        bool noSoftGbuf = !sunDeferred && !noSunGbuf && gbuf && !_capturing && viz == 0 && !hasCascades
                       && VkDefNoSoftGbufReady(vk, s, log);
        _vkdef.SunActive = sunDeferred;
        _vkdef.SunGbufActive = sunDeferred || noSunGbuf;
        _vkdef.NoSoftGbufActive = noSoftGbuf;

        VkIdBegin(vk, w, h, log);
        cl.BeginLabel("prepass"u8);
        if (!VkPrepass(cl, s, vp, viewport, near, far, indirect, CullPassVk.PhasePrepass)) return false;
        cl.EndLabel();
        if (indirect && _depthPrepass)
        {
            cl.BeginLabel("hi-Z"u8);
            CullPassVk.BuildHiZ(vk, cl, s.Depth, w, h);
            cl.EndLabel();
            if (CullPassVk.RetestPending)
            {
                cl.BeginLabel("retest"u8);
                CullPassVk.RecordRetest(cl);
                if (!VkPrepass(cl, s, vp, viewport, near, far, indirect, CullPassVk.PhaseRetest)) return false;
                cl.EndLabel();
            }
        }
        if (indirect)
        {
            cl.BeginLabel("colour cull"u8);
            CullPassVk.RecordColour(cl);
            cl.EndLabel();
        }
        // the depth the colour pass's draws may not sample (it is their own attachment) and the AO pass reads,
        // as it stood when the prepass finished -- which is the depth the lit stage's ownership test is against
        cl.BeginLabel("AO"u8);
        if (_depthPrepass)
            VkCopyDepth(cl, s);
        fixed (Matrix4x4* pr = &proj) SsaoPassVk.Record(vk, cl, s.DepthRead, _depthPrepass, pr, vp, vpClean, viewport, log);
        cl.EndLabel();
        cl.BeginLabel("decals"u8);
        // CX-273: the ground decals into their layer, off the list the cull just compacted and against the prepass
        // depth, before the first surface that folds them in is drawn
        if (!VkDecalPass(vk, cl, _gOpaqueEnd, DecalEnd(), vp, viewport, near, far,
                         lightingOn && perspective && !_capturing && _depthPrepass && viewport[0] == 0 && viewport[1] == 0,
                         indirect, log)) return false;
        cl.EndLabel();

        cl.BeginLabel("G-buffer"u8);
        // The rig was staged before the prepass. UploadedLights covers live and baked tile-volume lights.
        bool keep = _capturing || viz != 0 || NeedsSurfaceRecords(AlloyLights.UploadedLights, s.MoverDebt, Weather.Film, AlloyLights.Volume.Baked > 0, sunDeferred);
        if (!VkGbufPass(vk, cl, s, vp, viewport, near, far, indirect, colour, gbuf, wantG3, refl, keep, log, out bool cover)) return false;
        cl.EndLabel();

        // the sky after the G-buffer writers rather than between them as GL's graph has it: the dome draws only
        // where nothing wrote depth, so a cutout drawn before it covers exactly the pixels it would have covered
        cl.BeginLabel("sky"u8);
        if (!VkRecordSky(vk, cl, s, vp, viewport, near, far, log)) return false;
        cl.EndLabel();
        cl.BeginLabel("storm sky"u8);
        if (!VkStormSkyPass(vk, cl, s, vp, proj, viewport, log)) return false;
        cl.EndLabel();
        if (asyncFog)
        {
            // the fog volume on the async queue, beside the prepass through the sky recorded above: those fog through last
            // frame's sum, so every stage that fogs itself after them reads this one
            CommandList al = s.Async!;
            al.Reset();
            al.BeginLabel("fog volume"u8);
            VkFogPass(vk, al, view, vpClean, viewport, near, far, perspective, lightingOn, log);
            al.EndLabel();
            if (!vk.Submit(al) || !vk.SubmitAlongside(cl)) return false;
        }
        // ...and then ADR 0029's dispatches, at the graph's own place: after the cutout pass and the sky,
        // before the blended one. A sky pixel has no G-buffer record, so both passes leave it alone.
        // Only outer labels receive Vulkan GPU timestamps, so VkDeferred emits its own top-level labels
        // ("deferred sun", "light volume", "def shadow", "def debt", "def walk", "def film") directly.
        VkDeferred(vk, cl, vp, view, proj, viewport, near, far, indirect ? CullPassVk.Slots(CullPassVk.PhaseColour) : s.Slots, log);
        // the passes the reactive mask covers, the coverage layer's first, add their own coverage, so it starts at zero
        cl.BeginLabel("reactive clear"u8);
        VkReactiveBegin(cl, s, log);
        cl.EndLabel();
        // the fog over bare sky ahead of the coverage layer, grass, reflections and blended passes: A2C resolves its MSAA
        // samples over s.Hdr, grass blits it and blends soft fringes over it, and fogging later leaves dark silhouettes
        // on partial coverage or double-fogs fragments that kept depth 0
        PostStack.SkyFogVk(vk, cl, s.Hdr, s.Depth, w, h, SkyDomeDrew || _capturing, log);
        // the coverage layer at the graph's own place: seeded from the frame the deferred walk just lit
        cl.BeginLabel("coverage"u8);
        if (cover && !VkCoverPass(cl, s, vp, viewport, near, far, indirect)) return false;
        cl.EndLabel();
        // the grass class where GL's graph has it: after the deferred lights it is lit beside, before the blended one
        long tGrass0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Scene = tGrass0 - tScene0;
        cl.BeginLabel("grass"u8);
        if (!VkGrassPass(vk, cl, s, vp, viewport, near, far, lightingOn, log)) return false;
        cl.EndLabel();
        long tRest0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Grass = tRest0 - tGrass0;
        // the reflections at the graph's own place: after the deferred walk, before the blended class
        cl.BeginLabel("reflections"u8);
        VkSsrRun(vk, cl, vp, view, proj, viewport, near, far, lightingOn && perspective, log);
        cl.EndLabel();

        long tBlend0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Reflections = tBlend0 - tRest0;
        cl.BeginLabel("blended"u8);
        bool washes = _gOpaqueEnd < _gBlendEnd;
        Span<ColorAttachment> colors = stackalloc ColorAttachment[ColourTargets];
        bool ok = true;
        bool oit = VkOitArm(vk, w, h, log);
        VkHandOverReads(cl, s);
        cl.BeginLabel("glow occluder"u8);
        if (!VkHighlightGather(vk, cl, s, vp, viewport, near, far, groups, log)) return false;
        cl.EndLabel();
        if (oit)
        {
            cl.BeginLabel("oit front depth"u8);
            VkOitFrontDepth(cl, s, w, h, vp, viewport, near, far, indirect);
            cl.EndLabel();
        }
        int arena0 = s.ArenaUsed;
        var b = new VkBound { Tex = -1 };
        VkWorldBegin(oit ? WorldKindOit : WorldKindBlended);
        var fwd = new VkRange(false, true, false, washes, VkTargets.Forward, false, VkDecalSkip);
        // the layer's readers are done with the blended range: additive takes it as GL does after DecalLayer.End
        VkRange add = fwd with { DepthMask = false, Decal = DecalLayer.ModeNone };
        bool disp = false, hdrDisplayed = false, needForwardPass = true;
        bool wantDisp = !_capturing && viz == 0 && _gOpaqueEnd < _gBlendEnd && VkHdrSpaceReady(vk, log);
        if (oit)
        {
            bool oitDisp = wantDisp && OitPass.Viz == 0;
            bool oitFoliage = lightingOn && perspective && !_capturing && viz == 0 && Lighting.OitFoliage.V
                           && !hasSnow && Weather.Viz.V == 0 && VkOitFoliageActive(vk, w, h, log);
            long oitBefore = s.Drawn;
            s.Oit = true;
            s.OitFoliage = oitFoliage;
            s.OitOut = 0;
            s.DisplayBlend = oitDisp;
            ok &= VkIssue(ref b, _gOpaqueEnd, _gBlendEnd,
                          fwd with { DepthMask = false, Targets = oitFoliage ? VkTargets.OitFoliage : VkTargets.Oit, Oit = VkOitPart.Accum },
                          vp, viewport, near, far, indirect);
            // the accumulation's own pass, recorded while its binds still read the front depth (s.Oit); one with no
            // batch is the pair's clear alone, which only the visualiser reads
            if (ok && (_vkWorld.NBatches > 0 || OitPass.Viz != 0))
            {
                cl.BeginLabel("oit accum"u8);
                ok = VkOitFlush(cl, s, arena0, w, h, oitFoliage, indirect);
                cl.EndLabel();
            }
            else VkWorldAbandon(arena0);
            s.Oit = false;
            s.OitFoliage = false;
            s.DisplayBlend = false;
            s.LightRec = false;
            b.Prog = null;
            if (!ok) return false;
            bool oitDrew = s.Drawn > oitBefore;
            if (oitFoliage && oitDrew)
            {
                cl.BeginLabel("oit foliage"u8);
                if (!VkOitFoliageLight(vk, cl, s, vp, view, proj, viewport, near, far,
                                       indirect ? CullPassVk.Slots(CullPassVk.PhaseColour) : s.Slots, oitDisp, log))
                    return false;
                cl.EndLabel();
            }
            if (!VkOitResolve(vk, cl, s, w, h, oitDrew, oitDisp, ref disp, ref hdrDisplayed, log)) return false;
            arena0 = s.ArenaUsed;
            b = new VkBound { Tex = -1 };
            VkWorldBegin(WorldKindBlended);
            // what the accumulation stepped over (non-SrcAlpha/OneMinusSrcAlpha blends and alpha-altering custom
            // shaders like fs_plt_hair), then the class's alpha-tested depth. Hosted draws write depth like
            // vanilla Material::SetBlendingMode (@0x5c5c50, glDepthMask(GL_TRUE) for non-additive blends) and
            // alloy.oit=0 so two-sided graded-alpha heads/hair (e.g. fs_plt_hair < 0.99) self-occlude cleanly.
            if (s.OitOut > 0)
            {
                s.DisplayBlend = disp;
                ok &= VkIssue(ref b, _gOpaqueEnd, _gBlendEnd, VkHostedRange(fwd), vp, viewport, near, far, indirect);
                s.DisplayBlend = false;
                b.Prog = null;
            }
            bool blendDepthDrew = VkBlendDepth(ref b, vp, viewport, near, far, indirect);
            needForwardPass = s.OitOut > 0 || blendDepthDrew || _capturing;
        }
        else
        {
            s.DisplayBlend = wantDisp;
            ok &= VkIssue(ref b, _gOpaqueEnd, _gBlendEnd, fwd, vp, viewport, near, far, indirect);
            s.DisplayBlend = false;
            b.Prog = null;
        }
        // the record is the blended class's alone: every later lit bind uploads the gate off again
        s.LightRec = false;
        b.Prog = null;
        // PassId.FbCopy: the one snapshot of everything drawn so far, which only water reads; with water the pass
        // ends so the copy can be recorded. A capture has no glow layer, so its additive class closes this pass
        bool water = _gWaterEnd > _gBlendEnd && !_capturing;
        if (_capturing) ok &= VkIssue(ref b, _gWaterEnd, groups, add, vp, viewport, near, far, indirect);
        if (!ok) { VkWorldAbandon(arena0); return false; }
        colors[0] = new ColorAttachment(s.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default);
        var sceneDepth = new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        // recorded ahead of the display-space dispatch that must precede it, which only a drawn blended batch asks for
        if (!needForwardPass) VkWorldAbandon(arena0);
        else if (!VkWorldRecord(s, arena0, colors[..1], in sceneDepth, w, h, indirect, CullPassVk.PhaseColour)) return false;
        if (!oit) disp = wantDisp && _vkWorld.AnyDrawn;
        bool ahead = disp && !hdrDisplayed;
        if (ahead) VkHdrToDisplayAhead(vk, cl, s, w, h, needForwardPass ? _vkWorld.Bytes : 0);
        if (needForwardPass)
        {
            cl.BeginLabel("hosted and depth"u8);
            if (ahead) cl.Append(s.Side!);
            else cl.AppendRust(_vkWorld.Bytes);
            cl.EndLabel();
        }
        if (disp)
        {
            cl.BeginLabel("hdr to linear"u8);
            VkHdrSpaceDispatch(vk, cl, s.Hdr, w, h, toDisplay: false);
            cl.EndLabel();
        }
        cl.EndLabel();
        VkLightVolUnwalked();
        long tWater0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Blend = tWater0 - tBlend0;
        if (!FluidWater.Active) VkFluidWaterRelease(vk);
        if (!_capturing && FluidWater.Active)
        {
            VkFluidEnsureWaterBoxes(vk, cl, s, log);
            if (!water && _vkFluid.Area.Current.WaterfallRunCount > 0) water = true;
            float fovY = proj.M22 != 0f ? 2f * MathF.Atan(1f / MathF.Abs(proj.M22)) : 1.0f;
            FluidWater.UpdateCamera(EyePos, near, fovY);
        }
        if (water)
        {
            cl.BeginLabel("water"u8);
            VkWaterCopy(vk, cl, w, h, log);
            arena0 = s.ArenaUsed;
            b = new VkBound { Tex = -1 };
            VkWorldBegin(WorldKindWater);
            ok &= VkWaterIssue(ref b, _gBlendEnd, _gWaterEnd, vp, viewport, near, far, indirect, out bool drewStockWater);
            if (!ok || !drewStockWater) VkWorldAbandon(arena0);
            if (!ok) return false;
            if (drewStockWater && !VkWorldFlush(cl, s, arena0, colors[..1], in sceneDepth, w, h, indirect, CullPassVk.PhaseColour)) return false;
            VkFluidWaterPass(vk, cl, s, in vp, viewport, near, far);
            cl.EndLabel();
            if (FluidWater.SplashesActive)
            {
                if (FluidWater.HasActiveDrips) _vkFluid.Area.Current.DripTailFrames = 120;
                cl.BeginLabel("fluid splashes"u8);
                VkFluidSplashPass(vk, cl, s, in vp, in view, viewport, near, far, log);
                cl.EndLabel();
            }
            VkWaterDone();
        }
        else if (!_capturing && FluidWater.Active)
        {
            if (FluidWater.CameraUnderwaterActive && !_vkFluid.Area.Current.FftInitialized && VkFluidWaterProgramEnsure(vk, log))
                VkFluidWaterStep(vk, cl, s, log);
            if (FluidWater.SplashesActive && (FluidWater.HasActiveDrips || _vkFluid.Area.Current.DripTailFrames > 0))
                VkFluidDripOnlyPass(vk, cl, s, w, h, in vp, in view, viewport, near, far, log);
        }
        long tAdd0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Water = tAdd0 - tWater0;
        if (!_capturing && _gWaterEnd < groups)
        {
            cl.BeginLabel("glow"u8);
            arena0 = s.ArenaUsed;
            b = new VkBound { Tex = -1 };
            VkWorldBegin(WorldKindGlow);
            if (!VkIssue(ref b, _gWaterEnd, groups, add with { Targets = VkTargets.Glow }, vp, viewport, near, far, indirect))
            {
                VkWorldAbandon(arena0);
                return false;
            }
            colors[0] = new ColorAttachment(s.Glow, 0, 0, LoadOp.Clear, StoreOp.Store, default);
            if (!VkWorldFlush(cl, s, arena0, colors[..1], in sceneDepth, w, h, indirect, CullPassVk.PhaseColour, writesDepth: false)) return false;
            s.GlowSeq = FrameSeq;
            cl.EndLabel();
        }

        // the air after the last pass that draws the world or writes its depth, so its march sees what every one wrote
        long tAir0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Add = tAir0 - tAdd0;
        cl.BeginLabel("air"u8);
        if (!VkAirPass(vk, cl, s, in vp, in view, in proj, viewport, near, far, log)) return false;
        cl.EndLabel();
        VkAirOrder(log);
        cl.BeginLabel("beams"u8);
        if (!VkBeamPass(vk, cl, s, view, proj, viewport, log)) return false;
        cl.EndLabel();
        long tParticles0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Air = tParticles0 - tAir0;
        cl.BeginLabel("particles"u8);
        if (!VkParticlePass(vk, cl, s, view, proj, viewport, near, far, lightingOn, log)) return false;
        cl.EndLabel();
        cl.BeginLabel("halos"u8);
        if (!VkHaloPass(vk, cl, s, view, proj, viewport, log)) return false;
        cl.EndLabel();
        long tWeather0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Particles = tWeather0 - tParticles0;
        cl.BeginLabel("storm effects"u8);
        if (!VkStormEffectsPass(vk, cl, s, vp, view, proj, viewport, log)) return false;
        cl.EndLabel();
        cl.BeginLabel("weather"u8);
        if (!VkWeatherPass(vk, cl, s, view, proj, viewport, near, far, lightingOn, log)) return false;
        cl.EndLabel();
        long tMask0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Weather = tMask0 - tWeather0;
        cl.BeginLabel("highlight mask"u8);
        if (!VkHighlightMask(vk, cl, s, vp, viewport, near, far)) return false;
        VkIdPaint(vk, cl, s, log);
        cl.EndLabel();

        // the resolve grades a far pixel by its world ray, off the camera the dome drew through; keep MainInvVp
        // unconditionally so resolve air-rip works in interiors without a sky dome while SkyInvVp keeps its dome flag
        if (!_capturing)
        {
            bool invOk = Matrix4x4.Invert(vp, out Matrix4x4 invVp);
            s.MainInvVp = invOk ? invVp : default;
            SkyInvVp = SkyDomeDrew && invOk ? invVp : default;
            if (FluidWater.Active && FluidWater.CameraUnderwaterActive)
                VkFluidUnderwaterPass(vk, cl, s, w, h, in view, viewport, near, far, log);
        }
        Matrix4x4 vpJ = vp, vpC = vpClean, pj = proj, vw = view;
        ToonStage.SetProj(&pj);
        FbPostStage.SetCamera(&vw, &pj);
        long tScr0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Mask = tScr0 - tMask0;
        rec.Rest = tScr0 - tRest0;
        if (screen.IsNull)
        {
            screen = vk.Screen();
            if (screen.IsNull) return false;
        }
        long tPost0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Screen = tPost0 - tScr0;
        if (!VkPostTail(vk, cl, s.Hdr, s.Depth, screen, &vpJ, &vpC, view, proj, viewport, display, near, far, log)) return false;
        long tProbe0 = System.Diagnostics.Stopwatch.GetTimestamp();
        rec.Post = tProbe0 - tPost0;
        // the probe last: this frame's lit stages read the cube as it stood, and its faces reuse the frame's side list
        cl.BeginLabel("probe"u8);
        VkProbeCapture(vk, cl, s, far, lightingOn && perspective, log);
        cl.EndLabel();
        rec.Probe = System.Diagnostics.Stopwatch.GetTimestamp() - tProbe0;
        if (s.Snapshot.TookMoreThanEver())
            log.Always($"AlloyRenderer: {s.Snapshot.High} scene-depth snapshot(s) in a frame at {w}x{h} -- a pass that "
                     + "samples the depth reuses the one standing until a pass writes depth again");
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan colour bracket is LIVE -- {s.Drawn} draws, {s.Skipped} skipped "
                     + "(water, and any batch whose mesh or pipeline is not on Vulkan yet); lit by the sun, ambient, the "
                     + "AO estimate, the deferred point lights, the shadow maps and the probe");
        }
        return true;
    }
    /// <summary>Square workgroup side for <c>cx_hdrspace_cs</c> that stays within the device's invocation limit
    /// (<c>cx_core::alloy::pass::hdr_space::group_for</c>).</summary>
    internal static int VkHdrSpaceGroupFor(int maxInvocations) => RustHost.cxrs_alloy_hdr_space_group((uint)Math.Max(maxInvocations, 0));

    /// <summary>Is Rust's in-place HDR colour-space bracket there on <paramref name="vk"/>: its text is compiled, at the
    /// side Rust asks for, the first time it is wanted (again after a shader reload).</summary>
    internal static bool VkHdrSpaceReady(VkBackend vk, ExtenderLog log)
    {
        RustAlloyHdrSpaceOut o = default;
        uint inv = (uint)Math.Max(vk.Caps.MaxComputeInvocations, 0);
        if (RustHost.cxrs_alloy_hdr_space_arm(vk.Handle, inv, &o) == RustHost.PassNeedPrograms)
        {
            const string label = "vk hdr space bracket";
            string src = ShaderStages.WithDefine(ShaderResource.Tokens(ShaderSource.Get("cx_hdrspace_cs.glsl")),
                                                 $"CX_HDRSPACE_GROUP {o.Group}");
            byte[]? cs = CX.Graphics.VulkanToolchain.Compile(VkBackend.Translate(src), label, ShaderStage.Compute, out string error);
            if (cs == null) log.Always($"AlloyRenderer: {label} did not compile -- {error}");
            cs ??= [];
            fixed (byte* p = cs)
                RustHost.cxrs_alloy_program_load(vk.Handle, RustHost.PassHdrSpace, RustHost.HdrSpaceSlot, p, (nuint)cs.Length, null, 0, 1);
            RustHost.cxrs_alloy_hdr_space_arm(vk.Handle, inv, &o);
        }
        return o.Status == RustHost.PassReady;
    }

    /// <summary>Convert <paramref name="hdr"/> in place between linear HDR and display-encoded values (Rust's record).</summary>
    internal static void VkHdrSpaceDispatch(VkBackend vk, CommandList cl, ImageId hdr, int w, int h, bool toDisplay)
    {
        RustAlloyHdrSpaceOut o = default;
        if (RustHost.cxrs_alloy_hdr_space_record(vk.Handle, hdr.Value, w, h, toDisplay ? (byte)1 : (byte)0, &o) != RustHost.PassRecorded) return;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Post);
    }

    /// <summary>The scene colour into display space ahead of the <paramref name="bytes"/>-byte pass Rust has just
    /// recorded, which is left in <c>s.Side</c> for the caller to append. Rust holds one recorded pass at a time and the
    /// conversion records its own, so a pass still held there when it runs would be lost.</summary>
    private static void VkHdrToDisplayAhead(VkBackend vk, CommandList cl, VkColourState s, int w, int h, int bytes)
    {
        CommandList side = s.Side!;
        side.Reset();
        side.AppendRust(bytes);
        cl.BeginLabel("hdr to display"u8);
        VkHdrSpaceDispatch(vk, cl, s.Hdr, w, h, toDisplay: true);
        cl.EndLabel();
    }

    /// <summary>Viewport and index buffer for a pass recorded aside.</summary>
    private static void VkPassStart(CommandList side, int w, int h)
    {
        side.SetViewport(0, 0, w, h);
        if (!MeshArena.VkEbo.IsNull) side.BindIndexBuffer(MeshArena.VkEbo, IndexType.U16, 0);
    }

    /// <summary>Only unfurled ground decals may borrow the deferred pass's surface lighting record when the decal
    /// fold layer is unavailable; independent blended meshes (hair, glass, veils) evaluate their own lighting.</summary>
    private static bool VkNeedsDecalRecord
        => NeedsDecalRecord(Lighting.LightRec.V, _capturing, _vkDecals.Live,
                            _gOpaqueEnd < _gBlendEnd && _gDecal[_gOpaqueEnd]);

    /// <summary>A blended ground decal may need the walk's answer only when the fold layer did not take it.</summary>
    internal static bool NeedsDecalRecord(bool enabled, bool capture, bool folded, bool hasDecal)
        => enabled && !capture && !folded && hasDecal;

    /// <summary>The writer and the blended reader use the same test, and only this frame may supply it.</summary>
    private static bool VkFallbackDecalRecord => _vkdef.Wrote && VkNeedsDecalRecord;

    /// <summary>The <see cref="VkOitPart.Hosted"/> pass range derived from the forward blended range: keeps
    /// <c>DepthMask = true</c> so non-additive OIT sit-outs (e.g. two-sided <c>fs_plt_hair</c> fringes below
    /// <c>CX_SOLID_ALPHA</c>) write depth like vanilla <c>Material::SetBlendingMode</c> and <c>alloy.oit 0</c>.</summary>
    private static VkRange VkHostedRange(VkRange fwd) => fwd with { Oit = VkOitPart.Hosted };

    /// <summary>Per-batch eligibility for sampling <c>uLightRec</c>: fallback ground-decal batches drawn blended
    /// through Alloy's plain lit stage, never hosted content shaders or independent transparent meshes.</summary>
    internal static bool BatchUsesLightRec(bool fallbackDecalRecord, bool blend, bool decal, bool content, bool inBlendedRange)
        => fallbackDecalRecord && blend && decal && !content && inBlendedRange;

    /// <summary>Hand over every image an earlier pass of this frame WROTE and the draws here read, OUTSIDE the pass:
    /// a bind inside a begun render pass cannot move an image into its read layout, and which program of the pass
    /// first declares one -- and whether a draw came before it -- is not something to depend on.</summary>
    private static void VkHandOverReads(CommandList cl, VkColourState s)
    {
        Span<ImageId> arm = stackalloc ImageId[3];
        int n = 0;
        s.LightRec = false;
        if (VkFallbackDecalRecord) arm[n++] = _vkdef.LightRec;
        if (SsaoPassVk.Live) arm[n++] = SsaoPassVk.Visibility;
        if (s.Snapshot.Filled) arm[n++] = s.DepthRead;
        cl.ReadImages(arm[..n]);
        VkDecalHandOver(cl, s);
    }

    /// <summary>The arena bytes the pass's binds gathered, uploaded ahead of it, then the pass and its draws, and after
    /// them the <paramref name="rust"/> bytes Rust recorded for inside it. A pass over the scene depth stales the snapshot
    /// unless <paramref name="writesDepth"/> says none of its draws write it.</summary>
    private static void VkFlushPass(CommandList cl, CommandList side, int arena0, in RenderPassDesc rp, bool writesDepth = true,
                                    int rust = 0)
    {
        VkColourState s = _vkc;
        int len = (s.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(s.Arena, arena0, s.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));
        if (writesDepth && rp.HasDepth && rp.Depth.Image == s.Depth) s.Snapshot.Wrote();
        if (rp.HasDepth && rp.Depth.Image == s.Depth) s.WorldPasses++;
        cl.BeginRenderPass(in rp);
        cl.Append(side);
        if (rust > 0) cl.AppendRust(rust);
        cl.EndRenderPass();
    }

    /// <summary>Per-slot cache of the last resolved <see cref="_dTexH"/> inputs so moving-creature dirty records
    /// whose textures have not changed skip 8x <see cref="VkTextures.Index"/> dictionary lookups.</summary>
    private sealed class VkTexHCacheState
    {
        public VkBackend? Dev;
        public BufferId TexH;
        public uint[]? Table;
        public long MutateGen = long.MinValue;
        public uint White, Null;
        public int Epoch;
        public TexHandles[] Src = [];
        public int[] SlotEpoch = [];
    }

    private static readonly VkTexHCacheState _vkTexHCache = new();

    /// <summary>The records, draw order, bones and handle table this frame's draws read, recorded ahead of the passes.</summary>
    private static bool VkUploads(VkBackend vk, CommandList cl)
    {
        VkColourState s = _vkc;
        if (!s.Impulses.IsNull)
        {
            WorldImpulses.PackBlock(out ImpulseBlock imp);
            cl.UpdateBuffer(s.Impulses, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<ImpulseBlock>(in imp)));
        }
        if (!s.Sky.IsNull && SkyEngine.Pack() is { } sky)
            cl.UpdateBuffer(s.Sky, 0, MemoryMarshal.AsBytes(sky.AsSpan()));
        int cap = _recOwnCap + MaxSkyDraws;
        bool whole = s.DirtyAll;
        if (s.RecCap < cap)
        {
            vk.Destroy(s.Records); vk.Destroy(s.TexH);
            s.Records = vk.CreateBuffer(new BufferDesc((long)cap * DrawFloats * sizeof(float), BufferUse.Storage, MemoryKind.Upload, "vk draw records"));
            s.TexH = vk.CreateBuffer(new BufferDesc((long)cap * TexHandles.MaterialSlots * sizeof(uint), BufferUse.Storage, MemoryKind.Upload, "vk handle table"));
            s.TexHTable = new uint[cap * TexHandles.MaterialSlots];
            _vkTexHCache.Epoch = 0;
            s.RecCap = cap;
            whole = true;
            RecordUploads.Claim(RecordWhole.Grew);
            if (s.Records.IsNull || s.TexH.IsNull) { s.RecCap = 0; return false; }
        }
        s.WhiteIndex = VkTextures.Index(OwnedTextures.WhiteTid());
        s.NullIndex = VkTextures.Index(OwnedTextures.NullTid());
        VkTexHCacheState hc = _vkTexHCache;
        if (hc.Src.Length < cap)
        {
            int nextCap = Math.Max(cap, hc.Src.Length == 0 ? 1024 : hc.Src.Length * 2);
            hc.Src = new TexHandles[nextCap];
            hc.SlotEpoch = new int[nextCap];
            hc.Epoch = 0;
        }
        long mutGen = VkTextures.MutateGen;
        if (hc.Dev != s.Dev || hc.TexH != s.TexH || !ReferenceEquals(hc.Table, s.TexHTable)
            || hc.MutateGen != mutGen
            || hc.White != s.WhiteIndex || hc.Null != s.NullIndex || hc.Epoch == 0)
        {
            hc.Dev = s.Dev;
            hc.TexH = s.TexH;
            hc.Table = s.TexHTable;
            hc.MutateGen = mutGen;
            hc.White = s.WhiteIndex;
            hc.Null = s.NullIndex;
            if (++hc.Epoch == 0)
            {
                Array.Clear(hc.SlotEpoch);
                hc.Epoch = 1;
            }
        }
        ReadOnlySpan<byte> rec = MemoryMarshal.AsBytes(_dData.AsSpan(0, cap));
        int rb = DrawFloats * sizeof(float), hb = TexHandles.MaterialSlots * sizeof(uint);
        int u = 0;
        if (!whole)
        {
            int nd = Math.Min(s.DirtyN, s.Dirty.Length);
            if (nd > 1)
            {
                bool sorted = true;
                for (int d = 1; d < nd; d++)
                    if (s.Dirty[d] < s.Dirty[d - 1]) { sorted = false; break; }
                if (!sorted) Array.Sort(s.Dirty, 0, nd);
            }
            int prev = -1;
            for (int d = 0; d < nd; d++)
            {
                int slot = s.Dirty[d];
                if (slot < 0) continue;
                if (slot >= cap) break;
                if (slot == prev) continue;
                s.Dirty[u++] = prev = slot;
            }
            if (u * 2 > cap)
            {
                RecordUploads.Claim(RecordWhole.Handover);
                whole = true;
            }
        }
        if (whole)
        {
            for (int r = 0; r < cap; r++) VkHandles(r);
            cl.UpdateBuffer(s.Records, 0, rec);
            cl.UpdateBuffer(s.TexH, 0, MemoryMarshal.AsBytes(s.TexHTable.AsSpan(0, cap * TexHandles.MaterialSlots)));
            RecordUploads.NoteWhole((long)cap * (rb + hb));
        }
        else
        {
            const int MaxRecGap = 12, MaxTexGap = 16;
            int runs = 0;
            long sent = 0;
            for (int d = 0; d < u;)
            {
                int first = s.Dirty[d];
                int last = first;
                while (++d < u && s.Dirty[d] <= last + 1 + MaxRecGap)
                    last = s.Dirty[d];
                int count = last - first + 1;
                cl.UpdateBuffer(s.Records, (long)first * rb, rec.Slice(first * rb, count * rb));
                sent += (long)count * rb;
                runs++;
            }
            int texStart = -1, texLast = -1;
            for (int d = 0; d < u; d++)
            {
                int r = s.Dirty[d];
                if (!VkHandles(r)) continue;
                if (texStart < 0) { texStart = texLast = r; }
                else if (r <= texLast + 1 + MaxTexGap) { texLast = r; }
                else
                {
                    int texCount = texLast - texStart + 1;
                    cl.UpdateBuffer(s.TexH, (long)texStart * hb,
                                    MemoryMarshal.AsBytes(s.TexHTable.AsSpan(texStart * TexHandles.MaterialSlots, texCount * TexHandles.MaterialSlots)));
                    sent += (long)texCount * hb;
                    texStart = texLast = r;
                }
            }
            if (texStart >= 0)
            {
                int texCount = texLast - texStart + 1;
                cl.UpdateBuffer(s.TexH, (long)texStart * hb,
                                MemoryMarshal.AsBytes(s.TexHTable.AsSpan(texStart * TexHandles.MaterialSlots, texCount * TexHandles.MaterialSlots)));
                sent += (long)texCount * hb;
            }
            RecordUploads.NoteDelta(runs, sent);
        }
        s.DirtyN = 0; s.DirtyAll = false;
        long slotBytes = Math.Max((long)_drawN * sizeof(int), 4);
        if (!HeldBuffer.Doubled(vk, ref s.Slots, ref s.SlotCap, slotBytes, BufferUse.Storage, MemoryKind.Upload, "vk draw order")) return false;
        if (_drawN > 0) cl.UpdateBuffer(s.Slots, 0, MemoryMarshal.AsBytes(_dSlot.AsSpan(0, _drawN)));
        if (Db.PltColors.Sends != s.PltSends && !Db.PltColors.Sent.IsEmpty)
        {
            ReadOnlySpan<byte> rows = MemoryMarshal.AsBytes(Db.PltColors.Sent);
            if (!HeldBuffer.Doubled(vk, ref s.Plt, ref s.PltCap, rows.Length, BufferUse.Storage, MemoryKind.Upload, "vk plt rows")) return false;
            cl.ZeroBuffer(s.Plt);
            cl.UpdateBuffer(s.Plt, 0, rows);
            s.PltSends = Db.PltColors.Sends;
        }
        if (Db.PltPalettes.Sends != s.PaletteSends && !Db.PltPalettes.Sent.IsEmpty)
        {
            vk.Destroy(s.Palette);
            s.Palette = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, Db.PltPalettes.Width, Db.PltPalettes.Height,
                                                     1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "vk plt palette"));
            if (!s.Palette.IsNull) vk.Upload(s.Palette, 0, 0, Db.PltPalettes.Sent);
            s.PaletteSends = Db.PltPalettes.Sends;
        }
        if (!VkContentRows(vk, cl)) return false;
        return VkUploadBones(vk, cl, s);
    }

    /// <summary>Maintain the double-buffered GPU bone blocks (<c>BonesA</c>/<c>BonesB</c>) and upload only contiguous
    /// dirty bone runs across the two-frame ping-pong window plus freshly seeded history bones.</summary>
    private static bool VkUploadBones(VkBackend vk, CommandList cl, VkColourState s)
    {
        long boneBytes = _skinning ? Math.Max((long)_boneSlots * BoneFloats * sizeof(float), 64) : 64;
        BufferId prevA = s.BonesA, prevB = s.BonesB;
        if (!HeldBuffer.Doubled(vk, ref s.BonesA, ref s.BoneCapA, boneBytes, BufferUse.Storage, MemoryKind.Upload, "vk bones a")) return false;
        if (!HeldBuffer.Doubled(vk, ref s.BonesB, ref s.BoneCapB, boneBytes, BufferUse.Storage, MemoryKind.Upload, "vk bones b")) return false;
        if (s.BonesA != prevA || s.BonesB != prevB) s.BoneSeedAllFrames = 2;
        s.BonesParity ^= 1;
        BoneState b = _bs;
        if (_skinning && _boneSlots > 0)
        {
            int slots = Math.Min(_boneSlots, _boneStage.Length);
            if (s.BoneSeedAllFrames > 0)
            {
                if (slots > 0) cl.UpdateBuffer(VkBones, 0, MemoryMarshal.AsBytes(_boneStage.Span[..slots]));
                if (s.BoneSeedAllFrames == 2 && _bonePrevStage.Length >= slots && slots > 0)
                    cl.UpdateBuffer(VkPrevBones, 0, MemoryMarshal.AsBytes(_bonePrevStage.Span[..slots]));
                else
                    VkUploadBoneMask(cl, VkPrevBones, _bonePrevStage.Span, b.Fresh, b.FreshMask, null, null, slots);
                s.BoneSeedAllFrames--;
            }
            else
            {
                VkUploadBoneMask(cl, VkBones, _boneStage.Span, b.DirtyCurr, b.DirtyCurrMask, b.DirtyPrev, b.DirtyPrevMask, slots);
                VkUploadBoneMask(cl, VkPrevBones, _bonePrevStage.Span, b.Fresh, b.FreshMask, null, null, slots);
            }
            int nWords = Math.Max(b.DirtyCurr.Length, Math.Max(b.DirtyPrev.Length, b.Fresh.Length));
            for (int w = 0; w < nWords; w++)
            {
                ulong currW = w < b.DirtyCurr.Length ? b.DirtyCurr[w] : 0UL;
                ulong prevW = w < b.DirtyPrev.Length ? b.DirtyPrev[w] : 0UL;
                ulong freshW = w < b.Fresh.Length ? b.Fresh[w] : 0UL;
                ulong anyW = currW | prevW | freshW;
                if (anyW == 0) continue;
                ulong nextPrevW = 0;
                while (anyW != 0)
                {
                    int bit = BitOperations.TrailingZeroCount(anyW);
                    anyW &= anyW - 1;
                    int slot = (w << 6) + bit;
                    ulong currM = (currW & (1UL << bit)) != 0 && slot < b.DirtyCurrMask.Length ? b.DirtyCurrMask[slot] : 0UL;
                    ulong freshM = (freshW & (1UL << bit)) != 0 && slot < b.FreshMask.Length ? b.FreshMask[slot] : 0UL;
                    ulong secondM = slot < b.CpuSecondHalfMask.Length ? b.CpuSecondHalfMask[slot] : 0UL;
                    // Bones written identically to BOTH VkBones and VkPrevBones this frame (FreshMask & ~CpuSecondHalfMask)
                    // already agree across the ping-pong pair and skip the next frame's second-half GPU upload.
                    ulong nextPrevM = currM & ~(freshM & ~secondM);
                    if (slot < b.DirtyPrevMask.Length) b.DirtyPrevMask[slot] = nextPrevM;
                    if (slot < b.DirtyCurrMask.Length) b.DirtyCurrMask[slot] = 0;
                    if (slot < b.FreshMask.Length) b.FreshMask[slot] = 0;
                    if (nextPrevM != 0) nextPrevW |= 1UL << bit;
                }
                if (w < b.DirtyPrev.Length) b.DirtyPrev[w] = nextPrevW;
                if (w < b.DirtyCurr.Length) b.DirtyCurr[w] = 0;
                if (w < b.Fresh.Length) b.Fresh[w] = 0;
            }
        }
        else if (!_skinning && (!s.BonesA.IsNull || !s.BonesB.IsNull))
        {
            s.BoneSeedAllFrames = 2;
        }
        return true;
    }

    /// <summary>Upload tight sub-slot bone matrix runs from the union of per-slot masks
    /// <paramref name="boneMasksA"/> and <paramref name="boneMasksB"/> into <paramref name="dst"/> up to
    /// <paramref name="slots"/>, coalescing small intra-skeleton gaps without bridging clean slots or identity tails.</summary>
    private static void VkUploadBoneMask(CommandList cl, BufferId dst, ReadOnlySpan<BonePalette> stage,
                                         ulong[] slotBitsA, ulong[] boneMasksA,
                                         ulong[]? slotBitsB, ulong[]? boneMasksB, int slots)
    {
        int max = Math.Min(slots, stage.Length);
        if (max <= 0) return;
        ReadOnlySpan<byte> bytes = MemoryMarshal.AsBytes(stage[..max]);
        int words = (max + 63) >> 6;
        const int BoneBytes = 16 * sizeof(float);
        const int MaxBoneGap = 4;
        int runStart = -1, runEnd = -1;
        for (int w = 0; w < words; w++)
        {
            ulong bitsA = w < slotBitsA.Length ? slotBitsA[w] : 0UL;
            ulong bitsB = slotBitsB != null && w < slotBitsB.Length ? slotBitsB[w] : 0UL;
            ulong bits = bitsA | bitsB;
            if (bits == 0) continue;
            while (bits != 0)
            {
                int bit = BitOperations.TrailingZeroCount(bits);
                bits &= bits - 1;
                int slot = (w << 6) + bit;
                if (slot >= max) break;
                ulong bm = ((bitsA & (1UL << bit)) != 0 && slot < boneMasksA.Length ? boneMasksA[slot] : 0UL)
                         | ((bitsB & (1UL << bit)) != 0 && boneMasksB != null && slot < boneMasksB.Length ? boneMasksB[slot] : 0UL);
                int slotBase = slot * BoneCount;
                while (bm != 0)
                {
                    int lo = BitOperations.TrailingZeroCount(bm);
                    ulong inv = ~(bm >> lo);
                    int len = inv == 0 ? BoneCount - lo : BitOperations.TrailingZeroCount(inv);
                    bm &= lo + len >= BoneCount ? 0UL : (ulong.MaxValue << (lo + len));
                    int absLo = slotBase + lo;
                    int absHi = absLo + len - 1;
                    if (runStart < 0)
                    {
                        runStart = absLo; runEnd = absHi;
                    }
                    else if (absLo <= runEnd + 1 + MaxBoneGap)
                    {
                        runEnd = absHi;
                    }
                    else
                    {
                        cl.UpdateBuffer(dst, (long)runStart * BoneBytes, bytes.Slice(runStart * BoneBytes, (runEnd - runStart + 1) * BoneBytes));
                        runStart = absLo; runEnd = absHi;
                    }
                }
            }
        }
        if (runStart >= 0)
            cl.UpdateBuffer(dst, (long)runStart * BoneBytes, bytes.Slice(runStart * BoneBytes, (runEnd - runStart + 1) * BoneBytes));
    }

    private static bool SameTexHandles(in TexHandles a, in TexHandles b)
    {
        for (int k = 0; k < TexHandles.MaterialSlots; k++)
            if (a[k] != b[k]) return false;
        return true;
    }

    /// <summary>Record <paramref name="r"/>'s handles as Vulkan descriptor indices, no index left zero: the diffuse
    /// falls to the white stand-in a record means by none, every map slot to the opaque-black <c>(0, 0, 0, 1)</c>
    /// stand-in matching OpenGL's unbound <c>GL_TEXTURE_2D</c>. True when any handle in the slot differed from the
    /// table last uploaded.</summary>
    private static bool VkHandles(int r)
    {
        VkTexHCacheState hc = _vkTexHCache;
        ref TexHandles cur = ref _dTexH[r];
        bool canCache = (uint)r < (uint)hc.SlotEpoch.Length && hc.Epoch != 0;
        if (canCache && hc.SlotEpoch[r] == hc.Epoch && SameTexHandles(in cur, in hc.Src[r]))
            return false;
        VkColourState s = _vkc;
        Span<uint> dst = s.TexHTable.AsSpan(r * TexHandles.MaterialSlots, TexHandles.MaterialSlots);
        bool changed = false, unresolved = false;
        for (int k = 0; k < TexHandles.MaterialSlots; k++)
        {
            uint v = cur[k];
            uint i = v != 0 ? VkTextures.Index((int)v) : 0;
            if (v != 0 && i == 0) unresolved = true;
            uint h = i != 0 ? i : k == 0 ? s.WhiteIndex : s.NullIndex;
            if (dst[k] != h) { dst[k] = h; changed = true; }
        }
        if (canCache)
        {
            if (!unresolved) { hc.Src[r] = cur; hc.SlotEpoch[r] = hc.Epoch; }
            else hc.SlotEpoch[r] = 0;
        }
        return changed;
    }

    /// <summary>Upper batch bound of a prepass phase: <see cref="CullPassVk.PhasePrepass"/> takes solid-interior
    /// blended batches up to <paramref name="blendEnd"/>, while <see cref="CullPassVk.PhaseRetest"/> stops at
    /// <paramref name="opaqueEnd"/> (<see cref="CullPassVk.CompactBelow"/>) -- sorted batches are never hi-Z tested in
    /// phase one and <c>RecordRetest</c> writes neither their commands nor their slots.</summary>
    internal static int PrepassBatchEnd(int phase, int opaqueEnd, int blendEnd)
        => phase == CullPassVk.PhaseRetest ? opaqueEnd : blendEnd;

    /// <summary>The G-buffer pass: the opaque and cutout classes, the coverage tail unless its layer arms
    /// (<paramref name="cover"/>), then the wash interiors, gathered for Rust and recorded in one call.
    /// <paramref name="keep"/> stores the G-buffer for a reader after the pass; false leaves it to the pass alone.</summary>
    private static bool VkGbufPass(VkBackend vk, CommandList cl, VkColourState s, in Matrix4x4 vp, int* viewport, float near,
                                   float far, bool indirect, VkTargets colour, bool gbuf, bool wantG3, bool refl, bool keep,
                                   ExtenderLog log, out bool cover)
    {
        cover = false;
        int arena0 = s.ArenaUsed;
        var b = new VkBound { Tex = -1 };
        // the batches gather for Rust, which records the whole pass in one call (VkWorldFlush)
        VkWorldBegin(WorldKindGbuf);
        // the record is this frame's deferred walk's, which runs after these draws; a resize remakes it there
        _vkdef.Wrote = false;
        // ...and so is the light volume's use: a blended draw ahead of the walk adds every light itself
        VkLightVolUnwalked();
        VkHandOverReads(cl, s);
        bool ok = true;
        var plain = new VkRange(_depthEqual, true, false, false, colour, gbuf, VkDecalFold);
        ok &= VkIssueClass(ref b, 0, _gCutoutStart, plain, vp, viewport, near, far, indirect);
        ok &= VkIssueClass(ref b, _gCutoutStart, _gA2cStart, plain, vp, viewport, near, far, indirect);
        // the coverage tail waits for its layer whenever one arms; otherwise it draws here, cut
        cover = VkCoverArm(vk, vp, viewport, log);
        if (!cover) ok &= VkIssue(ref b, _gA2cStart, _gOpaqueEnd, plain with { MatchDepth = false }, vp, viewport, near, far, indirect);
        if (_gOpaqueEnd < _gBlendEnd) ok &= VkIssue(ref b, _gOpaqueEnd, _gBlendEnd, plain with { Interior = true }, vp, viewport, near, far, indirect);
        if (!ok) { VkWorldAbandon(arena0); return false; }
        Span<ColorAttachment> colors = stackalloc ColorAttachment[ColourTargets];
        Vector3 c = PostChain.LastClear;
        var clear = new Vector4(MathF.Pow(MathF.Max(c.X, 0f), AlloyLights.SrgbGamma), MathF.Pow(MathF.Max(c.Y, 0f), AlloyLights.SrgbGamma),
                                MathF.Pow(MathF.Max(c.Z, 0f), AlloyLights.SrgbGamma), 1f);
        if (Post.ClearViz.V) clear = new Vector4(1f, 0f, 1f, 1f);
        colors[0] = new ColorAttachment(s.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, clear);
        int n = 1;
        if (gbuf)
        {
            n = wantG3 ? ColourTargets : ColourTargets - 1;
            // Keep the pipeline and the independent HDR, depth, SSR and standing-water attachments unchanged.
            StoreOp store = keep ? StoreOp.Store : StoreOp.DontCare;
            colors[GbufFirst] = new ColorAttachment(s.G0, 0, 0, keep ? LoadOp.Clear : LoadOp.DontCare, store, default);
            colors[GbufFirst + 1] = new ColorAttachment(s.G1, 0, 0, LoadOp.DontCare, store, default);
            colors[GbufFirst + 2] = new ColorAttachment(s.G2, 0, 0, LoadOp.DontCare, store, default);
            if (wantG3) colors[GbufFirst + 3] = new ColorAttachment(s.G3, 0, 0, LoadOp.Clear, StoreOp.Store, default);
            if (refl) VkSsrAttachments(colors);
        }
        var gbufDepth = new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        return VkWorldFlush(cl, s, arena0, colors[..n], in gbufDepth, viewport[2], viewport[3], indirect, CullPassVk.PhaseColour);
    }

    /// <summary>The depth prepass as <see cref="DepthPrepassPass"/> walks it -- plain, keyhole, then the feature sweep --
    /// with <see cref="_gPrepassed"/> measured as it draws, into a depth-only pass that clears the scene depth.</summary>
    private static bool VkPrepass(CommandList cl, VkColourState s, in Matrix4x4 vp, int* viewport, float near,
                                  float far, bool indirect, int phase)
    {
        bool retest = phase == CullPassVk.PhaseRetest;
        int groups = PrepassBatchEnd(phase, _gOpaqueEnd, _gBlendEnd);
        if (!retest) Array.Clear(_gPrepassed, 0, groups);
        int arena0 = s.ArenaUsed;
        var b = new VkBound { Tex = -1 };
        // the batches gather for Rust, which records the whole pass in one call (VkWorldFlush)
        VkWorldBegin(WorldKindPrepass);
        var depth = new DepthState(true, true, WorldDepth.Nearer);
        var push = new VkBatchPush { AlphaCut = -1f };
        BufferId slots = indirect ? CullPassVk.Slots(phase) : s.Slots;
        for (int sweep = 0; _depthPrepass && sweep < 2; sweep++)
        {
            bool dis = sweep == 1;
            if (dis && !_prepassKey) break;
            VkProg p = s.Progs[(int)(dis ? VkPrograms.Id.DepthKey : VkPrograms.Id.Depth)]!;
            for (int g = 0; g < groups; g++)
            {
                if (ShaderFeatures.OutOfPrepass(_gFeat[g]) || _gCls[g] >= (byte)AlloyClass.Cutout || _gDis[g] != dis) continue;
                if (!VkWorldBatch(ref b, p, g, VkTargets.Prepass, 0, depth, VkRaster(g), slots, 0, in push, in vp,
                                  viewport, near, far, indirect)) continue;
                _gPrepassed[g] = true;
            }
        }
        if (_depthPrepass && _prepassFeat)
        {
            VkProg plain = s.Progs[(int)VkPrograms.Id.DepthFeat]!;
            for (int g = 0; g < groups; g++)
            {
                bool solid = SolidPrepassable(g);
                if (!(solid || FeatPrepassable(g)) || (_gDis[g] && !_prepassKey) || !_gLit[g]) continue;
                VkProg? p = ShaderFeatures.OutOfPrepass(_gFeat[g]) ? VkContent(_gFeat[g], ContentVariant.Depth) : plain;
                if (p == null) continue;
                if (p.Feat != 0 && !s.Dev!.UnderHold)
                {
                    int fmt = _gVao[g] & ~DbArenaVaoBit;
                    if ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull
                        || !VkTryPipeline(p, fmt, VkTargets.Prepass, 0, out _, asyncOnly: true))
                        continue;
                }
                push.Solid = solid ? 1 : 0;
                push.AlphaCut = solid ? AlloyClasses.SolidCut : AlloyClasses.Discard(_gCls[g]);
                if (!VkWorldBatch(ref b, p, g, VkTargets.Prepass, 0, depth, VkRaster(g), slots, 0, in push, in vp,
                                  viewport, near, far, indirect)) continue;
                _gPrepassed[g] = true;
            }
        }
        // #493: the vis-ID attachment rides these draws on slot 1, slot 0 routed nowhere, as GL's draw-buffer
        // list has it; cleared on the first phase and loaded by the retest, which lands on the same image
        Span<ColorAttachment> ids = stackalloc ColorAttachment[PrepassTargets];
        var prepassDepth = new DepthAttachment(s.Depth, 0, 0, retest ? LoadOp.Load : LoadOp.Clear, StoreOp.Store, WorldDepth.Clear);
        // a feature program may bind the depth copy after a plain draw, where no barrier can move it
        if (_depthPrepass && s.Snapshot.Filled) cl.ReadImages([s.DepthRead]);
        return VkWorldFlush(cl, s, arena0, VkIdAttachments(ids, !retest), in prepassDepth, viewport[2], viewport[3], indirect, phase);
    }

    /// <summary><see cref="IssueClass"/>'s split: the plain run, then the keyhole dissolve partition at the class's tail.</summary>
    private static bool VkIssueClass(ref VkBound b, int from, int to, VkRange r, in Matrix4x4 vp, int* viewport,
                                     float near, float far, bool indirect)
    {
        int tail = from;
        while (tail < to && !_gDis[tail]) tail++;
        return VkIssue(ref b, from, tail, r, vp, viewport, near, far, indirect)
             & VkIssue(ref b, tail, to, r, vp, viewport, near, far, indirect);
    }

    /// <summary>Content pair <paramref name="feat"/>'s <paramref name="v"/> program for batch <paramref name="g"/>, or null
    /// while it or its pipeline is still being built off the frame. Under the loading hold only the program is awaited.</summary>
    private static VkProg? VkContentReady(int feat, ContentVariant v, int g, VkTargets targets, int blendKey, bool underHold)
    {
        VkProg? p = VkContent(feat, v);
        int fmt = _gVao[g] & ~DbArenaVaoBit;
        return p != null && !underHold && (uint)fmt < MeshArena.Formats && !MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull
               && !VkTryPipeline(p, fmt, targets, blendKey, out _, asyncOnly: true) ? null : p;
    }

    /// <summary>One range of batches, deciding per batch: the program, the
    /// cut, the blend pair, the depth rule, the wash's pull toward the eye, the cull. Water sits out (its pass is not on Vulkan); a
    /// content pair draws through the plain lit program until content programs port. False only on a refused bind.</summary>
    private static bool VkIssue(ref VkBound b, int from, int to, VkRange r, in Matrix4x4 vp, int* viewport,
                                float near, float far, bool indirect, int phase = CullPassVk.PhaseColour)
    {
        VkColourState s = _vkc;
        int viz = _capturing ? 0 : _lightViz;
        BufferId slots = indirect ? CullPassVk.Slots(phase) : s.Slots;
        var push = new VkBatchPush { Solid = r.Interior ? 1 : 0 };
        float pull = WorldDepth.Pull(near, far);
        bool decalRecord = VkFallbackDecalRecord;
        bool washTest = Renderer.WashTest.V;
        bool ssaoLive = SsaoPassVk.Live && !_capturing && !s.Oit;
        float aoDirect = ssaoLive ? SsaoPass.Direct : 0f;
        bool underHold = s.Dev!.UnderHold;
        for (int g = from; g < to; g++)
        {
            byte cls = _gCls[g];
            if (cls == (byte)AlloyClass.Water) { s.Skipped += _gLen[g]; continue; }
            bool lit = _gLit[g];
            int feat = _gFeat[g];
            bool ready = lit && ShaderFeatures.IsContent(feat) && ContentPrograms.AskReady(feat);
            bool content = ready && ContentPrograms.HasDeferred(feat);
            bool forwardOnly = ready && ContentPrograms.IsForwardOnly(feat);
            bool altersAlpha = ready && ContentPrograms.MayAlterAlpha(feat);
            bool oitOut = Issue.SitsOitOut(altersAlpha, _gSrc[g], _gDst[g]);
            if (r.Oit == VkOitPart.Accum && oitOut) { s.OitOut++; continue; }
            if (r.Oit == VkOitPart.Hosted && !oitOut) continue;
            bool twin = content && s.GbufWritten && !_capturing && g >= _gOpaqueEnd && _gWash[g] == 0
                        && VkContent(feat, ContentVariant.Deferred) != null;
            bool split = lit && g >= _gOpaqueEnd && Issue.SplitsSolid(wash: _gWash[g], twin, decal: _gDecal[g], _gSrc[g], _gDst[g],
                                                                     unhostedAlpha: !content && altersAlpha);
            if (r.Interior && !split) continue;
            bool deferred = lit && r.Gbuf && (viz == 0 || viz == VizLightFrom)
                            && !_capturing && (g < _gOpaqueEnd || r.Interior);
            bool blend = AlloyClasses.Blends(cls) && !r.Interior;
            // ponytail: a content pair's additive batch writes its linear colour into the glow layer; a glow variant of the pair is the upgrade
            int blendKey = blend && r.Oit != VkOitPart.Accum ? 1 + Math.Min((int)_gSrc[g], 7) * 8 + Math.Min((int)_gDst[g], 7) : 0;
            // World passes keep deferred-capable custom shaders deferred (except blended alpha-altering fringes);
            // forward-only pairs (no deferred twin) run their lean forward variant with G-buffer writes masked off.
            // The multisampled coverage pass has no G-buffer, so deferred-capable pairs also run lean forward there.
            bool blendForward = blend && r.Targets == VkTargets.Forward && !_capturing;
            bool opaqueForward = !blend && !_capturing && r.Targets is not (VkTargets.Glow or VkTargets.Oit or VkTargets.OitFoliage);
            bool coveragePass = r.Targets == VkTargets.Cover && opaqueForward;
            ContentVariant? variant = Issue.WorldContentVariant(deferred, content, blendForward, altersAlpha, opaqueForward, forwardOnly, coveragePass);
            if (variant == ContentVariant.Forward)
            {
                if (blendForward) ContentPrograms.WantBlended(feat);
                if (coveragePass) ContentPrograms.WantCoverage(feat);
            }
            // the pair's own G-buffer program follows the stock one: no sun of its own while cx_defsun_cs adds it, or
            // while there is none. Its inline-sun twin draws until that one is built.
            VkProg? contentProg = variant == ContentVariant.Deferred && r.Targets != VkTargets.Glow && _vkdef.SunGbufActive
                                ? VkContentReady(feat, ContentVariant.DeferredNoSun, g, r.Targets, blendKey, underHold) : null;
            contentProg ??= variant is { } v ? VkContentReady(feat, v, g, r.Targets, blendKey, underHold) : null;
            if (!r.Gbuf && !r.Interior && contentProg == null
                && Issue.SkipPlainBlendedFallback(content, altersAlpha, ContentPrograms.MayMove(feat), split && r.SplitRan))
                continue;
            bool oitFoliageBatch = contentProg == null && r.Oit == VkOitPart.Accum && s.OitFoliage
                                && _gWash[g] == WashFoliage && lit && !ShaderFeatures.IsContent(feat) && !_gDecal[g];
            VkProg p = contentProg
                       ?? (oitFoliageBatch
                           ? s.Progs[(int)VkPrograms.Id.LitOitFoliage]!
                           : deferred && r.Targets != VkTargets.Glow && _vkdef.SunGbufActive && _vkdef.SunGbuf != null
                           ? _vkdef.SunGbuf
                           : deferred && r.Targets != VkTargets.Glow && _vkdef.NoSoftGbufActive && _vkdef.NoSoftGbuf != null
                           ? _vkdef.NoSoftGbuf
                           : s.Progs[(int)VkPlainProgram(lit, deferred, r.Targets == VkTargets.Glow, blend && !_capturing)]!);
            bool equal = r.MatchDepth && _gPrepassed[g] && !(ShaderFeatures.OutOfPrepass(feat) && contentProg == null);
            bool wash = WashPulls(_gWash[g]) && !equal;
            CompareOp func = equal ? CompareOp.Equal : split && r.SplitRan && !r.Interior ? WorldDepth.Nearer : WorldDepth.NearerOrEqual;
            bool test = !(blend && wash && !washTest);
            var depth = new DepthState(test, !equal && r.DepthMask, func);
            push.AlphaCut = r.Targets == VkTargets.Cover ? CoverageLayer.Cut
                          : r.Targets == VkTargets.Glow ? GlowAlphaCut(cls, _gSrc[g])
                          : AlloyClasses.Discard(cls);
            // the batch's own AO membership, measured by the prepass exactly as the GL issue loop reads it
            push.SsaoOn = lit && ssaoLive ? Issue.AoWhy(g) : 0;
            push.AoDirect = push.SsaoOn > 0 ? aoDirect : 0f;
            // CX-273: fold the layer (a surface pass), or drop a decal batch's fragments it already took
            push.Decal = VkDecalMode(r.Decal, g);
            bool inherit = BatchUsesLightRec(decalRecord, blend, _gDecal[g], content || forwardOnly || altersAlpha, g >= _gOpaqueEnd && g < _gBlendEnd);
            if (s.LightRec != inherit) { s.LightRec = inherit; b.Prog = null; }
            push.Pull = wash ? pull : 0f;
            if (!VkWorldBatch(ref b, p, g, r.Targets, blendKey, depth, VkRaster(g), slots, p.TexBound ? _gTex[g] : 0, in push,
                              in vp, viewport, near, far, indirect, (byte)(WorldTagCounted | (r.Interior ? WorldTagUntallied : 0))))
                continue;
            Counters._batches++;
            Counters._draws += _gLen[g];
            if (!r.Interior) Counters._drawsByClass[cls] += _gLen[g];
        }
        return true;
    }

    /// <summary>Alpha-discard floor for an additive glow batch: zero for <c>SrcAlpha</c> sources so fully transparent
    /// border texels discard before lighting, and the class default (<c>-1</c>) for any other source factor.</summary>
    internal static float GlowAlphaCut(byte cls, byte src)
        => src == Issue.AuroraSrcAlpha ? 0f : AlloyClasses.Discard(cls);

    /// <summary>The colour program a batch with no content pair draws through: the glow layer's twin there, and the lean
    /// blended variant on the blended pass.</summary>
    private static VkPrograms.Id VkPlainProgram(bool lit, bool deferred, bool glow, bool blended = false)
    {
        VkPrograms.Id id = !lit ? VkPrograms.Id.Fullbright
                         : deferred ? VkPrograms.Id.LitDeferred
                         : blended && !glow ? VkPrograms.Id.LitBlended
                         : VkPrograms.Id.Lit;
        return glow ? VkPrograms.Glow(id) : id;
    }

    /// <summary>Batch <paramref name="g"/>'s cull, its winding flipped under the planar mirror.</summary>
    private static RasterState VkRaster(int g) => new(_gNoCull[g] ? CullMode.None : CullMode.Back, _planar);
}
