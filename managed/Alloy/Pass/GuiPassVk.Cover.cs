using System;
using System.Collections.Generic;
using CX.Alloy.Db;

namespace CX.Alloy;

internal static partial class GuiPassVk
{
    private static bool IsCoverage(in GuiCapture.Draw d)
        => d.Arena && AlloyClasses.Covers((int)d.ModelClass, d.ModelCoverage);

    private static readonly Dictionary<string, uint> CoverSeedUnits = new(StringComparer.Ordinal) { ["uDepth"] = 0 };
    private static readonly Dictionary<string, uint> EmptyUnits = new(StringComparer.Ordinal);

    private static Dictionary<string, uint> SeedUnits() => CoverSeedUnits;

    // Keep the offscreen seed and depth resolve at 2x even when the world uses more samples.
    private static int ModelSamples(int selected, int limit) => selected >= 2 && limit >= 2 ? 2 : 1;
}
