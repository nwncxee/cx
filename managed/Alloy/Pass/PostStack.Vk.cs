using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static unsafe partial class PostStack
{
    /// <summary>One stack stage on Vulkan: a reflected program Rust draws (<c>cx_alloy::stack</c>, its slot the stage's
    /// place). The hosted chain's draw also takes the engine's terms (<see cref="DrawHosted"/>).</summary>
    private sealed class StageVk
    {
        public bool Tried;
        /// <summary>Rust holds the stage's program.</summary>
        public bool Ready;
        /// <summary>The taa stage's program composites the precipitation overlay (it declares <c>uWxOn</c>).</summary>
        public bool WxOn;
        /// <summary>The hosted chain's native stage (-1 for none) and that stage's images its program binds; unused by every
        /// other stage.</summary>
        public int Native = -1;
        public StageResources.VkBind[] Binds = [];
    }

    /// <summary>The stack on one device, replaced whole with the device: the stages, the ping-pong pair, the velocity
    /// target, the TAA history and FSR's output.</summary>
    private sealed class StackVkState
    {
        public VkBackend? Dev;
        public readonly StageVk[] Stages = NewStages();
        /// <summary>Fused sharpen+vibrance stage used when both are active and neither is overridden by content.</summary>
        public StageVk SharpVib = new();
        public bool SharpVibStock;
        /// <summary>The stack slots whose program reads the engine block, a bit each, as this frame's <see cref="SlotReady"/>
        /// found them.</summary>
        public int ReadsEngine;
        public bool EngineSaid;
        /// <summary>The taa stage is out while the device builds a pipeline of it again: the frames draw unjittered.
        /// <see cref="TaaInto"/>: the target format its own draw waits for, none when the accumulator's does.</summary>
        public bool TaaHeld;
        public Format TaaInto;
        /// <summary>Cached stock-override flags for folding gamma/vibrance into the resolve without per-frame allocations.</summary>
        public bool FoldChecked, FoldChainUp, GammaStock, VibFsStock, VibStock;
        public ImageId A, B, Hist0, Hist1;
        /// <summary>The history images' move-back count the resolve last saw: a move starts their contents over.</summary>
        public int HistMoves;
        public int W, H, HistW, HistH, Cur;
        public bool HistValid, Up;
        /// <summary>The last FSR dispatch started its history over.</summary>
        public bool FsrReset;
        /// <summary>This frame's bare sky already carries the volumetric fog, laid ahead of the blended passes.</summary>
        public bool SkyFogged;
        /// <summary>The post chain's own programs Rust draws (<c>cx_alloy::post_aux</c>), a bit per
        /// <c>RustHost.PostAux*</c> slot: handed over since the device or the last shader reload, and refused.</summary>
        public int AuxTried, AuxRefused;
        /// <summary>The bare-sky fog's refusal was said.</summary>
        public bool SkyFogSaid;
        /// <summary>The DoF-blurred sky coverage: its target on <see cref="AliasLanes.Narrow"/>.</summary>
        public bool DofSkySaid;
        public ImageId DofSkyImg;
        public int DofSkyW, DofSkyH;
        /// <summary>The sky coverage under FSR: its two display-size images taking turns, and whether the one last
        /// written holds a history.</summary>
        public bool CoverValid, CoverSaid;
        public ImageId Cover0, Cover1;
        public int CoverW, CoverH, CoverCur;
        /// <summary>The coverage pair's move-backs as last seen.</summary>
        public int CoverMoves;
        /// <summary>The depth the toon stage reads under FSR: its two display-size images taking turns, whether the one last
        /// written holds a history, and their move-backs as last seen.</summary>
        public bool SteadyValid, SteadySaid;
        public ImageId Steady0, Steady1;
        public int SteadyW, SteadyH, SteadyCur, SteadyMoves;
        /// <summary>The live stages Vulkan cannot draw yet, as last said; null before the first frame.</summary>
        public string? Missing;
        /// <summary>The stages drawn, one bit per stage, as last said; -1 before the first frame.</summary>
        public int Said = -1;
        /// <summary>The stages folded into the resolve, as last said; -1 before the first frame.</summary>
        public int SaidFolded = -1;
        /// <summary>Whether sharpen and vibrance fused, as last said.</summary>
        public bool SaidFused;
        /// <summary>True once <see cref="RecordVk"/> has recorded stage execution on this device.</summary>
        public bool VkRecorded;
        /// <summary>Stage bits executed on the stack pair, and stage bits folded into the resolve, on the last frame.</summary>
        public int ExecutedMask, FoldedMask;
        /// <summary>Whether sharpen and vibrance executed as one fused pass on the last frame.</summary>
        public bool FusedSharpVib;
    }

    private static StackVkState _vk = new();
    private static readonly int GammaAt = Array.FindIndex(_stages, static s => s.Name == "gamma"),
                                ToonAt = Array.FindIndex(_stages, static s => s.Name == "toon");

    private static StageVk[] NewStages()
    {
        var a = new StageVk[_stages.Length];
        for (int i = 0; i < a.Length; i++) a[i] = new StageVk();
        return a;
    }

    /// <summary>The stages Vulkan draws: the plain ones, toon, the taa stage with its own resolve, the aa stage with
    /// its edge and weight passes, and the hosted chain -- its native version included.</summary>
    private static bool OnVulkan(Stage st) => st.Name is "gamma" or "toon" or "sharpen" or "vibrance" or "taa" or "aa"
                                              || st == _fbpost;

    /// <summary>Every history on Vulkan starts over, TAA's, the FSR sky coverage's and the toon stage's depth: the next frame takes
    /// the current one whole.</summary>
    internal static void ResetVk()
    {
        _vk.HistValid = false;
        _vk.CoverValid = false;
        _vk.SteadyValid = false;
    }

    /// <summary>The module changed under the hosted chain: its program is spliced from the resource chain, so it
    /// is dropped and rebuilt from the new module's.</summary>
    private static void DropSplicedVk()
    {
        int fb = Array.IndexOf(_stages, _fbpost);
        if (fb >= 0) _vk.Stages[fb] = new StageVk();
        _fbpost.Failed = false;
        _vk.SharpVib = new StageVk();
        _vk.FoldChecked = false;
        FbPostStage.DropProgram();
    }

    /// <summary>Destroy all compiled Vulkan stack programs on <paramref name="vk"/> so a live shader edit rebuilds cleanly.</summary>
    internal static void DropAllProgramsVk(VkBackend vk)
    {
        for (int i = 0; i < _stages.Length; i++) _stages[i].Failed = false;
        if (_vk.Dev != vk) return;
        for (int i = 0; i < _vk.Stages.Length; i++) _vk.Stages[i] = new StageVk();
        _vk.SharpVib = new StageVk();
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassPostAux);
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassStack);
        _vk.AuxTried = _vk.AuxRefused = 0;
        _vk.SkyFogSaid = _vk.DofSkySaid = _vk.CoverSaid = _vk.SteadySaid = false;
        MotionVectors.DropPrograms(vk);
        FbPostStage.DropProgram();
    }

    /// <summary>This frame's velocity, render size, with the movers in it; null on a frame neither TAA nor FSR painted one.</summary>
    internal static ImageId VkVelocity => MotionVectors.Velocity;

    /// <summary>Can the stack draw its stages this frame: switched on, with the engine's shader parameters to read? The
    /// taa stage is one, so a frame without them draws unjittered.</summary>
    internal static bool StagesDraw => Post.Stack.V && _gspI != null;

    /// <summary>Is the Vulkan taa stage refused on this device, or out while its pipeline is built again? The frame then draws
    /// unjittered.</summary>
    internal static bool TaaVkFailed => _vk.TaaHeld || _stages[TaaAt].Failed || (_vk.AuxRefused & 1 << RustHost.PostAuxTaa) != 0
                                         || (_vk.Dev is VkBackend d && MotionVectors.FailedOn(d));

    /// <summary>The post chain and the stack on Vulkan: the resolve into the stack's first image (or the screen
    /// when no stage is live), each live stage after it, the last into the screen with the dither. The taa stage
    /// paints the camera velocity off <paramref name="depth"/> first. False (logged) when the frame has no way to the
    /// screen.</summary>
    internal static bool RecordVk(VkBackend vk, CommandList cl, ImageId hdr, ImageId depth, Matrix4x4* vp,
                                  Matrix4x4* vpClean, int* viewport, int* display, float near, float far, float fovY,
                                  ExtenderLog log)
    {
        if (_vk.Dev != vk) _vk = new StackVkState { Dev = vk };
        StackVkState s = _vk;
        PostChainVk.BeginFrame();
        if (FbPostStage.Stale(Mask(), Quality())) s.Stages[Array.IndexOf(_stages, _fbpost)] = new StageVk();
        PostChainVk.Ensure(vk, log);
        int dw = display[2], dh = display[3];
        int* full = stackalloc int[4] { 0, 0, dw, dh };
        int depthW = viewport[2], depthH = viewport[3];
        bool fsr = FsrVk(vk, s, cl, ref hdr, depth, vp, vpClean, ref viewport, full, near, far, fovY, log);
        bool dofRan = DofVk(vk, cl, ref hdr, depth, viewport, dw, dh, depthW, depthH, near, far, fovY,
                            fsr ? PostChain.JitterUv : default, log, out DofCmd dofCmd);
        if (!s.FoldChecked || s.FoldChainUp != ShaderResource.ChainUp)
        {
            s.FoldChecked = true;
            s.FoldChainUp = ShaderResource.ChainUp;
            bool postVsStock = ShaderResource.Override(PostChain.ShdPostVs, null) == null;
            s.GammaStock = postVsStock && ShaderResource.Override(ShdGammaFs, null) == null;
            s.VibFsStock = ShaderResource.Override(ShdVibranceFs, null) == null;
            s.VibStock = postVsStock && s.VibFsStock;
        }
        int live = 0, folded = 0;
        string missing = "";
        bool taa = false;
        float resolveGamma = EngineGamma, resolveVibrance = 0f;
        if (StagesDraw)
        {
            bool resolveStock = PostChainVk.ResolveStock;
            for (int i = 0; i < _stages.Length; i++)
            {
                Stage st = _stages[i];
                if (st.Failed || !st.Active()) continue;
                if (!OnVulkan(st)) { missing += (missing.Length == 0 ? "" : ", ") + st.Name; continue; }
                if (i == GammaAt && resolveStock && s.GammaStock)
                {
                    resolveGamma = Gamma();
                    folded |= 1 << i;
                    continue;
                }
                if (i == VibranceAt)
                {
                    float vib = Vibrance();
                    if (MathF.Abs(vib) < 1e-6f && s.VibFsStock) continue;
                    // Only fold vibrance into resolve when no earlier stack stage (gamma, toon, sharpen) runs separately.
                    if (resolveStock && s.VibStock && (live & ((1 << GammaAt) | (1 << ToonAt) | (1 << SharpenAt))) == 0)
                    {
                        resolveVibrance = vib;
                        folded |= 1 << i;
                        continue;
                    }
                }
                StageVk v = s.Stages[i];
                if (!v.Tried) Build(vk, st, v, log);
                if (!v.Ready) continue;
                if (st.Name == "taa" && !TaaReady(vk, s, viewport, dw, dh, vp, vpClean, depth, cl, log)) continue;
                if (st.Name == "aa" && !SmaaStage.ReadyVk(vk, dw, dh, log)) continue;
                taa |= st.Name == "taa";
                live |= 1 << i;
            }
        }
        if (missing != s.Missing)
        {
            s.Missing = missing;
            if (missing.Length > 0)
                log.Always($"PostStack: NOT DRAWN on Vulkan, and switched on -- the {missing} stage(s); the frame resolves without them");
        }
        // the last stage draws to the screen, so which stages can draw is settled before any does
        if (s.TaaHeld) s.TaaHeld = TaaWaits(vk, cl, s, log);
        live = Drawable(vk, cl, s, live, out bool fuseSharpVib, log);
        taa &= (live & 1 << TaaAt) != 0;
        Rect rect = new(display[0], display[1], dw, dh);
        // upsampling, as GL's Begin decides it: the pair and every stage but the last at render size
        s.Up = taa && PostChain.TaaUpsample && (viewport[2] != dw || viewport[3] != dh);
        if (live != 0 && !Pair(vk, s, s.Up ? viewport[2] : dw, s.Up ? viewport[3] : dh, log)) { live = 0; taa = fuseSharpVib = false; _targetBad = true; }
        TaaLive = taa;
        s.VkRecorded = true;
        s.ExecutedMask = live;
        s.FoldedMask = folded;
        s.FusedSharpVib = fuseSharpVib;
        if (live != s.Said || folded != s.SaidFolded || fuseSharpVib != s.SaidFused)
        {
            s.Said = live;
            s.SaidFolded = folded;
            s.SaidFused = fuseSharpVib;
            string names = VkStatsNames(live, folded, fuseSharpVib, ", ");
            log.Info($"PostStack: drawn on Vulkan -- {(names.Length == 0 ? "no stage, the resolve alone" : names)}");
        }
        // the precipitation the scene held back: onto the upscaled frame, into the overlay the taa stage composites after its
        // resolve, or onto the scene's own frame when neither resolve ran after all
        ImageId wx = default;
        if (taa && Weather.DrawsWhere(fsr, taa) == Weather.Site.AfterTaa)
        {
            if (s.Stages[TaaAt].WxOn) wx = AlloyRenderer.VkWeatherOverlay(vk, dw, dh, log);
            else AlloyRenderer.VkWeatherNoOverlay(log);
        }
        bool over = !wx.IsNull, wide = fsr || over;
        if (!AlloyRenderer.VkWeatherLate(vk, cl, over ? wx : hdr, over, wide ? dw : viewport[2], wide ? dh : viewport[3], near, far, log))
            return false;
        AlloyRenderer.VkSpillLate(vk, cl, hdr, fsr ? dw : viewport[2], fsr ? dh : viewport[3], near, far, log);
        ImageId vel = taa || fsr ? VkVelocity : default;
        ImageId layer = AlloyRenderer.VkGlowLayer;
        ImageId held = (fsr || taa) && !layer.IsNull
            ? AlloyRenderer.VkGlowResolve(vk, cl, layer, depth, depthW, depthH, *vpClean, fsr ? s.FsrReset : !s.HistValid)
            : default;
        PostChainVk.GlowInput glow = !held.IsNull ? PostChainVk.GlowInput.Resolved(held)
                                   : taa ? PostChainVk.GlowInput.Resolved(layer) : PostChainVk.GlowInput.Shifted(layer);
        bool skyNeed = (AlloyRenderer.SkyInvVp != default && Post.SkyRaw.V)
                       || (AlloyRenderer.SkyInvVp == default && !s.SkyFogged && FogVolume.Built);
        bool skyCover = fsr && !FrameInputs.Interior && skyNeed;
        if (!skyCover) s.CoverValid = false;
        bool steady = fsr && (live & 1 << ToonAt) != 0;
        if (!steady) s.SteadyValid = false;
        if ((live & 1 << ToonAt) == 0 && !s.Steady0.IsNull)
        {
            vk.Destroy(s.Steady0); vk.Destroy(s.Steady1);
            s.Steady0 = s.Steady1 = default;
        }
        PostChainVk.SkyInput sky = (skyCover ? FsrSkyVk(vk, cl, depth, VkVelocity, depthW, depthH, dw, dh, s.FsrReset, log)
                                             : new PostChainVk.SkyInput(depth)) with { Fogged = s.SkyFogged };
        if (dofRan && skyNeed)
            sky = DofSkyVk(vk, cl, depth, sky, in dofCmd, viewport[2], viewport[3], log);
        if (live == 0)
        {
            if (fsr) MotionVectors.RollHistory();
            return PostChainVk.Record(vk, cl, hdr, sky, glow, vk.Screen(), true, viewport, display, vel, log,
                                      gamma: resolveGamma, vibrance: resolveVibrance, upscaled: fsr);
        }
        int* pair = stackalloc int[4] { 0, 0, s.W, s.H };
        // the pair is exactly s.W x s.H and the resolve draws all of it, so nothing of the clear would survive
        if (!PostChainVk.Record(vk, cl, hdr, sky, glow, s.A, false, viewport, pair, vel, log, LoadOp.DontCare,
                                gamma: resolveGamma, vibrance: resolveVibrance, upscaled: fsr)) return false;
        if (PostChainVk.ResolveSat)
        {
            // the stages would draw what the pair held before this frame
            s.HistValid = s.SteadyValid = false;
            if (taa || fsr) MotionVectors.RollHistory();
            return true;
        }
        ImageId read = s.A, write = s.B;
        int left = System.Numerics.BitOperations.PopCount((uint)live) - (fuseSharpVib ? 1 : 0);
        Vector2 sharpDepthLin = default;
        if (near > 0f && far > near && fovY > 0f)
        {
            (float depthA, float depthB) = WorldDepth.Decode(near, far);
            sharpDepthLin = new Vector2(depthB, depthA);
        }
        float sharpAa = SharpAaOn(fsr, taa, (live & (1 << AaAt)) != 0) ? 1f : 0f;
        for (int i = 0; i < _stages.Length; i++)
        {
            if ((live & 1 << i) == 0) continue;
            if (fuseSharpVib && i == VibranceAt) continue;
            Stage st = _stages[i];
            bool fused = fuseSharpVib && i == SharpenAt;
            StageVk v = fused ? s.SharpVib : s.Stages[i];
            bool last = --left == 0;
            ImageId into = last ? vk.Screen() : write;
            cl.BeginLabel(fused ? "stage sharpen+vibrance"u8 : st.Label ??= System.Text.Encoding.UTF8.GetBytes("stage " + st.Name));
            ImageId hist = st.Name == "taa" ? TaaResolve(vk, cl, s, read, depth, log) : default;
            bool aa = st.Name == "aa";
            ImageId reads = i == ToonAt && steady ? SteadyDepthVk(vk, cl, s, depth, vel, depthW, depthH, dw, dh, log) : depth;
            // the last stage draws the display rect, which may sit inside a larger screen image and needs the
            // clear for its margin; every earlier one draws the whole of the pair
            LoadOp load = last ? LoadOp.Clear : LoadOp.DontCare;
            Rect to = last ? rect : new Rect(0, 0, s.W, s.H);
            RustAlloyStageFrame f = default;
            f.Dither = last ? PostChain.DitherLsb : 0f;
            Stage valued = fused ? _stages[VibranceAt] : st;
            if (valued.Value != null)
            {
                f.ParamAt = ParamAt(valued.Param);
                f.Param = valued.Value();
            }
            if (i == SharpenAt)
            {
                f.Terms |= RustHost.StackTermsSharpen;
                f.DepthLin = sharpDepthLin;
                f.SharpAa = sharpAa;
            }
            if (i == ToonAt)
            {
                f.Terms |= RustHost.StackTermsToon;
                ToonStage.TermsVk(ref f);
            }
            if (i == TaaAt)
            {
                PostChain.GradeTerms g = PostChain.GradeTerms.Now;
                f.Terms |= RustHost.StackTermsWx;
                f.WxOn = wx.IsNull ? 0 : 1;
                (f.Mode, f.Knee, f.Exposure, f.AcesMix) = (g.Mode, g.Knee, g.Exposure, g.AcesMix);
            }
            // the blend reads weights only its own passes wrote this frame; without them the stage sits out
            bool drew = !aa || SmaaStage.PassesVk(vk, cl, read, depth, log);
            if (aa)
            {
                f.Terms |= RustHost.StackTermsRt;
                f.Rt = SmaaStage.VkRt;
            }
            f.Slot = (byte)(fused ? RustHost.StackSharpVib : i);
            f.Images = PostChainVk.PostImages(new PostChainVk.Inputs(read, default, reads, hist, Weights: aa ? SmaaStage.VkWeights : default,
                                                                      Wx: i == TaaAt ? wx : default));
            AuxDrawn d = !drew ? AuxDrawn.Failed
                       : st == _fbpost ? DrawHosted(vk, cl, v, ref f, last ? display : pair, into, load, to, log)
                       : DrawStage(vk, cl, ref f, into, PostChainVk.FormatOf(into), load, to, log);
            drew = d == AuxDrawn.Drew;
            // a refused pipeline or block holds: the stage sits the session out from the next frame on
            if (d == AuxDrawn.Skipped) st.Failed = true;
            cl.EndLabel();
            if (drew) (read, write) = (write, read);
            else if (last)
            {
                log.Always($"PostStack: the last stage ({st.Name}) did not draw on Vulkan -- this frame has no way to the screen");
                return false;
            }
        }
        if (taa || fsr) MotionVectors.RollHistory();
        _runs++;
        return true;
    }

    /// <summary>Does the held taa stage still wait for a pipeline? Asked here, ahead of any draw, so the frame that takes it
    /// back is jittered and resolved. A refusal that stands ends the wait: the stage is out until a reload.</summary>
    private static bool TaaWaits(VkBackend vk, CommandList cl, StackVkState s, ExtenderLog log)
    {
        // nobody asks for the stage now; the next frame that does finds out anew
        if (Post.Aa.V != Post.AaFsr || Fsr.On) return false;
        int stage = SlotReady(vk, cl, s, (byte)TaaAt, s.TaaInto, log);
        int accum = AuxReady(vk, s, RustHost.PostAuxTaa, log)
            ? RustHost.cxrs_alloy_post_aux_ready(vk.Handle, RustHost.PostAuxTaa, (byte)Format.Rgba16F) : RustHost.SkipStands;
        vk.WakeLinkerIfQueued();
        if (stage == RustHost.SkipStands) _stages[TaaAt].Failed = true;
        if (accum == RustHost.SkipStands) s.AuxRefused |= 1 << RustHost.PostAuxTaa;
        return stage == RustHost.SkipWaits || accum == RustHost.SkipWaits;
    }

    /// <summary>Of the stages in <paramref name="live"/>, those that can draw this frame, each asked from the last back for
    /// the target it would write: the screen for the last that can, the pair for every other. A stage whose refusal stands
    /// is dropped for the session, one the device builds again for this frame. <paramref name="fused"/>: sharpen and
    /// vibrance draw as one.</summary>
    private static int Drawable(VkBackend vk, CommandList cl, StackVkState s, int live, out bool fused, ExtenderLog log)
    {
        fused = false;
        if (live == 0) return 0;
        int both = 1 << SharpenAt | 1 << VibranceAt;
        bool fuse = (live & both) == both && SharpVibReady(vk, s);
        Format into = vk.ScreenFormat;
        for (int i = _stages.Length - 1; i >= 0; i--)
        {
            if ((live & 1 << i) == 0 || (fused && i == SharpenAt)) continue;
            if (fuse && i == VibranceAt && SlotReady(vk, cl, s, RustHost.StackSharpVib, into, log) == 0)
            {
                fused = true;
                into = Format.Rgba8;
                continue;
            }
            int why = SlotReady(vk, cl, s, (byte)i, into, log);
            if (why == 0 && i == AaAt) why = SmaaStage.PassesReady(vk, cl, log);
            if (why == 0)
            {
                into = Format.Rgba8;
                continue;
            }
            live &= ~(1 << i);
            if (why == RustHost.SkipStands)
            {
                _stages[i].Failed = true;
                log.Always($"PostStack: the {_stages[i].Name} stage's pipeline was REFUSED (logged above) -- it sits out until a shader reload");
            }
            if (i == TaaAt)
            {
                s.HistValid = false;
                if (why == RustHost.SkipWaits) (s.TaaHeld, s.TaaInto) = (true, into);
            }
        }
        vk.WakeLinkerIfQueued();   // a stage's first ask for a format makes its pipeline
        return live;
    }

    /// <summary>Can stack slot <paramref name="slot"/> draw into a <paramref name="fmt"/> target this frame: 0,
    /// <see cref="RustHost.SkipStands"/> or <see cref="RustHost.SkipWaits"/>? A program that reads the engine block has it
    /// staged now; a full arena is this frame's alone.</summary>
    internal static int SlotReady(VkBackend vk, CommandList cl, byte slot, Format fmt, ExtenderLog log) => SlotReady(vk, cl, _vk, slot, fmt, log);

    private static int SlotReady(VkBackend vk, CommandList cl, StackVkState s, byte slot, Format fmt, ExtenderLog log)
    {
        int r = RustHost.cxrs_alloy_stack_ready(vk.Handle, slot, (byte)fmt), bit = 1 << slot;
        if ((r & RustHost.StackReadsEngine) == 0)
        {
            s.ReadsEngine &= ~bit;
            return r;
        }
        s.ReadsEngine |= bit;
        r &= ~RustHost.StackReadsEngine;
        if (r != 0 || AlloyRenderer.VkStageEngine(cl, out _, out _) >= 0) return r;
        if (!s.EngineSaid) log.Always($"PostStack: the stage in slot {slot} NOT DRAWN -- the frame's uniform arena could not stage the engine block it reads");
        s.EngineSaid = true;
        return RustHost.SkipWaits;
    }

    /// <summary>Human-readable stage list executed on the stack pair or folded into resolve on Vulkan.</summary>
    internal static string VkStatsNames(int executedMask, int foldedMask, bool fusedSharpVib, string sep)
    {
        string names = "";
        for (int i = 0; i < _stages.Length; i++)
        {
            string? item = null;
            if ((executedMask & (1 << i)) != 0)
            {
                if (fusedSharpVib && i == VibranceAt) continue;
                item = fusedSharpVib && i == SharpenAt ? "sharpen+vibrance(fused)" : _stages[i].Name;
            }
            else if ((foldedMask & (1 << i)) != 0)
            {
                item = $"{_stages[i].Name}(resolve)";
            }
            if (item != null) names += (names.Length == 0 ? "" : sep) + item;
        }
        return names;
    }

    /// <summary>Build the fused stock sharpen+vibrance stage once per device/module when neither stage is overridden.</summary>
    private static bool SharpVibReady(VkBackend vk, StackVkState s)
    {
        StageVk v = s.SharpVib;
        if (v.Tried) return s.SharpVibStock && v.Ready;
        v.Tried = true;
        uint code = SlotPrograms.Load(vk, RustHost.PassStack, RustHost.StackSharpVib, RustHost.ProgPlain, null, out _, out _);
        s.SharpVibStock = code != RustHost.ProgNothing;
        return v.Ready = code == 0;
    }

    /// <summary>Stage <paramref name="st"/>'s program: the overridable pair, or the shipped text when the override breaks the
    /// stack's display-space contract or does not build. A refusal is said once and sits the stage out.</summary>
    private static void Build(VkBackend vk, Stage st, StageVk v, ExtenderLog log)
    {
        v.Tried = true;
        ProgHosted? chain = null;
        // the hosted chain's program may be built from its native stage, whose images it binds and frame terms it reads;
        // while that stage stands, a refusal is not final: the chain is built again without it
        bool hosted = st == _fbpost;
        int native = -1;
        if (hosted)
        {
            // an untouched text is no chain to host
            string spliced = HostedChain(Mask(), Quality(), log, out string raw, out bool anyContent);
            if (spliced == raw) return;
            if (!FbPostStage.HostsNative && FbPostStage.BuildMask == 0
                && ShaderResource.Override(FbPostStage.ShdFs, null) == null
                && ShaderResource.Override(PostChain.ShdPostVs, null) == null && !anyContent)
            {
                log.Info("PostStack: fbpost is stock-only with no active option bits -- skipped");
                return;
            }
            native = FbPostStage.NativeId;
            chain = new ProgHosted(spliced, FbPostStage.HostsNative ? StageResources.VkImageList(native, -1) : null);
        }
        byte slot = (byte)Array.IndexOf(_stages, st);
        uint code = SlotPrograms.Load(vk, RustHost.PassStack, slot, RustHost.ProgPlain, chain, out _, out List<VkOpaque> declared);
        if (code == RustHost.ProgNothing) return;
        v.Ready = code == 0;
        if (v.Ready)
        {
            v.WxOn = st.Name == "taa" && Declares(vk, slot, "uWxOn"u8);
            if (hosted)
            {
                v.Native = native;
                v.Binds = native >= 0 ? StageResources.VkBinds(declared, native, -1, draw: true) : [];
            }
            return;
        }
        if (FbPostStage.HostsNative && hosted)
        {
            FbPostStage.RefuseNative("its Vulkan post program did not build (logged above)", log);
            v.Tried = false;
            return;
        }
        st.Failed = true;
        log.Always($"PostStack: the {st.Name} stage did not build on Vulkan (logged above) -- it sits the session out");
    }

    /// <summary>The hosted chain's stage under option <paramref name="mask"/> at sharpen <paramref name="quality"/>, spliced
    /// as GL's build splices it; <paramref name="unspliced"/> is the text ahead of the splice.</summary>
    private static string HostedChain(int mask, int quality, ExtenderLog log, out string unspliced, out bool anyContent)
    {
        FbPostStage.Arm(mask, quality);
        unspliced = FbPostStage.Hosting(ShaderStages.Source(FbPostStage.ShdFs), log);
        return VanillaShader.Splice(unspliced, log, "PostStack fbpost", out anyContent);
    }

    /// <summary>The stages, each a Rust stack slot by its place (the slots past them are the fused and SMAA ones).</summary>
    internal static int StageCount => _stages.Length;

    /// <summary>Where a stage's one value goes in Rust's frame (<see cref="RustAlloyStageFrame.ParamAt"/>).</summary>
    private static byte ParamAt(string? name) => name switch
    {
        "uGamma" => 1,
        "uVibrance" => 2,
        "uSharp" => 3,
        _ => 0,
    };

    /// <summary>Does the stack program in <paramref name="slot"/> declare <paramref name="name"/>? Cold: once per load.</summary>
    private static bool Declares(VkBackend vk, byte slot, ReadOnlySpan<byte> name)
    {
        fixed (byte* p = name) return RustHost.cxrs_alloy_stack_declares(vk.Handle, slot, p, (nuint)name.Length) != 0;
    }

    /// <summary>Hands Rust stack slot <paramref name="slot"/>'s program again after it asked (a device it had not met, or
    /// a reload): the stage, the fused sharpen and vibrance, or a SMAA pass. False when it was refused.</summary>
    private static bool LoadSlot(VkBackend vk, StackVkState s, byte slot, ExtenderLog log)
    {
        if (slot >= RustHost.StackSmaaEdge) return SmaaStage.LoadVk(vk, slot);
        if (slot == RustHost.StackSharpVib)
        {
            s.SharpVib = new StageVk();
            return SharpVibReady(vk, s);
        }
        if (slot >= _stages.Length) return false;
        StageVk v = s.Stages[slot];
        v.Tried = true;
        v.Ready = false;
        Build(vk, _stages[slot], v, log);
        return v.Ready;
    }

    /// <summary>One stack stage or SMAA pass, recorded in Rust and spliced: the stage's slot and terms in
    /// <paramref name="f"/>, drawn over <paramref name="to"/> of <paramref name="into"/>. Hot: allocates nothing.</summary>
    private static AuxDrawn DrawStage(VkBackend vk, CommandList cl, ref RustAlloyStageFrame f, ImageId into, Format fmt, LoadOp load,
                                      Rect to, ExtenderLog log)
        => DrawStage(vk, cl, ref f, into, fmt, load, to, null, default, default, log);

    /// <summary>The hosted chain's draw: <see cref="DrawStage"/> with the engine's feature terms, the camera, the native
    /// stage's frame terms and images, for a target sized as <paramref name="size"/>. Hot: allocates nothing.</summary>
    private static AuxDrawn DrawHosted(VkBackend vk, CommandList cl, StageVk v, ref RustAlloyStageFrame f, int* size, ImageId into,
                                       LoadOp load, Rect to, ExtenderLog log)
    {
        RustAlloyHostTerms h = default;
        AlloyRenderer.FeatureTerms(size[2], size[3], out h.Feat);
        FbPostStage.CameraTerms(size[2], size[3], ref h);
        if (v.Native >= 0)
        {
            StageResources.Use(v.Native);
            StageResources.VkFrameTerms(v.Native, -1, main: true, ref h);
        }
        Span<ImageBinding> own = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        Span<ImageBinding> sto = stackalloc ImageBinding[(int)StageResources.DrawImgUnits];
        int no = 0, ns = 0;
        foreach (StageResources.VkBind b in v.Binds)
        {
            if (StageResources.VkImageFor(v.Binds, b.Binding, b.Storage) is not { } ib) continue;
            if (b.Storage) { if (ns < sto.Length) sto[ns++] = ib; }
            else if (no < own.Length) own[no++] = ib;
        }
        return DrawStage(vk, cl, ref f, into, PostChainVk.FormatOf(into), load, to, &h, own[..no], sto[..ns], log);
    }

    /// <summary><see cref="DrawStage"/>, hosted when <paramref name="host"/> is set.</summary>
    private static AuxDrawn DrawStage(VkBackend vk, CommandList cl, ref RustAlloyStageFrame f, ImageId into, Format fmt, LoadOp load,
                                      Rect to, RustAlloyHostTerms* host, ReadOnlySpan<ImageBinding> own,
                                      ReadOnlySpan<ImageBinding> storage, ExtenderLog log)
    {
        f.Seq = PostChainVk.Gen;
        (f.RectX, f.RectY, f.RectW, f.RectH) = (to.X, to.Y, to.W, to.H);
        f.Into = into.Value;
        f.Fmt = (byte)fmt;
        f.Load = (byte)load;
        f.Impulses = AlloyRenderer.VkImpulsesBuf().Value;
        if ((_vk.ReadsEngine & 1 << f.Slot) != 0 && AlloyRenderer.VkStageEngine(cl, out BufferId arena, out int len) is int e and >= 0)
            f.Engine = new BufferBinding(UboSlots.Engine, arena, e, len);
        RustAlloyResolveOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < AuxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            fixed (RustAlloyStageFrame* pf = &f)
            fixed (ImageBinding* po = own)
            fixed (ImageBinding* ps = storage)
            {
                byte rc = host == null ? RustHost.cxrs_alloy_stack_record(vk.Handle, pf, &o)
                        : RustHost.cxrs_alloy_stack_record_hosted(vk.Handle, pf, host, po, (uint)own.Length, ps, (uint)storage.Length, &o);
                switch (rc)
                {
                    case RustHost.PassRecorded:
                        if (o.Bytes > 0)
                        {
                            cl.AppendRust(o.Bytes);
                            VkBindTally.Count(VkBindBy.Post, o.Binds);
                        }
                        vk.WakeLinkerIfQueued();   // the pipeline is made per target format as it records
                        return DrawnOf(o.Skipped);
                    case RustHost.PassNeedPrograms:
                        if (!LoadSlot(vk, _vk, f.Slot, log)) return AuxDrawn.Failed;
                        break;
                    case RustHost.PassNeedRoom:
                        if (!vk.MakeRoom(AuxBlockBytes, ref evictions, ref lastTry)) return AuxDrawn.Failed;
                        break;
                    default:
                        return AuxDrawn.Failed;
                }
            }
        }
        return AuxDrawn.Failed;
    }

    /// <summary>The stack slots of the hosted chain and of toon, for a golden to load its own text into.</summary>
    internal static byte FbPostSlot => (byte)Array.IndexOf(_stages, _fbpost);
    internal static byte ToonSlot => (byte)ToonAt;

    /// <summary>A golden's stack draw: slot <c>f.Slot</c>'s program as loaded, recorded by the frame's own path (hosted when
    /// <paramref name="host"/> is set) over <paramref name="to"/> of <paramref name="into"/>. False when it did not draw.</summary>
    internal static bool DrawGoldenVk(VkBackend vk, CommandList cl, ref RustAlloyStageFrame f, RustAlloyHostTerms* host, ImageId into,
                                      Format fmt, Rect to, ExtenderLog log)
        => DrawStage(vk, cl, ref f, into, fmt, LoadOp.DontCare, to, host, default, default, log) == AuxDrawn.Drew;

    /// <summary><see cref="DrawStage"/> for <see cref="SmaaStage"/>'s passes: drew, or (<paramref name="refused"/>) sat out
    /// for good.</summary>
    internal static bool DrawSmaaVk(VkBackend vk, CommandList cl, ref RustAlloyStageFrame f, ImageId into, LoadOp load, Rect to,
                                    ExtenderLog log, out bool refused)
    {
        AuxDrawn d = DrawStage(vk, cl, ref f, into, Format.Rgba8, load, to, log);
        refused = d == AuxDrawn.Skipped;
        return d == AuxDrawn.Drew;
    }

    /// <summary>The stack's two 8-bit display-space images: the display size, or the render size when upsampling.</summary>
    private static bool Pair(VkBackend vk, StackVkState s, int w, int h, ExtenderLog log)
    {
        if (!s.A.IsNull && s.W == w && s.H == h) return true;
        vk.Destroy(s.A); vk.Destroy(s.B);
        s.A = PostChainVk.Target(vk, w, h, Format.Rgba8, "vk post stack 0", alias: AliasLanes.Wide);
        s.B = PostChainVk.Target(vk, w, h, Format.Rgba8, "vk post stack 1", alias: AliasLanes.Second);
        s.W = w; s.H = h;
        if (!s.A.IsNull && !s.B.IsNull) return true;
        log.Always($"PostStack: the {w}x{h} stack pair was REFUSED on Vulkan (logged above) -- the frame resolves without its stages");
        s.A = default;
        return false;
    }

    /// <summary>The taa stage's inputs this frame: its program, the history pair at the display size
    /// (<paramref name="dw"/> x <paramref name="dh"/>), and the camera velocity. False sits the stage out (the frame
    /// resolves without it).</summary>
    private static bool TaaReady(VkBackend vk, StackVkState s, int* viewport, int dw, int dh, Matrix4x4* vp,
                                 Matrix4x4* vpClean, ImageId depth, CommandList cl, ExtenderLog log)
    {
        if (!AuxReady(vk, s, RustHost.PostAuxTaa, log)) return false;
        if (s.Hist0.IsNull || s.HistW != dw || s.HistH != dh)
        {
            vk.Destroy(s.Hist0); vk.Destroy(s.Hist1);
            s.Hist0 = PostChainVk.Target(vk, dw, dh, Format.Rgba16F, "vk taa history 0");
            s.Hist1 = PostChainVk.Target(vk, dw, dh, Format.Rgba16F, "vk taa history 1");
            s.HistW = dw; s.HistH = dh;
            s.HistValid = false;
            if (s.Hist0.IsNull || s.Hist1.IsNull) { s.Hist0 = default; return false; }
        }
        int moves = vk.MovesOf(s.Hist0) + vk.MovesOf(s.Hist1);
        if (moves != s.HistMoves) { s.HistMoves = moves; s.HistValid = false; }
        return MotionVectors.Record(vk, cl, viewport, vp, vpClean, depth, log);
    }

    /// <summary>FSR 3.1 on this frame's full-window perspective view: the velocity, then the upscale into a display-size
    /// image that becomes <paramref name="hdr"/>, with <paramref name="viewport"/> the whole display, so the resolve and
    /// the stack run at the display size. A refusal stands FSR down for the session. True when FSR drew.</summary>
    private static bool FsrVk(VkBackend vk, StackVkState s, CommandList cl, ref ImageId hdr, ImageId depth, Matrix4x4* vp,
                              Matrix4x4* vpClean, ref int* viewport, int* full, float near, float far, float fovY, ExtenderLog log)
    {
        if (!Fsr.On) { Fsr.NoteScale(log); return false; }
        int rw = viewport[2], rh = viewport[3], dw = full[2], dh = full[3];
        // ponytail: one context and one history, so only the full-window world view; a second or orthographic view
        // draws unsmoothed. Per-view contexts if those views ever matter.
        if (fovY <= 0f || vk.FrameSize != (dw, dh)) return false;
        if (vk.FsrReady(rw, rh, dw, dh) is string why) { if (why != VkBackend.Settling) Fsr.Refuse(why, log); return false; }
        RustAlloyFsrFrame f = Fsr.Frame(vk, hdr, depth, default, AlloyRenderer.VkReactiveMask, rw, rh, dw, dh, near, far, fovY);
        if (!Fsr.Begin(vk, ref f, log)) return false;
        if (!MotionVectors.Record(vk, cl, viewport, vp, vpClean, depth, log)) { Fsr.Refuse("the velocity pass did not build", log); return false; }
        // the velocity image is made (and resized) by its pass, so only after it is the frame's motion known
        f.Motion = VkVelocity.Value;
        Fsr.Note(rw, rh, dw, dh, log);
        if (!Fsr.Record(vk, cl, ref f, log, out s.FsrReset, ref hdr)) return false;
        viewport = full;
        return true;
    }

    /// <summary>What the resolve tells sky from scene by on a frame FSR drew: <paramref name="depth"/>, this frame's
    /// <paramref name="rw"/> x <paramref name="rh"/> world depth under <see cref="PostChain.JitterX"/>, laid as a coverage on the
    /// <paramref name="dw"/> x <paramref name="dh"/> colour FSR rebuilt, which the resolve then draws whole. The depth when refused (logged).</summary>
    internal static PostChainVk.SkyInput FsrSkyVk(VkBackend vk, CommandList cl, ImageId depth, ImageId vel, int rw, int rh,
                                                  int dw, int dh, bool reset, ExtenderLog log)
    {
        if (_vk.Dev != vk) _vk = new StackVkState { Dev = vk };
        StackVkState s = _vk;
        if (!AuxReady(vk, s, RustHost.PostAuxCover, log) || !CoverPair(vk, s, dw, dh))
            return SkyRefused(s, depth, "its program or its images were refused", log);
        CoverFollow(vk, s);
        ImageId read = s.CoverCur == 0 ? s.Cover0 : s.Cover1, write = s.CoverCur == 0 ? s.Cover1 : s.Cover0;
        cl.BeginLabel("fsr sky coverage"u8);
        var f = new RustAlloyPostAuxFrame
        {
            Size = new Vector2(rw, rh),
            Jitter = new Vector2(PostChain.JitterX * rw * 0.5f, PostChain.JitterY * rh * 0.5f),
            Blend = reset || !s.CoverValid ? 1f : SkyCoverBlend,
            Images = PostChainVk.PostImages(new PostChainVk.Inputs(default, default, depth, read, vel, HistLinear: true)),
        };
        AuxDrawn d = Aux(vk, cl, s, RustHost.PostAuxCover, ref f, write, Format.R16F, LoadOp.DontCare, dw, dh, log);
        cl.EndLabel();
        if (d != AuxDrawn.Drew) s.CoverValid = false;
        if (d == AuxDrawn.Waits) return new(depth);
        if (d != AuxDrawn.Drew) return SkyRefused(s, depth, "its pipeline was refused", log);
        s.CoverCur ^= 1;
        s.CoverValid = true;
        return new(write, Cover: true);
    }

    /// <summary>The depth the toon stage finds its edges in on a frame FSR drew: <paramref name="depth"/>, this frame's
    /// <paramref name="rw"/> x <paramref name="rh"/> world depth under <see cref="PostChain.JitterX"/>, averaged over the frames into the
    /// <paramref name="dw"/> x <paramref name="dh"/> pixels of the colour FSR rebuilt. Read as it is, an edge in it moves by the jitter
    /// every frame, and the outline with it. The depth itself when refused (logged).</summary>
    private static ImageId SteadyDepthVk(VkBackend vk, CommandList cl, StackVkState s, ImageId depth, ImageId vel, int rw, int rh,
                                         int dw, int dh, ExtenderLog log)
    {
        if (!AuxReady(vk, s, RustHost.PostAuxSteadyDepth, log) || !SteadyPair(vk, s, dw, dh))
            return SteadyRefused(s, depth, "its program or its images were refused", log);
        if (vk.MovedBack(ref s.SteadyMoves, s.Steady0, s.Steady1)) s.SteadyValid = false;
        ImageId read = s.SteadyCur == 0 ? s.Steady0 : s.Steady1, write = s.SteadyCur == 0 ? s.Steady1 : s.Steady0;
        cl.BeginLabel("steady depth"u8);
        var f = new RustAlloyPostAuxFrame
        {
            Size = new Vector2(rw, rh),
            Jitter = new Vector2(PostChain.JitterX * rw * 0.5f, PostChain.JitterY * rh * 0.5f),
            Blend = s.FsrReset || !s.SteadyValid ? 1f : 0f,
            Images = PostChainVk.PostImages(new PostChainVk.Inputs(default, default, depth, read, vel)),
        };
        AuxDrawn d = Aux(vk, cl, s, RustHost.PostAuxSteadyDepth, ref f, write, Format.Rg32F, LoadOp.DontCare, dw, dh, log);
        cl.EndLabel();
        s.SteadyValid = d == AuxDrawn.Drew;
        if (d == AuxDrawn.Waits) return depth;
        if (d != AuxDrawn.Drew) return SteadyRefused(s, depth, "its pipeline was refused", log);
        s.SteadyCur ^= 1;
        return write;
    }

    /// <summary>The steady depth's pair at <paramref name="w"/> x <paramref name="h"/>, made anew with no history when the size
    /// changed; false when refused.</summary>
    private static bool SteadyPair(VkBackend vk, StackVkState s, int w, int h)
    {
        if (!s.Steady0.IsNull && s.SteadyW == w && s.SteadyH == h) return true;
        vk.Destroy(s.Steady0); vk.Destroy(s.Steady1);
        s.Steady0 = PostChainVk.Target(vk, w, h, Format.Rg32F, "vk steady depth a");
        s.Steady1 = PostChainVk.Target(vk, w, h, Format.Rg32F, "vk steady depth b");
        s.SteadyW = w; s.SteadyH = h; s.SteadyValid = false;
        if (!s.Steady0.IsNull && !s.Steady1.IsNull) return true;
        vk.Destroy(s.Steady0); vk.Destroy(s.Steady1);
        s.Steady0 = s.Steady1 = default;
        return false;
    }

    /// <summary>The steady depth stood down this frame: said once, and the toon stage reads <paramref name="depth"/>.</summary>
    private static ImageId SteadyRefused(StackVkState s, ImageId depth, string why, ExtenderLog log)
    {
        if (!s.SteadySaid)
            log.Always($"PostStack: the toon stage's steady depth is OFF -- {why} (logged above). The stage finds its edges in this "
                     + "frame's jittered depth, so the outline shimmers under FSR");
        s.SteadySaid = true;
        s.SteadyValid = false;
        return depth;
    }

    /// <summary>The volumetric fog laid over <paramref name="hdr"/>'s bare-sky texels at <paramref name="rw"/> x <paramref name="rh"/>,
    /// ahead of the coverage layer, grass, reflections and blended passes, where no <paramref name="dome"/> drew and the
    /// volume is built: A2C seeds from it, grass and blended passes draw over it, FSR's history carries it, and the resolve
    /// fogs nothing again. False when it laid none (a refusal logged once), which the frame's resolve reads to fog bare sky itself.</summary>
    internal static bool SkyFogVk(VkBackend vk, CommandList cl, ImageId hdr, ImageId depth, int rw, int rh, bool dome, ExtenderLog log)
    {
        if (_vk.Dev != vk) _vk = new StackVkState { Dev = vk };
        StackVkState s = _vk;
        s.SkyFogged = false;
        if (dome || !FogVolume.Built) return false;
        PostChainVk.Ensure(vk, log);
        AuxDrawn d = AuxDrawn.Failed;
        if (AuxReady(vk, s, RustHost.PostAuxSkyFog, log))
        {
            cl.BeginLabel("bare-sky fog"u8);
            var f = new RustAlloyPostAuxFrame
            {
                Jitter = PostChain.JitterUv,
                Images = PostChainVk.PostImages(new PostChainVk.Inputs(default, default, depth)),
            };
            f.VFog = FogVolume.Terms(capture: false, out f.VFogVp);
            d = Aux(vk, cl, s, RustHost.PostAuxSkyFog, ref f, hdr, Format.Rgba16F, LoadOp.Load, rw, rh, log);
            cl.EndLabel();
        }
        bool off = d is not (AuxDrawn.Drew or AuxDrawn.Waits);
        if (off && !s.SkyFogSaid)
            log.Always("PostStack: the bare-sky fog is OFF -- its program or its pipeline was refused (logged above). The resolve "
                     + "fogs bare sky after the effects, so an effect in front of open fog is hidden");
        s.SkyFogSaid |= off;
        return s.SkyFogged = d == AuxDrawn.Drew;
    }

    /// <summary>The sky coverage after FidelityFX Depth of Field, at <paramref name="w"/> x <paramref name="h"/> (the
    /// size DoF ran at): blurs <paramref name="sky"/> by <paramref name="cmd"/>'s circle of confusion so
    /// <c>cx_resolve_f</c>'s <c>Post.SkyRaw</c> transition follows a blurred silhouette instead of cutting a sharp
    /// seam along <c>depth == 0</c>. Returns <paramref name="sky"/> unchanged when refused (logged once).</summary>
    internal static PostChainVk.SkyInput DofSkyVk(VkBackend vk, CommandList cl, ImageId depth, PostChainVk.SkyInput sky,
                                                  in DofCmd cmd, int w, int h, ExtenderLog log)
    {
        if (_vk.Dev != vk) _vk = new StackVkState { Dev = vk };
        StackVkState s = _vk;
        PostChainVk.Ensure(vk, log);
        if (s.DofSkyImg.IsNull || s.DofSkyW != w || s.DofSkyH != h)
        {
            vk.Destroy(s.DofSkyImg);
            s.DofSkyImg = PostChainVk.Target(vk, w, h, Format.R16F, "vk dof sky coverage", alias: AliasLanes.Narrow);
            s.DofSkyW = w; s.DofSkyH = h;
        }
        AuxDrawn d = AuxDrawn.Failed;
        if (!s.DofSkyImg.IsNull && AuxReady(vk, s, RustHost.PostAuxDofSky, log))
        {
            cl.BeginLabel("dof sky coverage"u8);
            var f = new RustAlloyPostAuxFrame
            {
                Size = new Vector2(w, h),
                Jitter = new Vector2(cmd.JitterUvX, cmd.JitterUvY),
                DepthLin = new Vector2(cmd.DepthB, cmd.DepthA),
                Focus = new Vector4(cmd.FocusNear, cmd.FocusFar, cmd.DepthMin, cmd.DepthMax),
                Coc = new Vector4(cmd.CocScale, 0.5f * DepthOfField.CocLimitFactor * h, sky.Cover ? 1f : 0f, 0f),
                Images = PostChainVk.PostImages(new PostChainVk.Inputs(default, default, depth, sky.Cover ? sky.Image : default, HistLinear: true)),
            };
            d = Aux(vk, cl, s, RustHost.PostAuxDofSky, ref f, s.DofSkyImg, Format.R16F, LoadOp.DontCare, w, h, log);
            cl.EndLabel();
        }
        if (d == AuxDrawn.Waits) return sky;
        if (d != AuxDrawn.Drew)
        {
            if (!s.DofSkySaid)
                log.Always("PostStack: the DoF sky coverage is OFF -- its program, target or pipeline was refused (logged above). "
                         + "The resolve tells sky by the unblurred mask, so distant silhouettes against a sky dome may show a seam");
            s.DofSkySaid = true;
            return sky;
        }
        return sky with { Image = s.DofSkyImg, Cover = true };
    }

    /// <summary>The coverage pair at <paramref name="w"/> x <paramref name="h"/>, made anew with no history when the size
    /// changed, with <paramref name="extra"/> uses; false when refused.</summary>
    private static bool CoverPair(VkBackend vk, StackVkState s, int w, int h, ImageUse extra = ImageUse.None)
    {
        if (!s.Cover0.IsNull && s.CoverW == w && s.CoverH == h) return true;
        vk.Destroy(s.Cover0); vk.Destroy(s.Cover1);
        s.Cover0 = PostChainVk.Target(vk, w, h, Format.R16F, "vk fsr sky coverage a", extra);
        s.Cover1 = PostChainVk.Target(vk, w, h, Format.R16F, "vk fsr sky coverage b", extra);
        s.CoverW = w; s.CoverH = h; s.CoverValid = false;
        if (!s.Cover0.IsNull && !s.Cover1.IsNull) return true;
        vk.Destroy(s.Cover0); vk.Destroy(s.Cover1);
        s.Cover0 = s.Cover1 = default;
        return false;
    }

    /// <summary>A coverage image moved back to device memory and holds nothing: this frame's coverage stands alone.</summary>
    private static void CoverFollow(VkBackend vk, StackVkState s)
    {
        if (vk.MovedBack(ref s.CoverMoves, s.Cover0, s.Cover1)) s.CoverValid = false;
    }

    /// <summary>The sky coverage history over <paramref name="c0"/> and <paramref name="c1"/> is dropped once
    /// <paramref name="moved"/> has run between two frames' follows.</summary>
    internal static bool CoverDropsForCheck(VkBackend vk, ImageId c0, ImageId c1, Action moved)
    {
        var s = new StackVkState { Dev = vk, Cover0 = c0, Cover1 = c1 };
        CoverFollow(vk, s);
        s.CoverValid = true;
        moved();
        CoverFollow(vk, s);
        return !s.CoverValid;
    }

    /// <summary>The sky coverage stood down this frame: said once, and the resolve tells sky by <paramref name="depth"/>.</summary>
    private static PostChainVk.SkyInput SkyRefused(StackVkState s, ImageId depth, string why, ExtenderLog log)
    {
        if (!s.CoverSaid)
            log.Always($"PostStack: the FSR sky coverage is OFF -- {why} (logged above). The resolve tells sky by this frame's "
                     + "jittered depth, so thin far objects and edges against the sky flicker under FSR");
        s.CoverSaid = true;
        return new(depth);
    }

    /// <summary>The sky coverage's fragment stage.</summary>
    internal const string SkyCoverFs = "cx_skycov_f.glsl";

    /// <summary>The bare-sky fog's fragment stage.</summary>
    internal const string SkyFogFs = "cx_skyfog_f.glsl";

    /// <summary>The DoF-blurred sky coverage's fragment stage.</summary>
    internal const string DofSkyFs = "cx_dofsky_f.glsl";

    /// <summary>The share of this frame's sky coverage a still pixel takes, about twenty frames to settle: at FSR's own
    /// pace of 0.1 the coverage still ripples with the jitter where the sky and the scene grade far apart.</summary>
    private const float SkyCoverBlend = 0.05f;

    /// <summary>Depth of field on this frame's full-window perspective view, on the colour FSR left when it drew. Depth stays at
    /// <paramref name="depthW"/> x <paramref name="depthH"/>, the render size, and carries <paramref name="jitterUv"/> under FSR.</summary>
    private static bool DofVk(VkBackend vk, CommandList cl, ref ImageId hdr, ImageId depth, int* viewport, int dw, int dh, int depthW, int depthH,
                              float near, float far, float fovY, Vector2 jitterUv, ExtenderLog log, out DofCmd cmd)
    {
        cmd = default;
        if (!DepthOfField.Wanted || fovY <= 0f || vk.FrameSize != (dw, dh)) return false;
        DepthOfField.Scene scene = DepthOfField.EngineScene();
        bool ran = DepthOfField.RecordLanded(vk, cl, ref hdr, depth, viewport[2], viewport[3], in scene, Fsr.FrameMs() / 1000f,
                                             near, far, log, out cmd, jitterUv);
        ShaderExposedRuntimeData rt = AlloyRenderer.Rt;
        DepthOfField.AskDepths(vk, cl, depth, dw, dh, depthW, depthH, in scene, rt.MouseX, rt.MouseY, near, far, log);
        return ran;
    }

    /// <summary>The accumulator: this frame against the reprojected, clipped history into the other history image,
    /// which the stage draw then copies out with the sharpen. Its image; <paramref name="cur"/> itself, with the
    /// history started over, when the accumulator did not draw.</summary>
    private static ImageId TaaResolve(VkBackend vk, CommandList cl, StackVkState s, ImageId cur, ImageId depth, ExtenderLog log)
    {
        ImageId read = s.Cur == 0 ? s.Hist0 : s.Hist1, write = s.Cur == 0 ? s.Hist1 : s.Hist0;
        cl.BeginLabel("taa accumulate"u8);
        var f = new RustAlloyPostAuxFrame
        {
            Blend = s.HistValid ? PostChain.TaaBlend : 1f,
            Upsample = s.Up ? 1 : 0,
            Jitter = new Vector2(PostChain.JitterX * 0.5f * s.W, PostChain.JitterY * 0.5f * s.H),
            Images = PostChainVk.PostImages(new PostChainVk.Inputs(cur, default, depth, read, VkVelocity, HistLinear: true,
                                                                   React: AlloyRenderer.VkReactiveMask)),
        };
        AuxDrawn d = Aux(vk, cl, s, RustHost.PostAuxTaa, ref f, write, Format.Rgba16F, LoadOp.DontCare, s.HistW, s.HistH, log);
        cl.EndLabel();
        if (d != AuxDrawn.Drew)
        {
            // the frames after this one draw unjittered: until the pipeline is asked for again, or for the session
            if (d == AuxDrawn.Waits) (s.TaaHeld, s.TaaInto) = (true, default);
            else if (d == AuxDrawn.Skipped) s.AuxRefused |= 1 << RustHost.PostAuxTaa;
            s.HistValid = false;
            return cur;
        }
        s.Cur ^= 1;
        s.HistValid = true;
        return write;
    }

    /// <summary>How one of the post chain's own draws went.</summary>
    private enum AuxDrawn : byte
    {
        Drew,
        /// <summary>It sat out, and its refusal stands.</summary>
        Skipped,
        /// <summary>It sat this frame out: the device builds its pipeline again.</summary>
        Waits,
        Failed,
    }

    /// <summary>What a recorded draw's <see cref="RustAlloyResolveOut.Skipped"/> says.</summary>
    private static AuxDrawn DrawnOf(byte skipped)
        => skipped switch { 0 => AuxDrawn.Drew, RustHost.SkipWaits => AuxDrawn.Waits, _ => AuxDrawn.Skipped };

    /// <summary>The rounds one draw takes at most: a program load and the evictions making room for the block.</summary>
    private const int AuxRounds = 72;

    /// <summary>The bytes the programs' uniform arena asks of the device (<c>cx_alloy::reflect::UniformArena</c>).</summary>
    private const long AuxBlockBytes = 32 << 10;

    /// <summary>Program <paramref name="slot"/> handed to Rust once per device and shader reload; false when it was refused
    /// (said once).</summary>
    private static bool AuxReady(VkBackend vk, StackVkState s, byte slot, ExtenderLog log)
    {
        int bit = 1 << slot;
        if ((s.AuxTried & bit) == 0)
        {
            s.AuxTried |= bit;
            if (SlotPrograms.Load(vk, RustHost.PassPostAux, slot))
            {
                s.AuxRefused &= ~bit;
            }
            else
            {
                s.AuxRefused |= bit;
                if (slot == RustHost.PostAuxTaa)
                    log.Always("PostStack: the Vulkan TAA resolve did not build (logged above) -- the taa stage sits the session "
                             + "out and the frame draws unjittered");
            }
        }
        return (s.AuxRefused & bit) == 0;
    }

    /// <summary>A movie's frame on its plate, over a black screen. False when its program was refused.</summary>
    internal static bool MovieVk(VkBackend vk, CommandList cl, ImageId frame, Rect plate, ExtenderLog log)
    {
        if (_vk.Dev != vk) _vk = new StackVkState { Dev = vk };
        PostChainVk.Ensure(vk, log);
        var f = new RustAlloyPostAuxFrame { RectX = plate.X, RectY = plate.Y, Images = PostChainVk.PostImages(new PostChainVk.Inputs(frame)) };
        ImageId screen = vk.Screen();
        return Aux(vk, cl, _vk, RustHost.PostAuxMovie, ref f, screen, PostChainVk.FormatOf(screen), LoadOp.Clear, plate.W, plate.H, log) != AuxDrawn.Failed;
    }

    /// <summary>The finished world's alpha set to 1, its colour kept: what frame generation measures the UI against.
    /// False when it was not drawn, and <paramref name="stands"/> says whether it never will be.</summary>
    internal static bool OpaqueVk(VkBackend vk, CommandList cl, ImageId screen, int w, int h, ExtenderLog log, out bool stands)
    {
        if (_vk.Dev != vk) _vk = new StackVkState { Dev = vk };
        PostChainVk.Ensure(vk, log);
        var f = new RustAlloyPostAuxFrame { Images = PostChainVk.PostImages(new PostChainVk.Inputs(default)) };
        AuxDrawn d = Aux(vk, cl, _vk, RustHost.PostAuxOpaque, ref f, screen, PostChainVk.FormatOf(screen), LoadOp.Load, w, h, log);
        stands = d is AuxDrawn.Skipped or AuxDrawn.Failed;
        return d == AuxDrawn.Drew;
    }

    /// <summary>One draw of program <paramref name="slot"/> over <paramref name="w"/> x <paramref name="h"/> of
    /// <paramref name="into"/>, recorded in Rust and spliced; the terms and images in <paramref name="f"/>.</summary>
    private static AuxDrawn Aux(VkBackend vk, CommandList cl, StackVkState s, byte slot, ref RustAlloyPostAuxFrame f, ImageId into,
                                Format fmt, LoadOp load, int w, int h, ExtenderLog log)
    {
        f.Slot = slot;
        f.Seq = PostChainVk.Gen;
        f.RectW = w; f.RectH = h;
        f.Into = into.Value;
        f.Fmt = (byte)fmt;
        f.Load = (byte)load;
        RustAlloyResolveOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < AuxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            fixed (RustAlloyPostAuxFrame* pf = &f)
            {
                switch (RustHost.cxrs_alloy_post_aux_record(vk.Handle, pf, &o))
                {
                    case RustHost.PassRecorded:
                        if (o.Bytes > 0)
                        {
                            cl.AppendRust(o.Bytes);
                            VkBindTally.Count(VkBindBy.Post, o.Binds);
                        }
                        vk.WakeLinkerIfQueued();   // the pipeline is made per target format as it records
                        return DrawnOf(o.Skipped);
                    case RustHost.PassNeedPrograms:
                        s.AuxTried &= ~(int)o.Need;
                        if (!AuxReady(vk, s, slot, log)) return AuxDrawn.Failed;
                        break;
                    case RustHost.PassNeedRoom:
                        if (!vk.MakeRoom(AuxBlockBytes, ref evictions, ref lastTry)) return AuxDrawn.Failed;
                        break;
                    default:
                        return AuxDrawn.Failed;
                }
            }
        }
        return AuxDrawn.Failed;
    }
}
