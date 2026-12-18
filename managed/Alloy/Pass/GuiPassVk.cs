using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using NuiModelDoll = CX.Services.Nui.NuiModelDoll;

namespace CX.Alloy;

/// <summary>
/// The GUI path on Vulkan, on Vulkan: the layers <see cref="GuiCapture"/> listed and CX's own
/// windows either side of NUI are recorded into the <see cref="CX.Rhi"/> command list and drawn into the screen
/// Vulkan presents, over the same depth stacking GL Alloy's <see cref="GuiPass"/> uses. One flush is one submit, the
/// present's when it draws into the screen.
/// </summary>
internal static unsafe partial class GuiPassVk
{
    /// <summary>One model view's targets on Vulkan: the colour image standing in for the view's GL texture (both the
    /// draws' target and what a later panel samples), its depth, and the solve's two scratch images.</summary>
    private sealed class View
    {
        public uint Tex;
        public int W, H;
        public ImageId Colour, Depth, Black, White;
        public ImageId Front, FrontDepth, Accum, Reveal;
        public bool OitFailed;
        public ImageId MsColour, MsDepth;
        public int MsSamples;
        /// <summary>A pass of this flush has written the colour image -- and, with <see cref="Solved"/>, the solve's
        /// two scratches -- so a later pass that may sample them is handed them first.</summary>
        public bool Drawn, Solved;
    }

    /// <summary>Everything the device owns, in one object: a new device replaces it whole.</summary>
    private sealed class GuiVkState
    {
        public readonly HashSet<(uint Target, int Recipe, uint Gen, int Key, int Failed, AlloyClass Class, bool Alpha, ModelRoute Route, int Mode)> ModelRoutes = new();
        public GuiVkProg? ModelResolve, CoverSeed, CoverResolve;
        public PipelineId ModelResolvePipe, CoverSeedPipe, CoverResolvePipe;
        public bool CoverFailed;
        public bool ResolveFailed;
        public ImageId FrontSample;
        public VkBackend? Dev;
        public bool Failed, Live, OffThreadSaid, PrimSaid, BlendSaid, SolveSaid, DropSaid;
        public volatile bool ReloadWanted;
        public int PendingRebuilt, PendingKept, PendingFallbacks;
        /// <summary>The colour format of the pass open now: the screen's, or a model view's.</summary>
        public Format Fmt = ViewFormat;
        /// <summary>Alloy's own GUI program and the two loose terms it reads per flush.</summary>
        public GuiVkProg? Prog;
        public int BoneStart = -1, Gamma = -1;
        /// <summary>The model-view solve's program and its background term.</summary>
        public GuiVkProg? Solve;
        public int SolveBg = -1;
        /// <summary>Fullscreen theme reveal program, its loose terms, and the lazy pre-change screen snapshot.</summary>
        public GuiVkProg? ThemeProg;
        public int ThemeWave = -1, ThemeGlow = -1, ThemeView = -1;
        public ImageId ThemeSnap;
        public int ThemeSnapW, ThemeSnapH, ThemeCapW, ThemeCapH;
        public Format ThemeSnapFmt;
        /// <summary>Content programs by <see cref="GuiContent.Key"/>; null = no program of its own, said once.</summary>
        public readonly Dictionary<int, GuiContent.VkPair?> Content = new();
        /// <summary>The records-and-bones storage buffer, the stream vertex and index buffers, and the growable loose arena.</summary>
        public BufferId Recs, Vtx, Idx, Loose;
        public long RecCap, VtxCap, IdxCap, LooseCap;
        public byte[] Arena = new byte[LooseInit];
        public int ArenaUsed, ArenaNeed;
        /// <summary>Alloy's GUI program's block in this flush's arena, -1 until a draw through it stages it.</summary>
        public int GuiBlockAt = -1;
        /// <summary>Where the open render pass's arena bytes start, and the attachment treatment it begins with.</summary>
        public int Arena0;
        public bool ClearOwed, ClearDepth, ClearColour;
        public System.Numerics.Vector4 Clear;
        /// <summary>Where this flush's screen layers land (the null id = the screen), and whether its first pass
        /// clears that image to opaque black: the A/B's terms, not a frame's.</summary>
        public ImageId Into;
        public bool Black;
        /// <summary>The GUI's own depth, over the whole screen, and the size it was made at.</summary>
        public ImageId Depth;
        public int DepthW, DepthH;
        /// <summary>The master palette's Vulkan copy and the send count it came from.</summary>
        public ImageId Palette;
        public long PaletteSends = -1;
        /// <summary>One transparent-black texel, for a draw whose texture has no Vulkan image, the opaque-black
        /// <c>(0, 0, 0, 1)</c> stand-in for unset content map units (<c>texUnit1..10</c>, matching OpenGL's unbound
        /// <c>GL_TEXTURE_2D</c>), and the cube a twin declares for the probe a GUI scene does not have.</summary>
        public ImageId StandIn, MapStandIn, StandInCube;
        /// <summary>Bindless descriptor index for <see cref="StandIn"/>, stamped into records whose draw has no texture.</summary>
        public uint StandInIdx;
        /// <summary>Staged GUI records with resolved bindless texture indices stamped before upload.</summary>
        public GuiRec[] RecStage = [];
        public int RecStageN;
        /// <summary>The size this flush's screen layers cover: the present target's, or the image they land in.</summary>
        public int W, H;
        /// <summary>The content table as a twin reads it, its staging, sent byte size, and the table version it holds.</summary>
        public BufferId ConRows;
        public long ConCap, ConVersion = -1;
        public int ConSentN;
        public byte[] ConStage = [];
        /// <summary>The engine block in this flush's arena, -1 until a twin stages it.</summary>
        public int EngineAt = -1;
        public SamplerId Linear, Nearest;
        public readonly VertexLayoutId[] ArenaLayout = new VertexLayoutId[MeshArena.Formats];
        /// <summary>Stream layouts by (format, stride); a format the table cannot lay out has none.</summary>
        public readonly Dictionary<long, VertexLayoutId> Stream = new(8);
        public readonly View[] Views = new View[NuiModelDoll.MaxViews];
        public CommandList? Cmds, Now;
        /// <summary>A flush is recording: <see cref="ReplayNow"/> must not reuse its lists and arena.</summary>
        public bool Busy;
        public bool NowSaid;
        public CommandList? Side;
        public long Drawn, Skipped, NoLayout, NoTexture, Submits, Dropped;
        /// <summary>CX's own windows' programs and buffers.</summary>
        public readonly WinState Win = new();

