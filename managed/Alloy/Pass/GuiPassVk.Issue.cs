using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using NuiModelDoll = CX.Services.Nui.NuiModelDoll;

namespace CX.Alloy;

internal static unsafe partial class GuiPassVk
{
    /// <summary>The GUI's buffers sized and filled for this flush: the records and bone palettes in one storage
    /// buffer, the stream vertices and indices in their own. False (logged) when the device refused one.</summary>
    private static bool Stage(VkBackend vk, ExtenderLog log)
    {
        GuiVkState s = _s;
        long rec = (long)GuiCapture.DrawN * GuiCapture.RecFloats * sizeof(float);
        long bones = (long)GuiCapture.SkinN * GuiCapture.BoneFloats * sizeof(float);
        long looseNeed = Math.Min(LooseMax, Math.Max(LooseInit, Math.Max((long)s.ArenaNeed, (long)(GuiCapture.Con.N + GuiCapture.LayerN + 4) * 512)));
        // the whole-word lengths the uploads below write, not the staged counts: a recorded update is words
        return Grow(vk, ref s.Recs, ref s.RecCap, Math.Max(rec + bones, 64), BufferUse.Storage, "vk gui records", log)
            && Grow(vk, ref s.Vtx, ref s.VtxCap, Math.Max(VtxBytes, 64), BufferUse.Vertex, "vk gui stream vertices", log)
            && Grow(vk, ref s.Idx, ref s.IdxCap, Math.Max(IdxBytes, 64), BufferUse.Index, "vk gui stream indices", log)
            && Grow(vk, ref s.Loose, ref s.LooseCap, looseNeed, BufferUse.Uniform, "vk gui loose arena", log);
    }

    /// <summary>The stream vertex and index bytes this flush uploads, each rounded up to a whole word.</summary>
    private static int VtxBytes => (GuiCapture.VtxN + 3) & ~3;
    private static int IdxBytes => ((GuiCapture.IdxN + 1) & ~1) * sizeof(ushort);

    /// <summary>This flush's staged bytes into the buffers, recorded ahead of every pass that reads them.</summary>
    private static void Uploads(CommandList cl, ExtenderLog log)
    {
        GuiVkState s = _s;
        int rec = GuiCapture.DrawN * GuiCapture.RecFloats * sizeof(float);
        int bones = GuiCapture.SkinN * GuiCapture.BoneFloats * sizeof(float);
        if (rec > 0) cl.UpdateBuffer(s.Recs, 0, RecBytes());
        if (bones > 0) cl.UpdateBuffer(s.Recs, rec, MemoryMarshal.AsBytes(GuiCapture.Bones.AsSpan(0, GuiCapture.SkinN)));
        if (GuiCapture.VtxN > 0) cl.UpdateBuffer(s.Vtx, 0, GuiCapture.Vtx.AsSpan(0, VtxBytes));
        if (GuiCapture.IdxN > 0) cl.UpdateBuffer(s.Idx, 0, MemoryMarshal.AsBytes(GuiCapture.Idx.AsSpan(0, IdxBytes / sizeof(ushort))));
        if (GuiCapture.Con.N > 0 && s.Dev != null) ContentRows(s.Dev, cl, log);
    }

    /// <summary>This flush's records as the GPU reads them: the stamped stage when it holds every draw, else the capture's.</summary>
    private static ReadOnlySpan<byte> RecBytes()
        => _s.RecStageN == GuiCapture.DrawN
            ? MemoryMarshal.AsBytes(_s.RecStage.AsSpan(0, GuiCapture.DrawN))
            : MemoryMarshal.AsBytes(GuiCapture.Records.AsSpan(0, GuiCapture.DrawN));

