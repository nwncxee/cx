using System;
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
    /// <summary>One stack stage on Vulkan: its program and the two terms the stack sets on it.</summary>
    private sealed class StageVk
    {
        public GuiVkProg? P;
        public bool Tried;
        public int Dither = -1, Param = -1, DepthLin = -1, SharpAa = -1;
        /// <summary>The hosted chain's own terms; unused by every other stage.</summary>
        public FbPostStage.VkLocs Fb;
        /// <summary>The toon stage's terms, and the aa stage's <c>uRt</c>; unused by every other stage.</summary>
        public ToonStage.VkLocs Toon;
        public int Rt = -1;
        /// <summary>The taa stage's precipitation terms; unused by every other stage.</summary>
        public TaaStage.WxLocs Wx = new(-1, PostChain.GradeLocs.None);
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
        /// <summary>Cached stock-override flags for folding gamma/vibrance into the resolve without per-frame allocations.</summary>
        public bool FoldChecked, FoldChainUp, GammaStock, VibFsStock, VibStock;
        public ImageId A, B, Vel, Hist0, Hist1, FsrOut, FsrExposure;
        /// <summary>The history images' move-back count the resolve last saw: a move starts their contents over.</summary>
        public int HistMoves;
        public int W, H, VelW, VelH, HistW, HistH, Cur, FsrW, FsrH;
        /// <summary>The frame whose velocity <see cref="Vel"/> holds; -1 before the first.</summary>
        public int VelSeq = -1;
        /// <summary>The exposure last written into <see cref="FsrExposure"/>; NaN before the first.</summary>
        public float FsrExposureSet = float.NaN;
        public bool HistValid, Up;
        /// <summary>The last FSR dispatch started its history over.</summary>
        public bool FsrReset;
        /// <summary>This frame's bare sky already carries the volumetric fog, laid ahead of the blended passes.</summary>
        public bool SkyFogged;
        /// <summary>The bare-sky fog laid before FSR: its program and its loose terms.</summary>
        public GuiVkProg? SkyFog;
        public bool SkyFogTried, SkyFogSaid;
        public int FJitter = -1, FVFog = -1, FVFogVp = -1;
        /// <summary>The DoF-blurred sky coverage: its program, target on <see cref="AliasLanes.Narrow"/>, and loose terms.</summary>
        public GuiVkProg? DofSky;
        public bool DofSkyTried, DofSkySaid;
        public ImageId DofSkyImg;
        public int DofSkyW, DofSkyH;
        public int DSize = -1, DJitter = -1, DDepthLin = -1, DFocus = -1, DCoc = -1;
        /// <summary>The sky coverage under FSR: its program, its two display-size images taking turns, and whether
        /// the one last written holds a history.</summary>
        public GuiVkProg? Cover;
        public bool CoverTried, CoverValid, CoverSaid;
        public ImageId Cover0, Cover1;
        public int CoverW, CoverH, CoverCur;
        /// <summary>The coverage pair's move-backs as last seen.</summary>
        public int CoverMoves;
        public int CRender = -1, CJitter = -1, CBlend = -1;
        public GuiVkProg? Motion, Taa;
        public bool MotionTried, TaaTried;
        public int MReproj = -1, MSize = -1, MJitter = -1;
        public int TBlend = -1, TJitterPx = -1, TUpsample = -1;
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

    /// <summary>Every history on Vulkan starts over, TAA's and the FSR sky coverage's: the next frame takes the current one whole.</summary>
    internal static void ResetVk()
    {
        _vk.HistValid = false;
        _vk.CoverValid = false;
    }

    /// <summary>The module changed under the hosted chain: its program is spliced from the resource chain, so it
    /// is dropped and rebuilt from the new module's.</summary>
    private static void DropSplicedVk()
    {
        int fb = Array.IndexOf(_stages, _fbpost);
        if (_vk.Dev is VkBackend vk)
        {
            if (fb >= 0) _vk.Stages[fb].P?.Destroy(vk);
            _vk.SharpVib.P?.Destroy(vk);
        }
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
        for (int i = 0; i < _vk.Stages.Length; i++)
        {
            _vk.Stages[i].P?.Destroy(vk);
            _vk.Stages[i] = new StageVk();
        }
        _vk.SharpVib.P?.Destroy(vk);
        _vk.SharpVib = new StageVk();
        _vk.SkyFog?.Destroy(vk); _vk.SkyFog = null; _vk.SkyFogTried = false; _vk.SkyFogSaid = false;
        _vk.DofSky?.Destroy(vk); _vk.DofSky = null; _vk.DofSkyTried = false; _vk.DofSkySaid = false;
        _vk.Cover?.Destroy(vk); _vk.Cover = null; _vk.CoverTried = false; _vk.CoverSaid = false;
        _vk.Motion?.Destroy(vk); _vk.Motion = null; _vk.MotionTried = false;
        _vk.Taa?.Destroy(vk); _vk.Taa = null; _vk.TaaTried = false;
        FbPostStage.DropProgram();
    }

    /// <summary>This frame's velocity, render size, with the movers in it; null on a frame neither TAA nor FSR painted one.</summary>
    internal static ImageId VkVelocity => _vk.VelSeq == AlloyRenderer.FrameSeq ? _vk.Vel : default;

    /// <summary>Can the stack draw its stages this frame: switched on, with the engine's shader parameters to read? The
    /// taa stage is one, so a frame without them draws unjittered.</summary>
    internal static bool StagesDraw => Post.Stack.V && _gspI != null;

    /// <summary>Is the Vulkan taa stage refused on this device? The frame then draws unjittered.</summary>
    internal static bool TaaVkFailed => (_vk.TaaTried && _vk.Taa == null) || (_vk.MotionTried && _vk.Motion == null);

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
        if (FbPostStage.Stale(Mask(), Quality()))
        {
            int fb = Array.IndexOf(_stages, _fbpost);
            s.Stages[fb].P?.Destroy(vk);
            s.Stages[fb] = new StageVk();
        }
        if (!PostChainVk.Ensure(vk, log)) return false;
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
                if (v.P == null) continue;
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
        Rect rect = new(display[0], display[1], dw, dh);
        // upsampling, as GL's Begin decides it: the pair and every stage but the last at render size
        s.Up = taa && PostChain.TaaUpsample && (viewport[2] != dw || viewport[3] != dh);
        if (live != 0 && !Pair(vk, s, s.Up ? viewport[2] : dw, s.Up ? viewport[3] : dh, log)) { live = 0; taa = false; _targetBad = true; }
        TaaLive = taa;
        int sharpVibMask = (1 << SharpenAt) | (1 << VibranceAt);
        bool fuseSharpVib = live != 0 && (live & sharpVibMask) == sharpVibMask && SharpVibReady(vk, s, log);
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
            if (s.Stages[TaaAt].Wx.On >= 0) wx = AlloyRenderer.VkWeatherOverlay(vk, dw, dh, log);
            else AlloyRenderer.VkWeatherNoOverlay(log);
        }
        bool over = !wx.IsNull, wide = fsr || over;
        if (!AlloyRenderer.VkWeatherLate(vk, cl, over ? wx : hdr, over, wide ? dw : viewport[2], wide ? dh : viewport[3], near, far, log))
            return false;
        ImageId vel = taa || fsr ? s.Vel : default;
        ImageId layer = AlloyRenderer.VkGlowLayer;
        ImageId held = (fsr || taa) && !layer.IsNull
            ? AlloyRenderer.VkGlowResolve(vk, cl, layer, depth, depthW, depthH, *vpClean, fsr ? s.FsrReset : !s.HistValid, log)
            : default;
        PostChainVk.GlowInput glow = !held.IsNull ? PostChainVk.GlowInput.Resolved(held)
                                   : taa ? PostChainVk.GlowInput.Resolved(layer) : PostChainVk.GlowInput.Shifted(layer);
        bool skyNeed = (AlloyRenderer.SkyInvVp != default && Post.SkyRaw.V)
                       || (AlloyRenderer.SkyInvVp == default && !s.SkyFogged && FogVolume.Built);
        bool skyCover = fsr && !FrameInputs.Interior && skyNeed;
        if (!skyCover) s.CoverValid = false;
        PostChainVk.SkyInput sky = (skyCover ? FsrSkyVk(vk, cl, depth, s.Vel, depthW, depthH, dw, dh, s.FsrReset, log)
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
            ImageId hist = st.Name == "taa" ? TaaResolve(cl, s, read, depth, log) : default;
            bool aa = st.Name == "aa";
            if (aa) SmaaStage.PassesVk(cl, read, depth, log);
            PostChainVk.Open(v.P!);
            LooseBlock.Set(v.Dither, last ? PostChain.DitherLsb : 0f);
            if (fused) LooseBlock.Set(v.Param, _stages[VibranceAt].Value!());
            else if (st.Value != null) LooseBlock.Set(v.Param, st.Value());
            if (i == SharpenAt)
            {
                LooseBlock.Set(v.DepthLin, sharpDepthLin);
                LooseBlock.Set(v.SharpAa, sharpAa);
            }
            if (st == _fbpost) FbPostStage.WriteVk(in v.Fb, last ? display : pair);
            if (v.P!.Stage >= 0)
            {
                StageResources.Use(v.P.Stage);
                StageResources.VkUploadFrame(v.P.StageFrame, v.P.Stage, -1, main: true);
            }
            if (st.Name == "toon") ToonStage.WriteVk(in v.Toon);
            if (i == TaaAt) TaaStage.WriteWxVk(in v.Wx, !wx.IsNull);
            if (aa) SmaaStage.WriteVk(v.Rt);
            int at = PostChainVk.Close(cl, v.P!);
            // the last stage draws the display rect, which may sit inside a larger screen image and needs the
            // clear for its margin; every earlier one draws the whole of the pair
            PostChainVk.Draw(cl, v.P!, PostChainVk.FormatOf(into), PostChainVk.Blend.None, into, last ? LoadOp.Clear : LoadOp.DontCare, last ? rect : new Rect(0, 0, s.W, s.H),
                             at, new PostChainVk.Inputs(read, default, depth, hist, Weights: aa ? SmaaStage.VkWeights : default,
                                                        Wx: i == TaaAt ? wx : default), log);
            cl.EndLabel();
            (read, write) = (write, read);
        }
        if (taa || fsr) MotionVectors.RollHistory();
        _runs++;
        return true;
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
    private static bool SharpVibReady(VkBackend vk, StackVkState s, ExtenderLog log)
    {
        StageVk v = s.SharpVib;
        if (v.Tried) return s.SharpVibStock && v.P != null;
        v.Tried = true;
        s.SharpVibStock = ShaderResource.Override(ShdSharpenFs, null) == null
                       && ShaderResource.Override(ShdVibranceFs, null) == null
                       && ShaderResource.Override(PostChain.ShdPostVs, null) == null;
        if (!s.SharpVibStock) return false;
        string fs = PostStageHead + "\n"
                  + SharpenStageFs.Replace("vec4 CxStage(", "vec4 CxSharpStage(", StringComparison.Ordinal) + "\n"
                  + VibranceStageFs.Replace("vec4 CxStage(", "vec4 CxVibStage(", StringComparison.Ordinal) + "\n"
                  + "vec4 CxStage(vec4 c) { return CxVibStage(CxSharpStage(c)); }\n"
                  + PostStageMain;
        v.P = PostChainVk.Program(vk, PostChain.FullscreenVs, fs, "stack sharpen+vibrance", p =>
        {
            v.Dither = p.Loc("uDither");
            v.Param = p.Loc("uVibrance");
            v.DepthLin = p.Loc("uDepthLin");
            v.SharpAa = p.Loc("uSharpAa");
        }, log);
        return v.P != null;
    }

    /// <summary>Stage <paramref name="st"/>'s program as GL builds it: the overridable pair, or the embedded text when
    /// the override breaks the stack's display-space contract. A refusal is said once and sits the stage out.</summary>
    private static void Build(VkBackend vk, Stage st, StageVk v, ExtenderLog log)
    {
        v.Tried = true;
        string embedded = ShaderStages.Source(st.Resref);
        string raw = embedded;
        if (st == _fbpost)
        {
            // the chain spliced as GL's build splices it; an untouched text is no chain to host
            FbPostStage.Arm(Mask(), Quality());
            raw = FbPostStage.Hosting(raw, log);
            string spliced = VanillaShader.Splice(raw, log, "PostStack fbpost", out bool anyContent);
            if (spliced == raw) return;
            if (!FbPostStage.HostsNative && FbPostStage.BuildMask == 0
                && ShaderResource.Override(FbPostStage.ShdFs, null) == null
                && ShaderResource.Override(PostChain.ShdPostVs, null) == null && !anyContent)
            {
                log.Info("PostStack: fbpost is stock-only with no active option bits -- skipped");
                return;
            }
            raw = spliced;
        }
        bool stock = ShaderTexts.Pair(PostChain.ShdPostVs, ShaderStages.Source(PostChain.ShdPostVs), st.Resref, raw,
                                      log, $"PostStack {st.Name}", out string vs, out string fs);
        if (!(ShaderContract.DisplaySafe(fs) && RendererContract.SlotSafe(fs, "uSrc")))
        {
            log.Info($"PostStack: the {st.Name} override is refused on Vulkan too -- it converts colour space or dropped uSrc");
            AlloyRenderer.NotePassShaderFallback($"post {st.Name}");
            if (!stock && ShaderContract.DisplaySafe(raw) && RendererContract.SlotSafe(raw, "uSrc"))
            {
                vs = ShaderStages.Source(PostChain.ShdPostVs);
                fs = raw;
                stock = true;
            }
            else if (st == _fbpost)
            {
                return;
            }
            else
            {
                vs = ShaderStages.Source(PostChain.ShdPostVs);
                fs = embedded;
                stock = true;
            }
        }
        GuiVkProg? BuildWith(string bvs, string bfs) => PostChainVk.Program(vk, bvs, bfs, $"stack {st.Name}", p =>
        {
            v.Dither = p.Loc("uDither");
            v.Param = st.Param == null ? -1 : p.Loc(st.Param);
            if (st == _fbpost) v.Fb = FbPostStage.LocateVk();
            if (st.Name == "toon") v.Toon = ToonStage.LocateVk(p);
            if (st.Name == "sharpen") { v.DepthLin = p.Loc("uDepthLin"); v.SharpAa = p.Loc("uSharpAa"); }
            if (st.Name == "taa") v.Wx = TaaStage.LocateWxVk(p);
            v.Rt = p.Loc("uRt");
        }, log, st == _fbpost ? FbPostStage.NativeId : -1);
        v.P = BuildWith(vs, fs);
        if (v.P == null && !stock)
        {
            AlloyRenderer.NotePassShaderFallback($"post {st.Name}");
            log.Always($"PostStack: the {st.Name} override did not build on Vulkan (logged above) -- building the embedded stage");
            v.P = BuildWith(ShaderStages.Source(PostChain.ShdPostVs), raw);
        }
        if (v.P == null && st == _fbpost && FbPostStage.HostsNative)
        {
            FbPostStage.RefuseNative("its Vulkan post program did not build (logged above)", log);
            v.Tried = false;
            return;
        }
        if (v.P == null)
        {
            st.Failed = true;
            log.Always($"PostStack: the {st.Name} stage did not build on Vulkan (logged above) -- it sits the session out");
        }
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
        if (!s.TaaTried)
        {
            s.TaaTried = true;
            s.Taa = PostChainVk.Program(vk, PostChain.FullscreenVs, TaaStage.TaaFs, "TAA resolve", p =>
            {
                s.TBlend = p.Loc("uBlend"); s.TJitterPx = p.Loc("uJitterPx"); s.TUpsample = p.Loc("uUpsample");
            }, log);
            if (s.Taa == null)
                log.Always("PostStack: the Vulkan TAA resolve did not build (logged above) -- the taa stage sits the session "
                         + "out and the frame draws unjittered");
        }
        if (s.Taa == null) return false;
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
        return VelocityReady(vk, s, viewport, vp, vpClean, depth, cl, log);
    }

    /// <summary>The camera velocity, painted off the finished depth into the render-size velocity target, with the
    /// movers, the grass and the precipitation over it: what TAA and FSR both reproject through. False when its pass did not build.</summary>
    private static bool VelocityReady(VkBackend vk, StackVkState s, int* viewport, Matrix4x4* vp, Matrix4x4* vpClean,
                                      ImageId depth, CommandList cl, ExtenderLog log)
    {
        if (!s.MotionTried)
        {
            s.MotionTried = true;
            s.Motion = PostChainVk.Program(vk, PostChain.FullscreenVs, MotionVectors.CameraFs, "camera velocity", p =>
            {
                s.MReproj = p.Loc("uReproj"); s.MSize = p.Loc("uSize"); s.MJitter = p.Loc("uJitter");
            }, log);
            if (s.Motion == null)
                log.Always("PostStack: the Vulkan velocity pass did not build (logged above) -- TAA and FSR sit the session out "
                         + "and the frame draws unjittered");
        }
        if (s.Motion == null) return false;
        int w = viewport[2], h = viewport[3];
        if (s.Vel.IsNull || s.VelW != w || s.VelH != h)
        {
            vk.Destroy(s.Vel);
            s.Vel = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg16F, w, h, 1, 1, 1, 1,
                                                 ImageUse.Sampled | ImageUse.ColorTarget, "vk velocity", AliasLanes.Record));
            s.VelW = w; s.VelH = h;
            if (s.Vel.IsNull) return false;
        }
        if (!Matrix4x4.Invert(*vp, out Matrix4x4 inv)) return false;
        Matrix4x4 prev = MotionVectors.NoteVk(vpClean, AlloyRenderer.FrameSeq);
        cl.BeginLabel("velocity"u8);
        PostChainVk.Open(s.Motion);
        LooseBlock.Set(s.MReproj, inv * prev);
        LooseBlock.Set(s.MSize, [(float)w, h]);
        LooseBlock.Set(s.MJitter, [PostChain.JitterX, PostChain.JitterY]);
        int at = PostChainVk.Close(cl, s.Motion);
        PostChainVk.Draw(cl, s.Motion, Format.Rg16F, PostChainVk.Blend.None, s.Vel, LoadOp.DontCare, new Rect(0, 0, w, h), at,
                         new PostChainVk.Inputs(default, default, depth), log);
        AlloyRenderer.VkMoverMotion(vk, cl, s.Vel, w, h, vp, prev, log);
        AlloyRenderer.VkGrassMotion(vk, cl, s.Vel, w, h, vp, prev);
        AlloyRenderer.VkWeatherMotion(vk, cl, s.Vel, w, h, vp, prev, log);
        AlloyRenderer.VkParticleMotion(vk, cl, s.Vel, w, h, prev, log);
        cl.EndLabel();
        s.VelSeq = AlloyRenderer.FrameSeq;
        return true;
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
        if (s.FsrOut.IsNull || s.FsrW != dw || s.FsrH != dh)
        {
            vk.Destroy(s.FsrOut);
            s.FsrOut = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, dw, dh, 1, 1, 1, 1,
                                                    ImageUse.Sampled | ImageUse.Storage | ImageUse.ColorTarget, "vk fsr output"));
            s.FsrW = dw; s.FsrH = dh;
            if (s.FsrOut.IsNull) { Fsr.Refuse($"its {dw}x{dh} output image was refused (logged above)", log); return false; }
        }
        if (s.FsrExposure.IsNull)
        {
            s.FsrExposure = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, 1, 1, 1, 1, 1, 1,
                                                         ImageUse.Sampled | ImageUse.CopyDst, "vk fsr exposure"));
            if (s.FsrExposure.IsNull) { Fsr.Refuse("its exposure image was refused (logged above)", log); return false; }
        }
        float exposure = Post.Exposure.V;
        if (exposure != s.FsrExposureSet && vk.Upload(s.FsrExposure, 0, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<float>(in exposure))))
            s.FsrExposureSet = exposure;
        if (!VelocityReady(vk, s, viewport, vp, vpClean, depth, cl, log)) { Fsr.Refuse("the velocity pass did not build", log); return false; }
        Fsr.Note(rw, rh, dw, dh, log);
        cl.BeginLabel("fsr"u8);
        s.FsrReset = Fsr.TakeReset();
        cl.Upscale(Fsr.Command(hdr, depth, s.Vel, s.FsrExposure, s.FsrOut, rw, rh, PostChain.JitterX, PostChain.JitterY,
                               Fsr.FrameMs(), near, far, fovY, s.FsrReset, AlloyRenderer.VkReactiveMask));
        cl.EndLabel();
        hdr = s.FsrOut;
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
        if (!s.CoverTried)
        {
            s.CoverTried = true;
            s.Cover = PostChainVk.Program(vk, PostChain.FullscreenVs, ShaderSource.Get(SkyCoverFs), "sky coverage", p =>
            {
                s.CRender = p.Loc("uRenderSize"); s.CJitter = p.Loc("uJitterPx"); s.CBlend = p.Loc("uBlend");
            }, log);
        }
        if (s.Cover == null || !CoverPair(vk, s, dw, dh)) return SkyRefused(s, depth, "its program or its images were refused", log);
        CoverFollow(vk, s);
        ImageId read = s.CoverCur == 0 ? s.Cover0 : s.Cover1, write = s.CoverCur == 0 ? s.Cover1 : s.Cover0;
        cl.BeginLabel("fsr sky coverage"u8);
        PostChainVk.Open(s.Cover);
        LooseBlock.Set(s.CRender, new Vector2(rw, rh));
        LooseBlock.Set(s.CJitter, new Vector2(PostChain.JitterX * rw * 0.5f, PostChain.JitterY * rh * 0.5f));
        LooseBlock.Set(s.CBlend, reset || !s.CoverValid ? 1f : SkyCoverBlend);
        int at = PostChainVk.Close(cl, s.Cover);
        bool drew = PostChainVk.Draw(cl, s.Cover, Format.R16F, PostChainVk.Blend.None, write, LoadOp.DontCare, new Rect(0, 0, dw, dh), at,
                                     new PostChainVk.Inputs(default, default, depth, read, vel, HistLinear: true), log);
        cl.EndLabel();
        if (!drew) return SkyRefused(s, depth, "its pipeline was refused", log);
        s.CoverCur ^= 1;
        s.CoverValid = true;
        return new(write, Cover: true);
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
        if (dome || !FogVolume.Built || !PostChainVk.Ensure(vk, log)) return false;
        if (!s.SkyFogTried)
        {
            s.SkyFogTried = true;
            s.SkyFog = PostChainVk.Program(vk, PostChain.FullscreenVs, ShaderSource.Get(SkyFogFs), "bare-sky fog", p =>
            {
                s.FJitter = p.Loc("uJitterUv"); s.FVFog = p.Loc("uVFog"); s.FVFogVp = p.Loc("uVFogVp");
            }, log);
        }
        bool drew = false;
        if (s.SkyFog != null)
        {
            cl.BeginLabel("bare-sky fog"u8);
            PostChainVk.Open(s.SkyFog);
            LooseBlock.Set(s.FJitter, PostChain.JitterUv);
            FogVolume.Upload(s.FVFog, s.FVFogVp, capture: false);
            int at = PostChainVk.Close(cl, s.SkyFog);
            drew = PostChainVk.Draw(cl, s.SkyFog, Format.Rgba16F, PostChainVk.Blend.Fog, hdr, LoadOp.Load, new Rect(0, 0, rw, rh), at,
                                    new PostChainVk.Inputs(default, default, depth), log);
            cl.EndLabel();
        }
        if (!drew && !s.SkyFogSaid)
            log.Always("PostStack: the bare-sky fog is OFF -- its program or its pipeline was refused (logged above). The resolve "
                     + "fogs bare sky after the effects, so an effect in front of open fog is hidden");
        s.SkyFogSaid |= !drew;
        return s.SkyFogged = drew;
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
        if (!PostChainVk.Ensure(vk, log)) return sky;
        if (!s.DofSkyTried)
        {
            s.DofSkyTried = true;
            s.DofSky = PostChainVk.Program(vk, PostChain.FullscreenVs, ShaderSource.Get(DofSkyFs), "dof sky coverage", p =>
            {
                s.DSize = p.Loc("uSize"); s.DJitter = p.Loc("uJitterUv"); s.DDepthLin = p.Loc("uDepthLin");
                s.DFocus = p.Loc("uFocus"); s.DCoc = p.Loc("uCoc");
            }, log);
        }
        if (s.DofSkyImg.IsNull || s.DofSkyW != w || s.DofSkyH != h)
        {
            vk.Destroy(s.DofSkyImg);
            s.DofSkyImg = PostChainVk.Target(vk, w, h, Format.R16F, "vk dof sky coverage", alias: AliasLanes.Narrow);
            s.DofSkyW = w; s.DofSkyH = h;
        }
        bool drew = false;
        if (s.DofSky != null && !s.DofSkyImg.IsNull)
        {
            cl.BeginLabel("dof sky coverage"u8);
            PostChainVk.Open(s.DofSky);
            LooseBlock.Set(s.DSize, new Vector2(w, h));
            LooseBlock.Set(s.DJitter, new Vector2(cmd.JitterUvX, cmd.JitterUvY));
            LooseBlock.Set(s.DDepthLin, new Vector2(cmd.DepthB, cmd.DepthA));
            LooseBlock.Set(s.DFocus, new Vector4(cmd.FocusNear, cmd.FocusFar, cmd.DepthMin, cmd.DepthMax));
            LooseBlock.Set(s.DCoc, new Vector4(cmd.CocScale, 0.5f * DepthOfField.CocLimitFactor * h, sky.Cover ? 1f : 0f, 0f));
            int at = PostChainVk.Close(cl, s.DofSky);
            drew = PostChainVk.Draw(cl, s.DofSky, Format.R16F, PostChainVk.Blend.None, s.DofSkyImg, LoadOp.DontCare,
                                    new Rect(0, 0, w, h), at,
                                    new PostChainVk.Inputs(default, default, depth, sky.Cover ? sky.Image : default, HistLinear: true), log);
            cl.EndLabel();
        }
        if (!drew)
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
        bool ran = DepthOfField.Record(vk, cl, ref hdr, depth, viewport[2], viewport[3], in scene, Fsr.FrameMs() / 1000f,
                                       near, far, log, out cmd, jitterUv);
        ShaderExposedRuntimeData rt = AlloyRenderer.Rt;
        DepthOfField.AskDepths(vk, cl, depth, dw, dh, depthW, depthH, in scene, rt.MouseX, rt.MouseY, near, far, log);
        return ran;
    }

    /// <summary>The accumulator: this frame against the reprojected, clipped history into the other history image,
    /// which the stage draw then copies out with the sharpen. Its image.</summary>
    private static ImageId TaaResolve(CommandList cl, StackVkState s, ImageId cur, ImageId depth, ExtenderLog log)
    {
        ImageId read = s.Cur == 0 ? s.Hist0 : s.Hist1, write = s.Cur == 0 ? s.Hist1 : s.Hist0;
        cl.BeginLabel("taa accumulate"u8);
        PostChainVk.Open(s.Taa!);
        LooseBlock.Set(s.TBlend, s.HistValid ? PostChain.TaaBlend : 1f);
        LooseBlock.Set(s.TUpsample, s.Up ? 1 : 0);
        LooseBlock.Set(s.TJitterPx, [PostChain.JitterX * 0.5f * s.W, PostChain.JitterY * 0.5f * s.H]);
        int at = PostChainVk.Close(cl, s.Taa!);
        PostChainVk.Draw(cl, s.Taa!, Format.Rgba16F, PostChainVk.Blend.None, write, LoadOp.DontCare, new Rect(0, 0, s.HistW, s.HistH), at,
                         new PostChainVk.Inputs(cur, default, depth, read, s.Vel, HistLinear: true,
                                                React: AlloyRenderer.VkReactiveMask), log);
        cl.EndLabel();
        s.Cur ^= 1;
        s.HistValid = true;
        return write;
    }
}