        public GuiVkState() { for (int i = 0; i < Views.Length; i++) Views[i] = new View(); }
    }

    private static GuiVkState _s = new();

    /// <summary>The loose arena: initial capacity (1 MiB) and runaway sanity ceiling (16 MiB), grown between flushes
    /// via <see cref="HeldBuffer.Doubled"/> rather than reallocated mid-submit.</summary>
    private const int LooseInit = 1 << 20, LooseMax = 16 << 20;

    /// <summary>Flags stamped into <c>uGui[r + 13].x</c> when diffuse (<c>R10.W</c>) or env (<c>R12.W</c>) sampling
    /// uses a bindless index in set 1 instead of set 0's <c>uTex</c> / <c>uEnvMap</c>.</summary>
    private const int FlagBindlessTex = 1 << 10, FlagBindlessEnv = 1 << 11;

    /// <summary>One GUI GPU record laid out as 16 <c>vec4</c>s matching <c>uGui</c> in <c>cx_guilib.glsl</c>, allowing
    /// bindless slot stamping without flat array indexing.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct GuiRec
    {
        public Vector4 R0, R1, R2, R3, R4, R5, R6, R7, R8, R9, R10, R11, R12, Misc, R14, R15;
    }

    /// <summary>The GUI's depth format on Vulkan. GL packs stencil beside it because its captured layers clear
    /// stencil; nothing in the pass tests it, so Vulkan carries depth alone.</summary>
    private const Format DepthFormat = Format.D32F;

