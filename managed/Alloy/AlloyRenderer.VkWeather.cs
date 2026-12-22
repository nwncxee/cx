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
        public readonly Weather.Loc[] L = new Weather.Loc[2];
        public Weather.SpLoc Sp;
        public readonly bool[] Tried = new bool[3];
        /// <summary>The mesh path's own pass over the scene; every other draw records through the world pass.</summary>
        public CommandList? Side;
        /// <summary>The cull stage's reflection; its pipeline is Rust's (<c>cx_alloy::weather</c>).</summary>
        public VkDefStage? Cull;
        public Weather.Loc CullL;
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
        public Weather.SpLoc SpPre;
        public int SpPreCrownsLoc, SpDrawPreLoc;
        public BufferId SplashBuf;
        public bool SplashPreTried;
        public VkProg? Motion;
        public Weather.Loc ML;
        public int MVp, MPrevVp, MJitter, MSize;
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
        /// <summary>The mesh path's own pass after the resolve.</summary>
        public CommandList? LateSide;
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

    /// <summary>What the cull stage is compiled under: its record cap, and the wave variant where the device has one.</summary>
    private static string VkWxCullDefine(bool wave) => $"CX_WX_REC_CAP {VkWxRecCap}u" + (wave ? "\nCX_WX_WAVE 1" : "");

    /// <summary>Both commands' records, the room a refused begin asks for: five vec4s each.</summary>
    private const long VkWxDropsBytes = 2L * VkWxRecCap * 5 * 16;

    /// <summary>One weather compute set's bindings, as <see cref="VkWxComputeFill"/> fills them.</summary>
    private const int VkWxUbos = 12, VkWxSsbos = 16, VkWxTextures = 48;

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
        s.Cull = null;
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
        if (s.MeshState is { } m)
        {
            for (int i = 0; i < m.Pipe.Length; i++)
            {
                vk.Destroy(m.Pipe[i]); m.Pipe[i] = default;
                vk.Destroy(m.LatePipe[i]); m.LatePipe[i] = default;
                VkProgFree(vk, m.Prog[i]); m.Prog[i] = null;
                m.Tried[i] = false;
                m.PipeTried[i] = false;
                m.LateTried[i] = false;
            }
        }
    }

    /// <summary>The precipitation into <paramref name="cl"/> as its own pass; false only when the arena is full.</summary>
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
        bool culls = !mesh && any && VkWxCullEnsure(vk, s, log);
        bool fall = count > 0 && (mesh || culls && VkWxEnsure(vk, s, k, log));
        bool drip = drips > 0 && (mesh || culls && VkWxEnsure(vk, s, 0, log));
        bool lit = lightingOn && AlloyLights.Ready;
        float step = RustHost.cxrs_alloy_weather_step(Weather.Phase, Weather.PhaseWrap, fall || drip ? (byte)1 : (byte)0);
        bool culled = true;
        if (!mesh && (fall || drip) && !VkWxCull(cl, s, c, snow ? 2 : 1, fall ? count : 0, drip ? drips : 0, step, view, proj, viewport, near, far, lit, out culled))
            return false;
        // the records were not written this frame: nothing draws from them
        if (!culled) fall = drip = false;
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
            // the world pass records no task and mesh stages: the mesh path's fall and drips take a pass of their own first
            if (mesh && (fall || drip))
            {
                CommandList side = s.Side ??= new CommandList("vulkan weather mesh", 1 << 12, log);
                side.Reset();
                side.SetViewport(0, 0, viewport[2], viewport[3]);
                Matrix4x4 mv = view, mp = proj;
                if (fall && !VkWxMeshDraw(vk, side, s, c, k, s.Kind, count, false, &mv, &mp, viewport, near, far, lit, log)) return false;
                if (drip && !VkWxMeshDraw(vk, side, s, c, 0, 3, drips, false, &mv, &mp, viewport, near, far, lit, log)) return false;
                VkFlushPass(cl, side, arena0, new RenderPassDesc(colors, depth), writesDepth: VkWxDepth.Write);
                arena0 = c.ArenaUsed;
            }
            VkWorldBegin(WorldKindWeather);
            if ((!mesh && fall && !VkWxDraw(s, k, s.Kind, 0, view, proj, viewport, near, far, lit, false))
                || (!mesh && drip && !VkWxDraw(s, 0, 3, 1, view, proj, viewport, near, far, lit, false))
                || (splash && !VkSplashDraw(s, c, view, proj, viewport, near, far, lit, false, preN, preRan)))
            {
                VkWorldAbandon(arena0);
                return false;
            }
            if (_vkWorld.NBatches == 0) VkWorldAbandon(arena0);
            else if (!VkWorldFlush(cl, c, arena0, colors, in depth, viewport[2], viewport[3], indirect: false, phase: 0,
                                   writesDepth: VkWxDepth.Write, commands: s.Cmd)) return false;
        }
        if ((fall || drip) && VkWxPathLine(s, vk, mesh ? Weather.WxPath.Mesh : Weather.WxPath.Compute) is { } said)
            log.Always($"{said} -- the {(snow ? "snow" : "rain")} is LIVE, {count} lattice point(s) and {drips} drip(s)");
        return true;
    }

    /// <summary>The draw of <paramref name="kind"/> (1 rain, 2 snow, 3 drips) through program <paramref name="k"/>, its own
    /// loose block, indirect from the cull's command <paramref name="slot"/>, joins the world pass being gathered: over the
    /// scene, or <paramref name="late"/> after the resolve. False only when the arena is full.</summary>
    private static bool VkWxDraw(VkWxState s, int k, int kind, int slot, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                 float near, float far, bool lit, bool late, ReadOnlySpan<ImageBinding> own = default)
    {
        VkProg p = s.Prog[k]!;
        Matrix4x4 v = view, pr = proj;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            BindPass(p.L.CubeCount, viewport, near, far);
            Weather.WriteVk(in s.L[k], kind, &v, &pr, _eyePos, lit, viewport[3]);
            LooseBlock.Set(s.L[k].Screen, [(float)viewport[2], viewport[3]]);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        ReadOnlySpan<BufferBinding> drops = [new(SsboSlots.WxDrops, s.Drops)];
        if (VkWorldOwnBind(p, loose, drops, pass, 0, own))
            VkWorldPlain(slot, true, late ? VkWxLateDepth : VkWxDepth, late ? VkTargets.WeatherLate : VkTargets.Particles, VkWxBlend);
        return true;
    }

    /// <summary>The cull into <paramref name="cl"/>: both loose blocks staged here, then Rust's reset of both commands, one
    /// dispatch for the fall's <paramref name="count"/> lattice points and one for the <paramref name="drips"/>, and every
    /// thirtieth cull the commands copied back; false only when the arena is full, <paramref name="culled"/> false when
    /// nothing was recorded.</summary>
    private static bool VkWxCull(CommandList cl, VkWxState s, VkColourState c, int kind, int count, int drips, float step, in Matrix4x4 view,
                                 in Matrix4x4 proj, int* viewport, float near, float far, bool lit, out bool culled,
                                 ReadOnlySpan<ImageBinding> own = default)
    {
        culled = false;
        int arena0 = c.ArenaUsed;
        int fall = count > 0 ? VkWxCullBlock(s, kind, count, 0, step, view, proj, viewport, near, far, lit) : 0;
        int fallPass = count > 0 ? VkArenaPass() : 0;
        int drip = drips > 0 ? VkWxCullBlock(s, 3, drips, 1, step, view, proj, viewport, near, far, lit) : 0;
        int dripPass = drips > 0 ? VkArenaPass() : 0;
        if (fall < 0 || fallPass < 0 || drip < 0 || dripPass < 0) return false;
        int len = (c.ArenaUsed - arena0 + 3) & ~3;
        cl.UpdateBuffer(c.Arena, arena0, c.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));
        Span<BufferBinding> fu = stackalloc BufferBinding[VkWxUbos], du = stackalloc BufferBinding[VkWxUbos];
        Span<BufferBinding> fs = stackalloc BufferBinding[VkWxSsbos], ds = stackalloc BufferBinding[VkWxSsbos];
        Span<ImageBinding> ft = stackalloc ImageBinding[VkWxTextures], dt = stackalloc ImageBinding[VkWxTextures];
        ReadOnlySpan<BufferBinding> storage = [new(SsboSlots.WxCmd, s.Cmd), new(SsboSlots.WxDrops, s.Drops)];
        (int fnu, int fns, int fnt) = count > 0 ? VkWxComputeFill(s.Cull!, c, fall, fallPass, storage, own, fu, fs, ft) : default;
        (int dnu, int dns, int dnt) = drips > 0 ? VkWxComputeFill(s.Cull!, c, drip, dripPass, storage, own, du, ds, dt) : default;
        RustAlloyWeatherOut o;
        byte rec;
        fixed (BufferBinding* pfu = fu, pfs = fs, pdu = du, pds = ds)
        fixed (ImageBinding* pft = ft, pdt = dt)
        {
            var f = new RustAlloyFogBindSet { Uniforms = pfu, Storage = pfs, Sampled = pft, Nu = (uint)fnu, Ns = (uint)fns, Nt = (uint)fnt };
            var d = new RustAlloyFogBindSet { Uniforms = pdu, Storage = pds, Sampled = pdt, Nu = (uint)dnu, Ns = (uint)dns, Nt = (uint)dnt };
            rec = RustHost.cxrs_alloy_weather_record(&f, &d, count, drips, &o);
        }
        if (rec != RustHost.PassRecorded) return true;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Effects, o.Binds);
        if (o.Sample != 0) cl.WhenDone(VkWxSampleLanded, o.Sample);
        culled = true;
        return true;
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

    /// <summary>One cull dispatch's loose block, the pass block staged inside it: <paramref name="kind"/>'s terms, the
    /// <paramref name="count"/> it walks and the command <paramref name="slot"/> its survivors count into.</summary>
    private static int VkWxCullBlock(VkWxState s, int kind, int count, int slot, float step, in Matrix4x4 view, in Matrix4x4 proj,
                                     int* viewport, float near, float far, bool lit)
    {
        VkDefStage st = s.Cull!;
        Matrix4x4 v = view, pr = proj;
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
        try
        {
            BindPass(st.L.Cubes, viewport, near, far);
            Weather.WriteVk(in s.CullL, kind, &v, &pr, _eyePos, lit, viewport[3]);
            Weather.WriteCullVk(in s.CullL, count, slot, step);
        }
        finally { LooseBlock.EndCapture(); }
        return VkArena(st.Block);
    }

    /// <summary>Binds set 0 for a weather compute dispatch: uniform blocks (probe SH, loose and pass), caller-provided
    /// plus global storage buffers, and sampled textures/stand-ins.</summary>
    private static void VkWxComputeBind(CommandList cl, VkDefStage st, VkColourState c, int loose, int pass,
                                        ReadOnlySpan<BufferBinding> storage, ReadOnlySpan<ImageBinding> own = default)
    {
        Span<BufferBinding> ubo = stackalloc BufferBinding[VkWxUbos];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[VkWxSsbos];
        Span<ImageBinding> sampled = stackalloc ImageBinding[VkWxTextures];
        (int nu, int ns, int nt) = VkWxComputeFill(st, c, loose, pass, storage, own, ubo, ssbo, sampled);
        VkBindTally.Count(VkBindBy.Effects);
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], default));
    }

    /// <summary>Set 0 of a weather compute stage into <paramref name="ubo"/>, <paramref name="ssbo"/> and
    /// <paramref name="sampled"/>, answering how many of each: <see cref="VkWxComputeBind"/>'s bindings, for a set
    /// Rust binds.</summary>
    private static (int Nu, int Ns, int Nt) VkWxComputeFill(VkDefStage st, VkColourState c, int loose, int pass,
                                                           ReadOnlySpan<BufferBinding> storage, ReadOnlySpan<ImageBinding> own,
                                                           Span<BufferBinding> ubo, Span<BufferBinding> ssbo, Span<ImageBinding> sampled)
    {
        int nu = 0, ns = 0, nt = 0;
        BufferId lights = VkDeferredLights();
        foreach (VkOpaque o in st.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    ubo[nu++] = VkProbeSh(o.Binding) is { } sh ? sh
                              : o.Binding == UboSlots.Loose ? new BufferBinding(o.Binding, c.Arena, loose, st.Block.Length)
                              : o.Binding == UboSlots.Pass ? new BufferBinding(o.Binding, c.Arena, pass, PassBytes)
                              : o.Binding == UboSlots.Impulses && !c.Impulses.IsNull ? new BufferBinding(o.Binding, c.Impulses)
                              : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock:
                    ssbo[ns++] = Bound(storage, o.Binding) ?? new BufferBinding(o.Binding, o.Binding switch
                    {
                        SsboSlots.Lights when !lights.IsNull => lights,
                        SsboSlots.ClusterCount when !VkClusterCounts.IsNull => VkClusterCounts,
                        SsboSlots.ClusterIdx when !VkClusterIdx.IsNull => VkClusterIdx,
                        SsboSlots.Movers when !VkMovers.IsNull => VkMovers,
                        _ => c.ZeroSsbo,
                    });
                    break;
                case VkBindKind.StorageImage:
                    break;
                default:
                    sampled[nt++] = Own(own, o.Binding) ?? VkSampled(o, c, 0);
                    break;
            }
        }
        return (nu, ns, nt);
    }

    /// <summary>Rust's cull stage and buffers on <paramref name="vk"/>, this frame's ids in <paramref name="s"/>: the stage
    /// compiled here (through the compute path every resref takes, so a content override gets its guards and its
    /// fallback to the embedded stage) when Rust asks, room made when it asks. Refused, nothing falls until a shader
    /// reload, said once by Rust.</summary>
    private static bool VkWxCullEnsure(VkBackend vk, VkWxState s, ExtenderLog log)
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
            if (st == RustHost.PassNeedPrograms || st == RustHost.PassReady) VkWxCullLoad(vk, s, log);
            else if (st == RustHost.PassNeedRoom)
            {
                if (!vk.MakeRoom(VkWxDropsBytes, ref evictions, ref lastTry)) return false;
            }
            else return false;
        }
        s.Drops = new BufferId(b.Drops); s.Cmd = new BufferId(b.Cmd); s.CmdRead = new BufferId(b.CmdRead);
        return true;
    }

    /// <summary>The cull stage compiled and handed to Rust, its reflection kept here; it ends loaded or refused, so the
    /// next begin does not ask again. Cold: once per device and shader reload.</summary>
    private static void VkWxCullLoad(VkBackend vk, VkWxState s, ExtenderLog log)
    {
        nint dev = vk.Handle;
        bool Load(byte[] spirv, bool last)
        {
            fixed (byte* p = spirv)
                return RustHost.cxrs_alloy_program_load(dev, RustHost.PassWeather, 0, p, (nuint)spirv.Length, null, 0,
                                                        last ? (byte)1 : (byte)0) == 0;
        }
        s.Cull = VkDefBuild(vk, Weather.ShdWeatherCull, VkWxCullDefine(vk.WaveOps), "vk weather cull", log, ShaderResource.Override(Weather.ShdWeatherCull, log),
                            out _, default, Load);
        if (s.Cull == null) { Load([], true); return; }
        VkWxState w = s;
        LooseBlock.Resolve(s.Cull.Names, () => w.CullL = Weather.VkLocs());
        vk.WakeLinkerIfQueued();
    }

    /// <summary>The splash program's slot in <see cref="VkWxState"/>, past rain's and snow's.</summary>
    private const int VkSplashProg = 2;

    /// <summary>The per-crown splash compute pre-pass and its SSBO, made once per device; if refused, splash rendering
    /// falls back to the per-vertex path (re-enabling G3 standing water if needed).</summary>
    private static bool VkSplashPreEnsure(VkBackend vk, VkWxState s, ExtenderLog log)
    {
        if (s.SplashPreTried) return s.SplashPre != null;
        s.SplashPreTried = true;
        s.SplashPre = VkDefBuild(vk, Weather.ShdSplashCs, null, "vk weather splash prepass", log);
        s.SplashBuf = vk.CreateBuffer(new BufferDesc((long)Weather.MaxSplashCrowns * 6 * 16, BufferUse.Storage,
                                                     MemoryKind.Device, "vk splash crowns"));
        if (s.SplashPre == null || s.SplashBuf.IsNull)
        {
            if (s.SplashPre != null) vk.Destroy(s.SplashPre.Pipe);
            vk.Destroy(s.SplashBuf);
            s.SplashPre = null; s.SplashBuf = default;
            Weather.SetSplashStandingFromMap(false);
            log.Always("AlloyRenderer: the Vulkan splash compute pre-pass was REFUSED (logged above) -- falling back to per-vertex crown evaluation");
            return false;
        }
        VkWxState w = s;
        LooseBlock.Resolve(s.SplashPre.Names, () =>
        {
            w.SpPre = Weather.VkSplashLocs("uWxViz");
            w.SpPreCrownsLoc = LooseBlock.Loc("uSplashCrowns");
        });
        Weather.SetSplashStandingFromMap(true);
        return true;
    }

    /// <summary>Dispatches <c>cx_splash_cs</c> once per active crown ahead of the splash draw, storing landing, visibility,
    /// wetness standing water, sky and light terms into <see cref="VkWxState.SplashBuf"/>.</summary>
    private static bool VkSplashPre(VkBackend vk, CommandList cl, VkWxState s, VkColourState c, in Matrix4x4 view,
                                    in Matrix4x4 proj, int* viewport, float near, float far, bool lit, ExtenderLog log,
                                    out int n, out bool ran)
    {
        n = 0; ran = false;
        if (!VkSplashPreEnsure(vk, s, log)) return true;
        VkDefStage st = s.SplashPre!;
        Matrix4x4 v = view, pr = proj;
        int arena0 = c.ArenaUsed;
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
        try
        {
            BindPass(st.L.Cubes, viewport, near, far);
            n = Weather.WriteSplashVk(in s.SpPre, &v, &pr, viewport, _eyePos, lit);
            LooseBlock.Set(s.SpPre.Viz, Weather.Viz.V);
            if (n > 0) LooseBlock.Set(s.SpPreCrownsLoc, n / Weather.SplashParts);
        }
        finally { LooseBlock.EndCapture(); }
        ran = true;
        if (n == 0) return true;
        int loose = VkArena(st.Block), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        int len = (c.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(c.Arena, arena0, c.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));
        cl.SetPipeline(st.Pipe);
        ReadOnlySpan<BufferBinding> outBuf = [new(SsboSlots.WxDrops, s.SplashBuf)];
        VkWxComputeBind(cl, st, c, loose, pass, outBuf);
        int crowns = n / Weather.SplashParts;
        cl.Dispatch((crowns + 63) / 64);
        return true;
    }

    /// <summary>The rain and footfall crowns through the splash program, joining the world pass being gathered: in the
    /// scene, or <paramref name="late"/> after the resolve, where each part tests the depth copy itself. False only when
    /// the arena is full.</summary>
    private static bool VkSplashDraw(VkWxState s, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                     float near, float far, bool lit, bool late, int preN, bool preRan)
    {
        if (preRan && preN == 0) return true;
        VkProg p = s.Prog[VkSplashProg]!;
        Matrix4x4 v = view, pr = proj;
        int n = preN;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            BindPass(p.L.CubeCount, viewport, near, far);
            if (preRan)
            {
                Weather.WriteSplashDrawVk(in s.Sp, &v, &pr, viewport, _eyePos, lit);
                LooseBlock.Set(s.Sp.StandOn, 0);
                LooseBlock.Set(s.SpDrawPreLoc, 1);
            }
            else
            {
                n = Weather.WriteSplashVk(in s.Sp, &v, &pr, viewport, _eyePos, lit);
                LooseBlock.Set(s.Sp.StandOn, c.G3Written ? 1 : 0);
                LooseBlock.Set(s.SpDrawPreLoc, 0);
                if (!c.G3Written && !s.BareSaid)
                {
                    s.BareSaid = true;
                    _log?.Always("AlloyRenderer: the rain crowns read every landing point as bare ground -- this frame recorded no standing water (the deferred G-buffer is off), so puddles throw full crowns");
                }
            }
            LooseBlock.Set(s.Sp.Late, late ? 1 : 0);
            LooseBlock.Set(s.Sp.Viz, Weather.Viz.V);
            LooseBlock.Set(s.Sp.Screen, [(float)viewport[2], viewport[3]]);
        }
        finally { LooseBlock.EndCapture(); }
        if (n == 0) return true;
        int loose = VkArena(p.Block), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        ReadOnlySpan<BufferBinding> crowns = [new(SsboSlots.WxDrops, s.SplashBuf)];
        if (VkWorldOwnBind(p, loose, preRan ? crowns : default, pass))
            VkWorldInstanced(0, n, 4, late ? VkWxLateDepth : VkWxDepth, late ? VkTargets.WeatherLate : VkTargets.Particles, VkWxBlend);
        return true;
    }

    /// <summary>Program <paramref name="k"/>'s name in logs and pipeline labels.</summary>
    private static string VkWxLabel(int k) => k == VkSplashProg ? "splash" : k == 1 ? "snow" : "rain";

    /// <summary>The mesh path's premultiplied pipeline over <paramref name="p"/>, as the world pass makes every other
    /// precipitation draw's: in the <paramref name="scene"/> it is depth-tested against the frame's target and writes the
    /// reactive mask beside the colour; after the resolve it has neither.</summary>
    private static PipelineDesc VkWxPipeDesc(VkProg p, string label, bool scene)
    {
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Topo = Topology.TriangleStrip, Raster = new RasterState(CullMode.None), Label = label,
        };
        if (scene) d.Depth = VkWxDepth;
        // after the resolve there is no mask to write: the stage's second output has no attachment there, and a
        // fragment output with none is discarded
        d.Targets.ColorCount = scene ? 2 : 1;
        d.Targets.Colors[0] = Format.Rgba16F;
        if (scene) { d.Targets.Colors[1] = Format.R8; d.Targets.Depth = Format.D32F; }
        d.Targets.Samples = 1;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha, BlendFactor.One, BlendFactor.OneMinusSrcAlpha);
        if (scene) d.Blend[1] = ReactiveBlend(p);
        return d;
    }

    /// <summary>Program <paramref name="k"/> (0 rain, 1 snow, 2 splash) and its world pass pipeline over the scene, made once
    /// per device.</summary>
    private static bool VkWxEnsure(VkBackend vk, VkWxState s, int k, ExtenderLog log)
    {
        if (s.Tried[k]) return s.Prog[k] != null;
        s.Tried[k] = true;
        string label = VkWxLabel(k);
        VkPrograms.Effect id = VkWxProgram(k);
        VkProgramText gl = VkPrograms.Gl(id, log), own = VkPrograms.Gl(id, log, embeddedOnly: true);
        bool usedEmbeddedVs = gl.Vs == own.Vs;
        VkProg? p = BuildWxProg(vk, s, k, gl, label, log);
        if (p == null && (own.Vs != gl.Vs || own.Fs != gl.Fs))
        {
            log.Always($"AlloyRenderer: {label}'s shader override did not build (logged above) -- falling back to the embedded stage");
            NotePassShaderFallback(label);
            p = BuildWxProg(vk, s, k, own, label, log);
            usedEmbeddedVs = true;
        }
        if (k == 0) s.RainEmbedded = p != null && usedEmbeddedVs;
        s.Prog[k] = p;
        if (p == null)
            log.Always(k == VkSplashProg ? "AlloyRenderer: the Vulkan splash program was REFUSED (logged above) -- no rain impacts on Vulkan this session"
                                         : "AlloyRenderer: the Vulkan weather program was REFUSED (logged above) -- nothing falls on Vulkan this session");
        return p != null;
    }

    /// <summary>Program <paramref name="k"/> of <see cref="VkWxEnsure"/> in Rust's table.</summary>
    private static VkPrograms.Effect VkWxProgram(int k)
        => k == VkSplashProg ? VkPrograms.Effect.Splashes : k == 1 ? VkPrograms.Effect.Snow : VkPrograms.Effect.Rain;

    private static VkProg? BuildWxProg(VkBackend vk, VkWxState s, int k, VkProgramText gl, string label, ExtenderLog log)
    {
        VkProg? p = VkBuild(vk, VkPrograms.Vulkan(VkWxProgram(k), gl), label, true, log);
        if (p == null) return null;
        VkWxState w = s;
        if (k == VkSplashProg)
        {
            LooseBlock.Resolve(p.Names, () =>
            {
                w.Sp = Weather.VkSplashLocs();
                w.SpDrawPreLoc = LooseBlock.Loc("uSplashPre");
            });
        }
        else LooseBlock.Resolve(p.Names, () => w.L[k] = Weather.VkLocs());
        if (!VkWorldPlainPipeline(vk, p, true, VkTargets.Particles, VkWxBlend)) { VkProgFree(vk, p); return null; }
        return p;
    }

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
            VkWxCullEnsure(vk, s, log);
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
