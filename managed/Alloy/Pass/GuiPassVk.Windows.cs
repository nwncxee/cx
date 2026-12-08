using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;
using Vortice.ShaderCompiler;

namespace CX.Alloy;

internal static unsafe partial class GuiPassVk
{
    /// <summary>One of CX's window programs on Vulkan: <see cref="TextRig"/>'s GL text for one draw kind, and the
    /// locations of the loose terms its replay sets per command.</summary>
    private sealed class WinProg
    {
        public GuiVkProg P = null!;
        public int Proj = -1, Offset = -1, Occl = -1, Anchor = -1, Crop = -1, Rows = -1, Vp = -1, DepthK = -1, View = -1, Scene = -1, CircleClip = -1;
    }

    /// <summary>CX's window replay on the device: a program per kind (null until built, refused for the session when
    /// one did not), the UI vertex layout, and each layer's vertex buffer.</summary>
    private sealed class WinState
    {
        public readonly WinProg?[] Progs = new WinProg?[KindCount];
        public bool Tried, Ok;
        public VertexLayoutId Layout;
        public readonly BufferId[] Vtx = new BufferId[NowList + 1];
        public readonly long[] VtxCap = new long[NowList + 1];
        public readonly UiDrawList?[] List = new UiDrawList?[NowList + 1];
        public readonly ulong[] ListGen = new ulong[NowList + 1];
        public readonly int[] ListVertN = new int[NowList + 1];
    }

    private const int KindCount = (int)UiDrawKind.IconPlt + 1;

    /// <summary>The vertex buffer <see cref="ReplayNow"/>'s list takes, past every band's.</summary>
    private static readonly int NowList = UiHost.Layers.Length;

    /// <summary>A list drawn outside the GUI flush -- the loading screen's lines, the compile notice -- recorded over the
    /// screen and submitted at once, as GL's immediate replay draws it. False (said once) when the device is not on
    /// this thread or a flush is recording.</summary>
    internal static bool ReplayNow(UiDrawList l, ExtenderLog log)
        => TakeNow(log, out VkBackend? vk, out CommandList? cl) && Windows(vk!, cl!, l, NowList, log) && vk!.Submit(cl!);

    /// <summary>Every layer of CX's recorded windows over the screen at once: a frame whose GUI flush could not
    /// draw still shows them, as GL replays them in the engine's context.</summary>
    internal static bool ReplayLayersNow(ExtenderLog log)
    {
        if (!TakeNow(log, out VkBackend? vk, out CommandList? cl)) return false;
        foreach (UiLayer layer in UiHost.Layers) if (!Windows(vk!, cl!, layer, log)) return false;
        return vk!.Submit(cl!);
    }

    /// <summary>The immediate list, reset, outside any flush; false (said once) when the Vulkan GUI cannot take a draw now.</summary>
    private static bool TakeNow(ExtenderLog log, out VkBackend? vk, out CommandList? cl)
    {
        cl = null;
        vk = AlloyDevice.Vulkan(log);
        // before the first flush sizes the screen nothing is presented either (ScreenOwner says so)
        if (vk != null && !vk.HasScreen) return false;
        if (vk == null || !vk.OnOwnThread || _s.Busy || !Ensure(vk, default, log))
        {
            if (!_s.NowSaid)
            {
                _s.NowSaid = true;
                log.Always("GuiPassVk: an immediate UI draw (the loading screen's lines, the compile notice or CX's windows on "
                         + "a frame whose GUI flush failed) came while the Vulkan GUI could not take it -- that draw is NOT "
                         + "SHOWN; further ones are not said");
            }
            return false;
        }
        GuiVkState s = _s;
        s.Into = default;
        s.ArenaUsed = 0;
        cl = s.Now ??= new CommandList("vulkan ui now", 1 << 14, log);
        cl.Reset();
        return true;
    }

    /// <summary>The replay's blend, GL's <c>BlendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA)</c>, as a <see cref="Pipeline"/> key.</summary>
    private static readonly int WinBlend = 1 + (int)BlendFactor.SrcAlpha * 16 + (int)BlendFactor.OneMinusSrcAlpha;