    /// <summary>A model view's colour format: the RGBA8 its GL texture is, so a panel samples the same texels.</summary>
    private const Format ViewFormat = Format.Rgba8;

    /// <summary>What the GUI path cost this session, for the status line.</summary>
    internal static string Stats()
        => _s.Dev == null ? "" : $"gui vk: {_s.Submits} submits, {_s.Drawn} draws"
         + (_s.Dropped == 0 ? "" : $", {_s.Dropped} submit(s) REFUSED (those frames' GUI NOT DRAWN)")
         + (_s.Skipped == 0 ? "" : $", {_s.Skipped} skipped")
         + (_s.NoLayout == 0 ? "" : $", {_s.NoLayout} with no vertex layout (NOT DRAWN)")
         + (_s.NoTexture == 0 ? "" : $", {_s.NoTexture} on the stand-in texture") + EngineStats();

    /// <summary>The flush: layers <paramref name="from"/>..<paramref name="mid"/>, CX's below-NUI windows, layers
    /// <paramref name="mid"/>..<paramref name="front"/>, the above-NUI windows, then layers <paramref name="front"/>..<paramref name="to"/>,
    /// in one submit (the present's, for the screen). <paramref name="into"/> null = the screen; <paramref name="clearBlack"/> clears it first.</summary>
    internal static bool Flush(int from, int mid, int front, int to, bool windows, ExtenderLog log, ImageId into = default, bool clearBlack = false)
    {
        if (AlloyDevice.Vulkan(log) is not VkBackend vk) return false;
        return FlushOn(vk, from, mid, front, to, windows, log, into, clearBlack);
    }

    /// <summary><see cref="Flush"/> on the device given.</summary>
    internal static bool FlushOn(VkBackend vk, int from, int mid, int front, int to, bool windows, ExtenderLog log, ImageId into = default, bool clearBlack = false)
    {
        if (!vk.OnOwnThread)
        {
            if (!_s.OffThreadSaid)
            {
                _s.OffThreadSaid = true;
                log.Always("GuiPassVk: this flush is not on the thread the Vulkan device belongs to -- the GUI is "
                         + "NOT DRAWN on such flushes");
            }
            return false;
        }
        if (!Ensure(vk, into, log)) return false;
        GuiVkState s = _s;
        s.ArenaUsed = 0;
        s.GuiBlockAt = -1;
        s.EngineAt = -1;
        s.ThemeCapW = s.ThemeCapH = 0;
        foreach (View v in s.Views)
        {
            v.Drawn = v.Solved = false;
            bool closed = NuiModelDoll.OfTexture(v.Tex) == null;
            if (v.MsSamples != 0 && (!CoverageLayer.Armed || closed))
                ReleaseCoverage(vk, v);
            if (!v.Accum.IsNull && (!OitPass.OrderFree || closed))
                ReleaseWeighted(vk, v);
        }
        s.Into = into;
        s.Black = clearBlack;
        // the latch is taken whichever way it falls: on the A/B the GL half must not clear again, over black
        s.ClearOwed = GuiPass.TakeFrameClear() || clearBlack;
        bool ok;
        s.Busy = true;
        try
        {
            if (!Stage(vk, log)) return false;
            DrainEngine();
            PrepareRecs(vk, from, to, log);
            CommandList cl = s.Cmds!;
            cl.Reset();
            Uploads(cl, log);
            ok = FrameClear(vk, cl) && CX.Ui.GuiFrame.Draw(new FlushSink(vk, cl, from, mid, front, to, windows, log), windows) && Submit(vk, cl, log);
            if (s.ThemeCapW > 0)
            {
                if (ok) CX.Ui.ThemeTransition.CompleteCapture(s.ThemeCapW, s.ThemeCapH);
                else CX.Ui.ThemeTransition.Cancel();
                s.ThemeCapW = s.ThemeCapH = 0;
            }
        }
        finally { s.Busy = false; }
        if (ok && !s.Live)
        {
            s.Live = true;
            log.Always($"GuiPassVk: LIVE -- Vulkan draws the GUI and CX's windows into the screen it presents "
                     + $"({GuiCapture.LayerN} scene(s), {GuiCapture.DrawN} draw(s) this flush)");
        }
        return ok;
    }

