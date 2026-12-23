using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;

namespace CX.Alloy;

internal static unsafe partial class GuiPassVk
{
    /// <summary>CX's window replay on the device: how many of the window programs the Rust pass holds (refused for
    /// the session when one did not build), the UI vertex layout, and each layer's vertex buffer.</summary>
    private sealed class WinState
    {
        public int Loaded;
        public bool Tried, Ok;
        public VertexLayoutId Layout;
        public readonly BufferId[] Vtx = new BufferId[NowList + 1];
        public readonly long[] VtxCap = new long[NowList + 1];
        public readonly UiDrawList?[] List = new UiDrawList?[NowList + 1];
        public readonly ulong[] ListGen = new ulong[NowList + 1];
        public readonly int[] ListVertN = new int[NowList + 1];
    }

    internal const int KindCount = (int)UiDrawKind.IconPlt + 1;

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

    /// <summary>The immediate list, reset, outside any flush, with the Rust pass begun over the screen; false (said
    /// once) when the Vulkan GUI cannot take a draw now.</summary>
    private static bool TakeNow(ExtenderLog log, out VkBackend? vk, out CommandList? cl)
    {
        cl = null;
        vk = AlloyDevice.Vulkan(log);
        // before the first flush sizes the screen nothing is presented either (ScreenOwner says so)
        if (vk != null && !vk.HasScreen) return false;
        bool ok = vk != null && vk.OnOwnThread && !_s.Busy && Ensure(vk, default, log);
        if (ok)
        {
            GuiVkState g = _s;
            // a replay before any flush made the loose arena makes it now
            ok = (!g.Loose.IsNull || Grow(vk!, ref g.Loose, ref g.LooseCap, LooseInit, BufferUse.Uniform, "vk gui loose arena", log))
                 && BeginFrame(vk!, vk!.Screen());
        }
        if (!ok)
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
        cl = s.Now ??= new CommandList("vulkan ui now", 1 << 14, log);
        cl.Reset();
        return true;
    }

    /// <summary>CX's windows of <paramref name="layer"/> over the whole screen, in a pass of their own after the
    /// layers before them: display space, depth off, one draw per recorded command with its scissor. False = the
    /// flush refuses (the arena is full); a layer with nothing recorded, or programs that did not build, draws nothing.</summary>
    private static bool Windows(VkBackend vk, CommandList cl, UiLayer layer, ExtenderLog log)
        => Windows(vk, cl, UiHostService.Windows(layer), (int)layer, log);