    /// <summary>Copy captured GPU records into <see cref="GuiVkState.RecStage"/> and stamp bindless texture slots for
    /// diffuse (<c>R10.W</c>) and env (<c>R12.W</c>) sampling so draws skip per-texture set-0 rebinds.</summary>
    private static void PrepareRecs(VkBackend vk, int from, int to, ExtenderLog log)
    {
        GuiVkState s = _s;
        s.RecStageN = 0;
        if (GuiCapture.DrawN <= 0 || sizeof(GuiRec) != GuiCapture.RecFloats * sizeof(float)) return;
        if (s.RecStage.Length < GuiCapture.DrawN)
            s.RecStage = new GuiRec[Math.Max(GuiCapture.DrawN, Math.Max(s.RecStage.Length * 2, 64))];
        MemoryMarshal.Cast<byte, GuiRec>(MemoryMarshal.AsBytes(GuiCapture.Records.AsSpan(0, GuiCapture.DrawN))).CopyTo(s.RecStage);
        s.RecStageN = GuiCapture.DrawN;
        for (int li = from; li < to; li++)
        {
            ref GuiCapture.Layer l = ref GuiCapture.Layers[li];
            for (int di = l.First; di < l.First + l.Count; di++)
            {
                if ((uint)di >= (uint)s.RecStageN) continue;
                ref GuiCapture.Draw d = ref GuiCapture.Draws[di];
                ref GuiRec rec = ref s.RecStage[di];
                int flags = (int)rec.Misc.X;
                uint texSlot = BindlessSlot(vk, s, d.Tex, log);
                if (texSlot != 0)
                {
                    rec.R10.W = texSlot;
                    flags |= FlagBindlessTex;
                }
                uint envSlot = (flags & 768) == 768 ? BindlessSlot(vk, s, d.EnvTex, log) : s.StandInIdx;
                if (envSlot != 0)
                {
                    rec.R12.W = envSlot;
                    flags |= FlagBindlessEnv;
                }
                rec.Misc.X = flags;
            }
        }
    }

    private static uint BindlessSlot(VkBackend vk, GuiVkState s, int tex, ExtenderLog log)
    {
        if (tex == 0) return s.StandInIdx;
        if (NuiModelDoll.OfTexture((uint)tex) != null || !StillImage((uint)tex).IsNull || !TextAtlas.VkImage(tex).IsNull) return 0;
        uint idx = VkTextures.Index(tex);
        if (idx != 0) return idx;
        if (MirrorEngine(vk, tex, log)) idx = VkTextures.Index(tex);
        return idx;
    }

    private static bool Grow(VkBackend vk, ref BufferId id, ref long cap, long bytes, BufferUse use, string label, ExtenderLog log)
    {
        if (HeldBuffer.Doubled(vk, ref id, ref cap, bytes, use, MemoryKind.Device, label)) return true;
        log.Always($"GuiPassVk: {label} at {bytes} bytes was REFUSED (logged above) -- this frame's GUI is NOT DRAWN");
        return false;
    }

    /// <summary>A grown-by-doubling array the Rust list reuses, at least <paramref name="n"/> long, keeping what it held.</summary>
    private static void Room<T>(ref T[] a, int n)
    {
        if (a.Length < n) Array.Resize(ref a, Math.Max(n, Math.Max(a.Length * 2, 64)));
    }

