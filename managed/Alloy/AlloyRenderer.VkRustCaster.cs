using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The colour machinery's half of the layered caster loop (<c>cx_alloy::caster</c>, driven by
/// <c>CasterPass.VkFlushTarget</c>): the frame's resources a
/// caster stage may read, and each content twin's program and its hosted stage's own images.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The colour arena the content twins' loose and engine blocks are staged in.</summary>
    internal static BufferId VkArenaBuffer => _vkc.Arena;

    /// <summary>The frame's resources a caster stage may read, by kind, for one flush. Only what a stage cannot
    /// mistake for the depth array it writes: every scene and shadow sampler is left null for Rust's type-matched
    /// stand-in, as the content twins' old binds routed them; the palette and the noise unit are the frame's.</summary>
    internal static void VkRustCasterBinds(out RustAlloyFrameBinds t)
    {
        VkColourState s = _vkc;
        t = default;
        t.Ubo[(int)VkUboKind.Zero] = new BufferBinding(RustAnySlot, s.ZeroUbo);
        t.Ssbo[(int)VkSsboKind.Zero] = new BufferBinding(RustAnySlot, s.ZeroSsbo);
        t.Ubo[(int)VkUboKind.Impulses] = new BufferBinding(RustAnySlot, s.Impulses);
        if (!s.ContentRows.IsNull) t.Ssbo[(int)VkSsboKind.Content] = new BufferBinding(RustAnySlot, s.ContentRows, 0, s.ContentSentN);
        t.Ssbo[(int)VkSsboKind.Draw] = new BufferBinding(RustAnySlot, s.Records);
        t.Ssbo[(int)VkSsboKind.Bones] = new BufferBinding(RustAnySlot, VkBones);
        t.Ssbo[(int)VkSsboKind.TexH] = new BufferBinding(RustAnySlot, s.TexH);
        t.Ssbo[(int)VkSsboKind.Plt] = new BufferBinding(RustAnySlot, s.Plt);
        VkRustDecalImages(ref t, s);
        if (!s.Palette.Image.IsNull) t.Sampled[(int)VkSampledKind.PltPal] = new ImageBinding(RustAnySlot, s.Palette.Image);
        int noise = FrameSnapshot.Noise;
        if (noise != 0 && VkTextures.Image(noise) is { IsNull: false } grain)
            t.Sampled[(int)VkSampledKind.TexUnitNoise] = new ImageBinding(RustAnySlot, grain, VkTextures.SamplerId(noise));
        for (int k = 0; k < RustStandIns; k++) t.StandIn[k] = VkStandInOf((VkStandInKind)k, RustAnySlot, s);
        t.Shadow = s.Shadow;
    }

    /// <summary>A golden's frame binds: <see cref="VkRustCasterBinds"/> with the draw records and the texture
    /// handles read from <paramref name="records"/> and <paramref name="texH"/> instead of the frame's.</summary>
    internal static void VkRustCasterBindsForCheck(out RustAlloyFrameBinds t, BufferId records, BufferId texH)
    {
        VkRustCasterBinds(out t);
        t.Ssbo[(int)VkSsboKind.Draw] = new BufferBinding(RustAnySlot, records);
        t.Ssbo[(int)VkSsboKind.TexH] = new BufferBinding(RustAnySlot, texH);
    }

    /// <summary>Content pair <paramref name="feat"/>'s caster twin as Rust holds it, with its hosted stage's own
    /// images appended at <paramref name="ns"/> and <paramref name="ni"/> (grown past their high water only) and its
    /// loose block's size. False when the twin is gone or Rust refused it: its batches take the solid stage.</summary>
    internal static bool VkRustContentCaster(VkBackend vk, int feat, ref ImageBinding[] sampled, ref int ns,
                                             ref ImageBinding[] images, ref int ni, out ulong prog, out int looseLen)
    {
        prog = 0; looseLen = 0;
        VkColourState s = _vkc;
        if (!s.Content.TryGetValue(VkContentKey(feat, ContentVariant.CasterLayer), out VkProg? p) || p == null) return false;
        prog = VkRustProg(vk, p);
        if (prog == 0) return false;
        looseLen = p.BlockBytes;
        if (p.StageBinds.Length == 0) return true;
        VkRustRoom(ref sampled, ns + p.Plan.Length);
        VkRustRoom(ref images, ni + p.Plan.Length);
        foreach (ref readonly RustAlloyPlanEntry e in p.Plan.AsSpan())
            if (e.Class == RustAlloyPlanEntry.Image && StageResources.VkImageFor(p.StageBinds, e.Binding, true) is { } stored) images[ni++] = stored;
            else if (e.Class == RustAlloyPlanEntry.Sampled && StageResources.VkImageFor(p.StageBinds, e.Binding, false) is { } st) sampled[ns++] = st;
        return true;
    }
}
