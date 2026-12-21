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
    /// <summary>What the recorded run has bound since its render pass began, so a draw re-records only what changed.</summary>
    private struct Bound
    {
        public PipelineId Pipe;
        public GuiVkProg? Prog;
        public BufferId Vtx, Idx;
        public DepthState Depth;
        public RasterState Raster;
        public int Loose, Tex, EnvTex, ConAt;
        public bool StateSet;
    }

    /// <summary>The render pass being recorded: which image pair it writes and at what size, and whether a draw has
    /// gone into it (a pass with none is dropped rather than submitted empty).</summary>
    private struct Pass
    {
        public bool Open;
        public ImageId Colour, Depth, Reveal;
        public int W, H;
    }

    /// <summary>The GUI's buffers sized and filled for this flush: the records and bone palettes in one storage
    /// buffer, the stream vertices and indices in their own. False (logged) when the device refused one.</summary>
    private static bool Stage(VkBackend vk, ExtenderLog log)
    {
        GuiVkState s = _s;
        long rec = (long)GuiCapture.DrawN * GuiCapture.RecFloats * sizeof(float);
        long bones = (long)GuiCapture.SkinN * GuiCapture.BoneFloats * sizeof(float);
        long looseNeed = Math.Min(LooseMax, Math.Max(LooseInit, Math.Max((long)s.ArenaNeed, (long)(GuiCapture.Con.N + GuiCapture.LayerN + 4) * 512)));
        // the whole-word lengths the uploads below write, not the staged counts: a recorded update is words
        bool ok = Grow(vk, ref s.Recs, ref s.RecCap, Math.Max(rec + bones, 64), BufferUse.Storage, "vk gui records", log)
            && Grow(vk, ref s.Vtx, ref s.VtxCap, Math.Max(VtxBytes, 64), BufferUse.Vertex, "vk gui stream vertices", log)
            && Grow(vk, ref s.Idx, ref s.IdxCap, Math.Max(IdxBytes, 64), BufferUse.Index, "vk gui stream indices", log)
            && Grow(vk, ref s.Loose, ref s.LooseCap, looseNeed, BufferUse.Uniform, "vk gui loose arena", log);
        if (ok && s.Arena.Length < s.LooseCap) s.Arena = new byte[(int)s.LooseCap];
        return ok;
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
        if (rec > 0)
        {
            ReadOnlySpan<byte> recBytes = s.RecStageN == GuiCapture.DrawN
                ? MemoryMarshal.AsBytes(s.RecStage.AsSpan(0, GuiCapture.DrawN))
                : MemoryMarshal.AsBytes(GuiCapture.Records.AsSpan(0, GuiCapture.DrawN));
            cl.UpdateBuffer(s.Recs, 0, recBytes);
        }
        if (bones > 0) cl.UpdateBuffer(s.Recs, rec, MemoryMarshal.AsBytes(GuiCapture.Bones.AsSpan(0, GuiCapture.SkinN)));
        if (GuiCapture.VtxN > 0) cl.UpdateBuffer(s.Vtx, 0, GuiCapture.Vtx.AsSpan(0, VtxBytes));
        if (GuiCapture.IdxN > 0) cl.UpdateBuffer(s.Idx, 0, MemoryMarshal.AsBytes(GuiCapture.Idx.AsSpan(0, IdxBytes / sizeof(ushort))));
        if (GuiCapture.Con.N > 0 && s.Dev != null) ContentRows(s.Dev, cl, log);
    }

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
        if (NuiModelDoll.OfTexture((uint)tex) != null || !TextAtlas.VkImage(tex).IsNull) return 0;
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

    /// <summary>The engine's swallowed frame clear when this flush owes it, in its own clear colour and unscissored,
    /// ahead of everything the flush draws. False = there is no screen or depth to draw into, and the flush refuses.</summary>
    private static bool FrameClear(VkBackend vk, CommandList cl)
    {
        GuiVkState s = _s;
        ImageId screen = s.Into.IsNull ? vk.Screen() : s.Into;
        if (screen.IsNull || s.Depth.IsNull) return false;
        if (!s.ClearOwed) return true;
        s.ClearOwed = false;
        float[] c = ScreenOwner.ClearRgba;
        var pass = new Pass();
        var b = new Bound();
        Open(cl, ref pass, ref b, screen, s.Depth, s.W, s.H, true, true, s.Black ? Zero : new Vector4(c[0], c[1], c[2], c[3]));
        Close(cl, ref pass);
        return true;
    }

    /// <summary>Layers <paramref name="from"/>..<paramref name="to"/> recorded into <paramref name="cl"/>, in capture
    /// order: one render pass per run of layers sharing a target, split again where a layer clears the depth. The
    /// model-view solve draws its run twice into scratch images and resolves. False = the flush refuses.</summary>
    private static bool Record(VkBackend vk, CommandList cl, int from, int to, ExtenderLog log)
    {
        GuiVkState s = _s;
        ImageId screen = s.Into.IsNull ? vk.Screen() : s.Into;
        if (screen.IsNull || s.Depth.IsNull) return false;
        var pass = new Pass();
        var b = new Bound();
        bool gamma = !PostChain.GammaOff();
        // No target yet, which 0 does NOT mean here: 0 is the screen, so the first layer must open its pass. GL
        // binds the base framebuffer before the loop instead, which is why its own latch starts at 0.
        uint curTarget = uint.MaxValue;
        bool released = false;
        int li = from, solve = 0, runStart = 0, runEnd = 0;
        while (li < to || solve != 0)
        {
            if (solve != 0 && li == runEnd)
            {
                ref GuiCapture.Layer last = ref GuiCapture.Layers[runStart];
                View v = ViewOf(vk, curTarget, last.W, last.H, log);
                if (solve == 1)
                {
                    solve = 2; li = runStart;
                    Open(cl, ref pass, ref b, v.White, v.Depth, last.W, last.H, true, true, One);
                    v.Solved = true;
                }
                else
                {
                    solve = 0;
                    Open(cl, ref pass, ref b, v.Colour, v.Depth, last.W, last.H, true, true, Background(curTarget));
                    v.Drawn = true;
                    Resolve(cl, ref pass, ref b, v, last.W, last.H, curTarget, log);
                    curTarget = uint.MaxValue;
                    if (li >= to) break;
                }
                continue;
            }
            ref GuiCapture.Layer l = ref GuiCapture.Layers[li++];
            bool reopen = l.Clear;
            if (l.Target != curTarget)
            {
                curTarget = l.Target;
                NuiModelDoll.ModelSlot? owner = NuiModelDoll.OfTexture(curTarget);
                // A released view's texture may be a reused GL name: draw nothing into it.
                released = curTarget != 0 && owner == null;
                if (released) continue;
                if (curTarget != 0)
                {
                    View v = ViewOf(vk, curTarget, l.W, l.H, log);
                    if (v.Colour.IsNull) { released = true; continue; }
                    bool wanted = s.Solve != null && GuiModelSolve.Wanted(li - 1, to, owner, out runEnd);
                    if (wanted)
                    {
                        solve = 1; runStart = li - 1;
                        Open(cl, ref pass, ref b, v.Black, v.Depth, l.W, l.H, true, true, Zero);
                    }
                    else
                    {
                        Open(cl, ref pass, ref b, v.Colour, v.Depth, l.W, l.H, true, true, Background(curTarget));
                        v.Drawn = true;
                    }
                }
                // A screen pass clears the depth only where the layer asks, as GL's loop does; a model view's own
                // depth is cleared with its colour above.
                else Open(cl, ref pass, ref b, screen, s.Depth, s.W, s.H, l.Clear, false);
                reopen = false;
            }
            else if (released) continue;
            // The run's depth clear rides on its FIRST view, drawn or not: skipped with an empty layer, it left last
            // flush's text quads (0.001 nearer) in the buffer, and everything behind them failed there.
            if (reopen) Open(cl, ref pass, ref b, pass.Colour, pass.Depth, pass.W, pass.H, true, false);
            if (l.Count == 0 || l.W <= 0 || l.H <= 0) continue;
            CommandList side = s.Side!;
            side.SetViewport(l.X, l.Y, l.W, l.H);
            side.SetScissor(l.SX, l.SY, l.SW, l.SH);
            side.SetDepthRange(l.Near, l.Far);
            bool cw = curTarget != 0;
            if (cw && Renderer.ModelMaterials.Boot)
            {
                if (!ModelLayer(vk, cl, ref pass, ref b, in l, gamma, log)) return false;
            }
            else if (!Draws(vk, side, ref b, in l, cw, gamma, log)) return false;
        }
        Close(cl, ref pass);
        return true;
    }

    /// <summary>The clear colours a model-view pass takes: the solve's black and white passes, and the server's
    /// background for a single-pass view.</summary>
    private static readonly Vector4 Zero = new(0f, 0f, 0f, 1f), One = new(1f, 1f, 1f, 1f);

    /// <summary>The background colour the slot drawing into <paramref name="tex"/> names, opaque black for none.</summary>
    private static Vector4 Background(uint tex)
    {
        NuiModelDoll.ModelSlot? slot = NuiModelDoll.OfTexture(tex);
        if (slot == null) return Zero;
        float* c = stackalloc float[4];
        NuiModelDoll.Background(slot, c);
        return new Vector4(c[0], c[1], c[2], c[3]);
    }

    /// <summary>Close whatever pass is open and begin one over <paramref name="colour"/> and
    /// <paramref name="depth"/>. The draws recorded aside go in when it closes, so the loose arena they read is
    /// uploaded ahead of them.</summary>
    private static void Open(CommandList cl, ref Pass pass, ref Bound b, ImageId colour, ImageId depth, int w, int h,
                             bool clearDepth, bool clearColour, Vector4 clear = default)
    {
        Close(cl, ref pass);
        GuiVkState s = _s;
        pass = new Pass { Open = true, Colour = colour, Depth = depth, W = w, H = h };
        s.Fmt = s.Dev is { } vk && vk.DescOf(colour, out ImageDesc cd) ? cd.Fmt : ViewFormat;
        s.Side!.Reset();
        s.Arena0 = s.ArenaUsed;
        b = new Bound();
        s.ClearDepth = clearDepth;
        s.ClearColour = clearColour;
        s.Clear = clear;
    }

    /// <summary>Every image this flush has drawn into that the pass about to begin may sample -- a model view's own
    /// texture, and the solve's two scratches -- handed over before it, where the backend can place the barrier. The
    /// panel that shows a doll need not be the pass's first draw.</summary>
    private static void Readable(CommandList cl, GuiVkState s, ImageId colour)
    {
        Span<ImageId> read = stackalloc ImageId[NuiModelDoll.MaxViews * 3];
        int n = 0;
        foreach (View v in s.Views)
        {
            if (v.Drawn && v.Colour != colour && !v.Colour.IsNull) read[n++] = v.Colour;
            if (!v.Solved) continue;
            if (v.Black != colour && !v.Black.IsNull) read[n++] = v.Black;
            if (v.White != colour && !v.White.IsNull) read[n++] = v.White;
        }
        if (n > 0) cl.ReadImages(read[..n]);
    }

    /// <summary>The open pass: the arena bytes its binds gathered, uploaded ahead of it, then the pass and its draws.
    /// A pass whose attachments only wanted clearing still begins, so the clears happen.</summary>
    private static void Close(CommandList cl, ref Pass pass)
    {
        if (!pass.Open) return;
        GuiVkState s = _s;
        int len = (s.ArenaUsed - s.Arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(s.Loose, s.Arena0, s.Arena.AsSpan(s.Arena0, Math.Min(len, s.Arena.Length - s.Arena0)));
        Span<ColorAttachment> colors = stackalloc ColorAttachment[2];
        Vector4 clear = s.ClearColour ? s.Clear : default;
        colors[0] = new ColorAttachment(pass.Colour, 0, 0, s.ClearColour ? LoadOp.Clear : LoadOp.Load, StoreOp.Store, clear);
        var d = new DepthAttachment(pass.Depth, 0, 0, s.ClearDepth ? LoadOp.Clear : LoadOp.Load, StoreOp.Store, GlDepth.Clear);
        Readable(cl, s, pass.Colour);
        if (!pass.Reveal.IsNull)
            colors[1] = new ColorAttachment(pass.Reveal, 0, 0, LoadOp.Clear, StoreOp.Store, One);
        cl.BeginRenderPass(new RenderPassDesc(colors[..(pass.Reveal.IsNull ? 1 : 2)], d));
        cl.Append(s.Side!);
        cl.EndRenderPass();
        pass.Open = false;
    }

    // Keep the original draw indices for SSBO and bone lookups. Sort only the draws left outside weighted transparency.
    internal static bool HostedAlpha(in GuiCapture.Draw d)
        => d.Content != 0 && SortedAlpha(in d);

    private static bool SortedAlpha(in GuiCapture.Draw d)
        => d.Arena && (d.Content == 0 || d.ConAt >= 0) && d.ModelClass == AlloyClass.Blended
           && d.Blend && d.Src == EngineTokens.SRC_ALPHA && d.Dst == EngineTokens.ONE_MINUS_SRC_ALPHA;

    private static int AlphaOrder(VkBackend vk, View v, in GuiCapture.Layer l, ExtenderLog log, out bool weighted)
    {
        weighted = false;
        int[] order = GuiCapture.ModelOrder;
        int count = 0;
        for (int i = l.First; i < l.First + l.Count; i++)
        {
            ref var d = ref GuiCapture.Draws[i];
            d.Weighted = false;
            if (!SortedAlpha(in d)) continue;
            if (CanAccumulate(vk, v, in d, log))
            {
                d.Weighted = weighted = true;
                continue;
            }
            int j = count++;
            float z = GuiCapture.Draws[i].ModelZ;
            while (j > 0 && GuiCapture.Draws[order[j - 1]].ModelZ > z)
            {
                order[j] = order[j - 1];
                j--;
            }
            order[j] = i;
        }
        return count;
    }

    /// <summary>One layer's draws, in capture order followed by its hosted alpha draws: a stream draw out of the GUI's own buffers and a database part
    /// out of the mesh arena's, each through Alloy's GUI program or the content program its material names.</summary>
    private static bool Draws(VkBackend vk, CommandList side, ref Bound b, in GuiCapture.Layer l, bool cw, bool gamma, ExtenderLog log,
                              ModelPhase phase = ModelPhase.Base, int count = 0, int samples = 1)
    {
        GuiVkState s = _s;
        bool model = l.Target != 0 && NuiModelDoll.OfTexture(l.Target) != null && Renderer.ModelMaterials.Boot;
        bool covering = phase == ModelPhase.Coverage;
        bool late = phase == ModelPhase.Hosted;
        bool weighted = phase is ModelPhase.Front or ModelPhase.Accumulate;
        for (int i = 0; i < (late ? count : l.Count); i++)
        {
            int di = late ? GuiCapture.ModelOrder[i] : l.First + i;
            ref GuiCapture.Draw d = ref GuiCapture.Draws[di];
            if (model && d.Weighted != weighted) continue;
            if (samples > 1 && IsCoverage(in d) != covering) continue;
            float solid = 0f;
            if (model && !weighted && !late && d.Content == 0 && SortedAlpha(in d)) continue;
            if (model && !weighted && HostedAlpha(in d))
            {
                int feat = GuiCapture.Con.Draws[d.ConAt].Feat;
                bool split = Issue.BlendedAlphaHost(true, feat) && ContentPrograms.HasDeferred(feat)
                    && Issue.SplitsSolid(0, true, false, DrawRecipe.BlendSrcAlpha, DrawRecipe.BlendInvSrcAlpha);
                if (!late && !split) continue;
                if (split) solid = late ? -AlloyClasses.SolidCut : AlloyClasses.SolidCut;
            }
            VertexLayoutId layout;
            BufferId vtx, idx;
            if (d.Arena)
            {
                // CX-120: a DB draw's geometry is the mesh arena's, so Vulkan binds that layout's buffers. Nothing
                // else changes: the record, the storage buffer and the per-rect viewport are the captured path's.
                int fmt = d.ArenaFmt;
                if ((uint)fmt >= MeshArena.Formats) { s.NoLayout++; continue; }
                layout = s.ArenaLayout[fmt];
                vtx = MeshArena.VkVbo((MeshArena.Fmt)fmt);
                idx = MeshArena.VkEbo;
            }
            else if (d.Stream) { layout = StreamLayout(vk, d.Format, d.Stride, log); vtx = s.Vtx; idx = s.Idx; }
            else { s.NoLayout++; continue; }
            if (layout.IsNull || vtx.IsNull || (d.Indexed && idx.IsNull)) { s.NoLayout++; continue; }
            if (Topo(d.Prim, log) is not { } topo) { s.Skipped++; continue; }
            if (Blend(in d, log) is not { } blend) { s.Skipped++; continue; }
            GuiContent.VkPair? content = d.Content == 0 ? null : ContentProgram(vk, d.Content, d.ConAt, log, d.Arena && model);
            // a twin with no terms for this draw or no table to read takes the baked texel
            if (content?.Twin != null && (d.ConAt < 0 || s.ConRows.IsNull)) content = null;
            if (solid != 0f && content?.Twin == null)
            {
                if (!late) continue;
                solid = 0f;
            }
            var capturedBlend = blend;
            float cut = covering ? CoverageLayer.Cut : model && d.Arena ? AlloyClasses.Discard((int)d.ModelClass) : -1f;
            if (covering || solid > 0f || (model && d.Arena && content?.Twin != null && d.ModelClass == AlloyClass.Cutout)) blend = 0;
            GuiVkProg prog = content?.Program ?? s.Prog!;
            if (weighted)
            {
                prog = (phase == ModelPhase.Front ? prog.Front : prog.Accum)!;
                blend = 0;
            }
            PipelineId pipe = covering
                ? Pipeline(prog, layout, 0, topo, Format.Rgba16F, log, samples, true)
                : Pipeline(prog, layout, blend, topo, log);
            if (pipe.IsNull && model && content != null && !weighted && !covering)
            {
                if (solid > 0f) continue;
                content = null;
                prog = s.Prog!;
                pipe = Pipeline(prog, layout, capturedBlend, topo, log);
            }
            if (pipe.IsNull) { s.Skipped++; continue; }
            int loose = content != null ? ContentBlock(content, prog, cut, solid, di, l.W, l.H, gamma, log)
                : weighted ? Block(prog, new GuiFill(prog.ModelTerms!.BoneStart, prog.ModelTerms.Gamma, gamma), log)
                : GuiBlock(prog, gamma, log);
            if (loose < 0) return false;
            if (pipe != b.Pipe) { side.SetPipeline(pipe); b.Pipe = pipe; b.StateSet = false; }
            bool write = phase == ModelPhase.Front || (phase != ModelPhase.Accumulate && d.DepthWrite);
            var depth = new DepthState(d.DepthTest, write, GlDepth.NearerOrEqual);
            var raster = new RasterState(d.Cull ? CullMode.Back : CullMode.None, cw);
            if (!b.StateSet || depth != b.Depth) { side.SetDepthState(depth); b.Depth = depth; }
            if (!b.StateSet || raster != b.Raster) { side.SetRasterState(raster); b.Raster = raster; }
            b.StateSet = true;
            if (vtx != b.Vtx) { side.BindVertexBuffer(vtx); b.Vtx = vtx; }
            if (d.Indexed && idx != b.Idx) { side.BindIndexBuffer(idx, IndexType.U16, 0); b.Idx = idx; }
            bool usesBindless = content == null || content.Twin != null;
            int flags = (uint)di < (uint)s.RecStageN ? (int)s.RecStage[di].Misc.X : 0;
            bool bindlessTex = usesBindless && (flags & FlagBindlessTex) != 0;
            bool bindlessEnv = usesBindless && (flags & FlagBindlessEnv) != 0;
            int texKey = bindlessTex ? b.Tex : d.Tex;
            int envKey = bindlessEnv ? b.EnvTex : d.EnvTex;
            if (b.Prog != prog || b.Loose != loose || b.Tex != texKey || b.EnvTex != envKey || b.ConAt != d.ConAt)
            {
                BindSet(side, prog, loose, in d, bindlessTex, bindlessEnv);
                b.Prog = prog;
                b.Loose = loose;
                b.Tex = bindlessTex ? -1 : d.Tex;
                b.EnvTex = bindlessEnv ? -1 : d.EnvTex;
                b.ConAt = d.ConAt;
            }
            if (d.Indexed) side.DrawIndexed(d.Count, 1, (int)(d.Offset / sizeof(ushort)), d.BaseVertex, di);
            else side.Draw(d.Count, 1, (int)d.Offset, di);
            if (phase != ModelPhase.Front && model && d.Arena && d.Content != 0 && d.ConAt >= 0 && Renderer.ModelTrace.V)
                TraceModel(l.Target, in d, content, solid, covering, log);
            s.Drawn++;
        }
        return true;
    }

    private static void TraceModel(uint target, in GuiCapture.Draw d, GuiContent.VkPair? pair, float solid, bool covering, ExtenderLog log)
    {
        ref GuiCapture.ConDraw c = ref GuiCapture.Con.Draws[d.ConAt];
        bool alpha = ShaderFeatures.IsContent(c.Feat) && ContentPrograms.MayAlterAlpha(c.Feat);
        bool blended = d.ModelClass == AlloyClass.Blended;
        ModelRoute route = pair == null ? ModelRoute.Fallback : covering ? ModelRoute.Coverage : d.Weighted ? ModelRoute.Weighted
            : solid > 0 ? ModelRoute.Solid : solid < 0 ? ModelRoute.Fringe
            : HostedAlpha(in d) ? ModelRoute.Sorted : ModelRoute.Captured;
        var seen = _s.ModelRoutes;
        if (seen.Count >= 4096) seen.Clear();
        if (!seen.Add((target, c.Recipe, DrawRecipe.Gen(c.Recipe), d.Content, c.FailedUnits, d.ModelClass, alpha, route, OitPass.Mode))) return;
        string world = !blended ? d.ModelClass.ToString() : OitPass.Mode == 0 ? "sorted"
            : Issue.SitsOitOut(alpha, DrawRecipe.Src(c.Recipe), DrawRecipe.Dst(c.Recipe)) ? "hosted" : "weighted eligible";
        string material = DrawRecipe.Mtr(c.Recipe)?.Name ?? "unnamed";
        log.Always($"ModelView target={target} material={material} {GuiContent.What(d.Content)} class={d.ModelClass} "
                 + $"altersAlpha={alpha} worldPolicy={world} preview={route} depthWrite={!d.Weighted && d.DepthWrite}");
        for (int unit = 1; unit <= GuiCapture.ConMapCount; unit++)
            if ((c.FailedUnits & (1 << unit)) != 0)
                log.Always($"ModelView material={material} unit={unit} recipeTexture={DrawRecipe.TexName(c.Recipe, DrawRecipe.SlotOfUnit(unit))} load failed, slot disabled");
    }

    /// <summary>The solved model view into the pass open over the view's own texture: the same full-screen draw GL
    /// makes, reading the two scratch images.</summary>
    private static void Resolve(CommandList cl, ref Pass pass, ref Bound b, View v, int w, int h, uint tex, ExtenderLog log)
    {
        GuiVkState s = _s;
        if (s.Solve == null) return;
        if (!s.SolveSaid)
        {
            s.SolveSaid = true;
            log.Always($"GuiPassVk: a model view with translucent draws is solved over black and white ({w}x{h})");
        }
        Vector4 bg = Background(tex);
        int loose = Block(s.Solve, new SolveFill(s.SolveBg, bg), log);
        if (loose < 0) return;
        PipelineId pipe = Pipeline(s.Solve, default, 0, Topology.Triangles, log);
        if (pipe.IsNull) return;
        CommandList side = s.Side!;
        side.SetPipeline(pipe);
        side.SetViewport(0, 0, w, h);
        side.SetScissor(0, 0, w, h);
        side.SetDepthRange(0f, 1f);
        side.SetDepthState(default);
        side.SetRasterState(default);
        ReadOnlySpan<BufferBinding> ubo = [new(UboSlots.Loose, s.Loose, loose, s.Solve.Block.Length)];
        ReadOnlySpan<ImageBinding> tex2 = [new(0, v.Black, s.Linear), new(1, v.White, s.Linear)];
        VkBindTally.Count(VkBindBy.Gui);
        side.BindSet(0, new BindSet(ubo, default, tex2, default));
        side.Draw(3);
        b = new Bound();
    }

    /// <summary>Model view slot <paramref name="tex"/>'s Vulkan targets at <paramref name="w"/> x
    /// <paramref name="h"/>, remade when the view or its size changed. The colour image stands in for the view's GL
    /// texture on both sides: Vulkan draws into it and a later panel samples it, and GL never reads it under this
    /// backend.</summary>
    private static View ViewOf(VkBackend vk, uint tex, int w, int h, ExtenderLog log)
    {
        GuiVkState s = _s;
        int k = NuiModelDoll.OfTexture(tex)?.Index ?? 0;
        View v = s.Views[(uint)k < (uint)s.Views.Length ? k : 0];
        if (v.Tex == tex && v.W == w && v.H == h && !v.Colour.IsNull) return v;
        vk.Destroy(v.Colour); vk.Destroy(v.Depth); vk.Destroy(v.Black); vk.Destroy(v.White);
        ReleaseWeighted(vk, v);
        ReleaseCoverage(vk, v);
        v.Tex = tex; v.W = w; v.H = h;
        v.Colour = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, ViewFormat, w, h, 1, 1, 1, 1,
                                                ImageUse.ColorTarget | ImageUse.Sampled | ImageUse.CopyDst, $"vk gui model view {k}"));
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

    /// <summary>Stand-in pixels (<paramref name="w"/> x <paramref name="h"/> RGBA) into model view texture
    /// <paramref name="tex"/>'s colour image, which a panel samples until the doll draws over it. Device thread.</summary>
    internal static void ViewStandin(uint tex, uint[] px, int w, int h, ExtenderLog log)
    {
        if (AlloyDevice.Vulkan(log) is not VkBackend vk || px.Length != w * h) return;
        View v = ViewOf(vk, tex, w, h, log);
        if (v.Colour.IsNull) return;
        if (!vk.Upload(v.Colour, 0, 0, System.Runtime.InteropServices.MemoryMarshal.AsBytes(px.AsSpan())))
            log.Always($"GuiPassVk: the stand-in for model view texture {tex} was REFUSED (logged above) -- it shows blank");
    }

    /// <summary>The Vulkan image standing in for model view texture <paramref name="tex"/>, null id for any other
    /// name.</summary>
    private static ImageId ViewImage(int tex)
    {
        // GL names can be recycled across slots. Only the current owner may supply a preview.
        var owner = NuiModelDoll.OfTexture((uint)tex);
        if (owner == null) return default;
        View v = _s.Views[owner.Index];
        return v.Tex == (uint)tex ? v.Colour : default;
    }
}
