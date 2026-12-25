using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GuiPassVk
{
    /// <summary>Material unit <paramref name="unit"/> of a content draw: <c>texUnit1</c> is 1. An empty or
    /// unresolved unit takes <see cref="GuiVkState.MapStandIn"/> (<c>(0, 0, 0, 1)</c>).</summary>
    private static RustAlloyGuiBind Map(GuiVkState s, in GuiCapture.Draw d, int unit)
    {
        int gl = d.ConAt >= 0 ? GuiCapture.Con.Draws[d.ConAt].Maps[unit - 1] : 0;
        if (gl == 0) return new RustAlloyGuiBind { Image = s.MapStandIn, Sampler = s.Nearest };
        RustAlloyGuiBind b = Texture(s, gl);
        return b.Image == s.StandIn ? new RustAlloyGuiBind { Image = s.MapStandIn, Sampler = s.Nearest } : b;
    }

    /// <summary>GL texture name <paramref name="tex"/>'s Vulkan image: a CX font atlas, a model view's target, an
    /// owned texture's mirror, or an engine texture's copy. A name with none takes the stand-in, counted -- its part
    /// then draws untextured rather than against whatever descriptor the slot held.</summary>
    private static RustAlloyGuiBind Texture(GuiVkState s, int tex)
    {
        if (tex == 0) return new RustAlloyGuiBind { Image = s.StandIn, Sampler = s.Nearest };
        if (TextAtlas.VkImage(tex) is { IsNull: false } atlas) return new RustAlloyGuiBind { Image = atlas, Sampler = TextAtlas.VkSampler };
        if (ViewImage(tex) is { IsNull: false } view) return new RustAlloyGuiBind { Image = view, Sampler = s.Linear };
        if (VkTextures.Image(tex) is { IsNull: false } own) return new RustAlloyGuiBind { Image = own, Sampler = VkTextures.SamplerId(tex) };
        if (s.Dev != null && MirrorEngine(s.Dev, tex, KnobGroup.Log) && VkTextures.Image(tex) is { IsNull: false } copy)
            return new RustAlloyGuiBind { Image = copy, Sampler = VkTextures.SamplerId(tex) };
        s.NoTexture++;
        return new RustAlloyGuiBind { Image = s.StandIn, Sampler = s.Nearest };
    }

    /// <summary>The content table a twin reads, sent when it moved. Its own copy, because a screen with a doll may have no
    /// world frame to send the world's, and a twin takes its maps by name rather than as the handles that copy carries.</summary>
    private static void ContentRows(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        GuiVkState s = _s;
        Db.ContentTable.FillDue();
        long version = Db.ContentTable.Version;
        if (version == s.ConVersion && !s.ConRows.IsNull) return;
        int n = Db.ContentTable.Snapshot(ref s.ConStage);
        if (!Grow(vk, ref s.ConRows, ref s.ConCap, n, BufferUse.Storage, "vk gui content table", log)) return;
        Db.ContentTable.DrawnOn(vk);
        cl.UpdateBuffer(s.ConRows, 0, s.ConStage.AsSpan(0, n));
        s.ConSentN = n;
        s.ConVersion = version;
    }

    /// <summary>The vertex layout of engine stream format <paramref name="fmt"/> at <paramref name="stride"/> bytes,
    /// made on first ask. Every location Alloy's GUI stage declares is fed in every format, because Vulkan has no
    /// constant attribute: a stream without a UV, a normal, a colour or bones feeds those from the position, which
    /// the stage reads only behind a flag such a draw does not carry.</summary>
    private static VertexLayoutId StreamLayout(VkBackend vk, uint fmt, int stride, ExtenderLog log)
    {
        GuiVkState s = _s;
        long key = fmt | (long)stride << 32;
        if (s.Stream.TryGetValue(key, out VertexLayoutId id)) return id;
        if (!GuiStream.Layout(fmt, stride, out GuiStream.Offsets o))
        {
            log.Always($"GuiPassVk: the GUI stream format 0x{fmt:x} does not lay out at {stride} bytes -- those draws are NOT DRAWN");
            s.Stream[key] = default;
            return default;
        }
        VertexAttrib[] attribs =
        [
            new(AlloyRenderer.LocPos, o.PosN, VertexType.Float, o.Pos),
            new(AlloyRenderer.LocUv, 2, VertexType.Float, o.Uv >= 0 ? o.Uv : o.Pos),
            new(AlloyRenderer.LocNrm, 3, VertexType.Float, o.Normal >= 0 ? o.Normal : o.Pos),
            new(GuiPass.LocColor, 4, VertexType.U8Norm, o.Color >= 0 ? o.Color : o.Pos),
            new(AlloyRenderer.LocBoneIdx, 4, VertexType.U8, o.Pos),
            new(AlloyRenderer.LocBoneW, 4, VertexType.Float, o.Pos),
        ];
        id = vk.CreateVertexLayout(new VertexLayoutDesc(attribs, stride, $"gui stream 0x{fmt:x}"));
        s.Stream[key] = id;
        return id;
    }

    /// <summary>Content key <paramref name="key"/>'s Vulkan program, built on its first draw; null = no program of
    /// its own (said once by the build), and those parts draw through Alloy's GUI program as GL's do.</summary>
    private static GuiContent.VkPair? ContentProgram(VkBackend vk, int key, int conAt, ExtenderLog log, bool modelView)
    {
        GuiVkState s = _s;
        // a twin read the lanes of one layout: a later build of the pair is a new one
        int cacheKey = modelView ? ~key : key;
        if (s.Content.TryGetValue(cacheKey, out GuiContent.VkPair? pair)
            && (pair?.Twin is not { } t || t.Epoch == ContentPrograms.Epoch(t.Feat))) return pair;
        pair?.Release(vk);
        pair = GuiContent.VkBuild(vk, key, conAt >= 0 ? GuiCapture.Con.Draws[conAt].Feat : 0, log, modelView);
        s.Content[cacheKey] = pair;
        return pair;
    }
}