    /// <summary>One flush's steps on the device: the panels are layers <c>from..mid</c>, NUI is <c>mid..front</c> and
    /// the overlay scenes <c>front..to</c>.</summary>
    private readonly struct FlushSink(VkBackend vk, CommandList cl, int from, int mid, int front, int to, bool windows, ExtenderLog log) : CX.Ui.IGuiFrameSink
    {
        public bool Windows(CX.Ui.UiLayer layer) => GuiPassVk.Windows(vk, cl, layer, log);
        public bool Panels() => Record(vk, cl, from, mid, log);
        public bool Nui() => Record(vk, cl, mid, front, log);
        public bool Overlays() => (!windows || !_s.Into.IsNull || ThemeTransitionStep(vk, cl, log)) && Record(vk, cl, front, to, log);
    }

    /// <summary>A held flush the present never queued is a dropped one, counted like a refused submit.</summary>
    private static readonly Action<int, bool> HeldTold = (_, ran) =>
    {
        if (ran) return;
        _s.Dropped++;
        CX.Ui.ThemeTransition.Cancel();
    };

    /// <summary>The flush's one submit; a refusal is said once and counted after. A flush into the screen rides the
    /// present's submit, ahead of the window image's move to presentable.</summary>
    private static bool Submit(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        GuiVkState s = _s;
        if (s.Into.IsNull) cl.WhenDone(HeldTold, 0);
        if (!(s.Into.IsNull ? vk.HoldOrAppendForPresent(cl) : vk.Submit(cl)))
        {
            if (!s.DropSaid)
            {
                s.DropSaid = true;
                log.Always("GuiPassVk: the GUI submit was REFUSED (logged above) -- that frame's GUI is NOT DRAWN, "
                         + "and further refusals are only counted (/alloy)");
            }
            s.Dropped++;
            return false;
        }
        s.Submits++;
        return true;
    }

    /// <summary>Request GUI shader rebuild on the next GUI flush (for main-menu or in-game live shader edits).</summary>
    internal static void RequestReload() => _s.ReloadWanted = true;

