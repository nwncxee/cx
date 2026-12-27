using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;

using static CX.Alloy.AlloyRenderer;

namespace CX.Alloy;

/// <summary>BATCH ISSUE: upload the staged per-draw records and bone snapshots, then submit the built groups
/// as one multidraw per (program, VDO, texture, primitive) cut -- plus the blended and water variants that
/// ride the same records under different draw state. Hot: nothing on this path allocates. An ADR 0014 module,
/// not a partial: it reaches the renderer's tables through <c>using static</c>, the same static load.</summary>
internal static unsafe class Issue
{
    /// <summary>Forget every cached handle, the render device having gone and taken them with it. Cleared
    /// unconditionally, and nothing is made non-resident -- that would be a call on a dead device.</summary>
    internal static void ForgetHandles()
    {
        InvalidateRecords(RecordWhole.Handles);   // #242: the persistent records hold the handles this forgets
        Array.Clear(_hTid, 0, _hTid.Length);
        Array.Clear(_hVal, 0, _hVal.Length);
    }

    /// <summary>Forget the cached handles at an enrollment. Only meaningful while the cache holds ENGINE names,
    /// which get recycled behind us; with <c>ownedtex</c> armed the names are Alloy's own and are invalidated
    /// precisely by <c>OwnedTextures.Drain</c> -&gt; <see cref="DropHandle"/>.</summary>
    internal static void WipeHandles()
    {
        if (OwnedTextures.Armed) return;
        InvalidateRecords(RecordWhole.Handles);   // #242: same reason as ForgetHandles -- a record outlives the wipe otherwise
        Array.Clear(_hTid, 0, _hTid.Length);
    }