    /// <summary>One command's loose terms, set as <see cref="TextRig"/>'s GL replay sets them.</summary>
    private readonly record struct WinFill(WinProg W, UiDrawList L, int Cmd, Matrix4x4 Ortho, bool Scene, Matrix4x4 Vp, Vector2 K) : IFill
    {
        public void Write()
        {
            ref UiCmd c = ref L.Cmds[Cmd];
            LooseBlock.Set(W.Proj, Ortho);
            LooseBlock.Set(W.Offset, [c.OffX, c.OffY]);
            LooseBlock.Set(W.Occl, [c.Wx, c.Wy, c.Wz, c.Occl ? c.Hidden : TextRig.NoSceneTest]);
            LooseBlock.Set(W.Anchor, [c.Ax, c.Ay]);
            LooseBlock.Set(W.CircleClip, [c.CircleX, c.CircleY, c.CircleClip ? c.CircleR : 0f, c.Alpha]);
            LooseBlock.Set(W.Scene, Scene ? 1 : 0);
            if (c.Kind == UiDrawKind.IconPlt)
            {
                LooseBlock.Set(W.Crop, [c.U1, c.V0]);
                LooseBlock.SetEach(W.Rows, L.Rows.AsSpan(c.RowsAt, TextRig.PltRows));
            }
            if (!Scene) return;
            LooseBlock.Set(W.Vp, Vp);
            LooseBlock.Set(W.DepthK, [K.X, K.Y]);
            LooseBlock.Set(W.View, [(float)L.ViewW, L.ViewH]);
        }
    }

    /// <summary>CX's windows of <paramref name="layer"/> over the whole screen, in a pass of their own after the
    /// layers before them: display space, depth off, one draw per recorded command with its scissor. False = the
    /// flush refuses (the arena is full); a layer with nothing recorded, or programs that did not build, draws nothing.</summary>
    private static bool Windows(VkBackend vk, CommandList cl, UiLayer layer, ExtenderLog log)
        => Windows(vk, cl, UiHostService.Windows(layer), (int)layer, log);