    /// <summary>The capture's layers <paramref name="from"/>..<paramref name="to"/> as the Rust pass reads them, once
    /// per flush: each layer's model view resolved first (so no view target is remade after a draw named it), then
    /// every draw of a layer that draws, with its geometry, programs, textures and flags. Programs a draw needs are
    /// built here, as the C# recorder built them on first ask.</summary>
    private static void Fill(VkBackend vk, int from, int to, ExtenderLog log)
    {
        GuiVkState s = _s;
        Room(ref s.Layers, GuiCapture.LayerN);
        Room(ref s.Draws, GuiCapture.DrawN);
        s.MapN = 0;
        uint target = uint.MaxValue;
        int view = RustHost.GuiViewScreen;
        for (int li = from; li < to; li++)
        {
            ref GuiCapture.Layer l = ref GuiCapture.Layers[li];
            if (l.Target != target)
            {
                target = l.Target;
                view = RustHost.GuiViewScreen;
                if (target != 0)
                {
                    // A released view's texture may be a reused GL name: draw nothing into it.
                    NuiModelDoll.ModelSlot? owner = NuiModelDoll.OfTexture(target);
                    view = owner == null || ViewOf(vk, target, l.W, l.H, log).Colour.IsNull ? RustHost.GuiViewReleased : owner.Index;
                }
            }
            s.Layers[li] = new RustAlloyGuiLayer
            {
                X = l.X, Y = l.Y, W = l.W, H = l.H, SX = l.SX, SY = l.SY, SW = l.SW, SH = l.SH, First = l.First, Count = l.Count,
                Near = l.Near, Far = l.Far, Target = l.Target, View = view, Clear = (byte)(l.Clear ? 1 : 0),
            };
        }
        bool wantCover = false;
        bool boot = Renderer.ModelMaterials.Boot;
        bool cover = ModelSamples(Renderer.A2c.V, vk.Caps.MaxSamples) >= 2;
        for (int li = from; li < to; li++)
        {
            ref RustAlloyGuiLayer l = ref s.Layers[li];
            if (l.View == RustHost.GuiViewReleased || l.Count == 0 || l.W <= 0 || l.H <= 0) continue;
            bool model = l.View >= 0 && boot;
            for (int di = l.First; di < l.First + l.Count; di++)
            {
                FillDraw(vk, di, model, log);
                wantCover |= model && cover && IsCoverage(in GuiCapture.Draws[di]);
            }
        }
        if (wantCover && !s.CoverTried)
        {
            s.CoverTried = true;
            LoadStage(vk, RustHost.GuiProgCoverSeed, out _);
            LoadStage(vk, RustHost.GuiProgCoverResolve, out _);
        }
    }

