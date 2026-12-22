using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static unsafe partial class SmaaStage
{
    /// <summary>The stage on one device: the two tables, the edge and weight targets, and which preset levels' edge and
    /// weight programs Rust holds (stack slots <c>RustHost.StackSmaaEdge</c>/<c>StackSmaaWeight</c> + level), each handed
    /// over on first use of its level.</summary>
    private sealed class SmaaVkState
    {
        public VkBackend? Dev;
        public bool Tried, Failed;
        public ImageId Area, Search, Edges, Weights;
        public int W, H;
        public readonly bool[] Built = new bool[4];
    }

    private static SmaaVkState _vk = new();

    /// <summary>Hand the SMAA edge/weight programs over again on <paramref name="vk"/> (the stack's reload drops Rust's) while
    /// preserving lookup tables and edge/weight targets.</summary>
    internal static void VkDropPrograms(VkBackend vk)
    {
        SmaaVkState s = _vk;
        if (s.Dev != vk) return;
        for (int i = 0; i < s.Built.Length; i++) s.Built[i] = false;
        if (s.Area.IsNull || s.Search.IsNull)
        {
            vk.Destroy(s.Area); s.Area = default;
            vk.Destroy(s.Search); s.Search = default;
            s.Tried = false;
        }
        s.Failed = false;
    }

    /// <summary>The weights the blend stage reads this frame.</summary>
    internal static ImageId VkWeights => _vk.Weights;

    /// <summary><see cref="Ready"/> on Vulkan: the tables, this preset's two programs and the targets at
    /// <paramref name="w"/> x <paramref name="h"/>. False sits the stage out; a refusal is said once and holds for the device.</summary>
    internal static bool ReadyVk(VkBackend vk, int w, int h, ExtenderLog log)
    {
        SmaaVkState s = _vk;
        if (s.Dev != vk) _vk = s = new SmaaVkState { Dev = vk };
        if (s.Failed) return false;
        if (!s.Tried && !VkTables(vk, s, log)) return Fail(s, log, "the area/search tables were missing or REFUSED");
        int level = Post.Smaa.V;
        if (!s.Built[level])
        {
            s.Built[level] = true;
            if (!LoadVk(vk, (byte)(RustHost.StackSmaaEdge + level), log) || !LoadVk(vk, (byte)(RustHost.StackSmaaWeight + level), log))
                return Fail(s, log, $"a SMAA {PresetName(level)} pass did not build (logged above)");
        }
        if (s.W == w && s.H == h) return true;
        vk.Destroy(s.Edges); vk.Destroy(s.Weights);
        const ImageUse use = ImageUse.Sampled | ImageUse.ColorTarget;
        s.Edges = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, w, h, 1, 1, 1, 1, use, "vk smaa edges", AliasLanes.Narrow));
        s.Weights = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, w, h, 1, 1, 1, 1, use, "vk smaa weights", AliasLanes.Weight));
        if (s.Edges.IsNull || s.Weights.IsNull) return Fail(s, log, $"the {w}x{h} edge/weight targets were REFUSED");
        s.W = w; s.H = h;
        log.Info($"SmaaStage: Vulkan edge + weight targets {w}x{h} at SMAA {PresetName(level)}");
        return true;
    }

    /// <summary>Edges of <paramref name="src"/> (predicated against <paramref name="depth"/>), then the weights off them, ahead
    /// of the blend stage's draw. False when either did not draw: the blend then has no weights of this frame's to read,
    /// and a pass refused for good sits the stage out from the next frame on (said once).</summary>
    internal static bool PassesVk(VkBackend vk, CommandList cl, ImageId src, ImageId depth, ExtenderLog log)
    {
        SmaaVkState s = _vk;
        int l = Post.Smaa.V;
        var rect = new Rect(0, 0, s.W, s.H);
        var f = new RustAlloyStageFrame
        {
            Slot = (byte)(RustHost.StackSmaaEdge + l), Terms = RustHost.StackTermsRt, Rt = VkRt,
            Images = PostChainVk.PostImages(new PostChainVk.Inputs(src, Depth: depth)),
        };
        // the edge pass discards non-edges, so last frame's must go: the clear
        bool refused;
        if (PostStack.DrawSmaaVk(vk, cl, ref f, s.Edges, LoadOp.Clear, rect, log, out refused))
        {
            f = new RustAlloyStageFrame
            {
                Slot = (byte)(RustHost.StackSmaaWeight + l), Terms = RustHost.StackTermsRt, Rt = VkRt,
                Images = PostChainVk.PostImages(new PostChainVk.Inputs(default, Edges: s.Edges, Area: s.Area, Search: s.Search)),
            };
            if (PostStack.DrawSmaaVk(vk, cl, ref f, s.Weights, LoadOp.DontCare, rect, log, out refused)) return true;
        }
        if (refused) Fail(s, log, $"a SMAA {PresetName(l)} pass's pipeline or uniform block was REFUSED (logged above)");
        return false;
    }

    /// <summary><c>uRt</c>, SMAA's (1/w, 1/h, w, h), at the targets' size.</summary>
    internal static System.Numerics.Vector4 VkRt => new(1f / _vk.W, 1f / _vk.H, _vk.W, _vk.H);

    /// <summary>Stack slot <paramref name="slot"/>'s SMAA pass, handed to Rust at the preset level the slot names: the
    /// override first, then (logged) the embedded stage. Cold: once per level and reload.</summary>
    internal static bool LoadVk(VkBackend vk, byte slot, ExtenderLog log)
    {
        PostChainVk.PostSource shipped = VkSource(slot, out string fsRef);
        string label = shipped.Label;
        bool stock = ShaderTexts.Pair(PostChain.ShdPostVs, shipped.Vs, fsRef, shipped.Fs, log, label, out string v, out string f);
        if (PostChainVk.LoadReflected(vk, RustHost.PassStack, slot, shipped with { Vs = v, Fs = f }, stock, log) == 0) return true;
        if (stock) return false;
        AlloyRenderer.NotePassShaderFallback(label);
        log.Always($"SmaaStage: {label}'s override did not build (logged above) -- falling back to the embedded stage");
        return PostChainVk.LoadReflected(vk, RustHost.PassStack, slot, in shipped, last: true, log) == 0;
    }

    /// <summary>Stack slot <paramref name="slot"/>'s SMAA pass as shipped, and the resref that overrides it. The slot's
    /// preset becomes <see cref="Level"/>, which the texts are made at.</summary>
    internal static PostChainVk.PostSource VkSource(byte slot, out string fsRef)
    {
        bool edge = slot < RustHost.StackSmaaWeight;
        Level = slot - (edge ? RustHost.StackSmaaEdge : RustHost.StackSmaaWeight);
        fsRef = edge ? ShdEdgeFs : ShdWeightFs;
        return new(ShaderStages.Source(PostChain.ShdPostVs), ShaderStages.Source(fsRef), edge ? "SMAA edges" : "SMAA weights");
    }

    /// <summary>The two embedded tables, uploaded once per device.</summary>
    private static bool VkTables(VkBackend vk, SmaaVkState s, ExtenderLog log)
    {
        s.Tried = true;
        byte[]? area = TableBytes("SmaaArea", AreaW * AreaH * 2), search = TableBytes("SmaaSearch", SearchW * SearchH);
        if (area == null || search == null) return false;
        const ImageUse use = ImageUse.Sampled | ImageUse.CopyDst;
        s.Area = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg8, AreaW, AreaH, 1, 1, 1, 1, use, "vk smaa area"));
        s.Search = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, SearchW, SearchH, 1, 1, 1, 1, use, "vk smaa search"));
        if (s.Area.IsNull || s.Search.IsNull || !vk.Upload(s.Area, 0, 0, area) || !vk.Upload(s.Search, 0, 0, search))
        {
            vk.Destroy(s.Area); s.Area = default;
            vk.Destroy(s.Search); s.Search = default;
            return false;
        }
        return true;
    }

    private static bool Fail(SmaaVkState s, ExtenderLog log, string why)
    {
        s.Failed = true;
        log.Always($"SmaaStage: {why} on Vulkan -- the aa stage sits out on this device; the frame resolves without anti-aliasing");
        return false;
    }
}