    /// <summary>The record upload's own decision, which no other check reaches: the table goes up WHOLE when a
    /// restage is pending or the capacity grew, the GPU capacity is a high-water mark that never shrinks, and
    /// the dirty list and both flags come back clear. Oracle: the slot counts and flags set before each call.</summary>
    internal static void UploadSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        int ownCap = _recOwnCap, capGpu = _recCapGpu, dirtyN = _recDirtyN;
        bool dirtyAll = _recDirtyAll, texH = _texHDirty;
        try
        {
            const int grown = 7, shrunk = 3;
            _recOwnCap = grown; _recCapGpu = 0; _recDirtyAll = false; _recDirtyN = 2; _texHDirty = true;
            _recDirty[0] = 1; _recDirty[1] = 4;
            UploadDraws();
            check.Expect(_recCapGpu == grown + MaxSkyDraws, "the GPU capacity follows the owned slots plus the sky block");
            check.Expect(_recDirtyN == 0 && !_recDirtyAll && !_texHDirty, "the dirty list and both flags come back clear");
            _recOwnCap = shrunk;
            UploadDraws();
            check.Expect(_recCapGpu == grown + MaxSkyDraws, "a pass with fewer owned slots does not shrink the GPU capacity");
        }
        finally
        {
            _recOwnCap = ownCap; _recCapGpu = capGpu; _recDirtyN = dirtyN;
            _recDirtyAll = dirtyAll; _texHDirty = texH;
        }
    }

    /// <summary>Hand the moved records and this pass's draw order to the Vulkan frame: the moved records go to
    /// the Vulkan table's dirty list, which uploads them in its own frame. The whole table goes up when a
    /// restage is pending or the capacity grew; the GPU capacity is a high-water mark.</summary>
    internal static void UploadDraws()
    {
        RustUploadPlanOut plan = RustHost.P19BatchesPlanDrawUpload(
            _recOwnCap, MaxSkyDraws, _recCapGpu, _recDirtyAll, _recDirtyN, _recDirty.Length);
        _recCapGpu = plan.NewCapGpu;
        bool whole = plan.Whole != 0;
        StaleMirrorRecords(plan.Cap, whole, _recDirty, plan.DirtyCount);
        VkNoteDirty(_recDirty, plan.DirtyCount, whole);
        _recDirtyN = 0; _recDirtyAll = false; _texHDirty = false;
    }

    /// <summary>Did a batch write the depth <see cref="SsaoPass"/> read, and if not, WHICH of the prepass's
    /// exclusions caught it? A batch the prepass skipped must not consume the visibility buffer at all. The
    /// reason travels to the lit stage as the SIGN of <c>uSsaoOn</c> (which tests <c>&gt; 0</c>), so
    /// <c>/alloy viz 35</c> can tell "has no AO" from "CANNOT have AO" on the pixel.</summary>
    internal const int AoIn = 1, AoCutout = -1, AoOutOfPrepass = -2, AoBlended = -3, AoKeyhole = -4;

    /// <summary>Membership is MEASURED (<see cref="_gPrepassed"/>, written by the prepass as it walks); only
    /// the reason a batch is out is inferred, and only to colour <c>/alloy viz 35</c>. Predicting membership
    /// from the class was the bug this replaces.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int AoWhy(int g)
        => _gPrepassed[g] ? AoIn
         : g >= _gOpaqueEnd ? AoBlended
         : _batch[g].Cls == (byte)AlloyClass.Cutout ? AoCutout
         : ShaderFeatures.OutOfPrepass(_batch[g].Feat) ? AoOutOfPrepass
         : _batch[g].Dis ? AoKeyhole
         : AoOutOfPrepass;

    /// <summary>Aurora blend-mode indices (see <see cref="BlendGl"/>) of the one pair OIT accumulates.</summary>
    internal const byte AuroraSrcAlpha = 0, AuroraOneMinusSrcAlpha = 1, AuroraOne = 2;

    /// <summary>Does a lit, non-water batch draw a content pair's deferred program -- built with a deferred twin?</summary>
    internal static bool HostedBody(bool lit, int feat)
        => lit && ShaderFeatures.IsContent(feat) && ContentPrograms.AskReady(feat) && ContentPrograms.HasDeferred(feat);

    /// <summary>Does a lit, non-water batch draw a forward-only content pair (no deferred twin, e.g. post-lighting
    /// colour edits such as wet sheen or palette tinting) via its lean forward program on opaque/cutout passes?</summary>
    internal static bool ForwardOnlyHost(bool lit, int feat)
        => lit && ShaderFeatures.IsContent(feat) && ContentPrograms.AskReady(feat) && ContentPrograms.IsForwardOnly(feat);

    /// <summary>Does a lit blended batch need its lean forward content shader (<see cref="ContentVariant.Forward"/>)?
    /// True for any ready alpha-altering pair (e.g. <c>fs_plt_hair</c>): deferred-capable pairs draw <c>&gt;= 0.99</c>
    /// in Pass 1 and blend fringes in Pass 2, while forward-only pairs run whole in Pass 2 with depth writes instead
    /// of falling back to plain OIT. Non-alpha-altering shaders stay deferred and blend in OIT.</summary>
    internal static bool BlendedAlphaHost(bool lit, int feat)
        => lit && ShaderFeatures.IsContent(feat) && ContentPrograms.AskReady(feat) && ContentPrograms.MayAlterAlpha(feat);

    /// <summary>The content variant a world batch may bind in <c>VkIssue</c>: <see cref="ContentVariant.Deferred"/>
    /// inside the deferred G-buffer pass when the pair has a deferred twin; lean <see cref="ContentVariant.Forward"/>
    /// for the multisample coverage pass (no G-buffer), for a blended alpha-altering pair whose coverage/alpha plain
    /// <c>LitBlended</c> cannot reproduce, or for an opaque/cutout forward-only pair (no deferred twin) so it runs its
    /// own shader with G-buffer writes masked off.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static ContentVariant? WorldContentVariant(bool deferred, bool hostedDeferred,
                                                        bool blendForward = false, bool altersAlpha = false,
                                                        bool opaqueForward = false, bool forwardOnly = false,
                                                        bool coveragePass = false)
        => deferred ? (hostedDeferred ? ContentVariant.Deferred
                       : opaqueForward && forwardOnly ? ContentVariant.Forward : null)
         : coveragePass && hostedDeferred ? ContentVariant.Forward
         : blendForward && altersAlpha ? ContentVariant.Forward
         : opaqueForward && forwardOnly ? ContentVariant.Forward
         : null;

    /// <summary>Should the blended pass skip the plain <c>LitBlended</c> fallback when no custom forward shader bound?
    /// When Pass 1 already drew the custom shader's body into the G-buffer (<paramref name="splitRan"/>) and the pair
    /// alters alpha (e.g. while its lean forward SPIR-V is still compiling) or moves vertices, drawing the plain stage
    /// would paint raw diffuse alpha over custom cutouts or render an undisplaced ghost copy.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool SkipPlainBlendedFallback(bool hostedDeferred, bool altersAlpha, bool mayMove, bool splitRan)
        => hostedDeferred && splitRan && (altersAlpha || mayMove);

    /// <summary>Does a blended batch sit the OIT accumulation out and draw after the resolve, the plain-blend way?
    /// Weighted blending represents only the SrcAlpha / OneMinusSrcAlpha pair (a modulating veil would paint its
    /// colour), and alpha-altering custom shaders (e.g. <c>fs_plt_hair</c>) draw their soft fringe back-to-front
    /// through their lean forward variant. Non-alpha-altering custom shaders stay in OIT on the plain lit stage.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool SitsOitOut(bool blendedAlphaHost, int src, int dst)
        => blendedAlphaHost || src != AuroraSrcAlpha || dst != AuroraOneMinusSrcAlpha;

    /// <summary>Does a plain-blended batch draw its fully covered texels solid ahead of the rest? A wash marked to split does, as does a blended body (<see cref="AlloyRenderer.BodySplits"/>),
    /// and so does a part whose pair's deferred twin this frame can draw, which then pays the forward walk only at its edges.
    /// A forward-only alpha-altering content pair (<paramref name="unhostedAlpha"/>) has no deferred twin, so Pass 1 must
    /// not split it on raw diffuse alpha.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool SplitsSolid(byte wash, bool twin, bool decal, int src, int dst, bool unhostedAlpha = false)
        => !unhostedAlpha && src == AuroraSrcAlpha && dst == AuroraOneMinusSrcAlpha
           && (AlloyRenderer.WashSplits(wash) || (wash == 0 && twin && !decal));

    /// <summary>One <c>Aurora::AuroraBlendModes</c> value as its GL blend factor -- the engine's own
    /// translation table at 0x12f5040, which <c>GLRender::SetBlendFunc</c> @0x4cb0c0 indexes. Out-of-range
    /// values fall back to the pair the engine's own default is, rather than to whatever GL enum 0 means.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static uint BlendGl(int aurora) => aurora switch
    {
        0 => GlSrcAlpha,
        1 => GlOneMinusSrcAlpha,
        2 => GlOne,
        3 => GlZero,
        4 => GlDstColor,
        5 => GlSrcColor,
        6 => GlOneMinusDstAlpha,
        _ => GlSrcAlpha,
    };
}