    /// <summary>Draw <paramref name="di"/> resolved for the Rust pass: what GL state the capture holds as flags, the
    /// buffers its geometry is in, the content program it runs and the weighted variants it may take in a model view,
    /// and the images its texture, environment map and material units mean.</summary>
    private static void FillDraw(VkBackend vk, int di, bool model, ExtenderLog log)
    {
        GuiVkState s = _s;
        ref GuiCapture.Draw d = ref GuiCapture.Draws[di];
        ref RustAlloyGuiDraw o = ref s.Draws[di];
        o = default;
        o.Prog = o.Front = o.Accum = RustHost.GuiNoProg;
        o.MapsAt = -1;
        uint flags = (d.Indexed ? RustHost.GuiIndexed : 0) | (d.Blend ? RustHost.GuiBlend : 0)
                   | (d.DepthTest ? RustHost.GuiDepthTest : 0) | (d.DepthWrite ? RustHost.GuiDepthWrite : 0)
                   | (d.Cull ? RustHost.GuiCull : 0) | (d.Arena ? RustHost.GuiArena : 0)
                   | (d.Content != 0 ? RustHost.GuiContent : 0) | (d.ModelCoverage ? RustHost.GuiModelCoverage : 0)
                   | (d.ModelClass == AlloyClass.Blended ? RustHost.GuiBlended : 0)
                   | (d.ModelClass == AlloyClass.Cutout ? RustHost.GuiCutout : 0);
        int recFlags = (uint)di < (uint)s.RecStageN ? (int)s.RecStage[di].Misc.X : 0;
        if (d.Arena)
        {
            // CX-120: a DB draw's geometry is the mesh arena's, so Vulkan binds that layout's buffers. Nothing
            // else changes: the record, the storage buffer and the per-rect viewport are the captured path's.
            if ((uint)d.ArenaFmt < MeshArena.Formats)
            {
                o.Layout = s.ArenaLayout[d.ArenaFmt];
                o.Vtx = MeshArena.VkVbo((MeshArena.Fmt)d.ArenaFmt);
                o.Idx = MeshArena.VkEbo;
            }
        }
        else if (d.Stream) { o.Layout = StreamLayout(vk, d.Format, d.Stride, log); o.Vtx = s.Vtx; o.Idx = s.Idx; }
        o.Count = d.Count;
        o.First = d.Indexed ? (int)(d.Offset / sizeof(ushort)) : (int)d.Offset;
        o.BaseVertex = d.BaseVertex;
        o.ConAt = d.ConAt;
        if (d.ConAt >= 0)
        {
            ref GuiCapture.ConDraw c = ref GuiCapture.Con.Draws[d.ConAt];
            o.Row = c.Row;
            o.Slots = c.Slots;
        }
        o.TexName = d.Tex;
        o.EnvName = d.EnvTex;
        o.Prim = d.Prim;
        o.Src = d.Src;
        o.Dst = d.Dst;
        o.ModelZ = d.ModelZ;
        o.Discard = AlloyClasses.Discard((int)d.ModelClass);
        GuiContent.VkPair? pair = d.Content == 0 ? null : ContentProgram(vk, d.Content, d.ConAt, log, d.Arena && model);
        if (pair != null)
        {
            o.Prog = pair.Id;
            if (pair.Twin != null) flags |= RustHost.GuiTwin;
        }
        if (HostedAlpha(in d))
        {
            int feat = GuiCapture.Con.Draws[d.ConAt].Feat;
            if (Issue.BlendedAlphaHost(true, feat) && ContentPrograms.HasDeferred(feat)
                && Issue.SplitsSolid(0, true, false, DrawRecipe.BlendSrcAlpha, DrawRecipe.BlendInvSrcAlpha))
                flags |= RustHost.GuiSplit;
        }
        if (model && SortedAlpha(in d) && CanAccumulate(vk, in d, pair, log, out GuiContent.VkPair? variants))
        {
            flags |= RustHost.GuiAccumOk;
            o.Front = variants!.Front;
            o.Accum = variants.Accum;
        }
        // the pass binds the stand-in where a draw samples through its bindless slot; the images are resolved
        // either way, as the draw may fall back to a program that samples them
        if ((recFlags & FlagBindlessTex) != 0) flags |= RustHost.GuiBindlessTex;
        if ((recFlags & FlagBindlessEnv) != 0) flags |= RustHost.GuiBindlessEnv;
        o.Tex = Texture(s, d.Tex);
        o.Env = Texture(s, d.EnvTex);
        if (d.Content != 0 && d.ConAt >= 0)
        {
            Room(ref s.Maps, s.MapN + RustHost.GuiMaps);
            o.MapsAt = s.MapN;
            for (int unit = 1; unit <= RustHost.GuiMaps; unit++) s.Maps[s.MapN++] = Map(s, in d, unit);
        }
        Vector4 colour = GuiCapture.Records[di].Colour;
        bool gamma = !PostChain.GammaOff();
        o.R = GuiContent.Lin(colour.X, gamma);
        o.G = GuiContent.Lin(colour.Y, gamma);
        o.B = GuiContent.Lin(colour.Z, gamma);
        o.A = colour.W;
        o.Flags = flags;
    }

