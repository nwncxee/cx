using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The owned highlight on Vulkan: <see cref="Highlight"/>'s mask -- each highlighted record redrawn in its root's
/// colour, depth-tested against the frame's own depth -- then the one full-screen fill and dilated outline over the
/// finished screen, as GL draws them after the post stack. The mask records through the world pass; its target, its
/// history and the full-screen draws are Rust's (<c>cx_alloy::highlight</c>).
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The mask program on one device, and the mask target Rust made for it.</summary>
    private sealed class VkHlState
    {
        public VkBackend? Dev;
        public VkProg? Mask;
        public int Color = -1;
        public bool Tried;
        /// <summary>Rust's programs handed over since the device or the last shader reload, a bit per <c>RustHost.Hl*</c> slot.</summary>
        public int Handed;
        /// <summary>The mask Rust's arm answered; Rust owns and remakes it.</summary>
        public ImageId Target;
        /// <summary>The mask's own draw table, indexed as the frame's: each masked draw at the level the cull chose.</summary>
        public int[] Counts = [], Bases = [];
        public nint[] Offsets = [];
        /// <summary>This frame's mask holds at least one draw, so the composite runs.</summary>
        public bool Drawn;
        /// <summary>This frame's outline draws, gathered ahead of the blended class.</summary>
        public int Gathered;
        /// <summary>The root colour a content pair's depth twin or the glow occluder writes, as <c>uHlColor</c>, at its
        /// bind; w above 0 has it write the part's own alpha.</summary>
        public Vector4 TwinColour;
    }

    private static VkHlState _vkHl = new();

    /// <summary>Drop the compiled Vulkan highlight programs on <paramref name="vk"/> -- the mask here, the composite, the
    /// resolves and the trigger highlight in Rust -- while preserving targets.</summary>
    private static void VkHlDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassHighlight);
        VkHlState s = _vkHl;
        if (s.Dev != vk) return;
        VkProgFree(vk, s.Mask); s.Mask = null;
        s.Tried = false;
        s.Handed = 0;
    }

    /// <summary>The frame's highlighted draws, sorted into the outline's and the glow's, and the glow's occluder mask
    /// recorded for the second. Runs once the opaque scene is in the depth and before the blended class lays its own: an
    /// object's solid part behind its own blended one (hair, a cloak) must still count as hiding the glow.</summary>
    private static bool VkHighlightGather(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport,
                                          float near, float far, int groups, ExtenderLog log)
    {
        VkHlState s = VkHlOwner(vk);
        s.Gathered = 0;
        if (_capturing) return true;
        int n = Highlight.GatherVk(groups);
        if (n > 0 && !VkHlEnsure(vk, s, viewport[2], viewport[3], log)) { Highlight.UnmaskVk(); n = 0; }
        s.Gathered = n;
        return VkGlowMask(vk, cl, c, in vp, viewport, near, far, groups, log);
    }

    /// <summary>The outline's mask of the draws <see cref="VkHighlightGather"/> found, recorded after the colour passes
    /// against the frame's depth. Nothing when nothing is highlighted.</summary>
    private static bool VkHighlightMask(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport,
                                        float near, float far)
    {
        VkHlState s = VkHlOwner(vk);
        s.Drawn = false;
        return _capturing || s.Gathered == 0
            || VkRecordMaskPass(cl, c, s, s.Target, in vp, viewport, near, far, s.Gathered, occluder: null, out s.Drawn);
    }

    /// <summary>The occluder's blend key (<c>cx_alloy::world</c>): One, one minus source alpha.</summary>
    private const int VkOccluderBlend = 18;

    /// <summary>Record <paramref name="n"/> mask draws into <paramref name="target"/> against the frame's depth, through
    /// the world pass: each draw its own entry, at the level the cull chose for it, biased toward the eye. The outline's
    /// cutouts test equal instead; with <paramref name="occluder"/> the draws are the glow occluder's, which that program
    /// cuts itself and lays over each other by alpha. False when the arena had no room; a recording Rust refused leaves
    /// the mask undrawn.</summary>
    private static bool VkRecordMaskPass(CommandList cl, VkColourState c, VkHlState s, ImageId target, in Matrix4x4 vp,
                                         int* viewport, float near, float far, int n, VkProg? occluder, out bool drew)
    {
        drew = false;
        VkProg plain = occluder ?? s.Mask!;
        int blend = occluder != null ? VkOccluderBlend : 0;
        VkWorldState w = _vkWorld;
        int arena0 = c.ArenaUsed;
        VkRustRoom(ref s.Counts, _dCount.Length);
        VkRustRoom(ref s.Offsets, _dCount.Length);
        VkRustRoom(ref s.Bases, _dCount.Length);
        VkWorldBegin(WorldKindHighlightMask);
        VkWorldOwnDraws(s.Counts, s.Offsets, s.Bases);
        VkProg? prog = null;
        Vector4 bound = new(float.NaN);
        float pull = WorldDepth.Pull(near, far);
        for (int k = 0; k < n; k++)
        {
            (int j, int g, Vector3 rgb, bool equal) = occluder != null ? Highlight.VkGlowOcclDraw(k) : Highlight.VkDraw(k);
            var colour = new Vector4(rgb, occluder != null && _gCls[g] == (byte)AlloyClass.Blended ? 1f : 0f);
            int f = _gVao[g] & ~DbArenaVaoBit;
            if ((uint)f >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)f).IsNull) continue;
            VkProg? p = ShaderFeatures.OutOfPrepass(_gFeat[g]) ? VkContent(_gFeat[g], ContentVariant.Depth) : plain;
            if (p == null) continue;
            if (p.Feat != 0 && !c.Dev!.UnderHold && !VkTryPipeline(p, f, VkTargets.Mask, blend, out _, asyncOnly: true)) continue;
            ulong rust = VkRustProg(c.Dev!, p);
            if (rust == 0) continue;
            if (p != prog || colour != bound)
            {
                if (p == s.Mask)
                {
                    Array.Clear(p.Block);
                    LooseBlock.Capture(p.Members, p.Block);
                    LooseBlock.Set(p.Vp, vp);
                    LooseBlock.Set(s.Color, in rgb);
                    LooseBlock.EndCapture();
                    int loose = VkArena(p.Block);
                    if (loose < 0 || !VkWorldOwnBind(p, loose, default)) { VkWorldAbandon(arena0); return false; }
                }
                else
                {
                    s.TwinColour = colour;
                    if (!VkWorldBind(w, c, p, rust, 0, in vp, viewport, near, far)) { VkWorldAbandon(arena0); return false; }
                }
                prog = p; bound = colour;
            }
            int count = _dCount[j], first = (int)(_dOff[j] / sizeof(ushort)), baseVtx = _dBase[j];
            if (CullPassVk.Ran)
                CullPassVk.ResolveDrawLod(in _dSrc[j], in _dSph[_dSlot[j]], in _dBox[_dSlot[j]], out count, out first, out baseVtx);
            s.Counts[j] = count; s.Offsets[j] = (nint)first * sizeof(ushort); s.Bases[j] = baseVtx;
            VkWorldIndexed(f, j, new DepthState(true, false, equal ? CompareOp.Equal : WorldDepth.NearerOrEqual), VkTargets.Mask, blend,
                           cut: p == s.Mask ? -1f : AlloyClasses.Discard(_gCls[g]), pull: WashPulls(_gWash[g]) ? pull : 0f, bias: !equal,
                           // a blended back face the colour pass culls would hide the glow a second time
                           cull: occluder != null ? VkRaster(g).Cull : CullMode.None);
        }
        // a twin may bind the depth copy, where no barrier can move it once the pass is open
        if (c.Snapshot.Filled) cl.ReadImages([c.DepthRead]);
        ReadOnlySpan<ColorAttachment> colors = [new(target, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        // GL's offset pulls toward the eye by going down; the world's reversed depth goes up
        if (!VkWorldFlush(cl, c, arena0, colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear),
                          viewport[2], viewport[3], indirect: false, phase: 0, writesDepth: false,
                          biasFactor: -Highlight.VkBiasFactor, biasUnits: -Highlight.VkBiasUnits))
            return true;
        drew = w.AnyDrawn;
        return true;
    }

    /// <summary>Can a part of content pair <paramref name="feat"/>, whose depth is its own, draw into the mask?</summary>
    internal static bool VkMaskTwinReady(int feat) => VkContent(feat, ContentVariant.Depth) != null;

    /// <summary>The mask resolved over frames, then the fill and outline over the screen, after the post stack,
    /// when this frame's mask drew (Rust's record). A frame with no mask drops the history, so the next highlight starts
    /// clean.</summary>
    internal static void VkHighlightComposite(VkBackend vk, CommandList cl, ImageId screen, ImageId depth, in Matrix4x4 vpClean,
                                              int* display, ExtenderLog log)
    {
        VkHlState s = _vkHl;
        if (s.Dev != vk || s.Target.IsNull) return;
        RustAlloyHlFrame f = VkHlFrame(RustHost.HlHighlight, depth, in vpClean, display);
        f.Screen = screen.Value;
        f.ScreenFmt = (byte)PostChainVk.FormatOf(screen);
        f.Fill = Highlight.FillOf(Renderer.Highlight.V);
        f.Drawn = s.Drawn ? (byte)1 : (byte)0;
        VkHlRun(vk, cl, ref f, default, log);
    }

    /// <summary>A call of op <paramref name="op"/> with the frame's camera, jitter, depth and velocity.</summary>
    internal static RustAlloyHlFrame VkHlFrame(byte op, ImageId depth, in Matrix4x4 vpClean, int* display)
    {
        var f = new RustAlloyHlFrame
        {
            Op = op,
            VpClean = vpClean,
            InvOk = Matrix4x4.Invert(vpClean, out Matrix4x4 inv) ? (byte)1 : (byte)0,
            Unjitter = PostChain.JitterUv,
            Frame = FrameSeq,
            Images = PostChainVk.PostImages(new PostChainVk.Inputs(default, Depth: depth, Vel: PostStack.VkVelocity)),
        };
        f.InvVp = inv;
        if (display != null) { f.DisplayX = display[0]; f.DisplayY = display[1]; f.DisplayW = display[2]; f.DisplayH = display[3]; }
        return f;
    }

    /// <summary>The rounds one call takes at most: the program loads and the evictions making room.</summary>
    private const int HlRounds = 72;

    /// <summary>The bytes the highlight's uniform arena asks of the device (<c>cx_alloy::reflect::UniformArena</c>).</summary>
    private const long HlBlockBytes = 32 << 10;

    /// <summary>One call of <paramref name="f"/>'s op, its programs handed over and room made as Rust asks; what it
    /// recorded is spliced into <paramref name="cl"/>. <paramref name="stage"/>: the trigger highlight's outlines.</summary>
    internal static RustAlloyHlOut VkHlRun(VkBackend vk, CommandList? cl, ref RustAlloyHlFrame f, ReadOnlySpan<byte> stage,
                                           ExtenderLog log)
    {
        f.Seq = PostChainVk.Gen;
        RustAlloyHlOut o = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < HlRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            fixed (RustAlloyHlFrame* pf = &f)
            fixed (byte* ps = stage)
                RustHost.cxrs_alloy_highlight_record(vk.Handle, pf, ps, (nuint)stage.Length, &o);
            switch (o.Status)
            {
                case RustHost.PassRecorded:
                    if (o.Bytes > 0 && cl != null)
                    {
                        cl.AppendRust(o.Bytes);
                        VkBindTally.Count(VkBindBy.Post, o.Binds);
                    }
                    vk.WakeLinkerIfQueued();   // the pipeline is made per target format as it records
                    return o;
                case RustHost.PassNeedPrograms:
                    VkHlState s = VkHlOwner(vk);
                    s.Handed &= ~o.Need;
                    VkHlLoad(vk, s, o.Need, log);
                    break;
                case RustHost.PassNeedRoom:
                    if (!vk.MakeRoom(HlBlockBytes, ref evictions, ref lastTry)) { o.Status = RustHost.PassFailed; return o; }
                    break;
                default:
                    return o;
            }
        }
        o.Status = RustHost.PassFailed;
        return o;
    }

    /// <summary>The highlight's full-screen programs in <paramref name="need"/> (a bit per <c>RustHost.Hl*</c> slot) not yet
    /// handed to Rust; a refused one Rust says once and sits out. Cold: once per device and shader reload.</summary>
    private static void VkHlLoad(VkBackend vk, VkHlState s, int need, ExtenderLog log)
    {
        for (byte slot = 0; slot < RustHost.HlSlots; slot++)
        {
            int bit = 1 << slot;
            if ((need & ~s.Handed & bit) == 0) continue;
            s.Handed |= bit;
            PostChainVk.LoadReflected(vk, RustHost.PassHighlight, slot, VkHlSource(slot), last: true, log);
        }
    }

    /// <summary>The highlight's full-screen program for <paramref name="slot"/>.</summary>
    private static PostChainVk.PostSource VkHlSource(byte slot) => slot switch
    {
        RustHost.HlComp => new(PostChain.FullscreenVs, Highlight.HighlightCompFs, "highlight composite"),
        RustHost.HlResolve => new(PostChain.FullscreenVs, Highlight.HighlightResolveFs, "highlight resolve"),
        _ => new(PostChain.FullscreenVs, ShaderSource.Get(TriggerHighlight.Fs), "trigger highlight"),
    };

    /// <summary>The highlight's state on <paramref name="vk"/>, replaced whole when the device is another.</summary>
    private static VkHlState VkHlOwner(VkBackend vk)
    {
        VkHlState s = _vkHl;
        if (s.Dev != vk) _vkHl = s = new VkHlState { Dev = vk };
        return s;
    }

    /// <summary>The mask program, then Rust's RGBA8 mask and its two history images at the render size, made once per
    /// device and resized with the view (a resize, or a history image moved back, drops the history). False when any was
    /// refused (said once), which leaves the frame's highlights to the vanilla glow.</summary>
    private static bool VkHlEnsure(VkBackend vk, VkHlState s, int w, int h, ExtenderLog log)
    {
        if (!VkHlPrograms(vk, s, log)) return false;
        var f = new RustAlloyHlFrame { Op = RustHost.HlArm, W = w, H = h };
        RustAlloyHlOut o = VkHlRun(vk, null, ref f, default, log);
        s.Target = new ImageId(o.Image);
        return o.Status == RustHost.PassReady && !s.Target.IsNull;
    }

    /// <summary>The highlight history over <paramref name="h0"/> and <paramref name="h1"/> is dropped once
    /// <paramref name="moved"/> has run between two frames' follows (the history pairs' follow, in Rust).</summary>
    internal static bool VkHlDropsForCheck(VkBackend vk, ImageId h0, ImageId h1, Action moved)
    {
        int seen = 0;
        byte valid = 0;
        RustHost.cxrs_alloy_ssao_history_follow(vk.Handle, h0.Value, h1.Value, &seen, &valid);
        valid = 1;
        moved();
        RustHost.cxrs_alloy_ssao_history_follow(vk.Handle, h0.Value, h1.Value, &seen, &valid);
        return valid == 0;
    }

    /// <summary>The mask program, made once per device by the loading hold's prewarm or the first highlight, which hands
    /// Rust the composite and resolve beside it; false when the mask was refused (logged once), which leaves every
    /// highlight to the vanilla glow.</summary>
    private static bool VkHlPrograms(VkBackend vk, VkHlState s, ExtenderLog log)
    {
        if (!s.Tried)
        {
            s.Tried = true;
            s.Mask = VkBuild(vk, VkPrograms.Id.HighlightMask, log);
            if (s.Mask != null) LooseBlock.Resolve(s.Mask.Names, () => s.Color = LooseBlock.Loc("uColor"));
            else
                log.Always("AlloyRenderer: the Vulkan highlight mask was REFUSED (logged above) -- every highlight takes the "
                         + "vanilla glow on Vulkan this session");
            VkHlLoad(vk, s, (1 << RustHost.HlComp) | (1 << RustHost.HlResolve), log);
        }
        return s.Mask != null;
    }
}
