using System;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Falling rain and snow (<see cref="PassId.WeatherOwned"/>) on Vulkan: a compute cull places, tests and lights every
/// drop of <see cref="Weather"/>'s lattice once, keeps those on screen and under open sky, and the drops and flakes
/// draw indirect from its records, premultiplied over the scene colour, faded against a depth copy. The roof drips are
/// rain's program again, kept only under a lip.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The rain, snow and splash programs on one device.</summary>
    private sealed class VkWxState
    {
        public VkBackend? Dev;
        public readonly VkProg?[] Prog = new VkProg?[3];
        public readonly bool[] Tried = new bool[3];
        /// <summary>The cull stage's reflection; its pipeline is Rust's (<c>cx_alloy::weather</c>).</summary>
        public VkDefStage? Cull;
        /// <summary>Rust's cull survivors, five vec4 each, its two draw commands (the fall, then the drips) and their
        /// readback copy, as this frame's begin answered them.</summary>
        public BufferId Drops, Cmd, CmdRead;
        /// <summary>This frame's cull kept a fall of <see cref="Kind"/> and drips, so the velocity can draw them again.</summary>
        public bool Fell, Dripped;
        public int Kind;
        /// <summary>The mesh path's programs, made the first time the device offers it.</summary>
        public VkWxMeshState? MeshState;
        /// <summary>This frame drew through the mesh path, and the lattice points and drips it walked and the fall step it
        /// took, for the late draw to walk again.</summary>
        public bool Mesh, RainEmbedded;
        public int Count, Drips;
        public float Step;
        /// <summary>The path the last line named; null until one was said.</summary>
        public Weather.WxPath? SaidPath;
        /// <summary>A splash drew with no standing water recorded, and the line saying so is out.</summary>
        public bool BareSaid;
        /// <summary>Per-crown splash compute pre-pass and its SSBO (<c>6 vec4</c>s per crown).</summary>
        public VkDefStage? SplashPre;
        public BufferId SplashBuf;
        public bool SplashPreTried;
        public VkProg? Motion;
        public bool MotionTried, MotionLive;
        /// <summary>The camera the weather pass drew with, for the velocity's contact fade and the late draw.</summary>
        public Matrix4x4 View, Proj;
        /// <summary>This frame's fall, drips and crowns wait for the late draw after the temporal resolve, lit or flat; a late
        /// pipeline or the overlay was refused once, so they draw in the scene for the rest of the session.</summary>
        public bool Late, Lit, LateFailed;
        /// <summary>The splash program is ready this frame: with <see cref="Late"/>, the crowns wait for the late draw.</summary>
        public bool Splashed;
        /// <summary>The rain, snow and splash pipelines without depth, for the frame after the resolve, are made.</summary>
        public readonly bool[] LateMade = new bool[3];
        /// <summary>Where the late draw last said it drew; the scene until it first draws.</summary>
        public Weather.Site LateSaid;
        /// <summary>The display-size overlay the taa stage composites the precipitation from, and its size. It aliases
        /// nothing: it lives from the late draw to the taa stage, inside the post pair's lanes.</summary>
        public ImageId Over;
        public int OverW, OverH;
    }

    /// <summary>The command buffer's words (<c>cx_core::alloy::pass::weather::CMD_WORDS</c>): two four-word draw commands,
    /// then what each wanted before the cap.</summary>
    private const int VkWxCmdWords = 10;

    /// <summary>The most survivors one command keeps, the cull's define (<c>cx_core::alloy::pass::weather::REC_CAP</c>,
    /// which sizes the records). ponytail: a frame that would keep more draws an arbitrary subset; raise it, or cap by
    /// distance, if a real area reaches it.</summary>
    private const int VkWxRecCap = 1 << 17;

    /// <summary>Both commands' records, the room a refused begin asks for: five vec4s each.</summary>
    private const long VkWxDropsBytes = 2L * VkWxRecCap * 5 * 16;

    /// <summary>Every precipitation pipeline's depth: tested against the scene's target, never written. The pass
    /// hands <see cref="DepthState.Write"/> to the flush, so this is the one place it is decided.</summary>
    private static readonly DepthState VkWxDepth = new(true, false, WorldDepth.NearerOrEqual);

    /// <summary>After the resolve there is no depth target: each part tests the depth copy itself.</summary>
    private static readonly DepthState VkWxLateDepth = default;

    /// <summary>Every precipitation draw's engine blend pair: premultiplied, one and one minus the source alpha.</summary>
    private const int VkWxBlend = 18;

    /// <summary><c>cx_alloy::world::kind</c>: the precipitation over the scene, after the resolve, and its velocity.</summary>
    private const byte WorldKindWeather = 22, WorldKindWeatherLate = 23, WorldKindWeatherMotion = 24;

    private static VkWxState _vkWx = new();

    /// <summary>Drop all compiled Vulkan weather programs, compute stages and pipelines on <paramref name="vk"/> while preserving buffers and overlay image.</summary>
    private static void VkWxDropPrograms(VkBackend vk)
    {
        VkWxState s = _vkWx;
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassWeather);
        if (s.Dev != vk) return;
        VkDefLetGo(ref s.Cull);
        VkDefStageFree(vk, ref s.SplashPre);
        s.SplashPreTried = false;
        for (int i = 0; i < s.Prog.Length; i++)
        {
            VkProgFree(vk, s.Prog[i]); s.Prog[i] = null;
            s.Tried[i] = false;
            s.LateMade[i] = false;
        }
        VkProgFree(vk, s.Motion); s.Motion = null;
        s.MotionTried = false;
        s.RainEmbedded = false;
        s.LateFailed = false;
        if (s.MeshState is { } m) foreach (VkProg? p in m.Prog) VkProgFree(vk, p);
        s.MeshState = null;
    }

    /// <summary>The precipitation into <paramref name="cl"/> as its own pass, which sits out while the arena is full; false only when the
    /// recording was refused.</summary>
    private static bool VkWeatherPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj,
                                      int* viewport, float near, float far, bool lightingOn, ExtenderLog log)
    {
        VkWxState s = _vkWx;
        if (s.Dev != vk) _vkWx = s = new VkWxState { Dev = vk };
        s.Fell = s.Dripped = s.Splashed = false;
        if (_capturing || c.DepthRead.IsNull) { RustHost.cxrs_alloy_weather_step(Weather.Phase, Weather.PhaseWrap, 0); return true; }
        int count = Weather.StageVk(AreaWind(), out bool snow, out int drips);
        int k = snow ? 1 : 0;
        if (count < 0) { RustHost.cxrs_alloy_weather_quiet(); return true; }
        // FSR and TAA reconstruct from history, and a drop or a crown in it smears over the ground: hold them for after the resolve
        bool late = Weather.DrawsWhere(Fsr.On, PostChain.TaaOn) != Weather.Site.Scene && !s.LateFailed;
        bool any = count > 0 || drips > 0;
        // rain's own motion is drawn again from the cull's records, which only the compute path keeps
        bool mesh = any && VkWxMeshPath(vk, s, k, drips, Weather.MotionWanted(Fsr.On, PostChain.TaaOn, late), log);
        bool culls = !mesh && any && VkWxCullEnsure(vk, s);
        bool fall = count > 0 && (mesh || culls && VkWxEnsure(vk, s, k, log));
        bool drip = drips > 0 && (mesh || culls && VkWxEnsure(vk, s, 0, log));
        bool lit = lightingOn && AlloyLights.Ready;
        float step = RustHost.cxrs_alloy_weather_step(Weather.Phase, Weather.PhaseWrap, fall || drip ? (byte)1 : (byte)0);
        // the records were not written this frame: nothing draws from them
        if (!mesh && (fall || drip) && !VkWxCull(cl, s, c, snow ? 2 : 1, fall ? count : 0, drip ? drips : 0, step, view, proj, viewport, near, far, lit))
            fall = drip = false;
        s.Fell = fall; s.Dripped = drip; s.Kind = snow ? 2 : 1;
        s.Mesh = mesh; s.Count = count; s.Drips = drips; s.Step = step;
        s.View = view; s.Proj = proj;
        s.Late = late; s.Lit = lit;
        bool splash = VkWxEnsure(vk, s, VkSplashProg, log);
        s.Splashed = splash;
        if (splash && !s.SplashPreTried) VkSplashPreEnsure(vk, s, log);
        if (late)
        {
            if ((fall || drip) && VkWxPathLine(s, vk, mesh ? Weather.WxPath.Mesh : Weather.WxPath.Compute) is { } lateSaid)
                log.Always($"{lateSaid} -- the {(snow ? "snow" : "rain")} is LIVE, {count} lattice point(s) and {drips} drip(s)");
            return true;
        }
        VkCopyDepth(cl, c);
        ReadOnlySpan<ImageId> read = [c.DepthRead, c.G3];
        cl.ReadImages(c.G3Written ? read : read[..1]);
        int preN = 0; bool preRan = false;
        if (splash && !VkSplashPre(vk, cl, s, c, view, proj, viewport, near, far, lit, log, out preN, out preRan)) return false;
        bool anyDraw = fall || drip || (splash && (!preRan || preN > 0));
        if (anyDraw)
        {
            int arena0 = c.ArenaUsed;
            ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
            var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
            VkWorldBegin(WorldKindWeather);
            if ((fall && !(mesh ? VkWxMeshDraw(s, k, s.Kind, count, view, proj, viewport, near, far, lit, false)
                                : VkWxDraw(s, k, s.Kind, 0, view, proj, viewport, near, far, lit, false)))
                || (drip && !(mesh ? VkWxMeshDraw(s, 0, 3, drips, view, proj, viewport, near, far, lit, false)
                                   : VkWxDraw(s, 0, 3, 1, view, proj, viewport, near, far, lit, false)))
                || (splash && !VkSplashDraw(s, c, view, proj, viewport, near, far, lit, false, preN, preRan)))
            {
                s.Fell = s.Dripped = s.Splashed = false;
                return VkSitsOut(VkSit.Weather, arena0);
            }
            if (_vkWorld.NBatches == 0) VkWorldAbandon(arena0);
            else if (!VkWorldFlush(cl, c, arena0, colors, in depth, viewport[2], viewport[3], indirect: false, phase: 0,
                                   writesDepth: VkWxDepth.Write, commands: s.Cmd)) return false;
        }
        if ((fall || drip) && VkWxPathLine(s, vk, mesh ? Weather.WxPath.Mesh : Weather.WxPath.Compute) is { } said)
            log.Always($"{said} -- the {(snow ? "snow" : "rain")} is LIVE, {count} lattice point(s) and {drips} drip(s)");
        return true;
    }

    /// <summary>The terms of <paramref name="kind"/> (1 rain, 2 snow, 3 drips) for a stage that reads <paramref name="has"/>
    /// (<see cref="RustAlloyWeatherTerms.Has"/>) and the light it falls through; the pass block is staged for the view.</summary>
    private static RustAlloyWeatherTerms VkWxTerms(uint has, int kind, in Matrix4x4 view, in Matrix4x4 proj, int* viewport, float near, float far,
                                                   bool lit)
    {
        StagePass(viewport, near, far);
        RustAlloyWeatherTerms t = Weather.Terms(kind, in view, in proj, _eyePos, lit, viewport[3]);
        t.Has = has | RustAlloyWeatherTerms.Lights;
        t.Cubes = PassCubes;
        t.Screen = new(viewport[2], viewport[3]);
        return t;
    }

    /// <summary>The draw of <paramref name="kind"/> (1 rain, 2 snow, 3 drips) through program <paramref name="k"/>, its own
    /// loose block, indirect from the cull's command <paramref name="slot"/>, joins the world pass being gathered: over the
    /// scene, or <paramref name="late"/> after the resolve. False only when the arena is full.</summary>
    private static bool VkWxDraw(VkWxState s, int k, int kind, int slot, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                 float near, float far, bool lit, bool late, ReadOnlySpan<ImageBinding> own = default)
    {
        VkProg p = s.Prog[k]!;
        int loose = VkEffect(p, VkWxTerms(RustAlloyWeatherTerms.Draws, kind, view, proj, viewport, near, far, lit)), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        ReadOnlySpan<BufferBinding> drops = [new(SsboSlots.WxDrops, s.Drops)];
        if (VkWorldOwnBind(p, loose, drops, pass, 0, own))
            VkWorldPlain(slot, true, late ? VkWxLateDepth : VkWxDepth, late ? VkTargets.WeatherLate : VkTargets.Particles, VkWxBlend);
        return true;
    }

    /// <summary>The cull into <paramref name="cl"/>: each dispatch filled, staged and bound, then Rust's reset of both commands, one
    /// dispatch for the fall's <paramref name="count"/> lattice points and one for the <paramref name="drips"/>, and every
    /// thirtieth cull the commands copied back; false when nothing was recorded, and the fall and the drips sit out.</summary>
    private static bool VkWxCull(CommandList cl, VkWxState s, VkColourState c, int kind, int count, int drips, float step, in Matrix4x4 view,
                                 in Matrix4x4 proj, int* viewport, float near, float far, bool lit,
                                 ReadOnlySpan<ImageBinding> own = default)
    {
        int arena0 = c.ArenaUsed;
        VkDefStage st = s.Cull!;
        VkDispatchFrame(in st.Reads, c.Slots, out RustAlloyDispatchFrame frame);
        BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        RustAlloyFogBindSet f = room[0], d = room[1];
        if ((count > 0 && !VkWxCullStage(s, in frame, kind, count, 0, step, view, proj, viewport, near, far, lit, own, &f, out _))
            || (drips > 0 && !VkWxCullStage(s, in frame, 3, drips, 1, step, view, proj, viewport, near, far, lit, own, &d, out _)))
            return !VkSitsOut(VkSit.Weather, arena0);
        VkArenaUpload(cl, arena0);
        RustAlloyWeatherOut o;
        if (RustHost.cxrs_alloy_weather_record(&f, &d, count, drips, &o) != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Effects, o.Binds);
        if (o.Sample != 0) cl.WhenDone(VkWxSampleLanded, o.Sample);
        return true;
    }

    /// <summary>One of the cull's dispatches filled, staged and bound into <paramref name="set"/>: the <paramref name="count"/>
    /// lattice points of <paramref name="kind"/> it walks, the draw command <paramref name="slot"/> its survivors count into, and
    /// the metres <paramref name="step"/> the field fell since the last frame at speed 1.</summary>
    private static bool VkWxCullStage(VkWxState s, in RustAlloyDispatchFrame frame, int kind, int count, int slot, float step, in Matrix4x4 view,
                                      in Matrix4x4 proj, int* viewport, float near, float far, bool lit, ReadOnlySpan<ImageBinding> own,
                                      RustAlloyFogBindSet* set, out RustAlloyStaged at)
    {
        RustAlloyWeatherTerms t = VkWxTerms(RustAlloyWeatherTerms.Walks, kind, view, proj, viewport, near, far, lit);
        (t.Count, t.Slot, t.FallStep) = (count, slot, step);
        return VkEffectDispatch(s.Cull!, in t, true, in frame.Binds, [new(SsboSlots.WxCmd, s.Cmd), new(SsboSlots.WxDrops, s.Drops)], own, default, set, out at);
    }

    private static readonly Action<int, bool> VkWxSampleLanded = OnVkWxSample;

    /// <summary>The period line's cull figure: of the lattice points the fall walked, how many drops it kept.</summary>
    internal static string VkWxKept()
    {
        uint* kw = stackalloc uint[2];
        RustHost.cxrs_alloy_weather_kept(kw);
        return kw[1] == 0 ? "" : $", the cull kept {kw[0]} of {kw[1]}";
    }

    /// <summary>A sampled frame's list ran: its commands read back and handed to Rust, which takes the period line's
    /// figure from them and, when a command wanted more survivors than the records keep, says so once.</summary>
    private static void OnVkWxSample(int gen, bool ran)
    {
        VkWxState s = _vkWx;
        Span<uint> words = stackalloc uint[VkWxCmdWords];
        bool read = ran && s.Dev != null && !s.CmdRead.IsNull
                    && s.Dev.ReadMapped(s.CmdRead, 0, System.Runtime.InteropServices.MemoryMarshal.AsBytes(words));
        fixed (uint* w = words) RustHost.cxrs_alloy_weather_sampled(gen, read ? w : null);
    }

    /// <summary>Rust's cull stage and buffers on <paramref name="vk"/>, this frame's ids in <paramref name="s"/>: the stage
    /// compiled here (through the compute path every resref takes, so a content override gets its guards and its
    /// fallback to the embedded stage) when Rust asks, room made when it asks. Refused, nothing falls until a shader
    /// reload, said once by Rust.</summary>
    private static bool VkWxCullEnsure(VkBackend vk, VkWxState s)
    {
        RustAlloyWeatherBegin b;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; ; round++)
        {
            if (round == VkFogMaxRounds) return false;
            byte st = RustHost.cxrs_alloy_weather_begin(vk.Handle, lastTry ? (byte)1 : (byte)0, &b);
            // a state that never saw the stage (a new device here, the golden's own) has no reflection for Rust's pipeline
            if (st == RustHost.PassReady && s.Cull != null) break;
            if (st == RustHost.PassNeedPrograms || st == RustHost.PassReady) VkWxCullLoad(vk, s);
            else if (st == RustHost.PassNeedRoom)
            {
                if (!vk.MakeRoom(VkWxDropsBytes, ref evictions, ref lastTry)) return false;
            }
            else return false;
        }
        s.Drops = new BufferId(b.Drops); s.Cmd = new BufferId(b.Cmd); s.CmdRead = new BufferId(b.CmdRead);
        return true;
    }

    /// <summary>The cull stage loaded, its reflection kept here; it ends loaded or refused, so the next begin does not ask
    /// again. Cold: once per device and shader reload.</summary>
    private static void VkWxCullLoad(VkBackend vk, VkWxState s)
    {
        VkDefLetGo(ref s.Cull);
        s.Cull = VkDefLoaded(vk, RustHost.PassWeather, 0);
        if (s.Cull != null) vk.WakeLinkerIfQueued();
    }

    /// <summary>The splash program's slot in <see cref="VkWxState"/>, past rain's and snow's.</summary>
    private const int VkSplashProg = 2;

    /// <summary>The per-crown splash compute pre-pass and its SSBO, the program made again on a
    /// shader reload and the buffer once per device; if refused, splash rendering
    /// falls back to the per-vertex path (re-enabling G3 standing water if needed).</summary>
    private static bool VkSplashPreEnsure(VkBackend vk, VkWxState s, ExtenderLog log)
    {
        if (s.SplashPreTried) return s.SplashPre != null;
        s.SplashPreTried = true;
        s.SplashPre = VkDefOwned(vk, ProgOwned.SplashPre);
        if (s.SplashBuf.IsNull)
            s.SplashBuf = vk.CreateBuffer(new BufferDesc((long)Weather.MaxSplashCrowns * 6 * 16, BufferUse.Storage,
                                                         MemoryKind.Device, "vk splash crowns"));
        if (s.SplashPre == null || s.SplashBuf.IsNull)
        {
            VkDefStageFree(vk, ref s.SplashPre);
            vk.Destroy(s.SplashBuf);
            s.SplashBuf = default;
            Weather.SetSplashStandingFromMap(false);
            log.Always("AlloyRenderer: the Vulkan splash compute pre-pass was REFUSED (logged above) -- falling back to per-vertex crown evaluation");
            return false;
        }
        Weather.SetSplashStandingFromMap(true);
        return true;
    }

    /// <summary>Dispatches <c>cx_splash_cs</c> once per active crown ahead of the splash draw, storing landing, visibility,
    /// wetness standing water, sky and light terms into <see cref="VkWxState.SplashBuf"/>. Refused, it <paramref name="ran"/>
    /// and found no crown, so none draws this frame.</summary>
    private static bool VkSplashPre(VkBackend vk, CommandList cl, VkWxState s, VkColourState c, in Matrix4x4 view,
                                    in Matrix4x4 proj, int* viewport, float near, float far, bool lit, ExtenderLog log,
                                    out int n, out bool ran)
    {
        n = 0; ran = false;
        if (!VkSplashPreEnsure(vk, s, log)) return true;
        VkDefStage st = s.SplashPre!;
        int arena0 = c.ArenaUsed;
        RustAlloySplashTerms t = VkSplashPreTerms(view, proj, viewport, near, far, lit, out n);
        ran = true;
        if (n == 0) return true;
        VkDispatchFrame(in st.Reads, c.Slots, out RustAlloyDispatchFrame frame);
        BufferBinding* ub = stackalloc BufferBinding[(int)UboSlots.Budget], sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        RustAlloyFogBindSet set = new VkSetRoom(ub, sb, tb, ib)[0];
        if (!VkEffectDispatch(st, in t, true, in frame.Binds, [new(SsboSlots.WxDrops, s.SplashBuf)], default, default, &set, out _))
        {
            n = 0;
            return VkSitsOut(VkSit.Splash, arena0);
        }
        VkArenaUpload(cl, arena0);
        cl.SetPipeline(st.Pipe);
        VkBindTally.Count(VkBindBy.Effects);
        cl.BindSet(0, new BindSet(set.UniformsFilled, set.StorageFilled, set.SampledFilled, set.ImagesFilled));
        cl.Dispatch((t.Crowns + 63) / 64);
        return true;
    }

    /// <summary>The pre-pass's terms and the crown parts <paramref name="n"/> it finds; the pass block is staged for the view.</summary>
    private static RustAlloySplashTerms VkSplashPreTerms(in Matrix4x4 view, in Matrix4x4 proj, int* viewport, float near, float far, bool lit, out int n)
    {
        StagePass(viewport, near, far);
        n = Weather.CrownTerms(in view, in proj, viewport, _eyePos, lit, out RustAlloySplashTerms t);
        t.Has |= RustAlloySplashTerms.Ahead;
        (t.Cubes, t.PreViz, t.Crowns) = (PassCubes, Weather.Viz.V, n / Weather.SplashParts);
        return t;
    }

    /// <summary>The rain and footfall crowns through the splash program, joining the world pass being gathered: in the
    /// scene, or <paramref name="late"/> after the resolve, where each part tests the depth copy itself. False only when
    /// the arena is full.</summary>
    private static bool VkSplashDraw(VkWxState s, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                     float near, float far, bool lit, bool late, int preN, bool preRan)
    {
        if (preRan && preN == 0) return true;
        VkProg p = s.Prog[VkSplashProg]!;
        int n = preN;
        RustAlloySplashTerms t = VkSplashTerms(s, c, view, proj, viewport, near, far, lit, late, preRan, ref n);
        if (n == 0) return true;
        int loose = VkEffect(p, in t), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        ReadOnlySpan<BufferBinding> crowns = [new(SsboSlots.WxDrops, s.SplashBuf)];
        if (VkWorldOwnBind(p, loose, preRan ? crowns : default, pass))
            VkWorldInstanced(0, n, 4, late ? VkWxLateDepth : VkWxDepth, late ? VkTargets.WeatherLate : VkTargets.Particles, VkWxBlend);
        return true;
    }

    /// <summary>The crowns' draw terms: what the pre-pass left in its buffer when it <paramref name="preRan"/>, else all of it, and
    /// the parts <paramref name="n"/> found. The pass block is staged for the view.</summary>
    private static RustAlloySplashTerms VkSplashTerms(VkWxState s, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                                      float near, float far, bool lit, bool late, bool preRan, ref int n)
    {
        StagePass(viewport, near, far);
        RustAlloySplashTerms t = default;
        if (preRan)
        {
            Weather.SplashSeen(in view, in proj, viewport, _eyePos, lit, ref t);
            t.Pre = 1;
        }
        else
        {
            n = Weather.CrownTerms(in view, in proj, viewport, _eyePos, lit, out t);
            t.StandOn = c.G3Written ? 1 : 0;
            if (!c.G3Written && !s.BareSaid)
            {
                s.BareSaid = true;
                _log?.Always("AlloyRenderer: the rain crowns read every landing point as bare ground -- this frame recorded no standing water (the deferred G-buffer is off), so puddles throw full crowns");
            }
        }
        t.Has |= RustAlloySplashTerms.Draws;
        (t.Cubes, t.Late, t.Viz, t.Screen) = (PassCubes, late ? 1 : 0, Weather.Viz.V, new(viewport[2], viewport[3]));
        return t;
    }

    /// <summary>Program <paramref name="k"/>'s name in logs and pipeline labels.</summary>
    private static string VkWxLabel(int k) => k == VkSplashProg ? "splash" : k == 1 ? "snow" : "rain";

    /// <summary>Program <paramref name="k"/> (0 rain, 1 snow, 2 splash) and its world pass pipeline over the scene, made once
    /// per device.</summary>
    private static bool VkWxEnsure(VkBackend vk, VkWxState s, int k, ExtenderLog log)
    {
        if (s.Tried[k]) return s.Prog[k] != null;
        s.Tried[k] = true;
        ProgEffect id = VkWxProgram(k);
        VkProg? p = VkGet(vk, id, q => VkWorldPlainPipeline(vk, q, true, VkTargets.Particles, VkWxBlend));
        if (k == 0) s.RainEmbedded = p != null && (p.Embedded || SlotPrograms.Gl(id, null).Vs == SlotPrograms.Gl(id, null, embeddedOnly: true).Vs);
        s.Prog[k] = p;
        if (p == null)
            log.Always(k == VkSplashProg ? "AlloyRenderer: the Vulkan splash program was REFUSED (logged above) -- no rain impacts on Vulkan this session"
                                         : "AlloyRenderer: the Vulkan weather program was REFUSED (logged above) -- nothing falls on Vulkan this session");
        return p != null;
    }

    /// <summary>Program <paramref name="k"/> of <see cref="VkWxEnsure"/> in Rust's table.</summary>
    private static ProgEffect VkWxProgram(int k)
        => k == VkSplashProg ? ProgEffect.Splashes : k == 1 ? ProgEffect.Snow : ProgEffect.Rain;

    /// <summary>Under the loading hold: step weather compute cull, splash compute pre-pass, scene pipelines, late-resolve pipelines, and mesh
    /// variants within <paramref name="deadlineTicks"/> without needing viewport targets. True when done (or off).</summary>
    internal static bool VkWeatherPrewarmStep(VkBackend vk, long deadlineTicks, ExtenderLog log)
    {
        if (!Weather.Enabled.V) return true;
        VkWxState s = _vkWx;
        if (s.Dev != vk) _vkWx = s = new VkWxState { Dev = vk };
        if (vk.MeshShaders && !VkWxMeshPrewarmStep(vk, deadlineTicks, log)) return false;
        if (s.Cull == null)
        {
            VkWxCullEnsure(vk, s);
            if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        if (!s.SplashPreTried)
        {
            VkSplashPreEnsure(vk, s, log);
            if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        for (int k = 0; k <= VkSplashProg; k++)
        {
            if (!s.Tried[k])
            {
                VkWxEnsure(vk, s, k, log);
                if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
            }
            if (s.Prog[k] != null && !s.LateMade[k] && !s.LateFailed)
            {
                VkWxLateReady(vk, s, k, log);
                if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
            }
        }
        return true;
    }
}