    /// <summary>The Rust pass's frame: the screen this flush lands in, the buffers and stand-ins it binds, the
    /// flush-wide terms its programs read, and each model view's targets. False = the pass refused it (logged by Rust).</summary>
    private static bool BeginFrame(VkBackend vk, ImageId screen)
    {
        GuiVkState s = _s;
        float* bg = stackalloc float[4];
        for (int k = 0; k < RustHost.GuiMaxViews; k++)
        {
            ref RustAlloyGuiView t = ref s.ViewTerms[k];
            View v = s.Views[k < s.Views.Length ? k : 0];
            NuiModelDoll.ModelSlot? slot = k < s.Views.Length ? NuiModelDoll.OfTexture(v.Tex) : null;
            bg[0] = bg[1] = bg[2] = 0f;
            bg[3] = 1f;
            if (slot != null) NuiModelDoll.Background(slot, bg);
            t = k < s.Views.Length
                ? new RustAlloyGuiView
                {
                    Colour = v.Colour, Depth = v.Depth, Black = v.Black, White = v.White, W = v.W, H = v.H, Tex = v.Tex,
                    Closed = (byte)(slot == null ? 1 : 0), BgR = bg[0], BgG = bg[1], BgB = bg[2], BgA = bg[3],
                }
                : default;
        }
        var f = new RustAlloyGuiFrame
        {
            Screen = screen, Depth = s.Depth, W = s.W, H = s.H, Loose = s.Loose, LooseCap = (int)s.LooseCap, UniformAlign = vk.UniformAlign,
            Recs = s.Recs, ConRows = s.ConRows, ConBytes = s.ConSentN,
            StandIn = s.StandIn, MapStandIn = s.MapStandIn, StandInCube = s.StandInCube, Palette = s.Palette.Image,
            Linear = s.Linear, Nearest = s.Nearest,
            EngineBytes = AlloyRenderer.EngineBytes, BoneStart = GuiCapture.DrawN * (GuiCapture.RecFloats / 4),
            TimeOfDay = AlloyRenderer.TimeOfDay, CoverCut = CoverageLayer.Cut,
            A2c = Renderer.A2c.V, MaxSamples = vk.Caps.MaxSamples,
            Gamma = (byte)(PostChain.GammaOff() ? 0 : 1), Boot = (byte)(Renderer.ModelMaterials.Boot ? 1 : 0),
            Armed = (byte)(CoverageLayer.Armed ? 1 : 0), OrderFree = (byte)(OitPass.OrderFree ? 1 : 0),
            ScreenFmt = (byte)(vk.DescOf(screen, out ImageDesc sd) ? sd.Fmt : ViewFormat),
            WorldAlpha = (byte)(FrameGen.WorldAlpha(vk, screen) ? 1 : 0),
        };
        fixed (RustAlloyGuiView* views = s.ViewTerms)
        fixed (EngineBlockPacked* e = &AlloyRenderer.EngineBlockStaged())
            return RustHost.cxrs_alloy_gui_begin(vk.Handle, &f, views, (nuint)s.ViewTerms.Length, e) == RustHost.PassReady;
    }

    /// <summary>The engine's swallowed frame clear when this flush owes it, in its own clear colour and unscissored,
    /// ahead of everything the flush draws. False = there is no screen or depth to draw into, and the flush refuses.</summary>
    private static bool FrameClear(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        GuiVkState s = _s;
        ImageId screen = s.Into.IsNull ? vk.Screen() : s.Into;
        if (screen.IsNull || s.Depth.IsNull) return false;
        if (!s.ClearOwed) return true;
        s.ClearOwed = false;
        float[] c = ScreenOwner.ClearRgba;
        float* rgba = stackalloc float[4];
        rgba[0] = s.Black ? 0f : c[0];
        rgba[1] = s.Black ? 0f : c[1];
        rgba[2] = s.Black ? 0f : c[2];
        rgba[3] = s.Black ? 1f : c[3];
        RustAlloyGuiOut o;
        RustHost.cxrs_alloy_gui_clear(vk.Handle, rgba, &o);
        return Took(cl, in o, log);
    }

    /// <summary>Layers <paramref name="from"/>..<paramref name="to"/> recorded by the Rust pass into
    /// <paramref name="cl"/>, in capture order: one render pass per run of layers sharing a target, split again where a
    /// layer clears the depth, a model view's run solved, cut out at two samples and accumulated where it asks.
    /// False = the flush refuses.</summary>
    private static bool Record(VkBackend vk, CommandList cl, int from, int to, ExtenderLog log)
    {
        GuiVkState s = _s;
        ImageId screen = s.Into.IsNull ? vk.Screen() : s.Into;
        if (screen.IsNull || s.Depth.IsNull) return false;
        RustAlloyGuiOut o;
        fixed (RustAlloyGuiLayer* layers = s.Layers) o = RecordList(vk, layers, GuiCapture.LayerN, from, to);
        if (!Took(cl, in o, log)) return false;
        for (int li = from; li < to; li++)
        {
            ref RustAlloyGuiLayer l = ref s.Layers[li];
            if (l.View < 0) continue;
            if (l.Count > 0) NuiModelDoll.LayerDrawn(l.View, (o.Late >> l.View & 1) != 0);
            for (int di = l.First; di < l.First + l.Count; di++)
            {
                ref RustAlloyGuiDraw rd = ref s.Draws[di];
                GuiCapture.Draws[di].Weighted = (rd.Flags & RustHost.GuiWeighted) != 0;
                if (rd.Route != 0 && Renderer.ModelTrace.V) TraceModel(l.Target, in GuiCapture.Draws[di], rd.Route, log);
            }
        }
        return true;
    }