    /// <summary>Drop cached GUI content programs and rebuild the base GUI shaders on <paramref name="vk"/>.</summary>
    internal static (int Rebuilt, int Kept, int Fallbacks) DropContentPrograms(VkBackend vk, ExtenderLog log, bool fromWorldReload = true)
    {
        GuiVkState s = _s;
        if (!s.ReloadWanted) return (0, 0, 0);
        if (s.Dev != vk) return (0, 0, 0);
        s.ReloadWanted = false;
        foreach (GuiContent.VkPair? pair in s.Content.Values)
            pair?.Program.Destroy(vk);
        s.Content.Clear();
        s.ModelRoutes.Clear();
        vk.Destroy(s.CoverSeedPipe);
        vk.Destroy(s.CoverResolvePipe);
        s.CoverSeedPipe = s.CoverResolvePipe = default;
        s.CoverSeed?.Destroy(vk);
        s.CoverResolve?.Destroy(vk);
        s.CoverSeed = s.CoverResolve = null;
        s.CoverFailed = false;
        foreach (View view in s.Views) ReleaseCoverage(vk, view);
        vk.Destroy(s.ModelResolvePipe);
        s.ModelResolvePipe = default;
        s.ModelResolve?.Destroy(vk);
        s.ModelResolve = null;
        s.ResolveFailed = false;
        foreach (View view in s.Views) ReleaseWeighted(vk, view);

        int rebuilt = 0, kept = 0, fallbacks = 0;
        if (s.Prog != null)
        {
            var none = new Dictionary<string, uint>(StringComparer.Ordinal);
            int boneStart = s.BoneStart, gamma = s.Gamma;
            GuiVkProg? nextProg = BuildProg(vk, "cx_gui_v.glsl", "cx_gui_f.glsl", none, "Alloy GUI",
                                            p => { boneStart = p.Loc("uBoneStart"); gamma = p.Loc("uGamma"); }, log, out bool fbProg);
            if (fbProg) fallbacks++;
            if (nextProg != null)
            {
                s.Prog.Destroy(vk);
                s.Prog = nextProg;
                s.BoneStart = boneStart;
                s.Gamma = gamma;
                s.Failed = false;
                rebuilt++;
            }
            else
            {
                kept++;
            }
            int solveBg = s.SolveBg;
            GuiVkProg? nextSolve = BuildProg(vk, "cx_fullscreen_v.glsl", "cx_mvsolve_f.glsl", none,
                                             "Alloy model view solve", p => solveBg = p.Loc("uBg"), log, out bool fbSolve);
            if (fbSolve) fallbacks++;
            if (nextSolve != null)
            {
                s.Solve?.Destroy(vk);
                s.Solve = nextSolve;
                s.SolveBg = solveBg;
                rebuilt++;
            }
            else
            {
                kept++;
            }
            GuiVkProg? nextTheme = BuildThemeProg(vk, log, out int tw, out int tg, out int tv, out bool fbTheme);
            if (fbTheme) fallbacks++;
            if (nextTheme != null)
            {
                s.ThemeProg?.Destroy(vk);
                s.ThemeProg = nextTheme;
                s.ThemeWave = tw; s.ThemeGlow = tg; s.ThemeView = tv;
                rebuilt++;
            }
            else
            {
                kept++;
            }
        }
        s.Failed = false;
        if (!fromWorldReload)
        {
            if (!GameGate.InModule)
            {
                AlloyRenderer.NotifyGuiShaderReload(rebuilt, kept, fallbacks);
                Programs.State.ShaderReloadWanted = false;
            }
            else
            {
                s.PendingRebuilt += rebuilt;
                s.PendingKept += kept;
                s.PendingFallbacks += fallbacks;
            }
        }
        else
        {
            rebuilt += s.PendingRebuilt;
            kept += s.PendingKept;
            fallbacks += s.PendingFallbacks;
            s.PendingRebuilt = 0;
            s.PendingKept = 0;
            s.PendingFallbacks = 0;
        }
        return (rebuilt, kept, fallbacks);
    }