    /// <summary>List <paramref name="l"/> over the screen through vertex buffer <paramref name="li"/>.</summary>
    private static bool Windows(VkBackend vk, CommandList cl, UiDrawList l, int li, ExtenderLog log)
    {
        GuiVkState s = _s;
        ImageId screen = s.Into.IsNull ? vk.Screen() : s.Into;
        if (l.CmdN == 0 || l.ViewW <= 0 || l.ViewH <= 0 || screen.IsNull || !WinEnsure(vk, s.Win, log)) return true;
        BufferId prevBuf = s.Win.Vtx[li];
        if (!Grow(vk, ref s.Win.Vtx[li], ref s.Win.VtxCap[li], Math.Max((long)l.VertN * sizeof(float), 64), BufferUse.Vertex,
                  $"vk ui windows {li}", log)) return false;
        BufferId buf = s.Win.Vtx[li];
        if (buf != prevBuf || !ReferenceEquals(s.Win.List[li], l) || s.Win.ListGen[li] != l.VertsGen || s.Win.ListVertN[li] != l.VertN)
        {
            if (buf == prevBuf && ReferenceEquals(s.Win.List[li], l) && s.Win.ListVertN[li] == l.VertN
                && s.Win.ListGen[li] >= l.FrameBaseGen && !l.DirtyFull
                && (uint)l.DirtyStart < (uint)l.DirtyEnd && l.DirtyEnd <= l.VertN)
            {
                long byteOff = (long)l.DirtyStart * sizeof(float);
                cl.UpdateBuffer(buf, byteOff, System.Runtime.InteropServices.MemoryMarshal.AsBytes(
                    l.Verts.AsSpan(l.DirtyStart, l.DirtyEnd - l.DirtyStart)));
            }
            else
            {
                cl.UpdateBuffer(buf, 0, System.Runtime.InteropServices.MemoryMarshal.AsBytes(l.Verts.AsSpan(0, l.VertN)));
            }
            s.Win.List[li] = l;
            s.Win.ListGen[li] = l.VertsGen;
            s.Win.ListVertN[li] = l.VertN;
        }
        ImageId atlas = TextRig.VkAtlas(vk, out SamplerId atlasSampler);
        bool scene = UiScene.GetVk(out Matrix4x4 vp, out Vector2 k, out ImageId depth);
        Matrix4x4 ortho = TextRig.Ortho(l.ViewW, l.ViewH);
        var pass = new Pass();
        var b = new Bound();
        Open(cl, ref pass, ref b, screen, s.Depth, PresentTarget.Width, PresentTarget.Height, false, false);
        CommandList side = s.Side!;
        side.SetViewport(0, 0, l.ViewW, l.ViewH);
        side.SetDepthRange(0f, 1f);
        side.BindVertexBuffer(s.Win.Vtx[li]);
        Span<BufferBinding> ubo = stackalloc BufferBinding[1];
        Span<ImageBinding> img = stackalloc ImageBinding[4];
        bool hasPrev = false, hasScissor = false;
        UiCmd prev = default;
        int prevLoose = -1, psx = 0, psy = 0, psw = 0, psh = 0;
        for (int i = 0; i < l.CmdN; i++)
        {
            ref UiCmd c = ref l.Cmds[i];
            WinProg w = s.Win.Progs[(int)c.Kind]!;
            PipelineId pipe = Pipeline(w.P, s.Win.Layout, WinBlend, Topology.Triangles, log);
            if (pipe.IsNull) { s.Skipped++; continue; }
            bool sameKind = hasPrev && c.Kind == prev.Kind;
            bool sameFill = sameKind && SameWinFill(in prev, in c, l);
            int loose = sameFill ? prevLoose : Block(w.P, new WinFill(w, l, i, ortho, scene, vp, k), log);
            if (loose < 0) return false;
            // a pipeline bind re-asserts the pipeline's own depth and raster state, so a window's must follow it
            if (pipe != b.Pipe) { side.SetPipeline(pipe); side.SetDepthState(default); side.SetRasterState(default); b.Pipe = pipe; }
            int sx = c.Clip ? c.Cx : 0;
            int sy = c.Clip ? l.ViewH - (c.Cy + c.Ch) : 0;
            int sw = c.Clip ? Math.Max(c.Cw, 0) : l.ViewW;
            int sh = c.Clip ? Math.Max(c.Ch, 0) : l.ViewH;
            if (!hasScissor || sx != psx || sy != psy || sw != psw || sh != psh)
            {
                side.SetScissor(sx, sy, sw, sh);
                psx = sx; psy = sy; psw = sw; psh = sh;
                hasScissor = true;
            }
            bool sameTex = sameKind
                        && (c.Kind == UiDrawKind.Text || (c.Tex == prev.Tex && c.Sampler == prev.Sampler))
                        && (c.Kind != UiDrawKind.IconPlt || c.Pal == prev.Pal);
            if (!sameFill || !sameTex || loose != prevLoose)
            {
                int nt = 0;
                ubo[0] = new BufferBinding(UboSlots.Loose, s.Loose, loose, w.P.Block.Length);
                foreach (VkOpaque o in w.P.Opaques)
                {
                    if (o.Set != 0 || o.Kind != VkBindKind.Sampled || nt == img.Length) continue;
                    ImageBinding t = o.Name switch
                    {
                        "uTex" when c.Kind == UiDrawKind.Text => atlas.IsNull ? Texture(s, 0) : new ImageBinding(0, atlas, atlasSampler),
                        "uTex" => c.Sampler ? Texture(s, (int)c.Tex) with { Sampler = s.Linear } : Texture(s, (int)c.Tex),
                        "uPal" when c.Pal == Db.PltPalettes.Texture && !s.Palette.IsNull => new ImageBinding(0, s.Palette, s.Nearest),
                        "uPal" => Texture(s, (int)c.Pal),
                        "uDepth" when scene => new ImageBinding(0, depth, s.Nearest),
                        _ => new ImageBinding(0, s.StandIn, s.Nearest),
                    };
                    img[nt++] = t with { Slot = o.Binding };
                }
                VkBindTally.Count(VkBindBy.Gui);
                side.BindSet(0, new BindSet(ubo, default, img[..nt], default));
            }
            hasPrev = true;
            prev = c;
            prevLoose = loose;
            side.Draw(c.Count, 1, c.First, 0);
            s.Drawn++;
        }
        Close(cl, ref pass);
        return true;
    }

    /// <summary>True when two consecutive window commands produce byte-identical <see cref="WinFill"/> loose blocks.</summary>
    private static bool SameWinFill(in UiCmd a, in UiCmd b, UiDrawList l)
        => a.Alpha == b.Alpha && a.OffX == b.OffX && a.OffY == b.OffY
        && a.Wx == b.Wx && a.Wy == b.Wy && a.Wz == b.Wz
        && a.Ax == b.Ax && a.Ay == b.Ay
        && (a.Occl ? a.Hidden : TextRig.NoSceneTest) == (b.Occl ? b.Hidden : TextRig.NoSceneTest)
        && a.CircleClip == b.CircleClip && (!a.CircleClip || (a.CircleX == b.CircleX && a.CircleY == b.CircleY && a.CircleR == b.CircleR))
        && (a.Kind != UiDrawKind.IconPlt || (a.U1 == b.U1 && a.V0 == b.V0
            && l.Rows.AsSpan(a.RowsAt, TextRig.PltRows).SequenceEqual(l.Rows.AsSpan(b.RowsAt, TextRig.PltRows))));