    /// <summary>Layers <paramref name="from"/>..<paramref name="to"/> of a list of <paramref name="n"/>, over this flush's draws, recorded by
    /// the Rust pass into the frame it was last begun on.</summary>
    private static RustAlloyGuiOut RecordList(VkBackend vk, RustAlloyGuiLayer* layers, int n, int from, int to)
    {
        GuiVkState s = _s;
        RustAlloyGuiOut o;
        fixed (RustAlloyGuiDraw* draws = s.Draws)
        fixed (RustAlloyGuiBind* maps = s.Maps)
        fixed (byte* recs = RecBytes())
        {
            var a = new RustAlloyGuiArrays
            {
                Layers = layers, LayerN = (nuint)n, Draws = draws, DrawN = (nuint)GuiCapture.DrawN,
                Maps = maps, MapN = (nuint)s.MapN, Recs = (float*)recs, RecN = (nuint)(GuiCapture.DrawN * GuiCapture.RecFloats),
            };
            RustHost.cxrs_alloy_gui_record(vk.Handle, &a, (uint)from, (uint)to, &o);
        }
        return o;
    }

    /// <summary>Each route a model-view content draw took this flush (the Rust pass's bits), said once per material,
    /// class and route, with the units whose texture did not load.</summary>
    private static void TraceModel(uint target, in GuiCapture.Draw d, byte routes, ExtenderLog log)
    {
        ref GuiCapture.ConDraw c = ref GuiCapture.Con.Draws[d.ConAt];
        bool alpha = ShaderFeatures.IsContent(c.Feat) && ContentPrograms.MayAlterAlpha(c.Feat);
        bool blended = d.ModelClass == AlloyClass.Blended;
        for (int bit = 0; bit < 7; bit++)
        {
            if ((routes & (1 << bit)) == 0) continue;
            var route = (ModelRoute)bit;
            var seen = _s.ModelRoutes;
            if (seen.Count >= 4096) seen.Clear();
            if (!seen.Add((target, DrawRecipe.IdOf(c.Recipe), d.Content, c.FailedUnits, d.ModelClass, alpha, route, OitPass.Mode))) continue;
            string world = !blended ? d.ModelClass.ToString() : OitPass.Mode == 0 ? "sorted"
                : Issue.SitsOitOut(alpha, DrawRecipe.Src(c.Recipe), DrawRecipe.Dst(c.Recipe)) ? "hosted" : "weighted eligible";
            string material = DrawRecipe.Mtr(c.Recipe)?.Name ?? "unnamed";
            log.Always($"ModelView target={target} material={material} {GuiContent.What(d.Content)} class={d.ModelClass} "
                     + $"altersAlpha={alpha} worldPolicy={world} preview={route} depthWrite={!d.Weighted && d.DepthWrite}");
            for (int unit = 1; unit <= GuiCapture.ConMapCount; unit++)
                if ((c.FailedUnits & (1 << unit)) != 0)
                    log.Always($"ModelView material={material} unit={unit} recipeTexture={DrawRecipe.TexName(c.Recipe, DrawRecipe.SlotOfUnit(unit))} load failed, slot disabled");
        }
    }

    // Keep the original draw indices for SSBO and bone lookups. Sort only the draws left outside weighted transparency.
    internal static bool HostedAlpha(in GuiCapture.Draw d)
        => d.Content != 0 && SortedAlpha(in d);

