using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

using static CX.Alloy.AlloyRenderer;

namespace CX.Alloy;

internal static unsafe partial class Highlight
{
    /// <summary>This frame's outline draws for the Vulkan mask: each record's draw index, its root, whether it is a
    /// cutout (tested EQUAL, unbiased), the roots' colours, and which roots the mask covers.</summary>
    private sealed class HlVkState
    {
        public readonly int[] Draw = new int[MaxHlDraws], Root = new int[MaxHlDraws], Grp = new int[MaxHlDraws];
        public readonly bool[] Cut = new bool[MaxHlDraws];
        public readonly int[] GlowDraw = new int[MaxHlDraws], GlowGrp = new int[MaxHlDraws];
        public readonly bool[] GlowCut = new bool[MaxHlDraws];
        public readonly float[] Cols = new float[MaxHlRoots * 3];
        public readonly bool[] Masked = new bool[MaxHlRoots];
        public int N, GlowN, Roots;
    }

    private static readonly HlVkState _vkHl = new();

    /// <summary>Record draws the Vulkan mask takes a frame; past it a highlighted crowd's last parts go unmasked.</summary>
    private const int MaxHlDraws = 4096;

    /// <summary>The outline's draws on Vulkan, gathered off the staged batches: every
    /// highlighted root the source hook claimed and its attached children, matched against the staged batches up to
    /// the blended class's end. A content pair with depth of its own is masked through its depth twin, which keeps the
    /// pair's cuts and vertex placement; a root with no masked draw is left to <see cref="StageGlowVk"/>. The draws gathered.</summary>
    internal static int GatherVk(int groups)
    {
        HlVkState s = _vkHl;
        s.N = 0;
        DbId dbScene = AlloyRenderer.DbPassScene;
        int nGobs = Math.Min(SceneFeed.HighlightCount(dbScene), MaxHlRoots);
        s.Roots = nGobs;
        Array.Clear(s.Masked, 0, nGobs);
        for (int i = 0; i < nGobs; i++)
        {
            SceneFeed.HighlightAt(dbScene, i, out _, out Vector3 c);
            s.Cols[i * 3] = c.X; s.Cols[i * 3 + 1] = c.Y; s.Cols[i * 3 + 2] = c.Z;
        }
        if (nGobs == 0 || !Renderer.OutlineHighlight) return 0;
        IntPtr* targets = stackalloc IntPtr[MaxHlTargets];
        byte* targetRoot = stackalloc byte[MaxHlTargets];
        int nT = 0;
        for (int i = 0; i < nGobs; i++)
        {
            SceneFeed.HighlightAt(dbScene, i, out DbId o, out _);
            if (nT >= MaxHlTargets || !OwnedHighlightDb(o)) continue;
            targetRoot[nT] = (byte)i;
            targets[nT++] = (IntPtr)o.Value;
            nT = DbAttached(o, (byte)i, targets, targetRoot, nT);
        }
        int end = groups < _gBlendEnd ? groups : _gBlendEnd;
        for (int g = 0; g < end && s.N < MaxHlDraws; g++)
        {
            if (ShaderFeatures.OutOfPrepass(_gFeat[g]) && !AlloyRenderer.VkMaskTwinReady(_gFeat[g])) continue;
            for (int j = _gStart[g]; j < _gStart[g] + _gLen[g] && s.N < MaxHlDraws; j++)
            {
                int slot = _dSlot[j];
                if (!DbSlot(slot)) continue;
                int part = _oDbPart[slot];
                if (SceneDb.PartAlpha[part] <= 0f || AlloyRenderer.DbUntextured(slot)) continue;
                IntPtr gob = (IntPtr)SceneDb.PartObj[part].Value;
                int hit = -1;
                for (int k = 0; k < nT; k++)
                    if (targets[k] == gob) { hit = k; break; }
                if (hit < 0) continue;
                s.Draw[s.N] = j; s.Grp[s.N] = g; s.Root[s.N] = targetRoot[hit]; s.Cut[s.N] = _gCls[g] == (byte)AlloyClass.Cutout;
                s.Masked[targetRoot[hit]] = true;
                s.N++;
            }
        }
        return s.N;
    }

    /// <summary>The mask drew nothing this frame (its program or target was refused), so every root falls to the glow.</summary>
    internal static void UnmaskVk() => Array.Clear(_vkHl.Masked, 0, _vkHl.Roots);

    /// <summary>Every highlighted root the mask does not cover, staged into <see cref="GobGlow"/> with its propagating
    /// attachments: an unclaimed channel, a root with no masked draw, or every root when the outline is off. After
    /// <see cref="GatherVk"/>; the quads staged.</summary>
    internal static int StageGlowVk(Vector3 eye)
    {
        HlVkState s = _vkHl;
        if (s.Roots == 0) return 0;
        DbId dbScene = AlloyRenderer.DbPassScene;
        GobGlow.Begin(dbScene, eye);
        IntPtr* kids = stackalloc IntPtr[MaxHlTargets];
        byte* kidRoot = stackalloc byte[MaxHlTargets];
        for (int i = 0; i < s.Roots; i++)
        {
            if (s.Masked[i]) continue;
            SceneFeed.HighlightAt(dbScene, i, out DbId root, out _);
            GobGlow.Stage(root, new Vector3(s.Cols[i * 3], s.Cols[i * 3 + 1], s.Cols[i * 3 + 2]), kids,
                          DbAttached(root, 0, kids, kidRoot, 0));
        }
        return GobGlow.Staged().Length;
    }

