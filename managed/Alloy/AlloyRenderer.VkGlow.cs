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
/// The vanilla highlight glow on Vulkan: <see cref="GobGlow"/>'s staged quads, one instanced strip each, added over the
/// finished screen after the post stack -- where the engine's <c>Scene::DoHighlightGob</c> drew them -- and
/// depth-tested in the fragment stage against the frame's depth. The quads are one instanced batch of the world pass
/// (<see cref="WorldKindHighlightGlow"/>), which Rust records with its pipeline.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass's program, occluder mask and quad buffer on one device.</summary>
    private sealed class VkGlowState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        /// <summary>The program that draws the highlighted objects' own surfaces into <see cref="Mask"/>.</summary>
        public VkProg? Occl;
        public bool Tried, Live, TexSaid, MaskDrawn, GlowWarmTried, OcclTried;
        public Format GlowTarget;
        public BufferId Recs;
        public long RecCap;
        public ImageId Mask;
        public int MaskW, MaskH;
        public int View = -1, Proj = -1, Rect = -1, Unjitter = -1, MaskOn = -1;
        /// <summary>The program's own sampled bindings: the scene depth, the occluder mask and the highlight texture.</summary>
        public int DepthSlot = -1, MaskSlot = -1, TexSlot = -1;
    }

    private static VkGlowState _vkGlow = new();

    /// <summary>The quads' blend key (<c>cx_alloy::world</c>): One/One, the engine's <c>SetBlendFunc(0, 2)</c> at alpha
    /// folded into the fragment's colour.</summary>
    private const int VkGlowBlend = 19;

    /// <summary>The quads test the depth in the fragment stage, so the pass has no depth attachment.</summary>
    private static readonly DepthState VkGlowDepth = new(false, false, CompareOp.Always);

    /// <summary>Drop the compiled Vulkan highlight glow program on <paramref name="vk"/> while preserving quad buffer and mask image.</summary>
    private static void VkGlowDropPrograms(VkBackend vk)
    {
        VkGlowState s = _vkGlow;
        if (s.Dev != vk) return;
        VkProgFree(vk, s.Prog); s.Prog = null;
        s.Tried = false;
        s.GlowWarmTried = false;
    }

    /// <summary>Drop the occluder program on <paramref name="vk"/>: at a shader reload, and when the module's own shader
    /// text, which its vertex stage is spliced from, changes.</summary>
    private static void VkGlowDropOccluder(VkBackend vk)
    {
        VkGlowState s = _vkGlow;
        if (s.Dev != vk) return;
        VkProgFree(vk, s.Occl); s.Occl = null;
        s.OcclTried = false;
    }

    /// <summary>The glow's state on <paramref name="vk"/>, replaced whole when the device is another.</summary>
    private static VkGlowState VkGlowOwner(VkBackend vk)
    {
        VkGlowState s = _vkGlow;
        if (s.Dev != vk) _vkGlow = s = new VkGlowState { Dev = vk };
        return s;
    }

    /// <summary>The occluder program, made once per device and content; false when it was refused (said once), which leaves
    /// the glow over the object it lights.</summary>
    private static bool VkGlowOccluder(VkBackend vk, VkGlowState s, ExtenderLog log)
    {
        if (s.OcclTried) return s.Occl != null;
        s.OcclTried = true;
        s.Occl = VkBuild(vk, VkPrograms.Id.GlowOcclude, log);
        if (s.Occl == null) log.Always("AlloyRenderer: the Vulkan glow occluder was REFUSED (logged above) -- the highlight glow draws "
                                     + "over the objects it lights this session");
        return s.Occl != null;
    }

    // The first world resolve has the real output format and the active module's
    // shader stack. Do not fetch any icon or allocate a mask until a real draw.
    private static void VkWarmGlow(VkBackend vk, ImageId screen, ExtenderLog log)
    {
        if (_capturing || !Renderer.GlowHighlight) return;
        VkGlowState s = VkGlowOwner(vk);
        if (s.Tried || s.GlowWarmTried || !vk.DescOf(screen, out ImageDesc desc)) return;
        s.GlowWarmTried = true;
        if (!VkGlowEnsure(vk, s, desc.Fmt, log)) s.Tried = false; // allow the normal on-demand attempt
    }

    /// <summary>How much of each pixel the highlighted roots the outline did not cover hide with their own surfaces,
    /// drawn against the opaque scene's depth so <see cref="VkGlowPass"/> keeps the glow behind the object: vanilla's
    /// <c>Scene::DoHighlightGob</c> runs before <c>RenderDynamicGeometry</c>, which draws the object over it, its blended
    /// parts by their alpha.</summary>
    private static bool VkGlowMask(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport,
                                   float near, float far, int groups, ExtenderLog log)
    {
        VkGlowState s = VkGlowOwner(vk);
        s.MaskDrawn = false;
        if (_capturing) return true;
        int n = Highlight.GatherGlowOcclVk(groups);
        if (n == 0) return true;
        if (!VkGlowOccluder(vk, s, log)) return true;
        int w = viewport[2], h = viewport[3];
        if (s.Mask.IsNull || s.MaskW != w || s.MaskH != h)
        {
            vk.Destroy(s.Mask);
            s.Mask = PostChainVk.Target(vk, w, h, Format.Rgba8, "vk glow occluder");
            s.MaskW = w; s.MaskH = h;
        }
        if (s.Mask.IsNull) return true;
        return VkRecordMaskPass(cl, c, VkHlOwner(vk), s.Mask, in vp, viewport, near, far, n, s.Occl, out s.MaskDrawn);
    }

    /// <summary>The glow over <paramref name="screen"/> at <paramref name="display"/>, for every highlighted root the
    /// outline mask did not cover. False only when the device refused an upload or the uniform arena is full.</summary>
    private static bool VkGlowPass(VkBackend vk, CommandList cl, VkColourState c, ImageId screen, in Matrix4x4 view,
                                   in Matrix4x4 proj, int* display, ExtenderLog log)
    {
        VkGlowState s = VkGlowOwner(vk);
        if (_capturing || Highlight.StageGlowVk(EyePos) == 0 || !VkGlowEnsure(vk, s, PostChainVk.FormatOf(screen), log)) return true;
        uint tex = GobGlow.TexName(out bool final, out string resref);
        ImageId img = tex != 0 ? VkTextures.Image((int)tex) : default;
        if (img.IsNull)
        {
            if (final && !s.TexSaid)
            {
                s.TexSaid = true;
                log.Always($"GobGlow: the scene's highlight texture '{resref}' is " + (resref.Length == 0 ? "unset" : "unreadable")
                         + " -- the vanilla highlight glow is NOT DRAWN");
            }
            return true;
        }
        ReadOnlySpan<byte> bytes = MemoryMarshal.AsBytes(GobGlow.Staged());
        int n = bytes.Length / sizeof(GlowRec);
        if (!HeldBuffer.Doubled(vk, ref s.Recs, ref s.RecCap, bytes.Length, BufferUse.Storage, MemoryKind.Upload, "vk highlight glow")) return false;
        cl.UpdateBuffer(s.Recs, 0, bytes);
        bool hasMask = s.MaskDrawn && !s.Mask.IsNull;
        ReadOnlySpan<ImageId> read = hasMask ? [c.Depth, s.Mask] : [c.Depth];
        cl.ReadImages(read);
        int drew = VkGlowRecord(vk, cl, s, c, screen, img, VkTextures.SamplerId((int)tex), hasMask, n, in view, in proj, display);
        if (drew < 0) return false;
        if (drew > 0 && !s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan highlight glow is LIVE -- {n} quad(s), three per visible mesh part of each "
                     + "highlighted root the outline does not cover, over the screen");
        }
        return true;
    }

    /// <summary>The <paramref name="n"/> quads staged in the record buffer, textured by <paramref name="img"/>, added over
    /// <paramref name="screen"/> at <paramref name="display"/> as one instanced batch of the world pass, held behind the
    /// objects' own surfaces when <paramref name="hasMask"/>: 1 when it drew, 0 when the bind or the recording was refused
    /// (logged by Rust), -1 when the arena is full.</summary>
    private static int VkGlowRecord(VkBackend vk, CommandList cl, VkGlowState s, VkColourState c, ImageId screen, ImageId img,
                                    SamplerId samp, bool hasMask, int n, in Matrix4x4 view, in Matrix4x4 proj, int* display)
    {
        int arena0 = c.ArenaUsed;
        VkWorldBegin(WorldKindHighlightGlow);
        int loose = VkGlowLoose(vk, s, screen, in view, in proj, display, hasMask);
        if (loose < 0) { VkWorldAbandon(arena0); return -1; }
        Span<ImageBinding> own = stackalloc ImageBinding[3];
        int k = 0;
        if (s.DepthSlot >= 0) own[k++] = new ImageBinding((uint)s.DepthSlot, c.Depth);
        if (hasMask && s.MaskSlot >= 0) own[k++] = new ImageBinding((uint)s.MaskSlot, s.Mask, c.Linear);
        if (s.TexSlot >= 0) own[k++] = new ImageBinding((uint)s.TexSlot, img, samp);
        ReadOnlySpan<BufferBinding> storage = [new(SsboSlots.Glow, s.Recs)];
        if (!VkWorldOwnBind(s.Prog!, loose, storage, -1, 0, own[..k])) { VkWorldAbandon(arena0); return 0; }
        VkWorldInstanced(0, n, 4, VkGlowDepth, VkTargets.Screen, VkGlowBlend);
        ReadOnlySpan<ColorAttachment> colors = [new(screen, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        return VkWorldFlush(cl, c, arena0, colors, default, display[2], display[3], indirect: false, phase: 0, writesDepth: false,
                            x: display[0], y: display[1], screen: s.GlowTarget) ? 1 : 0;
    }

    /// <summary>The glow's loose block staged in this frame's arena: the camera, with the TAA jitter taken back out of
    /// the projection (the screen is resolved), the display rect the depth fetch maps through, and the mask switch.
    /// Negative when the arena is full.</summary>
    private static int VkGlowLoose(VkBackend vk, VkGlowState s, ImageId screen, in Matrix4x4 view, in Matrix4x4 proj, int* display,
                                   bool hasMask)
    {
        Matrix4x4 clean = proj;
        clean.M31 -= PostChain.JitterX * clean.M34; clean.M32 -= PostChain.JitterY * clean.M34;
        VkProg p = s.Prog!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.View, view);
            LooseBlock.Set(s.Proj, clean);
            // a screen's rows run from the top, so its fragments' y comes back to the scene depth's rows through a flipped origin
            float flipH = vk.FlipHeight(screen), sy = 1f / Math.Max(display[3], 1);
            LooseBlock.Set(s.Rect, [display[0], flipH == 0f ? display[1] : flipH - display[1], 1f / Math.Max(display[2], 1), flipH == 0f ? sy : -sy]);
            LooseBlock.Set(s.Unjitter, PostChain.JitterUv);
            LooseBlock.Set(s.MaskOn, hasMask ? 1f : 0f);
        }
        finally { LooseBlock.EndCapture(); }
        return VkArena(p.Block);
    }

    /// <summary>The program, and its additive, depth-less pipeline into a screen of <paramref name="target"/>'s format
    /// prewarmed, made once per device and again when the format changes; a refusal is said once and the glow sits
    /// out.</summary>
    private static bool VkGlowEnsure(VkBackend vk, VkGlowState s, Format target, ExtenderLog log)
    {
        if (s.Tried && s.GlowTarget != target) VkGlowDropPrograms(vk);
        if (s.Tried) return s.Prog != null;
        s.GlowTarget = target;
        s.Tried = true;
        VkProgramText t = WorldDepth.Translate(ShaderResource.Tokens(ShaderSource.Get("cx_gobglow_v.glsl")),
                                               ShaderResource.Tokens(ShaderSource.Get("cx_gobglow_f.glsl")), VkPrograms.Units);
        VkProg? p = VkBuild(vk, t, "highlight glow", false, log);
        if (p != null)
        {
            LooseBlock.Resolve(p.Names, () =>
            {
                s.View = LooseBlock.Loc("uView"); s.Proj = LooseBlock.Loc("uProj"); s.Rect = LooseBlock.Loc("uViewRect");
                s.Unjitter = LooseBlock.Loc("uUnjitter"); s.MaskOn = LooseBlock.Loc("uMaskOn");
            });
            s.DepthSlot = VkPartSlot(p, "uSceneDepth");
            s.MaskSlot = VkPartSlot(p, "uGlowMask");
            s.TexSlot = VkPartSlot(p, "uTex");
            if (!VkWorldPlainPipeline(vk, p, strip: true, VkTargets.Screen, VkGlowBlend, target)) { VkProgFree(vk, p); p = null; }
        }
        s.Prog = p;
        if (p == null) log.Always("AlloyRenderer: the Vulkan highlight glow program was REFUSED (logged above) -- a highlight the "
                                + "outline does not cover shows nothing on Vulkan this session");
        return p != null;
    }
}