    /// <summary>Under the loading hold: the window programs, and each one's pipeline into the screen's format, so the
    /// first windows past the hold build none; the rest wait for the next hold frame once the prewarm's budget since
    /// <paramref name="since"/> is spent. Nothing before the GUI's first flush has made its state.</summary>
    internal static void PrewarmWindows(VkBackend vk, long since, ExtenderLog log)
    {
        GuiVkState s = _s;
        Format f = vk.ScreenFormat;
        if (s.Dev != vk || f == Format.Unknown || !WinEnsure(vk, s.Win, log)) return;
        foreach (WinProg? w in s.Win.Progs)
        {
            if (AlloyRenderer.VkPrewarmSpent(since)) return;
            if (w != null) Pipeline(w.P, s.Win.Layout, WinBlend, Topology.Triangles, f, log);
        }
    }

    /// <summary>The window programs and the UI vertex layout (pos2, uv2, rgb3, alpha1), made on the first replay. A
    /// refusal is said once and CX's windows are NOT DRAWN on Vulkan for the session.</summary>
    private static bool WinEnsure(VkBackend vk, WinState w, ExtenderLog log)
    {
        if (w.Tried) return w.Ok;
        w.Tried = true;
        int stride = VertexBatch.Floats * sizeof(float);
        w.Layout = vk.CreateVertexLayout(new VertexLayoutDesc(
        [
            new(0, 2, VertexType.Float, 0), new(1, 2, VertexType.Float, 2 * sizeof(float)),
            new(2, 3, VertexType.Float, 4 * sizeof(float)), new(3, 1, VertexType.Float, 7 * sizeof(float)),
        ], stride, "ui windows"));
        var units = new System.Collections.Generic.Dictionary<string, uint>(StringComparer.Ordinal)
        {
            ["uTex"] = 0, ["uPal"] = 1, ["uDepth"] = TextureSlots.HiliteDepth,
        };
        string vs = Vk460(TextRig.VertexText);
        if (!w.Layout.IsNull)
        {
            var batch = new List<(string Source, string Name, ShaderKind Kind)>(KindCount * 2);
            for (int k = 0; k < KindCount; k++)
            {
                string label = $"{PipeFeatures.CxWindowProgram}{(UiDrawKind)k}";
                VkProgramText t = VkGlsl.Translate(vs, Vk460(TextRig.FragmentText((UiDrawKind)k)), units);
                if (t.Error != null) continue;
                batch.Add((VkBackend.Translate(t.Vs), $"vk {label} vs", ShaderKind.VertexShader));
                batch.Add((VkBackend.Translate(t.Fs), $"vk {label} fs", ShaderKind.FragmentShader));
            }
            VulkanToolchain.PrecompileBatch(CollectionsMarshal.AsSpan(batch));
        }
        for (int k = 0; k < KindCount && !w.Layout.IsNull; k++)
        {
            var wp = new WinProg();
            wp.P = GuiVkProg.Build(vk, vs, Vk460(TextRig.FragmentText((UiDrawKind)k)), units, $"{PipeFeatures.CxWindowProgram}{(UiDrawKind)k}", p =>
            {
                wp.Proj = p.Loc("uProj"); wp.Offset = p.Loc("uOffset"); wp.Occl = p.Loc("uOccl");
                wp.Anchor = p.Loc("uAnchor"); wp.Crop = p.Loc("uCrop"); wp.Rows = p.Loc("uRows"); wp.Vp = p.Loc("uVp");
                wp.DepthK = p.Loc("uDepthK"); wp.View = p.Loc("uView"); wp.Scene = p.Loc("uScene"); wp.CircleClip = p.Loc("uCircleClip");
            }, log)!;
            if (wp.P == null) break;
            w.Progs[k] = wp;
        }
        w.Ok = !w.Layout.IsNull && Array.TrueForAll(w.Progs, p => p != null);
        log.Always(w.Ok ? $"GuiPassVk: CX's windows draw on Vulkan ({KindCount} programs)"
                        : "GuiPassVk: a CX window program or the UI vertex layout was REFUSED (logged above) -- CX's own windows "
                          + "(chat, panels, nameplates) are NOT DRAWN on Vulkan for the session");
        return w.Ok;
    }

    /// <summary>The replay's GL 3.3 text at the version the Vulkan translation targets. The newline is part of the
    /// match, so the line goes as a line and <see cref="VkGlsl.Version"/> arrives whole.</summary>
    private static string Vk460(string glsl) => glsl.Replace("#version 330 core\n", VkGlsl.Version, StringComparison.Ordinal);
}
