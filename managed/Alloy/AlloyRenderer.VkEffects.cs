using System;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>An effect's loose block: its terms gathered whole by the pass, the block filled and staged by Rust
/// (<c>cx_alloy::frame::effect</c>) in one call. The engine's own state goes beside them for an effect that reads it.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Program <paramref name="p"/>'s block of these terms in this frame's arena, or at <paramref name="reuse"/> when
    /// the slice there holds the same bytes; negative when the arena is full (said). Hot: allocates nothing.</summary>
    private static int VkEffect<T>(VkProg p, in T terms, RustAlloyFeatTerms* feat = null, int reuse = -1) where T : unmanaged, IRustEffect
    {
        VkColourState s = _vkc;
        int at;
        fixed (T* t = &terms)
        {
            var c = new RustAlloyEffectCall { Terms = t, Feat = feat, TermsLen = (uint)sizeof(T), Kind = T.Kind };
            at = RustHost.cxrs_alloy_effect_stage(s.ArenaKey, VkLooseOf(p, s), &c, reuse);
        }
        if (at >= 0) LooseBlock.Tap(p.Members, s.ArenaBytes.Slice(at, p.Block.Length));
        return at;
    }

    /// <summary>The same into <paramref name="into"/>, for a pass whose recording stages its blocks; a program built from a
    /// native stage takes that stage's frame terms. False when Rust refused it.</summary>
    private static bool VkEffectInto<T>(VkProg p, in T terms, RustAlloyFeatTerms* feat, Span<byte> into) where T : unmanaged, IRustEffect
    {
        VkColourState s = _vkc;
        RustAlloyNativeTerms n = default;
        bool native = p.StageA >= 0 || p.StageB >= 0;
        if (native) StageResources.VkNativeTerms(p.StageA, p.StageB, !_capturing, out n);
        bool ok;
        fixed (T* t = &terms)
        fixed (byte* o = into)
        {
            var c = new RustAlloyEffectCall { Terms = t, Feat = feat, Native = native ? &n : null, TermsLen = (uint)sizeof(T), Kind = T.Kind };
            ok = RustHost.cxrs_alloy_effect_fill(s.ArenaKey, VkLooseOf(p, s), &c, o, (nuint)into.Length) != 0;
        }
        if (ok) LooseBlock.Tap(p.Members, into);
        return ok;
    }

    /// <summary>The blocks of draws that differ only in what each has of its own, <paramref name="own"/> holding every draw's one
    /// after the other: their offsets into <paramref name="at"/>, one slice for draws that are alike. One call. False when the
    /// arena is full (said).</summary>
    private static bool VkEffectEach<T>(VkProg p, in T terms, RustAlloyFeatTerms* feat, ReadOnlySpan<float> own, Span<int> at)
        where T : unmanaged, IRustEffect
    {
        VkColourState s = _vkc;
        if (at.IsEmpty) return true;
        bool ok;
        fixed (T* t = &terms)
        fixed (float* o = own)
        fixed (int* a = at)
        {
            var c = new RustAlloyEffectCall { Terms = t, Feat = feat, TermsLen = (uint)sizeof(T), Kind = T.Kind };
            ok = RustHost.cxrs_alloy_effect_each(s.ArenaKey, VkLooseOf(p, s), &c, o, (nuint)(own.Length / at.Length), (nuint)at.Length, a) != 0;
        }
        if (ok) LooseBlock.Tap(p.Members, s.ArenaBytes.Slice(at[0], p.Block.Length));
        return ok;
    }

    /// <summary>One dispatch of an effect's compute stage: its block filled and staged, with the pass block beside it when
    /// <paramref name="pass"/>, and its set 0 resolved into <paramref name="set"/>'s arrays: the caller's own buffers and
    /// images by slot, then the maps it takes by name, then the frame's <paramref name="binds"/>. <paramref name="feat"/> is null for a
    /// stage that takes none. One call. False when the dispatch must sit out: the arena is full (said), or Rust refused the stage.
    /// Hot: allocates nothing.</summary>
    private static bool VkEffectDispatch<T>(VkDefStage st, in T terms, bool pass, in RustAlloyFrameBinds binds, ReadOnlySpan<BufferBinding> storage,
                                            ReadOnlySpan<ImageBinding> sampled, ReadOnlySpan<ImageBinding> images, RustAlloyFogBindSet* set,
                                            out RustAlloyStaged at, RustAlloyFeatTerms* feat = null, ReadOnlySpan<BufferBinding> uniforms = default)
        where T : unmanaged, IRustEffect
    {
        VkColourState s = _vkc;
        at = new RustAlloyStaged { Loose = -1, Pass = -1 };
        ReadOnlySpan<byte> block = pass ? PassStaged : default;
        if (pass && block.IsEmpty) return false;
        Span<ImageBinding> named = stackalloc ImageBinding[sampled.Length + (int)VkBackend.SampledSlots];
        sampled.CopyTo(named);
        int n = sampled.Length + VkNamed(st, named[sampled.Length..]);
        bool ok;
        fixed (T* t = &terms)
        fixed (RustAlloyFrameBinds* pf = &binds)
        fixed (BufferBinding* pb = storage, pu = uniforms)
        fixed (ImageBinding* ps = named, pi = images)
        fixed (byte* pp = block)
        fixed (RustAlloyStaged* pa = &at)
        {
            var c = new RustAlloyEffectDispatch
            {
                Effect = new RustAlloyEffectCall { Terms = t, Feat = feat, TermsLen = (uint)sizeof(T), Kind = T.Kind },
                Binds = pf, Sampled = ps, Images = pi, Storage = pb, Uniforms = pu, Block = pp, BlockLen = (nuint)block.Length, Stamp = _ps.Stamp,
                NSampled = (uint)n, NImages = (uint)images.Length, NStorage = (uint)storage.Length, NUniforms = (uint)uniforms.Length, Mips = VkProbeMips,
            };
            ok = RustHost.cxrs_alloy_dispatch_effect(s.ArenaKey, VkDispatchOf(st, s), &c, set, pa) != 0;
        }
        if (ok) LooseBlock.Tap(st.Members, s.ArenaBytes.Slice(at.Loose, st.Block.Length));
        return ok;
    }

    /// <summary>The block of a compute stage whose pass binds it itself, staged: its offset, negative when the arena is full (said)
    /// or Rust refused the stage.</summary>
    private static int VkEffectBlock<T>(VkDefStage st, in T terms) where T : unmanaged, IRustEffect
    {
        VkColourState s = _vkc;
        var at = new RustAlloyStaged { Loose = -1, Pass = -1 };
        fixed (T* t = &terms)
        {
            var c = new RustAlloyEffectDispatch { Effect = new RustAlloyEffectCall { Terms = t, TermsLen = (uint)sizeof(T), Kind = T.Kind } };
            if (RustHost.cxrs_alloy_dispatch_effect(s.ArenaKey, VkDispatchOf(st, s), &c, null, &at) == 0) return -1;
        }
        LooseBlock.Tap(st.Members, s.ArenaBytes.Slice(at.Loose, st.Block.Length));
        return at.Loose;
    }
}