    private static bool SortedAlpha(in GuiCapture.Draw d)
        => d.Arena && (d.Content == 0 || d.ConAt >= 0) && d.ModelClass == AlloyClass.Blended
           && d.Blend && d.Src == EngineTokens.SRC_ALPHA && d.Dst == EngineTokens.ONE_MINUS_SRC_ALPHA;

    /// <summary>Model view slot <paramref name="tex"/>'s Vulkan targets at <paramref name="w"/> x
    /// <paramref name="h"/>, remade when the view or its size changed. The colour image stands in for the view's GL
    /// texture on both sides: Vulkan draws into it and a later panel samples it, and GL never reads it under this
    /// backend. The Rust pass lets the targets it made beside them go when it sees these change.</summary>
    private static View ViewOf(VkBackend vk, uint tex, int w, int h, ExtenderLog log)
    {
        GuiVkState s = _s;
        int k = NuiModelDoll.OfTexture(tex)?.Index ?? 0;
        View v = s.Views[(uint)k < (uint)s.Views.Length ? k : 0];
        if (v.Tex == tex && v.W == w && v.H == h)
        {
            // a still took the colour image away as its picture: the rest serves the next one
            if (v.Colour.IsNull && !v.Depth.IsNull) v.Colour = ViewColour(vk, w, h, $"vk gui model view {k}");
            if (!v.Colour.IsNull) return v;
        }
        vk.Destroy(v.Colour); vk.Destroy(v.Depth); vk.Destroy(v.Black); vk.Destroy(v.White);
        v.Tex = tex; v.W = w; v.H = h;
        v.Colour = ViewColour(vk, w, h, $"vk gui model view {k}");
        v.Depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, DepthFormat, w, h, 1, 1, 1, 1, ImageUse.DepthTarget | ImageUse.Sampled, $"vk gui model view {k} depth"));
        v.Black = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, ViewFormat, w, h, 1, 1, 1, 1,
                                               ImageUse.ColorTarget | ImageUse.Sampled, $"vk gui model view {k} over black"));
        v.White = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, ViewFormat, w, h, 1, 1, 1, 1,
                                               ImageUse.ColorTarget | ImageUse.Sampled, $"vk gui model view {k} over white"));
        if (v.Colour.IsNull || v.Depth.IsNull)
            log.Always($"GuiPassVk: the Vulkan model view target {w}x{h} for GL texture {tex} was REFUSED (logged above) -- that view is NOT DRAWN");
        else log.Info($"GuiPassVk: model view target {w}x{h} on texture {tex}: a Vulkan image of its own");
        return v;
    }

    private static ImageId ViewColour(VkBackend vk, int w, int h, string label)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, ViewFormat, w, h, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.Sampled | ImageUse.CopyDst, label));

    /// <summary>Stand-in pixels (<paramref name="w"/> x <paramref name="h"/> RGBA) into model view texture
    /// <paramref name="tex"/>'s colour image, which a panel samples until the doll draws over it. Device thread.</summary>
    internal static void ViewStandin(uint tex, uint[] px, int w, int h, ExtenderLog log)
    {
        if (AlloyDevice.Vulkan(log) is not VkBackend vk || px.Length != w * h) return;
        View v = ViewOf(vk, tex, w, h, log);
        if (v.Colour.IsNull) return;
        if (!vk.Upload(v.Colour, 0, 0, MemoryMarshal.AsBytes(px.AsSpan())))
            log.Always($"GuiPassVk: the stand-in for model view texture {tex} was REFUSED (logged above) -- it shows blank");
    }

    /// <summary>The Vulkan image standing in for model view texture <paramref name="tex"/>, a still's picture included; null id
    /// for any other name.</summary>
    private static ImageId ViewImage(int tex)
    {
        // GL names can be recycled across slots. Only the current owner may supply a preview.
        var owner = NuiModelDoll.OfTexture((uint)tex);
        if (owner == null) return StillImage((uint)tex);
        View v = _s.Views[owner.Index];
        return v.Tex == (uint)tex ? v.Colour : default;
    }
}