    /// <summary>The device's programs, buffers, layouts and stand-ins, made once per device, and the depth and
    /// palette that follow the frame. False = the GUI cannot be drawn at all, which fails Alloy loudly.</summary>
    private static bool Ensure(VkBackend vk, ImageId into, ExtenderLog log)
    {
        if (_s.Dev != vk) _s = new GuiVkState { Dev = vk };
        GuiVkState s = _s;
        if (s.ReloadWanted) DropContentPrograms(vk, log, fromWorldReload: false);
        if (s.Failed) return false;
        if (s.Prog == null && !Make(vk, s, log)) { s.Failed = true; return false; }
        int w = PresentTarget.Width, h = PresentTarget.Height;
        if (!into.IsNull && vk.DescOf(into, out ImageDesc id)) { w = id.W; h = id.H; }
        if (w <= 0 || h <= 0) return false;
        s.W = w; s.H = h;
        if (s.Depth.IsNull || s.DepthW != w || s.DepthH != h)
        {
            vk.Destroy(s.Depth);
            s.Depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, DepthFormat, w, h, 1, 1, 1, 1, ImageUse.DepthTarget, "vk gui depth"));
            s.DepthW = w; s.DepthH = h;
            if (s.Depth.IsNull)
            {
                Fail($"the Vulkan GUI depth at {w}x{h} was refused", log);
                return false;
            }
            log.Info($"GuiPassVk: drawing into the present image, {w}x{h} colour with a depth of Alloy's own ({DepthFormat})");
        }
        if (Db.PltPalettes.Sends != s.PaletteSends && !Db.PltPalettes.Sent.IsEmpty)
        {
            vk.Destroy(s.Palette);
            s.Palette = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, Db.PltPalettes.Width, Db.PltPalettes.Height,
                                                     1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "vk gui plt palette"));
            if (!s.Palette.IsNull) vk.Upload(s.Palette, 0, 0, Db.PltPalettes.Sent);
            s.PaletteSends = Db.PltPalettes.Sends;
        }
        return true;
    }

    /// <summary>Everything that does not follow the frame: the two programs, the arena layouts, the samplers, the
    /// stand-in texel, the buffers and the two command lists.</summary>
    private static bool Make(VkBackend vk, GuiVkState s, ExtenderLog log)
    {
        var none = new Dictionary<string, uint>(StringComparer.Ordinal);
        s.Prog = BuildProg(vk, "cx_gui_v.glsl", "cx_gui_f.glsl", none, "Alloy GUI",
                           p => { s.BoneStart = p.Loc("uBoneStart"); s.Gamma = p.Loc("uGamma"); }, log, out _);
        if (s.Prog == null) { Fail("the Vulkan GUI program did not build (logged above)", log); return false; }
        s.Solve = BuildProg(vk, "cx_fullscreen_v.glsl", "cx_mvsolve_f.glsl", none,
                            "Alloy model view solve", p => s.SolveBg = p.Loc("uBg"), log, out _);
        if (s.Solve == null) log.Always("GuiPassVk: the Vulkan model-view solve did not build (logged above) -- a view "
                                      + "with additive draws keeps the single pass, so its background shows through them");
        s.ThemeProg = BuildThemeProg(vk, log, out s.ThemeWave, out s.ThemeGlow, out s.ThemeView, out _);
        if (s.ThemeProg == null) log.Always("GuiPassVk: the Vulkan theme transition shader did not build (logged above) -- theme switches apply immediately");
        for (int f = 0; f < MeshArena.Formats; f++)
        {
            s.ArenaLayout[f] = vk.CreateVertexLayout(ArenaLayout((MeshArena.Fmt)f));
            if (s.ArenaLayout[f].IsNull)
            {
                Array.Clear(s.ArenaLayout, 0, f);
                s.Prog?.Destroy(vk); s.Prog = null;
                s.Solve?.Destroy(vk); s.Solve = null;
                s.ThemeProg?.Destroy(vk); s.ThemeProg = null;
                Fail($"the Vulkan device refused GUI arena layout {(MeshArena.Fmt)f}", log);
                return false;
            }
        }
        s.Linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        s.Nearest = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
        s.StandIn = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 1, 1, 1, 1, 1, 1,
                                                 ImageUse.Sampled | ImageUse.CopyDst, "vk gui stand-in"));
        s.MapStandIn = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 1, 1, 1, 1, 1, 1,
                                                    ImageUse.Sampled | ImageUse.CopyDst, "vk gui map stand-in"));
        s.StandInCube = vk.CreateImage(new ImageDesc(ImageKind.Cube, Format.Rgba8, 1, 1, 1, 1, 1, 1,
                                                     ImageUse.Sampled | ImageUse.CopyDst, "vk gui stand-in cube"));
        if (s.Linear.IsNull || s.Nearest.IsNull || s.StandIn.IsNull || s.MapStandIn.IsNull || s.StandInCube.IsNull)
        {
            vk.Destroy(s.Linear); s.Linear = default;
            vk.Destroy(s.Nearest); s.Nearest = default;
            vk.Destroy(s.StandIn); s.StandIn = default;
            vk.Destroy(s.MapStandIn); s.MapStandIn = default;
            vk.Destroy(s.StandInCube); s.StandInCube = default;
            Array.Clear(s.ArenaLayout);
            s.Prog?.Destroy(vk); s.Prog = null;
            s.Solve?.Destroy(vk); s.Solve = null;
            Fail("the Vulkan GUI pass's constant resources were refused (logged above)", log);
            return false;
        }
        Span<byte> texel = stackalloc byte[4];
        texel.Clear();
        vk.Upload(s.StandIn, 0, 0, texel);
        ReadOnlySpan<byte> mapTexel = [0, 0, 0, 255];
        vk.Upload(s.MapStandIn, 0, 0, mapTexel);
        for (int face = 0; face < 6; face++) vk.Upload(s.StandInCube, 0, face, texel);
        s.StandInIdx = (uint)vk.Bindless(s.StandIn, s.Nearest).Value;
        s.Cmds = new CommandList("vulkan gui", 1 << 18, log);
        s.Side = new CommandList("vulkan gui draws", 1 << 19, log);
        log.Info($"GuiPassVk: programs built -- the GUI is Vulkan's from this flush ({MeshArena.Formats} arena layouts)");
        return true;
    }

    /// <summary>A GUI stage's text as it is compiled: the library overrides, then the vanilla splice and the sizing
    /// tokens -- the same two steps <see cref="VkPrograms"/> takes.</summary>
    internal static string Text(string resref, ExtenderLog log, bool embeddedOnly = false)
    {
        string what = $"GuiPassVk {resref}";
        string raw = embeddedOnly ? ShaderSource.Get(resref)
                                  : ShaderTexts.Lib(ShaderSource.Get(resref), log, what);
        return ShaderResource.Tokens(VanillaShader.Splice(raw, log, what, true, true));
    }

    private static GuiVkProg? BuildProg(VkBackend vk, string vsRef, string fsRef, IReadOnlyDictionary<string, uint> units,
                                        string label, Action<GuiVkProg> locate, ExtenderLog log, out bool fellBack)
    {
        fellBack = false;
        string vs = Text(vsRef, log), fs = Text(fsRef, log);
        GuiVkProg? prog = GuiVkProg.Build(vk, vs, fs, units, label, locate, log);
        if (prog != null) return prog;
        string embVs = Text(vsRef, log, embeddedOnly: true), embFs = Text(fsRef, log, embeddedOnly: true);
        if (embVs == vs && embFs == fs) return null;
        log.Always($"GuiPassVk: {label}'s shader override did not build (logged above) -- falling back to the embedded stage");
        AlloyRenderer.NotePassShaderFallback(label);
        fellBack = true;
        return GuiVkProg.Build(vk, embVs, embFs, units, label, locate, log);
    }

    /// <summary>Nothing draws the game's panels after this -- the scene database has no engine traversal underneath --
    /// so it is a hard failure naming the way out, as GL's is.</summary>
    private static void Fail(string why, ExtenderLog log)
    {
        _s.Failed = true;
        log.Always($"GuiPassVk: {why} -- the game's GUI panels are NOT DRAWN for the rest of the session");
        AlloyGate.Fail($"the interface could not be drawn on Vulkan ({why})");
    }

    /// <summary>The mesh arena's layout for the GUI path, which also feeds the one location a content stage may
    /// declare that no Alloy stage does -- the engine's <c>vColor</c> -- from the vertex-paint word, because
    /// Vulkan has no attribute for an input nothing feeds. <see cref="GuiPass.LocColor"/> is the lightmap chart's
    /// location here and stays it, as GL's own arena vertex array leaves it.</summary>
    private static VertexLayoutDesc ArenaLayout(MeshArena.Fmt f)
    {
        VertexLayoutDesc d = MeshArena.VkLayout(f);
        var attribs = new List<VertexAttrib>(d.Attribs);
        VertexAttrib paint = attribs.Find(a => a.Location == AlloyRenderer.LocPaint);
        attribs.Add(paint with { Location = GuiContent.UnusedLoc });
        return d with { Attribs = attribs.ToArray(), Label = $"gui arena {f}" };
    }

    /// <summary>A golden's twin for content key <paramref name="key"/>, drawn by its next <see cref="FlushOn"/>.</summary>
    internal static void TwinForCheck(VkBackend vk, int key, GuiContent.VkPair pair)
    {
        if (_s.Dev != vk) _s = new GuiVkState { Dev = vk };
        _s.Content[key] = pair;
    }

    /// <summary>GL names and the Vulkan device both die with the context: the state goes whole.</summary>
    internal static void ContextLost()
    {
        CX.Ui.ThemeTransition.Cancel();
        _s = new GuiVkState();
    }
}
