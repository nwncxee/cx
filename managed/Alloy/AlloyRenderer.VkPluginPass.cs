using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Services.Plugins.Host;

namespace CX.Alloy;

/// <summary>
/// The plugin passes (cx.pass, <see cref="PassHost"/>) on Vulkan: at each insertion point the passes declared there are
/// recorded in declaration order. Each pass's record callback stages its uniforms and issues its draws through
/// <see cref="PluginPassDraw"/>; those land in the pass's side list, which runs as one render pass over the lit scene
/// colour and the scene depth. A program is built at the pass's first draw; one that does not build is said once and
/// the pass sits the session out.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One pass's resources on one device.</summary>
    private sealed class VkPluginPassEntry
    {
        public bool Tried;
        public VkProg? Prog;
        public PipelineId Pipe;
        public ImageId Image;
        public int ImageW, ImageH, ImageFormat;
        public long ImageGen = -1;
        public CommandList? Side;
        public readonly PluginPassLocs L = new();
        public int[] Uniforms = [];
    }

    /// <summary>The program's CX-side locations: the camera and the lit world terms CX uploads for a pass.</summary>
    internal sealed class PluginPassLocs
    {
        public int Vp = -1, Viz = -1, Shade = -1, Lit = -1;
        public int Weather = -1, WeatherLook = -1, CoverVp = -1, CoverLayer = -1, SnowLook = -1, SnowLight = -1, SnowPom = -1;
        public int WxEdge = -1, WxRun = -1, WxCache = -1, WxTrackBounds = -1, CoverEsm = -1, WxMapXf = -1, WxMapP = -1, SkyVp = -1, SkyTerm = -1, CubeCount = -1;
        public FeatLoc Feat;
    }

    /// <summary>Every plugin pass's resources on the current device, and the record in progress: the frame's inputs a
    /// draw reads while a callback runs.</summary>
    private sealed class VkPluginPassState
    {
        public VkBackend? Dev;
        public SamplerId Linear;
        public readonly VkPluginPassEntry?[] Entries = new VkPluginPassEntry?[PassHost.MaxPasses];
        public readonly BufferBinding[] Storage = new BufferBinding[4];
        public int StorageCount, Draws, Arena0;
        public bool Full;
        public VkColourState? C;
        public Matrix4x4 Vp;
        public int* Viewport;
        public float Near, Far;
        public bool Lit;
        public ExtenderLog? Log;
    }

    private static readonly VkPluginPassState _vkpp = new();

    /// <summary>Room for one pass's binds and draws.</summary>
    private const int PluginPassArenaBytes = 1 << 14;

    /// <summary>Metres past which a plugin pass takes no shadow or per-fragment cluster tap (<c>uShade</c>): the grass's
    /// own shade line.</summary>
    private static float PluginPassShade => Grass.Shade.V;

    /// <summary>The passes declared at <paramref name="point"/> into <paramref name="cl"/>. False only when the uniform
    /// arena is full.</summary>
    private static bool VkPluginPasses(int point, VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport,
                                       float near, float far, bool lightingOn, ExtenderLog log)
    {
        if (!PassHost.Any(point) || _capturing) return true;
        VkPluginPassState g = _vkpp;
        if (g.Dev != vk)
        {
            g.Dev = vk;
            g.Linear = default;
            Array.Clear(g.Entries);
        }
        g.C = c; g.Vp = vp; g.Viewport = viewport; g.Near = near; g.Far = far; g.Lit = lightingOn; g.Log = log;
        g.StorageCount = 0;
        if (lightingOn && !VkDeferredLights().IsNull)
        {
            g.Storage[g.StorageCount++] = new BufferBinding(SsboSlots.Lights, VkDeferredLights());
            if (!VkClusterCounts.IsNull) g.Storage[g.StorageCount++] = new BufferBinding(SsboSlots.ClusterCount, VkClusterCounts);
            if (!VkClusterIdx.IsNull) g.Storage[g.StorageCount++] = new BufferBinding(SsboSlots.ClusterIdx, VkClusterIdx);
            if (!VkMovers.IsNull) g.Storage[g.StorageCount++] = new BufferBinding(SsboSlots.Movers, VkMovers);
        }
        for (int i = 0; i < PassHost.Count && i < PassHost.MaxPasses; i++)
        {
            PassHost.PassEntry e = PassHost.At(i);
            if (e.Point != point) continue;
            VkPluginPassEntry pe = g.Entries[i] ??= new VkPluginPassEntry { Side = new CommandList($"vulkan plugin pass {e.Name}", PluginPassArenaBytes, log) };
            cl.BeginLabel(e.Label);
            bool ok = VkPluginPassRecord(cl, c, g, pe, e, i, viewport, near, far, lightingOn);
            cl.EndLabel();
            if (!ok) return false;
        }
        return true;
    }

    /// <summary>One pass: its callback records into its side list, then the list runs as one render pass when it drew.</summary>
    private static bool VkPluginPassRecord(CommandList cl, VkColourState c, VkPluginPassState g, VkPluginPassEntry pe, PassHost.PassEntry e,
                                           int index, int* viewport, float near, float far, bool lightingOn)
    {
        CommandList side = pe.Side!;
        side.Reset();
        g.Draws = 0;
        g.Full = false;
        g.Arena0 = c.ArenaUsed;
        var rec = new CxPassRec { Pass = index, Lit = lightingOn ? 1 : 0, Width = viewport[2], Height = viewport[3], NearZ = near, FarZ = far };
        PassHost.Recording = index;
        try { e.Record(e.User, &rec); }
        finally { PassHost.Recording = -1; }
        if (g.Full) return false;
        if (g.Draws == 0) return true;
        ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        VkFlushPass(cl, side, g.Arena0, new RenderPassDesc(colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)));
        return true;
    }

    /// <summary>cx.pass <c>draw</c>: the staged uniforms and CX's terms into the arena, then <paramref name="vertices"/>
    /// vertices with no vertex input. Only inside the pass's own record callback.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static int PluginPassDraw(CxPassRec* rec, int vertices)
    {
        VkPluginPassState g = _vkpp;
        if (rec == null || rec->Pass != PassHost.Recording || (uint)rec->Pass >= (uint)PassHost.MaxPasses || vertices <= 0) return -1;
        if (g.Dev is not { } vk || g.C is not { } c || g.Entries[rec->Pass] is not { } pe || g.Log is not { } log) return -1;
        PassHost.PassEntry e = PassHost.At(rec->Pass);
        if (!VkPluginPassEnsure(vk, pe, e, log) || !VkPluginPassImage(vk, pe, e)) return -2;
        CommandList side = pe.Side!;
        VkProg p = pe.Prog!;
        int* viewport = g.Viewport;
        if (g.Draws == 0)
        {
            side.SetViewport(0, 0, viewport[2], viewport[3]);
            side.SetRasterState(new RasterState(CullMode.None));
            side.SetPipeline(pe.Pipe);
            side.SetDepthState(new DepthState(true, true, WorldDepth.NearerOrEqual));
        }
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            Matrix4x4 vp = g.Vp;
            PluginPassTerms(pe.L, &vp, viewport, g.Near, g.Far, g.Lit, (e.Inputs & PassHost.InputLit) != 0);
            for (int k = 0; k < pe.Uniforms.Length; k++)
                if (pe.Uniforms[k] >= 0) LooseBlock.Set(pe.Uniforms[k], e.Staged[k]);
        }
        finally { LooseBlock.EndCapture(); }
        int at = VkArena(p.Block);
        int pass = VkArenaPass();
        if (at < 0 || pass < 0) { g.Full = true; return -3; }
        ReadOnlySpan<BufferBinding> storage = (e.Inputs & PassHost.InputLit) != 0 ? g.Storage.AsSpan(0, g.StorageCount) : default;
        if (pe.Image.IsNull) VkBindSet(side, p, c, at, pass, c.Slots, 0, default, storage);
        else
        {
            ReadOnlySpan<ImageBinding> own = [new(VkPrograms.PluginPassUnit, pe.Image, g.Linear)];
            VkBindSet(side, p, c, at, pass, c.Slots, 0, default, storage, own);
        }
        side.Draw(vertices);
        g.Draws++;
        return 0;
    }

    /// <summary>One draw's CX terms into the open capture: the camera, and with <paramref name="litTerms"/> the shared lit
    /// terms (the pass block is staged inside), the weather's, the cover map's and the sky's.</summary>
    private static void PluginPassTerms(PluginPassLocs l, Matrix4x4* vp, int* viewport, float near, float far, bool lightingOn, bool litTerms)
    {
        LooseBlock.Set(l.Vp, *vp);
        LooseBlock.Set(l.Lit, lightingOn ? 1 : 0);
        UploadFeatureTerms(l.Feat, viewport);
        BindPass(l.CubeCount, viewport, near, far);
        if (!litTerms) return;
        LooseBlock.Set(l.Viz, _lightViz);
        LooseBlock.Set(l.Shade, PluginPassShade);
        Weather.UploadLit(l.Weather, l.WeatherLook, l.CoverVp, l.CoverLayer, l.SnowLook, l.SnowLight, l.SnowPom, l.WxEdge, l.WxRun, l.WxCache, l.WxTrackBounds, false);
        Weather.BindEsm(l.CoverEsm, false);
        Weather.UploadMap(l.WxMapXf, l.WxMapP, false);
        SkyView.UploadLit(l.SkyVp, l.SkyTerm, capturing: false);
    }

    /// <summary>The locations of the program whose names are being resolved.</summary>
    private static void PluginPassLocate(PluginPassLocs l)
    {
        l.Vp = LooseBlock.Loc("uVP"); l.Viz = LooseBlock.Loc("uViz"); l.Shade = LooseBlock.Loc("uShade"); l.Lit = LooseBlock.Loc("uLit");
        l.Weather = LooseBlock.Loc("uWeather"); l.WeatherLook = LooseBlock.Loc("uWeatherLook");
        l.CoverVp = LooseBlock.Loc("uCoverVp"); l.CoverLayer = LooseBlock.Loc("uCoverLayer");
        l.SnowLook = LooseBlock.Loc("uSnowLook"); l.SnowLight = LooseBlock.Loc("uSnowLight"); l.SnowPom = LooseBlock.Loc("uSnowPom");
        l.WxEdge = LooseBlock.Loc("uWxEdge"); l.WxRun = LooseBlock.Loc("uWxRun"); l.WxCache = LooseBlock.Loc("uWxCache"); l.WxTrackBounds = LooseBlock.Loc("uTrackBounds");
        l.CoverEsm = LooseBlock.Loc("uCoverEsmP"); l.WxMapXf = LooseBlock.Loc("uWxMapXf"); l.WxMapP = LooseBlock.Loc("uWxMapP");
        l.SkyVp = LooseBlock.Loc("uSkyVp"); l.SkyTerm = LooseBlock.Loc("uSkyTerm"); l.CubeCount = LooseBlock.Loc("uLocalCubes");
        l.Feat = Programs.FeatLocs();
    }

    /// <summary>The pass's data image on the device, sent again whenever the plugin handed over a new generation.</summary>
    private static bool VkPluginPassImage(VkBackend vk, VkPluginPassEntry pe, PassHost.PassEntry e)
    {
        if (e.ImageSampler == null || e.ImageGen < 0 || pe.ImageGen == e.ImageGen) return true;
        Format fmt = e.ImageFormat switch { PassHost.FormatR32F => Format.R32F, PassHost.FormatRg32F => Format.Rg32F, _ => Format.Rgba32F };
        if (pe.Image.IsNull || pe.ImageW != e.ImageW || pe.ImageH != e.ImageH || pe.ImageFormat != e.ImageFormat)
        {
            vk.Destroy(pe.Image);
            pe.Image = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, fmt, e.ImageW, e.ImageH, 1, 1, 1, 1,
                                                    ImageUse.Sampled | ImageUse.CopyDst, $"vk plugin pass {e.Name} image"));
            pe.ImageW = e.ImageW; pe.ImageH = e.ImageH; pe.ImageFormat = e.ImageFormat;
            if (pe.Image.IsNull) return false;
        }
        vk.Upload(pe.Image, 0, 0, MemoryMarshal.AsBytes(e.Texels.AsSpan()));
        pe.ImageGen = e.ImageGen;
        return true;
    }

    /// <summary>The program, its pipeline and the sampler, made once per device at the pass's first draw; a refusal is
    /// said once and the pass sits the session out.</summary>
    private static bool VkPluginPassEnsure(VkBackend vk, VkPluginPassEntry pe, PassHost.PassEntry e, ExtenderLog log)
    {
        if (pe.Tried) return pe.Prog != null;
        pe.Tried = true;
        VkPluginPassState g = _vkpp;
        if (g.Linear.IsNull) g.Linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        string label = $"plugin {e.Plugin} {e.Name}";
        VkProg? p = VkBuild(vk, VkPrograms.PluginPassText(e.Vs, e.Fs, e.ImageSampler, label, log), label, false, log);
        if (p != null)
        {
            VkPluginPassEntry s = pe;
            s.Uniforms = new int[e.Uniforms.Length];
            LooseBlock.Resolve(p.Names, () =>
            {
                PluginPassLocate(s.L);
                for (int k = 0; k < e.Uniforms.Length; k++) s.Uniforms[k] = LooseBlock.Loc(e.Uniforms[k]);
            });
            var d = new PipelineDesc
            {
                Vs = p.Vs, Fs = p.Fs, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
                Depth = new DepthState(true, true, WorldDepth.NearerOrEqual), Label = label,
            };
            d.Targets.ColorCount = 1;
            d.Targets.Colors[0] = Format.Rgba16F;
            d.Targets.Depth = Format.D32F;
            d.Targets.Samples = 1;
            pe.Pipe = vk.CreatePipeline(in d);
        }
        if (p == null || pe.Pipe.IsNull || g.Linear.IsNull)
        {
            log.Always($"AlloyRenderer: the Vulkan {label} pass program or pipeline was REFUSED (logged above) -- the pass sits this session out");
            return false;
        }
        pe.Prog = p;
        log.Always($"AlloyRenderer: Vulkan {label} pass built");
        return true;
    }

    /// <summary>NWScript's <c>SetShaderUniformFloat</c> slot <paramref name="n"/> (1..16) as the client table holds it now,
    /// or null when the table is not resolved or the slot is out of range: <c>cx.weather</c>'s read, beside
    /// <see cref="ScriptableInt"/>.</summary>
    internal static float? ScriptableFloat(int n) =>
        _shaderConstF == null || n < 1 || n > ScriptableSlots ? null : _shaderConstF[SFloatBase + n - 1];
}