    /// <summary>Gathered draw <paramref name="k"/>: its draw index, its batch, its root's colour and its depth rule.</summary>
    internal static (int Draw, int Group, Vector3 Colour, bool Cutout) VkDraw(int k)
    {
        HlVkState s = _vkHl;
        int r = s.Root[k];
        return (s.Draw[k], s.Grp[k], new Vector3(s.Cols[r * 3], s.Cols[r * 3 + 1], s.Cols[r * 3 + 2]), s.Cut[k]);
    }

    /// <summary>Opaque and cutout draws of every highlighted root the outline did not cover (and everything riding it),
    /// gathered off <c>0 .. _gOpaqueEnd</c> so the glow occluder mask keeps glow quads from drawing over the object's
    /// own solid surface -- matching vanilla's <c>DoHighlightGob</c> before <c>RenderDynamicGeometry</c>. Blended draws
    /// are left out so a fading or concealed creature still shows its glow through itself.</summary>
    internal static int GatherGlowOcclVk(int groups)
    {
        HlVkState s = _vkHl;
        s.GlowN = 0;
        if (s.Roots == 0) return 0;
        DbId dbScene = AlloyRenderer.DbPassScene;
        IntPtr* roots = stackalloc IntPtr[MaxHlRoots];
        int nR = 0;
        for (int i = 0; i < s.Roots; i++)
        {
            if (s.Masked[i]) continue;
            SceneFeed.HighlightAt(dbScene, i, out DbId o, out _);
            if (o.Value != 0) roots[nR++] = (IntPtr)o.Value;
        }
        if (nR == 0) return 0;
        int end = groups < _gOpaqueEnd ? groups : _gOpaqueEnd;
        for (int g = 0; g < end && s.GlowN < MaxHlDraws; g++)
        {
            if (ShaderFeatures.OutOfPrepass(_gFeat[g]) && !AlloyRenderer.VkMaskTwinReady(_gFeat[g])) continue;
            for (int j = _gStart[g]; j < _gStart[g] + _gLen[g] && s.GlowN < MaxHlDraws; j++)
            {
                int slot = _dSlot[j];
                if (!DbSlot(slot)) continue;
                int part = _oDbPart[slot];
                if (SceneDb.PartAlpha[part] <= 0f || AlloyRenderer.DbUntextured(slot)) continue;
                DbId po = SceneDb.PartObj[part];
                if (!SceneDb.Objects.Valid(po)) continue;
                IntPtr obj = (IntPtr)po.Value, run = (IntPtr)SceneDb.ObjRunRoot[po.Index].Value;
                bool hit = false;
                for (int k = 0; k < nR; k++)
                    if (roots[k] == obj || roots[k] == run) { hit = true; break; }
                if (!hit) continue;
                s.GlowDraw[s.GlowN] = j; s.GlowGrp[s.GlowN] = g; s.GlowCut[s.GlowN] = _gCls[g] == (byte)AlloyClass.Cutout;
                s.GlowN++;
            }
        }
        return s.GlowN;
    }

    /// <summary>Gathered glow-occluder draw <paramref name="k"/>: its draw index, its batch and its depth rule.</summary>
    internal static (int Draw, int Group, Vector3 Colour, bool Cutout) VkGlowOcclDraw(int k)
    {
        HlVkState s = _vkHl;
        return (s.GlowDraw[k], s.GlowGrp[k], Vector3.One, s.GlowCut[k]);
    }

    /// <summary>The composite's terms: fill opacity, and the mask's bias toward the viewer.</summary>
    internal const float VkFill = FillAlpha, VkBiasFactor = MaskOffsetFactor, VkBiasUnits = MaskOffsetUnits;

    /// <summary>The share of last frame's resolved mask each frame keeps: about twenty frames to settle a jittered edge.</summary>
    internal const float VkHistoryKeep = 0.9f;

    /// <summary>The outline radius in texels of a mask <paramref name="maskW"/> wide, drawn on a screen
    /// <paramref name="displayW"/> wide, so the outline is <see cref="OutlinePx"/> screen pixels at any render scale.</summary>
    internal static float OutlineTexels(int maskW, int displayW)
        => OutlinePx * maskW / displayW;

    /// <summary>Oracle: render scales written as literal sizes, and the outline width they must come to.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Highlight.SelfCheck");
        check.Expect(OutlineTexels(2560, 2560) == 5f, "at full scale the outline is 5 mask texels");
        check.Expect(OutlineTexels(1280, 2560) == 2.5f, "at half scale it is 2,5 mask texels, still 5 screen pixels");
        return check.Ok;
    }
}
