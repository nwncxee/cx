using System.Numerics;

namespace CX.Alloy;

/// <summary>The highlight mask golden's fixture: the Vulkan mask's gathered draws set by hand.</summary>
internal static partial class Highlight
{
    /// <summary>What <see cref="MaskDrawsForCheck"/> replaced, for <see cref="RestoreMaskDrawsForCheck"/>.</summary>
    internal sealed class MaskDrawsSaved
    {
        internal int[] Draw = [], Root = [], Grp = [];
        internal bool[] Cut = [];
        internal readonly Vector3[] Cols = new Vector3[MaxHlRoots];
        internal int N, Roots;
    }

    /// <summary>The mask's gathered draws become <paramref name="draws"/> of <paramref name="groups"/>, each its own root of
    /// colour <paramref name="colours"/>, cut where <paramref name="cut"/> says; what they replace is handed back.</summary>
    internal static MaskDrawsSaved MaskDrawsForCheck(int[] draws, int[] groups, Vector3[] colours, bool[] cut)
    {
        HlVkState s = _vkHl;
        var was = new MaskDrawsSaved { Draw = s.Draw, Root = s.Root, Grp = s.Grp, Cut = s.Cut, N = s.N, Roots = s.Roots };
        s.Cols.AsSpan().CopyTo(was.Cols);
        int n = draws.Length;
        s.Draw = (int[])draws.Clone();
        s.Grp = (int[])groups.Clone();
        s.Cut = (bool[])cut.Clone();
        s.Root = new int[n];
        for (int k = 0; k < n; k++) { s.Root[k] = k; s.Cols[k] = colours[k]; }
        s.N = n;
        return was;
    }

    /// <summary>The occluder's gathered draws become <paramref name="draws"/> of <paramref name="groups"/>; what they
    /// replace is handed back for <see cref="RestoreGlowDrawsForCheck"/>.</summary>
    internal static (int[] Draw, int[] Grp, int N) GlowDrawsForCheck(int[] draws, int[] groups)
    {
        HlVkState s = _vkHl;
        (int[], int[], int) was = (s.GlowDraw, s.GlowGrp, s.GlowN);
        (s.GlowDraw, s.GlowGrp, s.GlowN) = ((int[])draws.Clone(), (int[])groups.Clone(), draws.Length);
        return was;
    }

    internal static void RestoreGlowDrawsForCheck((int[] Draw, int[] Grp, int N) was)
        => (_vkHl.GlowDraw, _vkHl.GlowGrp, _vkHl.GlowN) = was;

    /// <summary>The gathered draws <paramref name="was"/> took back.</summary>
    internal static void RestoreMaskDrawsForCheck(MaskDrawsSaved was)
    {
        HlVkState s = _vkHl;
        (s.Draw, s.Root, s.Grp, s.Cut, s.N, s.Roots) = (was.Draw, was.Root, was.Grp, was.Cut, was.N, was.Roots);
        was.Cols.AsSpan().CopyTo(s.Cols);
    }
}
