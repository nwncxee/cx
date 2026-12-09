namespace CX.Alloy;

/// <summary>Caster batch stages: plain solid, plain bound-texture mask, and bindless content caster twins
/// (<see cref="ContentVariant.CasterLayer"/>), split by blended vs non-blended fallback policy.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>Caster draw stage kinds encoded in <see cref="KeyStage"/>.</summary>
    internal const int StageSolid = 0, StageMask = 1, StageContent = 2, StageContentBlend = 3;

    /// <summary>True when <paramref name="stage"/> draws through a content pair's layered caster twin.</summary>
    internal static bool IsContentStage(int stage) => stage >= StageContent;

    /// <summary>The stage batch <paramref name="g"/> draws through: solid (0), bound-texture mask (1),
    /// non-blended content twin (2), or blended content twin (3).</summary>
    private static int StageOf(int g) => _gStage[g];

    /// <summary>The stage encoded in batch key <paramref name="key"/>.</summary>
    internal static int StageOfKey(long key) => (int)((key >> KeyStage) & 3L);

    /// <summary>...for a plain mask name (0 = solid, non-zero = bound-texture mask).</summary>
    private static int StageForTex(int tex) => tex != 0 ? StageMask : StageSolid;
}