    /// <summary>List <paramref name="l"/> over the screen through vertex buffer <paramref name="li"/>: its vertices
    /// sent when they moved, each command's textures resolved, and the list recorded by the Rust pass in one call.</summary>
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
                cl.UpdateBuffer(buf, byteOff, MemoryMarshal.AsBytes(l.Verts.AsSpan(l.DirtyStart, l.DirtyEnd - l.DirtyStart)));
            }
            else
            {
                cl.UpdateBuffer(buf, 0, MemoryMarshal.AsBytes(l.Verts.AsSpan(0, l.VertN)));
            }
            s.Win.List[li] = l;
            s.Win.ListGen[li] = l.VertsGen;
            s.Win.ListVertN[li] = l.VertN;
        }
        ImageId atlas = TextRig.VkAtlas(vk, out SamplerId atlasSampler);
        bool scene = UiScene.GetVk(out Matrix4x4 vp, out Vector2 k, out ImageId depth);
        Matrix4x4 ortho = TextRig.Ortho(l.ViewW, l.ViewH);
        Room(ref s.WinBinds, l.CmdN);
        for (int i = 0; i < l.CmdN; i++)
        {
            ref UiCmd c = ref l.Cmds[i];
            ref RustAlloyGuiWinBind b = ref s.WinBinds[i];
            b.Tex = c.Kind == UiDrawKind.Text ? new RustAlloyGuiBind { Image = atlas, Sampler = atlasSampler }
                : c.Sampler ? Texture(s, (int)c.Tex) with { Sampler = s.Linear } : Texture(s, (int)c.Tex);
            b.Pal = c.Kind != UiDrawKind.IconPlt ? default
                : c.Pal == Db.PltPalettes.Texture && !s.Palette.IsNull ? new RustAlloyGuiBind { Image = s.Palette, Sampler = s.Nearest }
                : Texture(s, (int)c.Pal);
        }
        var w = new RustAlloyGuiWin
        {
            Screen = screen, Depth = s.Depth, PresentW = PresentTarget.Width, PresentH = PresentTarget.Height,
            ViewW = l.ViewW, ViewH = l.ViewH, Vtx = buf, Layout = s.Win.Layout, SceneDepth = scene ? depth : default,
            Scene = (byte)(scene ? 1 : 0), Fmt = (byte)(vk.DescOf(screen, out ImageDesc sd) ? sd.Fmt : Format.Unknown),
            NoSceneTest = TextRig.NoSceneTest, DepthK0 = k.X, DepthK1 = k.Y,
        };
        *(Matrix4x4*)&w.Ortho = ortho;
        *(Matrix4x4*)&w.Vp = vp;
        RustAlloyGuiOut o;
        fixed (UiCmd* cmds = l.Cmds)
        fixed (RustAlloyGuiWinBind* binds = s.WinBinds)
        fixed (int* rows = l.Rows)
            RustHost.cxrs_alloy_gui_windows(vk.Handle, &w, cmds, (nuint)l.CmdN, binds, (nuint)l.CmdN, rows, (nuint)l.Rows.Length, &o);
        return Took(cl, in o, log);
    }

    /// <summary>Under the loading hold: the window programs, and each one's pipeline into the screen's format, so the
    /// first windows past the hold build none; the rest wait for the next hold frame once the prewarm's budget since
    /// <paramref name="since"/> is spent. Nothing before the GUI's first flush has made its state.</summary>
    internal static void PrewarmWindows(VkBackend vk, long since, ExtenderLog log)
    {
        GuiVkState s = _s;
        Format f = vk.ScreenFormat;
        if (s.Dev != vk || f == Format.Unknown || !WinEnsure(vk, s.Win, log)) return;
        for (uint k = 0; k < KindCount; k++)
        {
            if (AlloyRenderer.VkPrewarmSpent(since)) return;
            RustHost.cxrs_alloy_gui_prewarm(vk.Handle, k, s.Win.Layout.Value, (byte)f);
        }
    }

    /// <summary>The two stages CX's windows draw <paramref name="kind"/> with.</summary>
    private static (string Vs, string Fs) WindowPair(UiDrawKind kind) => (Vk460(TextRig.VertexText), Vk460(TextRig.FragmentText(kind)));

    private static readonly Dictionary<string, uint> WindowUnits = new(StringComparer.Ordinal)
    {
        ["uTex"] = 0, ["uPal"] = 1, ["uDepth"] = TextureSlots.HiliteDepth,
    };

    /// <summary>The program CX's windows draw <paramref name="kind"/> with, translated.</summary>
    internal static VkProgramText WindowText(UiDrawKind kind)
    {
        (string vs, string fs) = WindowPair(kind);
        return RustHost.GlslPair(vs, fs, WindowUnits, scalarBlocks: VulkanToolchain.ScalarBlocks);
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
        if (!w.Layout.IsNull)
        {
            var batch = new List<(string Source, string Name, ShaderStage Kind)>(KindCount * 2);
            for (int k = 0; k < KindCount; k++)
            {
                string label = $"{PipeFeatures.CxWindowProgram}{(UiDrawKind)k}";
                VkProgramText t = WindowText((UiDrawKind)k);
                if (t.Error != null) continue;
                batch.Add((VkBackend.Translate(t.Vs), $"vk {label} vs", ShaderStage.Vertex));
                batch.Add((VkBackend.Translate(t.Fs), $"vk {label} fs", ShaderStage.Fragment));
            }
            VulkanToolchain.PrecompileBatch(CollectionsMarshal.AsSpan(batch));
        }
        w.Loaded = 0;
        for (int k = 0; k < KindCount && !w.Layout.IsNull; k++)
        {
            (string vs, string fs) = WindowPair((UiDrawKind)k);
            if (!SlotPrograms.LoadInterface(vk, RustHost.GuiProgWindow + (uint)k, $"{PipeFeatures.CxWindowProgram}{(UiDrawKind)k}", vs, fs, WindowUnits)) break;
            w.Loaded++;
        }
        w.Ok = !w.Layout.IsNull && w.Loaded == KindCount;
        log.Always(w.Ok ? $"GuiPassVk: CX's windows draw on Vulkan ({KindCount} programs)"
                        : "GuiPassVk: a CX window program or the UI vertex layout was REFUSED (logged above) -- CX's own windows "
                          + "(chat, panels, nameplates) are NOT DRAWN on Vulkan for the session");
        return w.Ok;
    }

    /// <summary>The replay's GL 3.3 text at the version the Vulkan translation targets. The newline is part of the
    /// match, so the line goes as a line and <see cref="ShaderStages.Version"/> arrives whole.</summary>
    internal static string Vk460(string glsl) => glsl.Replace("#version 330 core\n", ShaderStages.Version, StringComparison.Ordinal);
}
